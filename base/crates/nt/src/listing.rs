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
use std::collections::VecDeque;

/// 文档「FILE_INFORMATION_CLASS」里列文件夹的几类
pub const FILE_DIRECTORY_INFORMATION: u32 = 1;
pub const FILE_FULL_DIRECTORY_INFORMATION: u32 = 2;
pub const FILE_BOTH_DIRECTORY_INFORMATION: u32 = 3;
pub const FILE_NAMES_INFORMATION: u32 = 12;
pub const FILE_ID_BOTH_DIRECTORY_INFORMATION: u32 = 37;
pub const FILE_ID_FULL_DIRECTORY_INFORMATION: u32 = 38;
pub const FILE_ID_EXTD_DIRECTORY_INFORMATION: u32 = 60;
pub const FILE_ID_EXTD_BOTH_DIRECTORY_INFORMATION: u32 = 63;
/// Mac 的名字里可以有冒号（访达里显示成「/」），Windows 上冒号隔的是流名（ADR 0367）。给程序看的写成这个字，
/// macOS 连 Windows 共享时也这样换（Samba 的 string_replace.c 记着整张表）
pub const COLON: u16 = 0xF022;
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
    /// 重解析标记（[`crate::file::reparse_tag`]），平常的是 0
    pub tag: u32,
    pub id: u128,
}

/// 一个打开的文件夹句柄列到哪了
#[derive(Debug, Default)]
pub struct Cursor {
    /// 查过没有：第一次一个都没有答 C000000F，之后答 80000006
    asked: bool,
    /// 记下的查找条件（大写），None 是全部
    mask: Option<Vec<u16>>,
    /// 按条件筛过、排好且还没交出的。重来要重读，不用保留交过的名字。
    entries: VecDeque<Entry>,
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

/// fclasses.c 的 list 和 list_long：对象编号、配额、重解析点先查长度（文档 FILE_OBJECTID_INFORMATION、
/// FILE_QUOTA_INFORMATION、FILE_REPARSE_POINT_INFORMATION），普通目录再拒绝。前两种写 Information 0，第三种不写。
pub fn check_directory_class(class: u32, length: u32) -> Result<bool, Status> {
    let need = match class {
        29 => 72,
        32 => 56,
        33 => 16,
        // 这五类要放得下整个结构：固定部分加一个字，照 8 对齐（askpack/classes.c）
        50 | 78..=81 => (fixed_size(class)? as u32 + 2).next_multiple_of(8),
        _ => fixed_size(class)? as u32,
    };
    if length < need {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    if class == 33 {
        return Err(Status::INVALID_INFO_CLASS);
    }
    Ok(matches!(class, 29 | 32))
}

/// 这一类做了没有、一条的固定部分多长。
pub fn fixed_size(class: u32) -> Result<usize, Status> {
    Ok(Shape::of(class)?.fixed)
}

/// 文档「FILE_NAMES_INFORMATION」的第 12 类只列名字。带时间、大小、属性的几类
/// 见文档（FILE_DIRECTORY_INFORMATION、FILE_FULL_DIR_INFORMATION、
/// FILE_BOTH_DIR_INFORMATION、FILE_ID_BOTH_DIR_INFORMATION、FILE_ID_FULL_DIR_INFORMATION、FILE_ID_EXTD_DIR_INFORMATION、
/// FILE_ID_EXTD_BOTH_DIR_INFORMATION）前面都一样：下一条、索引、4 个时间、文件尾、分配量、属性、名字长度（到 64）；
/// 后面各有各的：EA 长度、短名（长度 1 字节、补 1 字节、12 个 WCHAR）、编号（64 位的照 8 字节对齐，128 位的）、重解析标记
struct Shape {
    class: u32,
    fixed: usize,
    /// 编号在哪、几字节
    id: Option<(usize, usize)>,
}

impl Shape {
    fn of(class: u32) -> Result<Shape, Status> {
        let (fixed, id) = match class {
            FILE_NAMES_INFORMATION => (NAMES_FIXED, None),
            FILE_DIRECTORY_INFORMATION => (64, None),
            FILE_FULL_DIRECTORY_INFORMATION => (68, None),
            FILE_BOTH_DIRECTORY_INFORMATION => (94, None),
            FILE_ID_BOTH_DIRECTORY_INFORMATION => (104, Some((96, 8))),
            FILE_ID_FULL_DIRECTORY_INFORMATION => (80, Some((72, 8))),
            FILE_ID_EXTD_DIRECTORY_INFORMATION => (88, Some((72, 16))),
            FILE_ID_EXTD_BOTH_DIRECTORY_INFORMATION => (114, Some((72, 16))),
            // FILE_ID_GLOBAL_TX_DIR_INFORMATION：编号、事务 GUID、事务标志。底座没有事务。
            50 => (92, Some((64, 8))),
            // FILE_ID_64_EXTD_DIR_INFORMATION、FILE_ID_ALL_EXTD_DIR_INFORMATION 及各自的 BOTH 版本。
            // fclasses.c 的 list_long_78～81：加上名字「.」的两个字节共 82、108、98、124。
            78 => (80, Some((72, 8))),
            79 => (106, Some((72, 8))),
            80 => (96, Some((80, 16))),
            81 => (122, Some((80, 16))),
            _ => return Err(Status::INVALID_INFO_CLASS),
        };
        Ok(Shape { class, fixed, id })
    }
}

impl Cursor {
    /// 查一次。`read` 读出文件夹里现在有的（第一次和重来时才读），交给它的是「这个名字要不要」：
    /// 可以交回整份目录。已经按条件筛过的用 [`Self::ask_filtered`]。
    pub fn ask(
        &mut self,
        ask: &Ask,
        read: impl FnOnce(&Filter<'_>) -> Result<Vec<Entry>, Status>,
    ) -> Result<Listed, Status> {
        self.ask_filtered(ask, |filter| {
            let mut entries = read(filter)?;
            entries.retain(|entry| filter.matches(&entry.name));
            Ok(entries)
        })
    }

    /// ADR 0306、q_listdir.h：读目录时已经用本次条件筛过，游标只排序、分页。
    /// 和 [`crate::file::Storage::entries`] 一样，所有来源都必须只交回匹配的原名。
    pub fn ask_filtered(
        &mut self,
        ask: &Ask,
        read: impl FnOnce(&Filter<'_>) -> Result<Vec<Entry>, Status>,
    ) -> Result<Listed, Status> {
        let shape = Shape::of(ask.class)?;
        // 连固定部分都放不下：没问过，照别的查询答长度不对
        if (ask.length as usize) < shape.fixed {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let first = !self.asked;
        if first || ask.restart {
            if first || ask.mask.is_some() {
                self.mask = ask.mask.as_ref().map(|m| upper(m)).filter(|m| !is_everything(m));
            }
            let filter = Filter::from_upper(self.mask.as_deref().unwrap_or(&[STAR]));
            let mut entries = read(&filter)?;
            sort_entries(&mut entries);
            self.entries = if entries.is_empty() { VecDeque::new() } else { entries.into() };
        }
        self.asked = true;
        if self.entries.is_empty() {
            return if first { Err(Status::NO_SUCH_FILE) } else { Ok(Listed::nothing()) };
        }

        // q_listdir.h 的 c63_chain：条目之间补齐，末尾不补。先只看名字长度，
        // 按实际能交出的字节分配，不能照调用方给的上限分配。
        let length = ask.length as usize;
        let mut used: usize = 0;
        let mut count = 0;
        // 队列从整张表建成，此后只去掉前缀，始终连续。借着原项写完一页再一起释放。
        let entries = self.entries.make_contiguous();
        for entry in entries.iter() {
            let end = used.next_multiple_of(8) + shape.size(entry);
            if end > length {
                if count == 0 {
                    // c63_one_short：首条只交出前一截，名字长度照写全长，下次仍从它开始。
                    let mut bytes = vec![0; length];
                    shape.write(entry, &mut bytes);
                    return Ok(Listed { status: Status::BUFFER_OVERFLOW, bytes, information: length as u64 });
                }
                break;
            }
            used = end;
            count += 1;
            if ask.single {
                break;
            }
        }

        let mut bytes = vec![0; used];
        let mut start = 0;
        for entry in &entries[..count] {
            let end = start + shape.size(entry);
            shape.write(entry, &mut bytes[start..end]);
            if end < used {
                let next = end.next_multiple_of(8);
                bytes[start..start + 4].copy_from_slice(&((next - start) as u32).to_le_bytes());
                start = next;
            }
        }
        self.entries.drain(..count);
        if self.entries.is_empty() {
            self.entries = VecDeque::new();
        } else if self.entries.capacity() >= 1024 && self.entries.len() <= (self.entries.capacity() / 4).min(4096) {
            // q_listdir.h 的 c63_chain、end：续查只用还没交出的项。大目录每剩四分之一
            // 才收一次，每次至多搬 4096 条，避免大目录某一页等太久。小数组留到读完再放。
            self.entries.shrink_to_fit();
        }
        Ok(Listed { status: Status::SUCCESS, bytes, information: used as u64 })
    }
}

/// 依据 FsRtlIsNameInExpression 和 ADR 0306。每次读目录只拆一次条件，宿主和游标共用。
pub struct Filter<'a> {
    prefix: &'a [u16],
    middle: &'a [u16],
    suffix: &'a [u16],
    star_words: bool,
}

impl<'a> Filter<'a> {
    /// 条件已经按单个 UTF-16 码元换成大写。
    pub fn from_upper(mask: &'a [u16]) -> Self {
        let first = mask.iter().position(|c| WILDCARDS.contains(c)).unwrap_or(mask.len());
        let (prefix, rest) = mask.split_at(first);
        let end = rest.iter().rposition(|c| WILDCARDS.contains(c)).map_or(0, |i| i + 1);
        let (middle, suffix) = rest.split_at(end);
        // FsRtlIsNameInExpression：DOS_DOT 在名字末尾可以跳过。若后面没有固定
        // 后缀，第一颗星就能吃完余下的名字，第二颗星也可以不吃字。
        let middle: &[u16] = if middle == [STAR, DOS_DOT, STAR] && suffix.is_empty() { &[STAR] } else { middle };
        let star_words = matches!(middle, [STAR, .., STAR])
            && !middle.iter().any(|&c| matches!(c, ONE | DOS_STAR | DOS_QM | DOS_DOT));
        Self { prefix, middle, suffix, star_words }
    }

    /// 目录项按原来的有损 UTF-8 规则转成 UTF-16，冒号换成 [`COLON`]。选中时，buffer 里是保留大小写的原名。
    pub fn select(&self, bytes: &[u8], buffer: &mut Vec<u16>) -> bool {
        // ADR 0306：固定部分必须逐码元相等。UTF-8 的两端只要还是 ASCII，
        // 每字节就恰好占一个码元。任一端遇到非 ASCII 就停比这一端，交给原来的
        // 转码和大写规则（如 ſ 大写是 S）。坏字节换成的 U+FFFD 也不多占码元。
        fn differs<'b>(pairs: impl Iterator<Item = (&'b u8, &'b u16)>) -> bool {
            for (&byte, &unit) in pairs {
                if !byte.is_ascii() || byte == b':' {
                    break;
                }
                if u16::from(byte.to_ascii_uppercase()) != unit {
                    return true;
                }
            }
            false
        }
        // FsRtlIsNameInExpression：单独的 DOS_STAR 不能越过最后一个点。
        // ASCII 的点在 UTF-8 中一定独占一个字节，坏序列也不会吞掉它。
        let alone = self.prefix.is_empty() && self.middle == [DOS_STAR] && self.suffix.is_empty();
        if alone && bytes.contains(&b'.') && !matches!(bytes, b"." | b"..") {
            return false;
        }
        if bytes.len() < self.prefix.len() + self.suffix.len()
            || (!self.prefix.is_empty() && differs(bytes.iter().zip(self.prefix)))
            || (!self.suffix.is_empty() && differs(bytes.iter().rev().zip(self.suffix.iter().rev())))
        {
            return false;
        }
        buffer.clear();
        // q_listdir.h 的第 12 类要交出原名。宿主每命中一次就取走缓冲，避免逐个名字反复扩容。
        // ASCII 一字节正好一个码元。其余按有损转换后的字符计长，补充平面占两个码元。
        if bytes.is_ascii() {
            buffer.extend(bytes.iter().map(|&byte| if byte == b':' { COLON } else { byte.into() }));
        } else {
            let name = String::from_utf8_lossy(bytes);
            // 连续落选时沿用上次的空间，别为每个名字多走一遍。
            if buffer.capacity() == 0 {
                buffer.reserve_exact(name.chars().map(char::len_utf16).sum());
            }
            buffer.extend(name.encode_utf16().map(|unit| if unit == u16::from(b':') { COLON } else { unit }));
        }
        self.matches(buffer)
    }

    /// 前后固定部分不能重叠。只有一个星号时，中间任意长都合格。
    pub fn matches(&self, name: &[u16]) -> bool {
        let Self { prefix, middle, suffix, star_words } = *self;
        if prefix.is_empty() && middle == [STAR] && suffix.is_empty() {
            return true;
        }
        let same = |name: &[u16], text: &[u16]| name.iter().copied().map(upper_unit).eq(text.iter().copied());
        if middle.is_empty() {
            return name.len() == prefix.len() && same(name, prefix);
        }
        if name.len() < prefix.len() + suffix.len() || !same(&name[..prefix.len()], prefix) {
            return false;
        }
        let tail = &name[prefix.len()..];
        let (body, end) = tail.split_at(tail.len() - suffix.len());
        if !same(end, suffix) {
            return false;
        }
        // FsRtlIsNameInExpression：固定后缀只能整段对上。最后一个点在后缀里时，
        // DOS_STAR 能吃完整个中段，否则中段不能带点。
        match middle {
            [STAR] => true,
            // `dir *.` 列得出这两个（twenty/listing.c）
            [DOS_STAR] if prefix.is_empty() && suffix.is_empty() && is_dots(name) => true,
            [DOS_STAR] => suffix.contains(&DOT) || !body.contains(&DOT),
            _ if star_words && body.len() <= WORD_BUFFER => contains_words(middle, body),
            _ => wildcard(middle, body, suffix),
        }
    }
}

// ADR 0306：一个码元换一个。相邻的候选位置可能重叠，只换一遍大写。
// 更长的中段仍逐行匹配，不按名字长度另分配。
const WORD_BUFFER: usize = 256;

// FsRtlIsNameInExpression：普通星号能跨过任意多个码元。两端都是星号、
// 词长固定时，每个词取最早的一处，留给下一词的只会更多。不能重用已匹配的字。
fn contains_words(mask: &[u16], body: &[u16]) -> bool {
    let mut units = [0; WORD_BUFFER];
    for (unit, &c) in units.iter_mut().zip(body) {
        *unit = upper_unit(c);
    }
    let mut rest = &units[..body.len()];
    for word in mask.split(|&c| c == STAR) {
        let Some(last) = word.last() else { continue };
        // 先比末字，连续同字、只差词尾时不用反复比较整段。
        let Some(start) = rest.windows(word.len()).position(|part| part.last() == Some(last) && part == word) else {
            return false;
        };
        rest = &rest[start + word.len()..];
    }
    true
}

impl Listed {
    fn nothing() -> Listed {
        Listed { status: Status::NO_MORE_FILES, bytes: Vec::new(), information: 0 }
    }
}

impl Shape {
    fn size(&self, entry: &Entry) -> usize {
        self.fixed + entry.name.len() * 2
    }

    /// q_listdir.h：固定部分总能放下。直接写进这一页，索引、短名、填充和最后一条的偏移沿用初值 0。
    fn write(&self, entry: &Entry, out: &mut [u8]) {
        let (fixed, name) = out.split_at_mut(self.fixed);
        let length_at = if self.class == FILE_NAMES_INFORMATION { 8 } else { 60 };
        fixed[length_at..length_at + 4].copy_from_slice(&((entry.name.len() * 2) as u32).to_le_bytes());
        let (pairs, tail) = name.as_chunks_mut::<2>();
        for (pair, unit) in pairs.iter_mut().zip(&entry.name) {
            *pair = unit.to_le_bytes();
        }
        // 沿用原来按字节截取的做法。差一个字节时的真机答案待 listpage.c 核对。
        if let ([low], Some(unit)) = (tail, entry.name.get(pairs.len())) {
            *low = *unit as u8;
        }
        if self.class == FILE_NAMES_INFORMATION {
            return;
        }

        // [MS-FSCC] 2.4.8 和真 Windows Server 2025：符号链接的重解析标记有专门一格时放那一格，
        // 没有时借 EA 长度的位置。没有 EA 时仍留 0。
        for (i, time) in entry.times.iter().enumerate() {
            fixed[8 + i * 8..16 + i * 8].copy_from_slice(&time.to_le_bytes());
        }
        fixed[40..48].copy_from_slice(&entry.end_of_file.to_le_bytes());
        fixed[48..56].copy_from_slice(&entry.allocation.to_le_bytes());
        fixed[56..60].copy_from_slice(&entry.attributes.to_le_bytes());
        let tag_at = match self.class {
            FILE_DIRECTORY_INFORMATION | 50 => None,
            FILE_ID_EXTD_DIRECTORY_INFORMATION | FILE_ID_EXTD_BOTH_DIRECTORY_INFORMATION | 78..=81 => Some(68),
            _ => Some(64),
        };
        if let Some(at) = tag_at {
            fixed[at..at + 4].copy_from_slice(&entry.tag.to_le_bytes());
        }
        // ALL 同时给 64 位编号和 128 位编号。
        if matches!(self.class, 80 | 81) {
            fixed[72..80].copy_from_slice(&entry.id.to_le_bytes()[..8]);
        }
        if let Some((at, size)) = self.id {
            fixed[at..at + size].copy_from_slice(&entry.id.to_le_bytes()[..size]);
        }
    }
}

// NtQueryDirectoryFile/c63_chain、ADR 0306：沿用原来的次序，先 . 和 ..，其余按大写 UTF-16。
fn rank(name: &[u16]) -> u16 {
    match name {
        [DOT] => 0,
        [DOT, DOT] => 1,
        _ => 2,
    }
}

// 读来已经有序就不用存排序键。只给不同的码元换大小写，折合后相同还得往后比。
fn in_order(a: &[u16], b: &[u16]) -> bool {
    if rank(a) != rank(b) {
        return rank(a) < rank(b);
    }
    for (&x, &y) in a.iter().zip(b) {
        if x != y {
            let order = upper_unit(x).cmp(&upper_unit(y));
            if !order.is_eq() {
                return order.is_lt();
            }
        }
    }
    a.len() <= b.len()
}

fn sort_entries(entries: &mut [Entry]) {
    if entries.is_sorted_by(|a, b| in_order(&a.name, &b.name)) {
        return;
    }
    // 所有键放在一块，每个名字前加一格区分点名。一个码元仍换一个，照原长切开。
    let mut names = Vec::with_capacity(entries.iter().map(|e| 1 + e.name.len()).sum());
    for e in entries.iter() {
        names.push(rank(&e.name));
        names.extend(e.name.iter().copied().map(upper_unit));
    }
    // 相同的键再比原下标，保持读到的先后。只排借来的切片和下标。
    let mut rest = names.as_slice();
    let mut indices = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        let (name, next) = rest.split_at(1 + e.name.len());
        indices.push((name, i));
        rest = next;
    }
    indices.sort_unstable();

    // 每个位置记着应从哪里取。沿环换到起点，换好的位置标回自己，不再搬第二遍。
    for start in 0..indices.len() {
        let mut i = start;
        loop {
            let next = std::mem::replace(&mut indices[i].1, i);
            if next == start {
                break;
            }
            entries.swap(i, next);
            i = next;
        }
    }
}

pub(crate) fn upper(name: &[u16]) -> Vec<u16> {
    name.iter().copied().map(upper_unit).collect()
}

fn upper_unit(c: u16) -> u16 {
    if c <= 0x7f {
        return u16::from((c as u8).to_ascii_uppercase());
    }
    let mut upper = char::from_u32(c.into()).map(char::to_uppercase);
    match (upper.as_mut().and_then(Iterator::next), upper.as_mut().and_then(Iterator::next)) {
        (Some(one), None) if (one as u32) <= 0xffff => one as u16,
        _ => c,
    }
}

const STAR: u16 = b'*' as u16;
const ONE: u16 = b'?' as u16;
const DOS_STAR: u16 = b'<' as u16;
const DOS_QM: u16 = b'>' as u16;
const DOS_DOT: u16 = b'"' as u16;
const DOT: u16 = b'.' as u16;

/// 条件里算通配符的字：`*`、`?`、`<`、`>`、`"`（见 [`wildcard`]）
const WILDCARDS: [u16; 5] = [STAR, ONE, DOS_STAR, DOS_QM, DOS_DOT];

/// 条件是不是一个确切的名字：不空、不是 `*`、没有通配符（这样的条件只对得上不分大小写一样的那一个名字）
pub fn is_exact(mask: &[u16]) -> bool {
    !is_everything(mask) && !mask.iter().any(|c| WILDCARDS.contains(c))
}

fn is_everything(mask: &[u16]) -> bool {
    mask == [STAR] || mask.is_empty()
}

/// 是不是文件夹自己和上一层那两个名字
fn is_dots(name: &[u16]) -> bool {
    matches!(name, [DOT] | [DOT, DOT])
}

/// 名字合不合条件（条件已大写）。文档「FsRtlIsNameInExpression」：`*` 任意多个、`?` 一个；
/// `<`（DOS_STAR）任意多个，但不越过名字里最后一个点；`>`（DOS_QM）一个字，碰到点或者名字完了就跳过连着的这几个、不吃字；
/// `"`（DOS_DOT）是一个点，或者名字后面的零个字。别的字照原样比。
/// 从名字末尾往前走，can[i] 表示条件从 i 起能否匹配当前后缀。更新只用上一行和本行右边一格。
fn wildcard(mask: &[u16], name: &[u16], suffix: &[u16]) -> bool {
    let m = mask.len();
    // 常见的条件在栈上放得下，长条件也只按条件长度分配，不截短。
    let mut small = [false; 256];
    let mut large;
    let can = if m < small.len() {
        &mut small[..=m]
    } else {
        large = vec![false; m + 1];
        &mut large[..]
    };
    // 中段用完，已经对上的固定后缀一个字也不能再吃。星号能跳过，
    // DOS_QM 还得在点前或名字末尾，DOS_DOT 只能在名字末尾跳过。
    can[m] = true;
    for i in (0..m).rev() {
        can[i] = can[i + 1]
            && match mask[i] {
                STAR | DOS_STAR => true,
                DOS_QM => suffix.is_empty() || suffix.first() == Some(&DOT),
                DOS_DOT => suffix.is_empty(),
                _ => false,
            };
    }
    let mut saw_dot = suffix.contains(&DOT);
    for c in name.iter().rev().copied().map(upper_unit) {
        let last_dot = c == DOT && !saw_dot;
        saw_dot |= c == DOT;
        // diagonal 是吃掉当前字、条件也前进一格时的旧值，覆盖前先留给左边。
        let mut diagonal = can[m];
        can[m] = false;
        for i in (0..m).rev() {
            let previous = can[i];
            can[i] = match mask[i] {
                STAR => can[i + 1] || previous,
                DOS_STAR => can[i + 1] || (!last_dot && previous),
                // 遇点时右边相邻的 DOS_QM 也已跳过，不用再找这一串的末尾。
                DOS_QM if c == DOT => can[i + 1],
                ONE | DOS_QM => diagonal,
                DOS_DOT => c == DOT && diagonal,
                literal => c == literal && diagonal,
            };
            diagonal = previous;
        }
    }
    can[0]
}

#[cfg(test)]
mod tests {
    mod order;
    mod raw;
    use super::*;

    // 不拆两端，整串从名字末尾开始匹配，和拆开后的结果对照。
    fn whole(mask: &[u16], name: &[u16]) -> bool {
        mask == [DOS_STAR] && is_dots(name) || wildcard(mask, name, &[])
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    fn file(name: &str, size: u64) -> Entry {
        Entry {
            name: wide(name),
            times: [1, 2, 3, 4],
            end_of_file: size,
            allocation: 0x1000,
            attributes: 0x20,
            tag: 0,
            id: 7,
        }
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

    /// q_listdir.h 的 c63_chain、c63_next_short。各类逐字节挪动页尾，对照单条结果。
    /// 奇数字节沿用原来的截断方式，只检查这次改动没改答案。
    #[test]
    fn every_page_boundary_preserves_the_next_name() {
        for class in [1, 2, 3, 12, 37, 38, 50, 60, 63, 78, 79, 80, 81] {
            let entries = [file("A中😀", 7), file("B", 8), file("C.txt", 9)];
            let singles = entries.each_ref().map(|entry| {
                Cursor::default().ask(&ask(class, 4096, true, None, false), |_| Ok(vec![entry.clone()])).unwrap().bytes
            });
            let fixed = fixed_size(class).unwrap();
            for (entry, bytes) in entries.iter().zip(&singles) {
                let name: Vec<_> = entry.name.iter().flat_map(|c| c.to_le_bytes()).collect();
                assert_eq!(&bytes[fixed..], name);
            }
            let mut chain = Vec::new();
            let mut ends = Vec::new();
            for bytes in &singles {
                let start = chain.len();
                chain.extend_from_slice(bytes);
                ends.push(chain.len());
                let step = bytes.len().next_multiple_of(8);
                chain[start..start + 4].copy_from_slice(&(step as u32).to_le_bytes());
                chain.resize(start + step, 0);
            }
            for length in fixed..=chain.len() {
                let mut cursor = Cursor::default();
                let page =
                    cursor.ask(&ask(class, length as u32, false, None, false), |_| Ok(entries.to_vec())).unwrap();
                let consumed = ends.iter().take_while(|&&end| end <= length).count();
                let mut expected = chain[..ends[..consumed].last().copied().unwrap_or(length)].to_vec();
                let last = if consumed < 2 { 0 } else { ends[consumed - 2].next_multiple_of(8) };
                expected[last..last + 4].fill(0);
                assert_eq!(page.status, if consumed == 0 { Status::BUFFER_OVERFLOW } else { Status::SUCCESS });
                assert_eq!(page.information, expected.len() as u64);
                assert_eq!(page.bytes, expected, "第 {class} 类，长度 {length}");
                let single = ask(class, u32::MAX, true, None, false);
                for bytes in &singles[consumed..] {
                    assert_eq!(&cursor.ask(&single, |_| unreachable!()).unwrap().bytes, bytes);
                }
                assert_eq!(cursor.ask(&single, |_| unreachable!()).unwrap(), Listed::nothing());
            }
        }
    }

    /// q_listdir.h 的 c63_chain、c63_next_short：留下的条目须能按原序交出，首条放不下时不前进。
    /// 模拟一次取一页就停很久的目录浏览，按实际容量数还留着多少字节。
    #[test]
    fn partial_pages_release_the_large_array() {
        let mut cursor = Cursor::default();
        let entries: Vec<_> = (0..8192).rev().map(|i| file(&format!("item{i:04}"), i)).collect();
        let page = ask(12, 4096, false, None, false);
        let mut input = Some(entries);
        let mut sizes = Vec::new();
        for p in 0..64 {
            let result = cursor.ask(&page, |_| input.take().ok_or(Status::NO_SUCH_FILE)).unwrap();
            assert_eq!(result.status, Status::SUCCESS);
            assert_eq!(result.information, 4092);
            for j in 0..128 {
                assert_eq!(name_at(&result.bytes, j * 32, 8, 12), format!("item{:04}", p * 128 + j));
            }
            if [0, 31, 47, 55, 62, 63].contains(&p) {
                let array = cursor.entries.capacity() * size_of::<Entry>();
                let names: usize = cursor.entries.iter().map(|e| e.name.capacity() * size_of::<u16>()).sum();
                sizes.push(array);
                eprintln!("余 {} 条，数组 {array} 字节，名字 {names} 字节", cursor.entries.len());
                if !cursor.entries.is_empty() {
                    let short = ask(63, 128, true, None, false);
                    let got = cursor.ask(&short, |_| Err(Status::NO_SUCH_FILE)).unwrap();
                    assert_eq!(got.status, Status::BUFFER_OVERFLOW);
                    assert_eq!(u64::from_le_bytes(got.bytes[40..48].try_into().unwrap()), (p as u64 + 1) * 128);
                }
            }
        }
        assert_eq!(sizes[5], 0);
        assert!(sizes[3] <= sizes[0] / 2);
        assert!(sizes[4] < sizes[3]);
    }

    /// 大目录中途不搬超过 4096 项。q_listdir.h 的 replace_restart：回收后换条件仍要重读。
    #[test]
    fn large_pages_limit_moves_and_restart() {
        let mut cursor = Cursor::default();
        let entries: Vec<_> = (0..20480).map(|i| file(&format!("{i:08}"), i)).collect();
        let original = entries.capacity();
        let page = ask(12, 32 * 15360, false, None, false);
        cursor.ask(&page, |_| Ok(entries)).unwrap();
        assert_eq!(cursor.entries.len(), 5120);
        assert_eq!(cursor.entries.capacity(), original);
        let next = ask(12, 32 * 1024, false, None, false);
        let result = cursor.ask(&next, |_| Err(Status::NO_SUCH_FILE)).unwrap();
        assert_eq!(name_at(&result.bytes, 0, 8, 12), "00015360");
        assert_eq!(cursor.entries.len(), 4096);
        assert!(cursor.entries.capacity() <= original / 4);
        let restart = ask(12, 4096, false, Some("B2.*"), true);
        let again = cursor.ask(&restart, |_| Ok(folder())).unwrap();
        assert_eq!(name_at(&again.bytes, 0, 8, 12), "B2.txt");
        assert_eq!(cursor.entries.capacity(), 0);
    }

    /// /end、/replace_restart：列完须重读，句柄开着也无需再留目录项。
    #[test]
    fn finished_pages_release_entries_before_close() {
        let mut cursor = Cursor::default();
        let retained = |c: &Cursor| {
            let names: usize = c.entries.iter().map(|e| e.name.capacity() * size_of::<u16>()).sum();
            c.entries.capacity() * size_of::<Entry>() + names
        };
        let page = ask(12, 4096, false, None, false);
        let first = cursor.ask(&page, |_| Ok((0..8192).map(|i| file(&format!("item{i:04}"), i)).collect())).unwrap();
        let after_first = retained(&cursor);
        // 头 12 字节加 16 字节名字，对齐后每页 128 条。
        assert_eq!(first.status, Status::SUCCESS);
        assert_eq!(cursor.entries.len(), 8192 - 128);
        for _ in 1..64 {
            let result = cursor.ask(&page, |_| unreachable!()).unwrap();
            assert_eq!(result.status, Status::SUCCESS);
        }
        eprintln!("第一页后 {after_first} 字节，读完后 {} 字节", retained(&cursor));
        assert_eq!(retained(&cursor), 0);
        assert_eq!(cursor.ask(&page, |_| unreachable!()).unwrap(), Listed::nothing());
        let again = cursor.ask(&Ask { restart: true, ..page }, |_| Ok(vec![file("新", 1)])).unwrap();
        assert_eq!(name_at(&again.bytes, 0, 8, 12), "新");
    }

    /// 读文件夹的那一边被告知要哪些名字（ADR 0306）：按确切的名字查（`FindFirstFile` 查一个文件在不在）时，
    /// 别的名字不用取大小、时间、属性。条件不分大小写，`*.TXT` 这种通配符也一样告诉它；没给条件就全要。
    #[test]
    fn reading_is_told_which_names_to_keep() {
        let kept = |mask: Option<&str>| {
            let mut cursor = Cursor::default();
            let mut kept = Vec::new();
            let _ = cursor.ask(&ask(12, 4096, false, mask, false), |keep: &Filter<'_>| {
                for name in ["A1.txt", "b1.TXT", "B2.txt", "c.dat", ".", ".."] {
                    if keep.matches(&wide(name)) {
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
                let mark = crate::file::reparse_tag(attributes, false);
                let entry = Entry { attributes, tag: mark, ..file("ld", 0) };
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
            (50, 92, Some((64, 8))),
            (78, 80, Some((72, 8))),
            (79, 106, Some((72, 8))),
            (80, 96, Some((80, 16))),
            (81, 122, Some((80, 16))),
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
            if matches!(class, 80 | 81) {
                assert_eq!(&b[72..80], &b[80..88]);
            }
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
        for class in [29, 32, 33] {
            assert_eq!(check_directory_class(class, 9), Err(Status::INFO_LENGTH_MISMATCH));
            let long = if class == 33 { Err(Status::INVALID_INFO_CLASS) } else { Ok(true) };
            assert_eq!(check_directory_class(class, 4096), long);
        }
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

    /// FsRtlIsNameInExpression 和 q_listdir.h。短条件按定义试遍每个星号能吃的长度，
    /// 同时检查交给宿主的筛子；只比较原先的规则，真机待答的短名等不在这里加。
    #[test]
    fn short_masks_agree_with_trying_each_split() {
        fn accepts(mask: &[u8], name: &[u8]) -> bool {
            let Some((&c, rest)) = mask.split_first() else { return name.is_empty() };
            match c {
                b'*' | b'<' => {
                    let end = if c == b'<' { name.iter().rposition(|&b| b == b'.') } else { None };
                    (0..=end.unwrap_or(name.len())).any(|k| accepts(rest, &name[k..]))
                }
                b'>' if name.is_empty() || name[0] == b'.' => {
                    let skip = rest.iter().take_while(|&&b| b == b'>').count();
                    accepts(&rest[skip..], name)
                }
                b'"' if name.is_empty() => accepts(rest, name),
                _ => name.split_first().is_some_and(|(&first, tail)| {
                    (matches!(c, b'?' | b'>')
                        || if c == b'"' { first == b'.' } else { c == first.to_ascii_uppercase() })
                        && accepts(rest, tail)
                }),
            }
        }
        fn words(alphabet: &str) -> Vec<String> {
            let mut all = vec![String::new()];
            let mut start = 0;
            for _ in 0..4 {
                let end = all.len();
                for i in start..end {
                    for c in alphabet.chars() {
                        all.push(format!("{}{c}", all[i]));
                    }
                }
                start = end;
            }
            all
        }
        let names: Vec<_> = words("ab.").into_iter().map(|n| (wide(&n), n)).collect();
        for mask in words("A.*?<>\"") {
            let result = Cursor::default().ask(&ask(12, 4096, false, Some(&mask), false), |keep| {
                for (units, name) in &names {
                    let expected =
                        mask.is_empty() || mask == "<" && is_dots(units) || accepts(mask.as_bytes(), name.as_bytes());
                    assert_eq!(keep.matches(units), expected, "{mask:?} / {name:?}");
                }
                Ok(Vec::new())
            });
            assert_eq!(result, Err(Status::NO_SUCH_FILE));
        }
    }

    #[test]
    fn words_between_stars_agree_with_the_whole_pattern() {
        // FsRtlIsNameInExpression：星号能跨点、也能不吃字。拿没拆开的整行核对
        // 重叠、重复、两端已占用和大小写折合同一字。混进 DOS 符号也要照原规则。
        for pattern in [
            "*A*A*",
            "*ABA*BA*",
            "**ABA**BA***",
            "AB*AB*BA",
            "*BA*A.TXT",
            "*.*.*",
            "*S*I*",
            "*ß*Σ*",
            "*😀*文*",
            "文*É*文",
            "*?*A*",
            "*<*A*",
            "*>*.*",
            "*\"*",
            "*\"*A",
            "A*\"*.TXT",
        ] {
            let mask = wide(pattern);
            let keep = Filter::from_upper(&mask);
            for name in [
                "", ".", "..", "a", "ababa", "aba", "abba", "a.ba", "ab.ab.ba", "AbaA.txt", "aba.txt", "ſ.ı", "ßς",
                "SSΣ", "😀文", "文é文", "文É", "a文.txt",
            ] {
                let units = wide(name);
                let expected = whole(&mask, &units);
                assert_eq!(keep.matches(&units), expected, "{pattern} / {name}");
                let mut buffer = Vec::new();
                assert_eq!(keep.select(name.as_bytes(), &mut buffer), expected, "{pattern} / {name}");
                if expected {
                    assert_eq!(buffer, units);
                }
            }
        }
        // ADR 0367：Mac 名字里的冒号列出来是 COLON，照列出来的写法找得到，照冒号找不到
        for (name, seen) in [("3:4.txt", "3\u{f022}4.TXT"), ("é:1", "É\u{f022}1"), (":", "\u{f022}")] {
            for (pattern, found) in [(seen, true), (&*name.to_uppercase(), false), ("*", true), ("*:*", false)] {
                let (mask, mut buffer) = (wide(pattern), Vec::new());
                assert_eq!(Filter::from_upper(&mask).select(name.as_bytes(), &mut buffer), found, "{pattern} / {name}");
                assert!(!found || buffer == wide(&name.replace(':', "\u{f022}")));
            }
        }
        // 沿用 ADR 0306 的逐码元比较。星号间可以只夹半个代理对。
        let mask = [STAR, 0xd800, STAR, 0xdc00, STAR];
        for name in [[0xd800, 0xdc00], [0xdc00, 0xd800]] {
            assert_eq!(Filter::from_upper(&mask).matches(&name), whole(&mask, &name));
        }
        // 缓冲边界左右各验一次。词尾相同也得核对中间，找到了还要给下一词留字。
        for len in [255, 256, 257] {
            for pattern in ["*文É文*", "*文文*文*", "*É*文文*"] {
                let mask = wide(pattern);
                for end in ["文文", "é文", "文é"] {
                    let name = wide(&format!("{}{end}", "文".repeat(len - 2)));
                    assert_eq!(Filter::from_upper(&mask).matches(&name), whole(&mask, &name));
                }
            }
        }
        for len in [254, 255, 256, 257, 1024] {
            let mask = wide(&format!("*{}B**B*", "A".repeat(len)));
            for end in ["b", "bb"] {
                let name = wide(&format!("{}{end}", "a".repeat(len + 1)));
                assert_eq!(Filter::from_upper(&mask).matches(&name), whole(&mask, &name));
            }
        }
    }

    /// ADR 0306：按码元大写再比较。快路和先把整个名字大写再逐格匹配必须一致，
    /// 包括大写会变长的字、代理对、不成对的码元，以及低字节碰巧是星号的字。
    #[test]
    fn fixed_parts_use_the_same_case_as_sorting() {
        for name in [wide("文档.éß"), wide("Ī.😀"), vec![0xd800, DOT, 0xdc00]] {
            let upper_name = upper(&name);
            let mut masks = vec![upper_name.clone(), wide("*.Éß"), wide("*.ÉSS"), wide("Ī*"), wide("文*ß")];
            masks.push([&upper_name[..1], &[STAR], &upper_name[1..]].concat());
            for mask in masks {
                let keep = Filter::from_upper(&mask);
                assert_eq!(keep.matches(&name), whole(&mask, &upper_name), "{mask:?} {name:?}");
            }
        }
    }

    /// FsRtlIsNameInExpression：固定后缀的首字和最后一个点都会影响前面的 DOS 通配符。
    /// 对照不拆条件的整行，既测中段为空，也测后缀里的点不在开头、连续跳过和跨栈长条件。
    #[test]
    fn fixed_suffix_keeps_dos_boundaries() {
        for middle in ["<", ">", ">>", "\"", "<>>", "<\"", "*>\"", "?>", "<<", "*->>>>", "*>*>"] {
            for suffix in ["", ".", ".TxT", "文", "ß.é", "😀", "A..B", "A.B.", "-snapshot.txt"] {
                let mask = upper(&wide(&format!("项{middle}{suffix}")));
                let filter = Filter::from_upper(&mask);
                for body in ["", ".", "..", "a", "a.", ".a", "a.b", "😀", "文-12", "A-1234"] {
                    let name = wide(&format!("项{body}{suffix}"));
                    assert_eq!(filter.matches(&name), whole(&mask, &name), "{middle} / {body} / {suffix}");
                }
            }
        }
        for len in [254, 255, 256, 257] {
            let mask = wide(&format!("{}A.TXT", ">".repeat(len)));
            let filter = Filter::from_upper(&mask);
            // 紧跟着的是 A，不能把这里当作名字末尾跳过剩下的问号。
            assert!(!filter.matches(&wide("a.txt")));
            assert!(filter.matches(&wide(&format!("{}a.txt", "b".repeat(len)))));
        }
    }

    /// ADR 0306：一次只大写一个 UTF-16 码元。多字展开、代理项和星号两头重叠都不能多吃或少吃。
    #[test]
    fn mask_edges_count_utf16_units() {
        for (mask, name, expected) in [
            ("ß*Σ", "ß文件ς", true),
            ("*ß", "文件ss", false),
            ("*ß", "文件ß", true),
            ("a*a", "A", false),
            ("ab*bc", "abc", false),
            ("ab*bc", "abbc", true),
            ("📁*é", "📁É", true),
            ("?é", "📁É", false),
            ("??é", "📁É", true),
        ] {
            let got = Cursor::default().ask(&ask(12, 4096, false, Some(mask), false), |_| Ok(vec![file(name, 0)]));
            assert_eq!(got.is_ok(), expected, "{mask:?} / {name:?}");
        }
    }

    /// FsRtlIsNameInExpression：连续 DOS_QM 在点前可以一起跳过。栈上和堆上的表都要比到最后一个字。
    #[test]
    fn long_masks_keep_their_last_unit() {
        for len in [255, 256, 257, 4096] {
            let mask = wide(&format!("{}.TXT", ">".repeat(len - 4)));
            assert!(whole(&mask, &wide("a.txt")));
            assert!(!whole(&mask, &wide("a.tx")));
            assert!(!whole(&mask, &wide("a.txz")));
        }
    }

    /// 文档「FsRtlIsNameInExpression」：`<`（DOS_STAR）到名字里最后一个点为止，`>`（DOS_QM）一个字、碰到点或名字完了就跳过连着的这几个，
    /// `"`（DOS_DOT）是一个点或者名字后面的零个字。借来的 kernelbase 把 `*.*` 换成 `*"*`、`*.` 换成 `<`、`?` 换成 `>`
    /// （对接：Wine `dlls/kernelbase/file.c` 的 `fixup_mask`），所以 `dir *.*` 要列出没扩展名的文件和文件夹
    #[test]
    fn dos_wildcards_follow_the_documentation() {
        let yes = |mask: &str, name: &str| whole(&wide(mask), &wide(name));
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
        assert!(whole(&upper(&wide("a?.TXT")), &upper(&wide("A1.txt"))));
        assert!(whole(&wide("*.TXT"), &wide("B2.TXT")));
        assert!(!whole(&wide("*.TXT"), &wide("B2.TX")));
        assert!(whole(&wide("*1*"), &wide("A1.TXT")));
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
