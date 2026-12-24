// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对象交给别的底座进程时怎么说：是哪一种、重新做出来要知道的几样（继承给子进程，[`crate::child`]；复制句柄，`crate::peer`）。
//! 带 fd 的（文件、共享内存），fd 另外交。

// arm64 上只有测试用
#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use base_nt::handles::HandleFlags;
use base_nt::shared::Shared;

/// 对象到了别的进程怎么重新做出来
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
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

/// 交过去的对象，带着它的安全描述符（挨着放的样子，没有是空的）：那边多要权限也照它看（SM/child_section_2）。
/// 交过去以后再改描述符的，那边不知道
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Carried {
    pub(crate) what: What,
    pub(crate) security: Vec<u8>,
}

impl Carried {
    /// 要不要带一个 fd
    pub(crate) fn has_fd(&self) -> bool {
        matches!(self.what, What::File(_) | What::Section(_))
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
    /// 一段：多长、内容
    pub(crate) fn piece(self, bytes: &[u8]) -> Body {
        let mut body = self.number(bytes.len() as u32);
        body.0.extend_from_slice(bytes);
        body
    }
    pub(crate) fn maybe(self, value: Option<u64>) -> Body {
        self.byte(value.is_some().into()).wide(value.unwrap_or(0))
    }
    pub(crate) fn flags(self, flags: HandleFlags) -> Body {
        self.byte(u8::from(flags.inherit) | u8::from(flags.protect) << 1)
    }
    pub(crate) fn carried(self, carried: &Carried) -> Body {
        let mut body = self.what(&carried.what).number(carried.security.len() as u32);
        body.0.extend_from_slice(&carried.security);
        body
    }
    fn what(self, what: &What) -> Body {
        match what {
            What::Event(s) => self.byte(1).number(s.index).wide(s.serial),
            What::Semaphore(s) => self.byte(2).number(s.index).wide(s.serial),
            What::Mutant(s) => self.byte(3).number(s.index).wide(s.serial),
            What::File(crate::files::Passed {
                keeps_position,
                root,
                facts,
                pipe,
                socket,
                guarded,
                hides_links,
                link,
            }) => {
                let body = self.byte(4).byte((*keeps_position).into()).byte((*root).into());
                let body = body.byte((*guarded).into()).byte((*hides_links).into());
                let body = body.byte(link.is_some().into()).wide(link.unwrap_or(0));
                let body = match facts {
                    None => body.byte(0),
                    Some(f) => [f.kind, f.read_mode, f.share, f.most, f.inbound, f.outbound, f.server.into()]
                        .iter()
                        .fold(body.byte(1), |body, &n| body.number(n)),
                };
                // 管道的名字：几个字加一（0 是不是管道），后面跟着名字
                let units = pipe.as_deref().unwrap_or_default();
                let mut body = body.number(pipe.as_ref().map_or(0, |name| name.len() as u32 + 1));
                body.0.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
                body.wide(socket.map_or(0, |socket| socket.pack()))
            }
            What::Section(shape) => {
                let body = self.byte(5).number(shape.protect).number(shape.attributes).wide(shape.size);
                shape.committed.iter().fold(body.number(shape.committed.len() as u32), |body, piece| {
                    body.wide(piece.start).wide(piece.end)
                })
            }
            What::Process(mac, exit) => self.byte(6).number(*mac).maybe(exit.map(u64::from)),
        }
    }
}

pub(crate) struct Fields<'a>(pub(crate) &'a [u8]);

impl<'a> Fields<'a> {
    pub(crate) fn piece(&mut self) -> Option<&'a [u8]> {
        let length = self.number()? as usize;
        let (piece, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(piece)
    }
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
        let what = self.what()?;
        let (security, rest) = self.number().and_then(|length| self.0.split_at_checked(length as usize))?;
        self.0 = rest;
        Some(Carried { what, security: security.to_vec() })
    }
    fn what(&mut self) -> Option<What> {
        Some(match self.byte()? {
            1 => What::Event(self.shared()?),
            2 => What::Semaphore(self.shared()?),
            3 => What::Mutant(self.shared()?),
            4 => What::File(crate::files::Passed {
                keeps_position: self.byte()? != 0,
                root: self.byte()? != 0,
                guarded: self.byte()? != 0,
                hides_links: self.byte()? != 0,
                link: Some((self.byte()?, self.wide()?)).filter(|(has, _)| *has != 0).map(|(_, id)| id),
                facts: match self.byte()? {
                    0 => None,
                    _ => Some(base_nt::pipe::Facts {
                        kind: self.number()?,
                        read_mode: self.number()?,
                        share: self.number()?,
                        most: self.number()?,
                        inbound: self.number()?,
                        outbound: self.number()?,
                        server: self.number()? != 0,
                    }),
                },
                pipe: match self.number()? {
                    0 => None,
                    count => Some((1..count).map(|_| self.bytes().map(u16::from_le_bytes)).collect::<Option<_>>()?),
                },
                socket: crate::net::Carried::unpack(self.wide()?),
            }),
            5 => {
                let (protect, attributes, size) = (self.number()?, self.number()?, self.wide()?);
                let count = self.number()? as usize;
                let committed = (0..count).map(|_| Some(self.wide()?..self.wide()?)).collect::<Option<Vec<_>>>()?;
                What::Section(base_nt::section::Shape { protect, attributes, size, committed })
            }
            6 => What::Process(self.number()?, self.maybe()?.map(|code| code as u32)),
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
        let passed = |facts: Option<base_nt::pipe::Facts>| {
            let pipe = facts.map(|_| "LOCAL\\雪".encode_utf16().collect());
            crate::files::Passed {
                keeps_position: true,
                root: false,
                facts,
                pipe,
                socket: None,
                guarded: true,
                hides_links: false,
                link: None,
            }
        };
        let facts =
            base_nt::pipe::Facts { kind: 1, read_mode: 1, share: 3, most: 4, inbound: 5, outbound: 6, server: true };
        let socket = crate::net::Carried {
            create: base_nt::socket::Create { family: 23, kind: 1, protocol: 6 },
            listening: true,
            connected: false,
            bound: true,
            nonblocking: true,
        };
        let shape =
            |committed| base_nt::section::Shape { protect: 4, attributes: 0x400_0000, size: 1 << 33, committed };
        for what in [
            What::Event(shared),
            What::Semaphore(shared),
            What::Mutant(shared),
            What::File(passed(None)),
            What::File(passed(Some(facts))),
            What::File(crate::files::Passed { socket: Some(socket), ..passed(None) }),
            What::File(crate::files::Passed { pipe: Some(Vec::new()), ..passed(None) }),
            What::File(crate::files::Passed { guarded: false, hides_links: true, link: Some(7), ..passed(None) }),
            What::Section(shape(vec![])),
            What::Section(shape(vec![0..0x1000, 0x3000..0x8000])),
            What::Process(123, None),
            What::Process(123, Some(0xC000_0005)),
        ] {
            let what = Carried { security: if what == What::Event(shared) { vec![] } else { vec![1, 2, 3] }, what };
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
