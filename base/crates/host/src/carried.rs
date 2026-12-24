// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对象交给别的底座进程时怎么说：是哪一种、重新做出来要知道的几样（继承给子进程，[`crate::child`]；复制句柄，`crate::peer`）。
//! 带 fd 的（文件、共享内存），fd 另外交。

// arm64 上只有测试用
#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use base_nt::handles::HandleFlags;
use base_nt::shared::Shared;

/// 对象到了别的进程怎么重新做出来
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Carried {
    Event(Shared),
    Semaphore(Shared),
    Mutant(Shared),
    /// 要带一个 fd
    File(crate::files::Passed),
    /// 要带一个 fd
    Section(base_nt::section::Shape),
    /// Mac 的进程号；已经结束的带着退出码
    Process(u32, Option<u32>),
}

impl Carried {
    /// 要不要带一个 fd
    pub(crate) fn has_fd(&self) -> bool {
        matches!(self, Carried::File(_) | Carried::Section(_))
    }
}

/// 消息内容：一个个小端的数
#[derive(Default)]
pub(crate) struct Body(pub(crate) Vec<u8>);

impl Body {
    pub(crate) fn byte(mut self, value: u8) -> Body {
        self.0.push(value);
        self
    }
    pub(crate) fn number(mut self, value: u32) -> Body {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    pub(crate) fn wide(mut self, value: u64) -> Body {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    pub(crate) fn maybe(self, value: Option<u64>) -> Body {
        self.byte(value.is_some().into()).wide(value.unwrap_or(0))
    }
    pub(crate) fn flags(self, flags: HandleFlags) -> Body {
        self.byte(u8::from(flags.inherit) | u8::from(flags.protect) << 1)
    }
    pub(crate) fn carried(self, what: &Carried) -> Body {
        match what {
            Carried::Event(s) => self.byte(1).number(s.index).wide(s.serial),
            Carried::Semaphore(s) => self.byte(2).number(s.index).wide(s.serial),
            Carried::Mutant(s) => self.byte(3).number(s.index).wide(s.serial),
            Carried::File(crate::files::Passed { keeps_position, root, quota }) => {
                self.byte(4).byte((*keeps_position).into()).byte((*root).into()).maybe(*quota)
            }
            Carried::Section(shape) => {
                let body = self.byte(5).number(shape.protect).number(shape.attributes).wide(shape.size);
                shape.committed.iter().fold(body.number(shape.committed.len() as u32), |body, piece| {
                    body.wide(piece.start).wide(piece.end)
                })
            }
            Carried::Process(mac, exit) => self.byte(6).number(*mac).maybe(exit.map(u64::from)),
        }
    }
}

pub(crate) struct Fields<'a>(pub(crate) &'a [u8]);

impl Fields<'_> {
    pub(crate) fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.bytes::<1>().map(|b| b[0])
    }
    pub(crate) fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }
    pub(crate) fn wide(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }
    pub(crate) fn maybe(&mut self) -> Option<Option<u64>> {
        let (some, value) = (self.byte()? != 0, self.wide()?);
        Some(some.then_some(value))
    }
    pub(crate) fn flags(&mut self) -> Option<HandleFlags> {
        let bits = self.byte()?;
        Some(HandleFlags { inherit: bits & 1 != 0, protect: bits & 2 != 0 })
    }
    pub(crate) fn shared(&mut self) -> Option<Shared> {
        Some(Shared { index: self.number()?, serial: self.wide()? })
    }
    pub(crate) fn carried(&mut self) -> Option<Carried> {
        Some(match self.byte()? {
            1 => Carried::Event(self.shared()?),
            2 => Carried::Semaphore(self.shared()?),
            3 => Carried::Mutant(self.shared()?),
            4 => Carried::File(crate::files::Passed {
                keeps_position: self.byte()? != 0,
                root: self.byte()? != 0,
                quota: self.maybe()?,
            }),
            5 => {
                let (protect, attributes, size) = (self.number()?, self.number()?, self.wide()?);
                let count = self.number()? as usize;
                let committed =
                    (0..count).map(|_| Some(self.wide()?..self.wide()?)).collect::<Option<Vec<_>>>()?;
                Carried::Section(base_nt::section::Shape { protect, attributes, size, committed })
            }
            6 => Carried::Process(self.number()?, self.maybe()?.map(|code| code as u32)),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_carried_reads_back_the_same() {
        let shared = Shared { index: 7, serial: 0x1_2345_6789 };
        let passed = |quota| crate::files::Passed { keeps_position: true, root: false, quota };
        let shape = |committed| base_nt::section::Shape { protect: 4, attributes: 0x400_0000, size: 1 << 33, committed };
        for what in [
            Carried::Event(shared),
            Carried::Semaphore(shared),
            Carried::Mutant(shared),
            Carried::File(passed(None)),
            Carried::File(passed(Some(0x2000))),
            Carried::Section(shape(vec![])),
            Carried::Section(shape(vec![0..0x1000, 0x3000..0x8000])),
            Carried::Process(123, None),
            Carried::Process(123, Some(0xC000_0005)),
        ] {
            let body = Body::default().carried(&what).byte(9).0;
            let mut fields = Fields(&body);
            assert_eq!(fields.carried().as_ref(), Some(&what));
            assert_eq!((fields.byte(), fields.byte()), (Some(9), None));
            // 少一个字节的读不出来，不乱读
            let short = Body::default().carried(&what).0;
            assert_eq!(Fields(&short[..short.len() - 1]).carried(), None);
        }
        assert_eq!(Fields(&[99]).carried(), None);
        // 说有四十亿段、后面却没有的：读不出来，也不先要那么多内存
        let lie = Body::default().byte(5).number(4).number(0).wide(0).number(u32::MAX).0;
        assert_eq!(Fields(&lie).carried(), None);
    }
}
