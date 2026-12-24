// SPDX-License-Identifier: LGPL-2.1-or-later
//! 列文件夹：`NtQueryDirectoryFile`（文档「NtQueryDirectoryFile」「ZwQueryDirectoryFile」）。
//!
//! 照第四十一批真 Windows 的答案（tools/nt-answers/q_listdir.h，四台一样）：
//! - 第一次查（或者带「重来」）时给的查找条件记下来，之后不带「重来」时给的条件不算；带「重来」又给了条件就换成新的
//!   （/replace_restart）。第一次没给条件就是全部。
//! - 缓冲区连一条都放不下：写进放得下的部分，答 80000005，Information 是缓冲区长度，名字长度一格照写全长，
//!   **这一条不算列过**，下次还给它（/c63_one_short、/c63_next_short）。
//! - 一次给多条时每条从 8 的倍数开始，上一条的「下一条在哪」指过去，最后一条是 0；Information 是最后一条的末尾（/c63_chain）。
//!   放不下的那条留到下次。
//! - 一个都没有：这个句柄第一次查时答 C000000F，之后（包括重来）都答 80000006，Information 是 0（/miss、/end）。
//!
//! 名字按大写后的 UTF-16 排序（/c63_chain 里 B1 在 B2 前面）；`.`、`..` 放最前面（没问过，FindFirstFile 的文档说会有），
//! 盘的根没有这两条（由读文件夹的那一边不交）。查找条件的通配符照文档「FsRtlIsNameInExpression」，见 [`wildcard`]。

use crate::Status;

/// 文档「FILE_INFORMATION_CLASS」里列文件夹的几类
pub const FILE_DIRECTORY_INFORMATION: u32 = 1;
pub const FILE_FULL_DIRECTORY_INFORMATION: u32 = 2;
pub const FILE_BOTH_DIRECTORY_INFORMATION: u32 = 3;
pub const FILE_NAMES_INFORMATION: u32 = 12;
pub const FILE_ID_BOTH_DIRECTORY_INFORMATION: u32 = 37;
pub const FILE_ID_FULL_DIRECTORY_INFORMATION: u32 = 38;
pub const FILE_ID_EXTD_DIRECTORY_INFORMATION: u32 = 60;
pub const FILE_ID_EXTD_BOTH_DIRECTORY_INFORMATION: u32 = 63;
/// 名字类一条的固定部分有多长（名字从这里开始）
const NAMES_FIXED: usize = 12;

/// 文件夹里的一条：名字（UTF-16）、四个时间（FILETIME）、文件尾、分配量、属性、编号
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u16>,
    /// 建立、访问、写、改动
    pub times: [i64; 4],
    pub end_of_file: u64,
    pub allocation: u64,
    pub attributes: u32,
    pub id: u128,
}

/// 一个打开的文件夹句柄列到哪了
#[derive(Debug, Default)]
pub struct Cursor {
    /// 查过没有：第一次一个都没有答 C000000F，之后答 80000006
    asked: bool,
    /// 记下的查找条件（大写），None 是全部
    mask: Option<Vec<u16>>,
    /// 按条件筛过、排好的
    entries: Vec<Entry>,
    next: usize,
}

/// 一次查询要的
#[derive(Debug, Clone)]
pub struct Ask {
    pub class: u32,
    pub length: u32,
    pub single: bool,
    pub mask: Option<Vec<u16>>,
    pub restart: bool,
}

/// 查到的：状态（成功或 80000005、80000006）、要写进缓冲区的字节、Information
#[derive(Debug, PartialEq, Eq)]
pub struct Listed {
    pub status: Status,
    pub bytes: Vec<u8>,
    pub information: u64,
}

const NOT_ASKED: [u32; 3] = [32, 33, 50];
/// 对象编号（29）：文档列着，普通文件夹上真 Windows 答 C0000003，但和 4、20 不一样，IO_STATUS_BLOCK 的 Information
/// 写成 0（/not_listing 的 info=0；Status 那一半没问）。像是过了参数检查、由文件夹那边拒的，所以在句柄之后答。
pub fn refused_by_the_folder(class: u32) -> bool {
    class == FILE_OBJECT_ID_INFORMATION
}
const FILE_OBJECT_ID_INFORMATION: u32 = 29;

/// 这一类做了没有、一条的固定部分多长。
pub fn fixed_size(class: u32) -> Result<usize, Status> {
    if class == FILE_NAMES_INFORMATION {
        return Ok(NAMES_FIXED);
    }
    if let Some(shape) = Shape::of(class) {
        return Ok(shape.fixed);
    }
    // 文档还列了配额、重解析点、事务（32、33、50），没问过、没做
    if NOT_ASKED.contains(&class) {
        return Err(Status::NOT_IMPLEMENTED);
    }
    // 别的都答 C0000003：文件的基本信息（4）、文件尾（20），连文档列着的对象编号（29，普通文件夹上）也是
    // （第五十四批 /not_listing，64 位两台一样；32 位经 WOW64 的 4、20 答 C0000002，底座只跑 64 位）
    Err(Status::INVALID_INFO_CLASS)
}

/// 带时间、大小、属性的几类一条怎么排。各类的文档（FILE_DIRECTORY_INFORMATION、FILE_FULL_DIR_INFORMATION、
/// FILE_BOTH_DIR_INFORMATION、FILE_ID_BOTH_DIR_INFORMATION、FILE_ID_FULL_DIR_INFORMATION、FILE_ID_EXTD_DIR_INFORMATION、
/// FILE_ID_EXTD_BOTH_DIR_INFORMATION）前面都一样：下一条、索引、4 个时间、文件尾、分配量、属性、名字长度（到 64）；
/// 后面各有各的：EA 长度、短名（长度 1 字节、补 1 字节、12 个 WCHAR）、编号（64 位的照 8 字节对齐，128 位的）、重解析标记
struct Shape {
    fixed: usize,
    /// 编号在哪、几字节
    id: Option<(usize, usize)>,
}

impl Shape {
    fn of(class: u32) -> Option<Shape> {
        let (fixed, id) = match class {
            FILE_DIRECTORY_INFORMATION => (64, None),
            FILE_FULL_DIRECTORY_INFORMATION => (68, None),
            FILE_BOTH_DIRECTORY_INFORMATION => (94, None),
            FILE_ID_BOTH_DIRECTORY_INFORMATION => (104, Some((96, 8))),
            FILE_ID_FULL_DIRECTORY_INFORMATION => (80, Some((72, 8))),
            FILE_ID_EXTD_DIRECTORY_INFORMATION => (88, Some((72, 16))),
            FILE_ID_EXTD_BOTH_DIRECTORY_INFORMATION => (114, Some((72, 16))),
            _ => return None,
        };
        Some(Shape { fixed, id })
    }
}

impl Cursor {
    /// 查一次。`read` 读出文件夹里现在有的（第一次和重来时才读），交给它的是「这个名字要不要」：
    /// 对不上条件的可以不取信息、不交（ADR 0306），交了也会再筛一遍。
    pub fn ask(
        &mut self,
        ask: &Ask,
        read: impl FnOnce(&dyn Fn(&[u16]) -> bool) -> Result<Vec<Entry>, Status>,
    ) -> Result<Listed, Status> {
        let fixed = fixed_size(ask.class)?;
        // 连固定部分都放不下：没问过，照别的查询答长度不对
        if (ask.length as usize) < fixed {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let first = !self.asked;
        if first || ask.restart {
            if first || ask.mask.is_some() {
                self.mask = ask.mask.as_ref().map(|m| upper(m)).filter(|m| !is_everything(m));
            }
            let read = read(&|name| self.matches(name))?;
            let mut entries: Vec<Entry> = read.into_iter().filter(|e| self.matches(&e.name)).collect();
            entries.sort_by_cached_key(|e| order(&e.name));
            self.entries = entries;
            self.next = 0;
        }
        self.asked = true;
        if self.next >= self.entries.len() {
            return if first { Err(Status::NO_SUCH_FILE) } else { Ok(Listed::nothing()) };
        }
        let length = ask.length as usize;
        let mut out = Vec::new();
        let mut last = None;
        while let Some(entry) = self.entries.get(self.next) {
            let one = layout(ask.class, entry);
            let start = last.map_or(0, |_| out.len().next_multiple_of(8));
            if start + one.len() > length {
                if last.is_none() {
                    out.extend_from_slice(&one[..length]);
                    return Ok(Listed { status: Status::BUFFER_OVERFLOW, bytes: out, information: length as u64 });
                }
                break;
            }
            if let Some(previous) = last {
                let step = (start - previous) as u32;
                out[previous..previous + 4].copy_from_slice(&step.to_le_bytes());
                out.resize(start, 0);
            }
            out.extend_from_slice(&one);
            last = Some(start);
            self.next += 1;
            if ask.single {
                break;
            }
        }
        let information = out.len() as u64;
        Ok(Listed { status: Status::SUCCESS, bytes: out, information })
    }

    fn matches(&self, name: &[u16]) -> bool {
        match &self.mask {
            None => true,
            // 没有通配符就是这一个名字（不分大小写）。[`upper`] 一个字换一个字、长度不变，长度不同的先不要，
            // 免得每一项都大写、填表（ADR 0306：7-Zip 解出每个文件前按名字查一次，几百项的文件夹每次都比一遍）
            Some(mask) if !mask.iter().any(|&c| WILDCARDS.contains(&c)) => {
                mask.len() == name.len() && upper(name) == *mask
            }
            Some(mask) => wildcard(mask, &upper(name)),
        }
    }
}

impl Listed {
    fn nothing() -> Listed {
        Listed { status: Status::NO_MORE_FILES, bytes: Vec::new(), information: 0 }
    }
}

/// 一条的字节（名字写全，不补齐）
fn layout(class: u32, entry: &Entry) -> Vec<u8> {
    let name_bytes: Vec<u8> = entry.name.iter().flat_map(|c| c.to_le_bytes()).collect();
    let mut out = match class {
        // 文档「FILE_NAMES_INFORMATION」：下一条、索引、名字长度、名字
        FILE_NAMES_INFORMATION => vec![0u8; NAMES_FIXED],
        // 别的见 [`Shape`]。索引是 0（/c63_wide 的 index=0），没有短名、EA。符号链接的重解析标记：有单独一格的（60、63）放那一格，
        // 别的放在 EA 长度那一格（[MS-FSCC] 2.4.8 这些：有 FILE_ATTRIBUTE_REPARSE_POINT 时 EaSize 是标记；真 Windows Server 2025 一样）
        _ => {
            let shape = Shape::of(class).expect("fixed_size 先查过");
            let mut fixed = vec![0u8; shape.fixed];
            for (i, time) in entry.times.iter().enumerate() {
                fixed[8 + i * 8..16 + i * 8].copy_from_slice(&time.to_le_bytes());
            }
            fixed[40..48].copy_from_slice(&entry.end_of_file.to_le_bytes());
            fixed[48..56].copy_from_slice(&entry.allocation.to_le_bytes());
            fixed[56..60].copy_from_slice(&entry.attributes.to_le_bytes());
            let tag_at = match class {
                FILE_DIRECTORY_INFORMATION => None,
                FILE_ID_EXTD_DIRECTORY_INFORMATION | FILE_ID_EXTD_BOTH_DIRECTORY_INFORMATION => Some(68),
                _ => Some(64),
            };
            if let Some(at) = tag_at {
                fixed[at..at + 4].copy_from_slice(&crate::file::reparse_tag(entry.attributes).to_le_bytes());
            }
            if let Some((at, size)) = shape.id {
                fixed[at..at + size].copy_from_slice(&entry.id.to_le_bytes()[..size]);
            }
            fixed
        }
    };
    let length_at = if class == FILE_NAMES_INFORMATION { 8 } else { 60 };
    out[length_at..length_at + 4].copy_from_slice(&(name_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&name_bytes);
    out
}

/// 排序用的：`.`、`..` 最前，别的按大写后的 UTF-16
fn order(name: &[u16]) -> (u8, Vec<u16>) {
    match name {
        [0x2e] => (0, Vec::new()),
        [0x2e, 0x2e] => (1, Vec::new()),
        _ => (2, upper(name)),
    }
}

fn upper(name: &[u16]) -> Vec<u16> {
    name.iter()
        .map(|&c| {
            let mut upper = char::from_u32(c.into()).map(char::to_uppercase);
            match (upper.as_mut().and_then(Iterator::next), upper.as_mut().and_then(Iterator::next)) {
                (Some(one), None) if (one as u32) <= 0xffff => one as u16,
                _ => c,
            }
        })
        .collect()
}

/// 条件里算通配符的字：`*`、`?`、`<`、`>`、`"`（见 [`wildcard`]）
const WILDCARDS: [u16; 5] = [b'*' as u16, b'?' as u16, b'<' as u16, b'>' as u16, b'"' as u16];

/// 条件是不是一个确切的名字：不空、不是 `*`、没有通配符（这样的条件只对得上不分大小写一样的那一个名字）
pub fn is_exact(mask: &[u16]) -> bool {
    !is_everything(mask) && !mask.iter().any(|c| WILDCARDS.contains(c))
}

fn is_everything(mask: &[u16]) -> bool {
    mask == [u16::from(b'*')] || mask.is_empty()
}

/// 名字合不合条件（两边都已经大写）。文档「FsRtlIsNameInExpression」：`*` 任意多个、`?` 一个；
/// `<`（DOS_STAR）任意多个，但不越过名字里最后一个点；`>`（DOS_QM）一个字，碰到点或者名字完了就跳过连着的这几个、不吃字；
/// `"`（DOS_DOT）是一个点，或者名字后面的零个字。别的字照原样比。
/// 从后往前填一张表（`可以[i][j]`：条件从第 i 个起能不能对上名字从第 j 个起），不会因为好几个 `*` 越试越慢。
fn wildcard(mask: &[u16], name: &[u16]) -> bool {
    const STAR: u16 = b'*' as u16;
    const ONE: u16 = b'?' as u16;
    const DOS_STAR: u16 = b'<' as u16;
    const DOS_QM: u16 = b'>' as u16;
    const DOS_DOT: u16 = b'"' as u16;
    const DOT: u16 = b'.' as u16;
    let (m, n) = (mask.len(), name.len());
    let width = n + 1;
    let mut can = vec![false; (m + 1) * width];
    can[m * width + n] = true;
    for i in (0..m).rev() {
        for j in (0..=n).rev() {
            let at = |i: usize, j: usize| can[i * width + j];
            let here = name.get(j).copied();
            can[i * width + j] = match mask[i] {
                STAR => at(i + 1, j) || (j < n && at(i, j + 1)),
                ONE => j < n && at(i + 1, j + 1),
                DOS_STAR => {
                    let last_dot = name[j..].iter().rposition(|&c| c == DOT).map_or(n, |k| j + k);
                    (j..=last_dot).any(|k| at(i + 1, k))
                }
                DOS_QM if here.is_none() || here == Some(DOT) => {
                    let after = mask[i..].iter().position(|&c| c != DOS_QM).map_or(m, |k| i + k);
                    at(after, j)
                }
                DOS_QM => at(i + 1, j + 1),
                DOS_DOT => match here {
                    Some(DOT) => at(i + 1, j + 1),
                    None => at(i + 1, j),
                    Some(_) => false,
                },
                c => here == Some(c) && at(i + 1, j + 1),
            };
        }
    }
    can[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    fn file(name: &str, size: u64) -> Entry {
        Entry { name: wide(name), times: [1, 2, 3, 4], end_of_file: size, allocation: 0x1000, attributes: 0x20, id: 7 }
    }
    /// 第四十一批的测试文件夹，故意不按顺序
    fn folder() -> Vec<Entry> {
        vec![file("B2.txt", 5), file("A1.txt", 8), file("B1.txt", 3)]
    }
    fn ask(class: u32, length: u32, single: bool, mask: Option<&str>, restart: bool) -> Ask {
        Ask { class, length, single, mask: mask.map(wide), restart }
    }
    fn name_at(bytes: &[u8], at: usize, length_at: usize, fixed: usize) -> String {
        let len = u32::from_le_bytes(bytes[at + length_at..at + length_at + 4].try_into().unwrap()) as usize;
        let units: Vec<u16> =
            bytes[at + fixed..at + fixed + len].chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        String::from_utf16(&units).unwrap()
    }

    /// 读文件夹的那一边被告知要哪些名字（ADR 0306）：按确切的名字查（`FindFirstFile` 查一个文件在不在）时，
    /// 别的名字不用取大小、时间、属性。条件不分大小写，`*.TXT` 这种通配符也一样告诉它；没给条件就全要。
    #[test]
    fn reading_is_told_which_names_to_keep() {
        let kept = |mask: Option<&str>| {
            let mut cursor = Cursor::default();
            let mut kept = Vec::new();
            let _ = cursor.ask(&ask(12, 4096, false, mask, false), |keep: &dyn Fn(&[u16]) -> bool| {
                for name in ["A1.txt", "b1.TXT", "B2.txt", "c.dat", ".", ".."] {
                    if keep(&wide(name)) {
                        kept.push(name);
                    }
                }
                Ok(folder())
            });
            kept
        };
        assert_eq!(kept(Some("B1.txt")), ["b1.TXT"]);
        assert_eq!(kept(Some("*.TXT")), ["A1.txt", "b1.TXT", "B2.txt"]);
        assert_eq!(kept(Some(".")), ["."]);
        assert_eq!(kept(None), ["A1.txt", "b1.TXT", "B2.txt", "c.dat", ".", ".."]);
        assert_eq!(kept(Some("*")), ["A1.txt", "b1.TXT", "B2.txt", "c.dat", ".", ".."]);
    }

    /// /c63_wide、/c63_exact：一条 126 字节，名字从 114 起
    #[test]
    fn one_entry_of_class_63() {
        for length in [4096, 126] {
            let mut cursor = Cursor::default();
            let got = cursor.ask(&ask(63, length, true, Some("A1.txt"), false), |_| Ok(folder())).unwrap();
            assert_eq!((got.status, got.information, got.bytes.len()), (Status::SUCCESS, 0x7e, 0x7e));
            assert_eq!(name_at(&got.bytes, 0, 60, 114), "A1.txt");
            assert_eq!(u64::from_le_bytes(got.bytes[40..48].try_into().unwrap()), 8);
            assert_eq!(u32::from_le_bytes(got.bytes[56..60].try_into().unwrap()), 0x20);
            assert_eq!(&got.bytes[0..8], &[0; 8], "下一条、索引都是 0");
            let then = cursor.ask(&ask(63, 4096, true, None, false), |_| unreachable!()).unwrap();
            assert_eq!((then.status, then.information), (Status::NO_MORE_FILES, 0));
        }
    }

    /// 真 Windows Server 2025 列一个指着文件夹的链接：标记在第 2、3、37、38 类放 EA 长度那一格（64），第 60、63 类有自己的一格（68），
    /// EA 长度是 0；第 1 类没有地方放。不是链接的都是 0
    #[test]
    fn a_symbolic_link_shows_its_tag() {
        let word = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        for (class, ea, tag) in [
            (2, 0xA000_000C, None),
            (3, 0xA000_000C, None),
            (37, 0xA000_000C, None),
            (38, 0xA000_000C, None),
            (60, 0, Some(0xA000_000C)),
            (63, 0, Some(0xA000_000C)),
        ] {
            for (attributes, there) in [(0x410, true), (0x10, false)] {
                let entry = Entry { attributes, ..file("ld", 0) };
                let got = Cursor::default().ask(&ask(class, 4096, true, None, false), |_| Ok(vec![entry.clone()]));
                let bytes = got.unwrap().bytes;
                assert_eq!(word(&bytes, 56), attributes, "第 {class} 类");
                assert_eq!(word(&bytes, 64), if there { ea } else { 0 }, "第 {class} 类的 EA 长度");
                if let Some(tag) = tag {
                    assert_eq!(word(&bytes, 68), if there { tag } else { 0 }, "第 {class} 类的标记");
                }
            }
        }
    }

    /// /c63_one_short：差 2 个字节，写放得下的 124 个，名字长度照写 12，下次还给这一条
    #[test]
    fn too_short_keeps_the_entry() {
        let mut cursor = Cursor::default();
        let got = cursor.ask(&ask(63, 124, true, Some("A1.txt"), false), |_| Ok(folder())).unwrap();
        assert_eq!((got.status, got.information, got.bytes.len()), (Status::BUFFER_OVERFLOW, 124, 124));
        assert_eq!(u32::from_le_bytes(got.bytes[60..64].try_into().unwrap()), 12);
        let again = cursor.ask(&ask(63, 4096, true, None, false), |_| unreachable!()).unwrap();
        assert_eq!(again.status, Status::SUCCESS);
        assert_eq!(name_at(&again.bytes, 0, 60, 114), "A1.txt");
    }

    /// /c63_chain：B1 在 128 之前，B2 从 128 开始，Information 0xfe；/c63_next_short 接着要时差一点也不往下走
    /// 文档里列文件夹的各类（FILE_DIRECTORY_INFORMATION、FILE_FULL_DIR_INFORMATION、FILE_BOTH_DIR_INFORMATION、
    /// FILE_ID_BOTH_DIR_INFORMATION、FILE_ID_FULL_DIR_INFORMATION、FILE_ID_EXTD_DIR_INFORMATION）：时间、文件尾、分配量、属性、
    /// 名字长度的位置各类都一样（8～64），名字从各自的固定部分后面开始；编号 64 位的放低 64 位
    #[test]
    fn every_documented_class_puts_the_name_after_its_fixed_part() {
        // (类, 固定部分多长, 编号在哪、几字节)
        for (class, fixed, id) in [
            (1, 64, None),
            (2, 68, None),
            (3, 94, None),
            (37, 104, Some((96, 8))),
            (38, 80, Some((72, 8))),
            (60, 88, Some((72, 16))),
            (63, 114, Some((72, 16))),
        ] {
            assert_eq!(fixed_size(class), Ok(fixed), "第 {class} 类");
            let mut cursor = Cursor::default();
            let mut entry = file("A1.txt", 8);
            entry.id = 0x1111_2222_3333_4444_5555_6666_7777_8888;
            let got = cursor.ask(&ask(class, 4096, true, None, false), |_| Ok(vec![entry.clone()])).unwrap();
            assert_eq!(got.status, Status::SUCCESS);
            let b = &got.bytes;
            assert_eq!(b.len(), fixed + 12, "第 {class} 类");
            assert_eq!(name_at(b, 0, 60, fixed), "A1.txt", "第 {class} 类");
            assert_eq!(i64::from_le_bytes(b[8..16].try_into().unwrap()), 1);
            assert_eq!(i64::from_le_bytes(b[32..40].try_into().unwrap()), 4);
            assert_eq!(u64::from_le_bytes(b[40..48].try_into().unwrap()), 8);
            assert_eq!(u64::from_le_bytes(b[48..56].try_into().unwrap()), 0x1000);
            assert_eq!(u32::from_le_bytes(b[56..60].try_into().unwrap()), 0x20);
            match id {
                Some((at, 8)) => {
                    assert_eq!(u64::from_le_bytes(b[at..at + 8].try_into().unwrap()), 0x5555_6666_7777_8888)
                }
                Some((at, _)) => assert_eq!(u128::from_le_bytes(b[at..at + 16].try_into().unwrap()), entry.id),
                None => {}
            }
        }
        for other in [0, 4, 20, 29, 84, 1000] {
            assert_eq!(fixed_size(other), Err(Status::INVALID_INFO_CLASS), "第 {other} 类");
        }
        assert!(refused_by_the_folder(29) && !refused_by_the_folder(4) && !refused_by_the_folder(20));
        assert_eq!(fixed_size(32), Err(Status::NOT_IMPLEMENTED));
    }

    #[test]
    fn several_entries_are_aligned_and_sorted() {
        let mut cursor = Cursor::default();
        let got = cursor.ask(&ask(63, 4096, false, Some("B*"), false), |_| Ok(folder())).unwrap();
        assert_eq!((got.status, got.information), (Status::SUCCESS, 0xfe));
        assert_eq!(u32::from_le_bytes(got.bytes[0..4].try_into().unwrap()), 0x80);
        assert_eq!(
            (name_at(&got.bytes, 0, 60, 114), name_at(&got.bytes, 0x80, 60, 114)),
            ("B1.txt".into(), "B2.txt".into())
        );
        assert_eq!(&got.bytes[0x80..0x84], &[0; 4], "最后一条的下一条是 0");

        let mut cursor = Cursor::default();
        cursor.ask(&ask(63, 4096, true, Some("B*"), false), |_| Ok(folder())).unwrap();
        let short = cursor.ask(&ask(63, 124, true, None, false), |_| unreachable!()).unwrap();
        assert_eq!((short.status, short.information), (Status::BUFFER_OVERFLOW, 124));
        let again = cursor.ask(&ask(63, 4096, true, None, false), |_| unreachable!()).unwrap();
        assert_eq!(name_at(&again.bytes, 0, 60, 114), "B2.txt");
    }

    /// 放得下第一条、放不下第二条：只给第一条，第二条留到下次（没问过，照「放不下的留着」）
    #[test]
    fn the_entry_that_does_not_fit_waits() {
        let mut cursor = Cursor::default();
        let got = cursor.ask(&ask(63, 200, false, Some("B*"), false), |_| Ok(folder())).unwrap();
        assert_eq!((got.status, got.information), (Status::SUCCESS, 0x7e));
        let next = cursor.ask(&ask(63, 200, false, None, false), |_| unreachable!()).unwrap();
        assert_eq!(name_at(&next.bytes, 0, 60, 114), "B2.txt");
    }

    /// /replace_restart：第 12 类，重来时换成新条件
    #[test]
    fn restart_with_a_new_mask_replaces_it() {
        let mut cursor = Cursor::default();
        let got = cursor.ask(&ask(12, 4096, true, Some("B*"), false), |_| Ok(folder())).unwrap();
        assert_eq!(name_at(&got.bytes, 0, 8, 12), "B1.txt");
        let restart = cursor.ask(&ask(12, 4096, false, Some("A*"), true), |_| Ok(folder())).unwrap();
        assert_eq!((restart.status, restart.information), (Status::SUCCESS, 12 + 12));
        assert_eq!(name_at(&restart.bytes, 0, 8, 12), "A1.txt");
        assert_eq!(&restart.bytes[0..4], &[0; 4]);
    }

    /// /miss、/end：第一次一个都没有是 C000000F，之后（重来也是）80000006、Information 0
    #[test]
    fn nothing_found_first_then_no_more() {
        let mut cursor = Cursor::default();
        assert_eq!(cursor.ask(&ask(12, 4096, false, Some("Z*"), false), |_| Ok(folder())), Err(Status::NO_SUCH_FILE));
        let no_more = Listed { status: Status::NO_MORE_FILES, bytes: Vec::new(), information: 0 };
        assert_eq!(cursor.ask(&ask(12, 4096, false, None, false), |_| unreachable!()), Ok(no_more));
        let restart = cursor.ask(&ask(12, 4096, false, None, true), |_| Ok(folder())).unwrap();
        assert_eq!(restart.status, Status::NO_MORE_FILES, "重来没给条件，照旧 Z*");
    }

    /// 文档「FsRtlIsNameInExpression」：`<`（DOS_STAR）到名字里最后一个点为止，`>`（DOS_QM）一个字、碰到点或名字完了就跳过连着的这几个，
    /// `"`（DOS_DOT）是一个点或者名字后面的零个字。借来的 kernelbase 把 `*.*` 换成 `*"*`、`*.` 换成 `<`、`?` 换成 `>`
    /// （对接：Wine `dlls/kernelbase/file.c` 的 `fixup_mask`），所以 `dir *.*` 要列出没扩展名的文件和文件夹
    #[test]
    fn dos_wildcards_follow_the_documentation() {
        let yes = |mask: &str, name: &str| wildcard(&wide(mask), &wide(name));
        for name in ["A1.TXT", "NOEXT", "SUB", ".", ".."] {
            assert!(yes("*\"*", name), "*.* 是全部：{name}");
        }
        assert!(!yes("*.*", "NOEXT"), "NT 这层的点是普通字");
        assert!(yes("<", "NOEXT") && !yes("<", "A1.TXT"), "*. 是没扩展名的");
        assert!(yes("<.C", "A.B.C") && !yes("<.C", "A.B.C.D"));
        for name in ["AB.TXT", "ABC.TXT", "A.TXT"] {
            assert!(yes("A>>.TXT", name), "a??.txt：{name}");
        }
        assert!(!yes("A>>.TXT", "ABCD.TXT"));
        assert!(yes("B\"*", "B") && yes("B\"*", "B.TXT") && !yes("B\"*", "B1"), "b.*");
        assert!(yes("**A", "BA") && !yes("*A?", "A"));
    }

    #[test]
    fn masks_ignore_case_and_dots_come_first() {
        assert!(wildcard(&upper(&wide("a?.TXT")), &upper(&wide("A1.txt"))));
        assert!(wildcard(&wide("*.TXT"), &wide("B2.TXT")));
        assert!(!wildcard(&wide("*.TXT"), &wide("B2.TX")));
        assert!(wildcard(&wide("*1*"), &wide("A1.TXT")));
        let mut cursor = Cursor::default();
        let mut entries = folder();
        entries.push(file("..", 0));
        entries.push(file(".", 0));
        entries.push(file("!a", 0));
        let got = cursor.ask(&ask(12, 4096, false, None, false), |_| Ok(entries)).unwrap();
        let mut names = Vec::new();
        let mut at = 0;
        loop {
            names.push(name_at(&got.bytes, at, 8, 12));
            let step = u32::from_le_bytes(got.bytes[at..at + 4].try_into().unwrap()) as usize;
            if step == 0 {
                break;
            }
            at += step;
        }
        assert_eq!(names, [".", "..", "!a", "A1.txt", "B1.txt", "B2.txt"]);
    }
}
