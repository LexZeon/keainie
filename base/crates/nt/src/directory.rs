// SPDX-License-Identifier: LGPL-2.1-or-later
//! 列一个对象目录里有什么：`NtQueryDirectoryObject`（文档「NtQueryDirectoryObject function」，微软写明「可能会改」，题问的是真 Windows）。
//! 借来的 kernelbase 靠它答 GetLogicalDrives、QueryDosDeviceW(NULL)。
//!
//! 依据：文档「NtQueryDirectoryObject」和 tools/nt-answers/w_drives.h 的题（题目名写在规则旁边）。

/// 文档「Directory Object Access Rights」的 DIRECTORY_QUERY
pub const DIRECTORY_QUERY: u32 = 1;
/// OBJECT_DIRECTORY_INFORMATION：名字、种类各一个 UNICODE_STRING（64 位的 16 个字节）
const ENTRY: usize = 32;

/// 目录里的一样东西：名字、是哪一种（`SymbolicLink`、`Directory` 这些）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: Vec<u16>,
    pub kind: &'static str,
}

/// 要写回去的：`bytes` 放在程序给的地方，`context` 是下回从第几个问起，`need` 是用了（不够时是要）几个字节
#[derive(Debug, PartialEq, Eq)]
pub struct Batch {
    pub bytes: Vec<u8>,
    pub count: usize,
    pub need: usize,
}

impl Listed {
    /// 两个名字各带一个结尾的 0 要几个字节，连这一项的格子
    fn size(&self) -> usize {
        ENTRY + (self.name.len() + 1) * 2 + (self.kind.len() + 1) * 2
    }
}

/// 从 `entries` 开头起能放下几样就放几样（`single` 只放一样），放在 `at` 开始、`room` 个字节的地方。前面是一格一格的
/// OBJECT_DIRECTORY_INFORMATION，跟一格全 0 的，再后面是一个个名字（名字、种类，都带结尾的 0）。
/// 一样也放不下的 `count` 是 0、`need` 是放下头一样要多少（[`Batch::need`]）
pub fn fill(entries: &[Listed], single: bool, at: u64, room: usize) -> Batch {
    let most = if single { 1 } else { usize::MAX };
    let mut used = ENTRY;
    let mut count = 0;
    for entry in entries.iter().take(most) {
        if used + entry.size() > room {
            break;
        }
        used += entry.size();
        count += 1;
    }
    if count == 0 {
        let need = entries.first().map_or(0, |first| ENTRY + first.size());
        return Batch { bytes: Vec::new(), count: 0, need };
    }
    let mut bytes = vec![0u8; (count + 1) * ENTRY];
    for (i, entry) in entries[..count].iter().enumerate() {
        let kind: Vec<u16> = entry.kind.encode_utf16().collect();
        for (half, text) in [&entry.name, &kind].into_iter().enumerate() {
            let (length, address) = ((text.len() * 2) as u16, at + bytes.len() as u64);
            let cell = i * ENTRY + half * ENTRY / 2;
            bytes[cell..cell + 2].copy_from_slice(&length.to_le_bytes());
            bytes[cell + 2..cell + 4].copy_from_slice(&(length + 2).to_le_bytes());
            bytes[cell + 8..cell + 16].copy_from_slice(&address.to_le_bytes());
            bytes.extend(text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()));
        }
    }
    Batch { need: bytes.len(), bytes, count }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(name: &str, kind: &'static str) -> Listed {
        Listed { name: name.encode_utf16().collect(), kind }
    }

    /// 第几格的第几半（名字、种类）：长度、最多多长、写的字
    fn text(bytes: &[u8], at: u64, cell: usize, half: usize) -> (u16, String) {
        let cell = &bytes[cell * ENTRY + half * 16..];
        let length = u16::from_le_bytes([cell[0], cell[1]]);
        assert_eq!(u16::from_le_bytes([cell[2], cell[3]]), length + 2, "带结尾的 0");
        let from = (u64::from_le_bytes(cell[8..16].try_into().unwrap()) - at) as usize;
        let raw = &bytes[from..from + usize::from(length) + 2];
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
        assert_eq!(units.last(), Some(&0));
        (length, String::from_utf16_lossy(&units[..units.len() - 1]))
    }

    #[test]
    fn one_and_many() {
        let all = [listed("C:", "SymbolicLink"), listed("Inner", "Directory"), listed("Z:", "SymbolicLink")];
        let at = 0x7000_0000;
        let one = fill(&all, true, at, 1024);
        assert_eq!((one.count, one.need), (1, 64 + 6 + 26));
        assert_eq!(text(&one.bytes, at, 0, 0), (4, "C:".into()));
        assert_eq!(text(&one.bytes, at, 0, 1), (24, "SymbolicLink".into()));
        assert_eq!(one.bytes[ENTRY..ENTRY * 2], [0u8; ENTRY], "后面跟一格全 0 的");
        let many = fill(&all, false, at, 1024);
        assert_eq!(many.count, 3);
        assert_eq!(text(&many.bytes, at, 1, 0).1, "Inner");
        assert_eq!(text(&many.bytes, at, 2, 1).1, "SymbolicLink");
        assert_eq!(many.bytes[ENTRY * 3..ENTRY * 4], [0u8; ENTRY]);
    }

    #[test]
    fn room_is_never_passed() {
        let all = [listed("C:", "SymbolicLink"), listed("Inner", "Directory"), listed("Z:", "SymbolicLink")];
        for room in 0..400 {
            for single in [true, false] {
                let got = fill(&all, single, 0, room);
                assert!(got.bytes.len() <= room, "{room}");
                assert!(got.count > 0 || got.need > room, "{room}：放不下就说要多少");
                let next = all.get(got.count);
                if !single {
                    assert!(
                        got.count == 0 || next.is_none_or(|n| got.need + n.size() > room),
                        "{room}：放得下的都放了"
                    );
                }
            }
        }
        assert_eq!(fill(&[], false, 0, 400).count, 0);
    }
}
