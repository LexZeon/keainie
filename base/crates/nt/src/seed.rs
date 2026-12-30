// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表的种子（ADR 0262）：一棵事先算好、只读的键树，摆成一串字节。底座把它接在注册表的根上，
//! 哪把键第一次需要值或子键才展开这一层（[`crate::registry`] 的 `lock`）。只列子键名时，子键自己不用展开。
//! 运行时 dll 的注册脚本（[`crate::registrar`]）每个环境算一次、存成这个样子，进程起来时只读一个文件。
//!
//! 摆法（小端）：
//!
//! ```text
//! 键   = u32 整个键（连子键）多少字节 | u16 名字几个字 | 名字（UTF-16） | u32 几个值 | 值… | u32 几个子键 | 键…
//! 值   = u16 名字几个字 | 名字 | u32 类型 | u32 数据多少字节 | 数据
//! ```
//!
//! 最外面那把键叫 `REGISTRY`（注册表的根）。读的时候每一处都查边界：坏的种子只是读不出来，不会崩。

/// 读出来的一把键（只这一层）：名字、值（名字、类型、数据）、每个子键在种子里的位置
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node<'a> {
    pub name: Vec<u16>,
    pub values: Vec<(Vec<u16>, u32, &'a [u8])>,
    pub children: Vec<usize>,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(out)
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn name(&mut self) -> Option<Vec<u16>> {
        let units = self.u16()? as usize;
        let bytes = self.take(units * 2)?;
        Some(bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
    }
}

/// `at` 处那把键的名字
pub fn name(bytes: &[u8], at: usize) -> Option<Vec<u16>> {
    let mut r = Reader { bytes, at: at.checked_add(4)? };
    r.name()
}

/// `at` 处那把键这一层；子键只给位置，不往下读
pub fn read(bytes: &[u8], at: usize) -> Option<Node<'_>> {
    let mut r = Reader { bytes, at };
    let size = r.u32()? as usize;
    let end = at.checked_add(size)?;
    if end > bytes.len() || size < 4 {
        return None;
    }
    let mut r = Reader { bytes: &bytes[..end], at: r.at };
    let name = r.name()?;
    let values = (0..r.u32()?)
        .map(|_| {
            let name = r.name()?;
            let kind = r.u32()?;
            let length = r.u32()? as usize;
            Some((name, kind, r.take(length)?))
        })
        .collect::<Option<Vec<_>>>()?;
    let count = r.u32()?;
    let mut children = Vec::with_capacity(count.min(4096) as usize);
    for _ in 0..count {
        let child = r.at;
        let size = r.u32()? as usize;
        if size < 4 {
            return None;
        }
        r.take(size - 4)?;
        children.push(child);
    }
    Some(Node { name, values, children })
}

/// 写一把键：先占住长度那 4 个字节，写完再回来填
pub struct Writer {
    pub bytes: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer { bytes: Vec::new() }
    }

    fn name(&mut self, name: &str) {
        let units: Vec<u16> = name.encode_utf16().collect();
        self.bytes.extend_from_slice(&(units.len() as u16).to_le_bytes());
        self.bytes.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    }

    /// 写一把键：名字、值，再由 `children` 往里写子键
    pub fn key(&mut self, name: &str, values: &[(String, u32, Vec<u8>)], children: impl FnOnce(&mut Writer) -> u32) {
        let start = self.bytes.len();
        self.bytes.extend_from_slice(&[0; 4]);
        self.name(name);
        self.bytes.extend_from_slice(&(values.len() as u32).to_le_bytes());
        for (value, kind, data) in values {
            self.name(value);
            self.bytes.extend_from_slice(&kind.to_le_bytes());
            self.bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            self.bytes.extend_from_slice(data);
        }
        let count_at = self.bytes.len();
        self.bytes.extend_from_slice(&[0; 4]);
        let count = children(self);
        self.bytes[count_at..count_at + 4].copy_from_slice(&count.to_le_bytes());
        let size = (self.bytes.len() - start) as u32;
        self.bytes[start..start + 4].copy_from_slice(&size.to_le_bytes());
    }
}

impl Default for Writer {
    fn default() -> Writer {
        Writer::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn sample() -> Vec<u8> {
        let mut w = Writer::new();
        w.key("REGISTRY", &[], |w| {
            w.key("MACHINE", &[("V".into(), 4, vec![1, 0, 0, 0])], |w| {
                w.key("A", &[], |_| 0);
                w.key("B", &[], |w| {
                    w.key("C", &[], |_| 0);
                    1
                });
                2
            });
            1
        });
        w.bytes
    }

    #[test]
    fn reads_one_level_at_a_time() {
        let bytes = sample();
        let root = read(&bytes, 0).unwrap();
        assert_eq!(root.name, wide("REGISTRY"));
        assert_eq!(root.children.len(), 1);
        let machine = read(&bytes, root.children[0]).unwrap();
        assert_eq!(machine.values, [(wide("V"), 4, &[1u8, 0, 0, 0][..])]);
        let names: Vec<Vec<u16>> = machine.children.iter().map(|&at| name(&bytes, at).unwrap()).collect();
        assert_eq!(names, [wide("A"), wide("B")]);
        let b = read(&bytes, machine.children[1]).unwrap();
        assert_eq!(name(&bytes, b.children[0]).unwrap(), wide("C"));
    }

    #[test]
    fn broken_seeds_read_as_nothing() {
        let bytes = sample();
        for cut in [0, 3, 10, bytes.len() - 1] {
            assert!(read(&bytes[..cut], 0).is_none(), "{cut}");
        }
        let mut bad = bytes.clone();
        bad[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&bad, 0).is_none());
        assert!(read(&bytes, usize::MAX - 2).is_none());
        assert!(name(&bytes, usize::MAX).is_none());
    }
}
