// SPDX-License-Identifier: LGPL-2.1-or-later
//! Windows 字体文件的替身：`C:\Windows\Fonts\msyh.ttc` 打开来是 Mac 上顶替它的那个字体的字形，名字、粗细、行高照 Windows 那份写。
//!
//! 很多程序不问系统有哪些字体，自己把那个文件夹里的文件一份份翻开，照里头写的名字认（Python 的 matplotlib、Rust 的 fontdb——
//! egui、Bevy、Lapce 都用它——和不少游戏引擎）。只摆一个指着冬青黑体的链接，它们翻出来是「Hiragino Sans GB」，
//! 要雅黑、黑体时就说没有，中文全是方框。
//!
//! 格式照 OpenType 规格（「The OpenType Font File」「name — Naming Table」）。每个文件里几个字体、各写什么，照真 Windows Server 2025 的答案
//! （`tools/nt-answers/twenty/fontfiles.c`，`renamed.tsv`）。字形一个字节不动；原来的版权、设计者、许可那几条名字留着。

use crate::font::{microsoft_cmap, Directory};

/// 一个字体里要改写的
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub file: &'static str,
    /// 名字表 1、2、4、6 号
    pub family: &'static str,
    pub style: &'static str,
    pub full: &'static str,
    pub postscript: &'static str,
    /// 16、17 号，没写的是空的
    pub typographic: [&'static str; 2],
    /// 1 号在别的语言里怎么写：「804=微软雅黑;1004=…」
    local: &'static str,
    pub weight: u16,
    /// OS/2 的 fsSelection、head 的 macStyle
    pub selection: u16,
    pub mac_style: u16,
    /// 一个字高分几格，下面的行高照它量
    pub units: u16,
    /// OS/2 的宽窄、字体类别，hhea 的上、下、空，OS/2 排版的上、下、空，OS/2 的窗口上、下。没问过的没有
    pub lines: Option<[i16; 10]>,
}

impl Row {
    pub fn italic(&self) -> bool {
        self.selection & 1 != 0
    }
}

/// 表里所有的，一个文件里的挨在一起、照文件里的次序
pub fn rows() -> impl Iterator<Item = Row> {
    include_str!("renamed.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|line| {
        let f: Vec<&str> = line.split('\t').collect();
        let [file, _, family, style, full, postscript, big, kind, local, weight, selection, mac, units, rest @ ..] =
            f.as_slice()
        else {
            return None;
        };
        let lines: Vec<i16> = rest.iter().filter_map(|n| n.parse().ok()).collect();
        Some(Row {
            file,
            family,
            style,
            full,
            postscript,
            typographic: [big, kind],
            local,
            weight: weight.parse().ok()?,
            selection: u16::from_str_radix(selection, 16).ok()?,
            mac_style: mac.parse().ok()?,
            units: units.parse().ok()?,
            lines: lines.try_into().ok(),
        })
    })
}

/// 一个字体从哪来、改成什么样
#[derive(Debug, Clone)]
pub struct Face<'a> {
    pub data: &'a [u8],
    pub directory: &'a Directory,
    pub row: Row,
}

enum Table<'a> {
    Kept(&'a [u8]),
    Made(Vec<u8>),
}

impl Table<'_> {
    fn bytes(&self) -> &[u8] {
        match self {
            Table::Kept(bytes) => bytes,
            Table::Made(bytes) => bytes,
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn put(b: &mut [u8], at: usize, value: u16) {
    if let Some(slot) = b.get_mut(at..at + 2) {
        slot.copy_from_slice(&value.to_be_bytes());
    }
}

/// 规格「Calculating Checksums」：当成一串四字节的数加起来，末尾不够的补 0
fn sum(bytes: &[u8]) -> u32 {
    let (whole, rest) = bytes.as_chunks::<4>();
    let mut last = [0; 4];
    last[..rest.len()].copy_from_slice(rest);
    whole.iter().chain([&last]).fold(0, |all, &c| all.wrapping_add(u32::from_be_bytes(c)))
}

const ENGLISH: u16 = 0x409;

/// 新的名字表：1、2、3、4、6、16、17 号自己写，别的说明（版权、版本、商标、厂商、设计者、许可）照原来英语那份抄
fn name_table(old: &[u8], row: &Row, from: &str) -> Option<Vec<u8>> {
    let wide = |text: &str| text.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let mut records: Vec<(u16, u16, Vec<u8>)> = vec![
        (ENGLISH, 1, wide(row.family)),
        (ENGLISH, 2, wide(row.style)),
        (ENGLISH, 3, wide(&format!("Keainie; {} from {from}", row.postscript))),
        (ENGLISH, 4, wide(row.full)),
        (ENGLISH, 6, wide(row.postscript)),
    ];
    for (id, text) in [16, 17].into_iter().zip(row.typographic) {
        if !text.is_empty() {
            records.push((ENGLISH, id, wide(text)));
        }
    }
    for (language, family) in row.local.split(';').filter_map(|one| one.split_once('=')) {
        records.push((u16::from_str_radix(language, 16).ok()?, 1, wide(family)));
    }
    let (count, base) = (u16_at(old, 2)?, usize::from(u16_at(old, 4)?));
    for record in old.get(6..)?.as_chunks::<12>().0.iter().take(count.into()) {
        let [platform, encoding, language, id, length, offset] =
            [0, 2, 4, 6, 8, 10].map(|at| u16::from_be_bytes([record[at], record[at + 1]]));
        let start = base + usize::from(offset);
        let Some(text) = old.get(start..start + usize::from(length)) else { continue };
        if !matches!(id, 0 | 5 | 7..=14) || records.iter().any(|r| r.1 == id) {
            continue;
        }
        match (platform, encoding, language) {
            (3, 1 | 10, ENGLISH) | (0, ..) => records.push((ENGLISH, id, text.to_vec())),
            (1, 0, 0) if text.is_ascii() => records.push((ENGLISH, id, text.iter().flat_map(|&c| [0, c]).collect())),
            _ => {}
        }
    }
    records.sort_by_key(|r| (r.0, r.1));
    let strings = 6 + records.len() * 12;
    let (mut head, mut text) = (Vec::<u8>::new(), Vec::<u8>::new());
    for n in [0, records.len() as u16, strings as u16] {
        head.extend(n.to_be_bytes());
    }
    for (language, id, bytes) in &records {
        for n in [3, 1, *language, *id, bytes.len().try_into().ok()?, text.len().try_into().ok()?] {
            head.extend(u16::to_be_bytes(n));
        }
        text.extend(bytes);
    }
    head.extend(text);
    Some(head)
}

fn tables<'a>(face: &Face<'a>) -> Option<Vec<([u8; 4], Table<'a>)>> {
    let row = &face.row;
    let find = |tag: &[u8; 4]| {
        let (at, length) = face.directory.find(tag)?;
        face.data.get(at as usize..(at as usize).checked_add(length as usize)?)
    };
    let units = find(b"head").and_then(|h| u16_at(h, 18))?;
    let scaled = |n: i16| {
        let (n, to, of) = (i32::from(n), i32::from(units), i32::from(row.units));
        ((2 * n * to + n.signum() * of) / (2 * of)) as u16
    };
    let mut out = Vec::new();
    for &(tag, ..) in &face.directory.tables {
        let Some(old) = find(&tag) else { continue };
        let mut new = old.to_vec().into_boxed_slice();
        let table = match &tag {
            b"name" => {
                let from = crate::font::name_string(old, 6).unwrap_or_default();
                Table::Made(name_table(old, row, &from)?)
            }
            b"head" => {
                put(&mut new, 44, row.mac_style);
                // 整份的校验，改过了就不对了：字体集里写 0，单个的最后算
                put(&mut new, 8, 0);
                put(&mut new, 10, 0);
                Table::Made(new.into())
            }
            b"OS/2" => {
                put(&mut new, 4, row.weight);
                put(&mut new, 62, row.selection);
                if let Some(lines) = row.lines {
                    put(&mut new, 6, lines[0] as u16);
                    put(&mut new, 30, lines[1] as u16);
                    for (at, n) in [68, 70, 72, 74, 76].into_iter().zip(&lines[5..]) {
                        put(&mut new, at, scaled(*n));
                    }
                }
                Table::Made(new.into())
            }
            b"hhea" => {
                if let Some(lines) = row.lines {
                    for (at, n) in [4, 6, 8].into_iter().zip(&lines[2..]) {
                        put(&mut new, at, scaled(*n));
                    }
                }
                Table::Made(new.into())
            }
            b"cmap" => match microsoft_cmap(old) {
                Some(start) => Table::Made([&start[..], old.get(start.len()..)?].concat()),
                None => Table::Kept(old),
            },
            // 签名对不上改过的文件
            b"DSIG" => continue,
            _ => Table::Kept(old),
        };
        out.push((tag, table));
    }
    out.sort_by_key(|t| t.0);
    Some(out)
}

/// 拼成一份文件：一个字体的是单个的，几个的是字体集，一样的表只放一份
pub fn build(faces: &[Face<'_>]) -> Option<Vec<u8>> {
    let all: Vec<_> = faces.iter().map(tables).collect::<Option<_>>()?;
    let set = faces.len() > 1;
    let mut starts = Vec::new();
    let mut end = if set { 12 + faces.len() * 4 } else { 0 };
    for tables in &all {
        starts.push(end);
        end += 12 + tables.len() * 16;
    }
    let mut out = vec![0; end];
    if set {
        out[..12].copy_from_slice(b"ttcf\0\x01\0\0\0\0\0\0");
        out[8..12].copy_from_slice(&(faces.len() as u32).to_be_bytes());
    }
    // 照抄的表：原来在哪、多长 → 新的在哪、校验
    let mut placed = std::collections::HashMap::<(*const u8, usize), (u32, u32)>::new();
    let mut first_head = None;
    for (i, tables) in all.iter().enumerate() {
        let start = starts[i];
        if set {
            out[12 + i * 4..16 + i * 4].copy_from_slice(&(start as u32).to_be_bytes());
        }
        let from = faces[i].directory.start.unwrap_or(0) as usize;
        out[start..start + 4].copy_from_slice(faces[i].data.get(from..from + 4)?);
        let count = tables.len() as u16;
        let power = count.checked_ilog2()? as u16;
        let range = 16 << power;
        for (at, n) in [4, 6, 8, 10].into_iter().zip([count, range, power, count * 16 - range]) {
            put(&mut out, start + at, n);
        }
        for (k, (tag, table)) in tables.iter().enumerate() {
            let bytes = table.bytes();
            let key = (bytes.as_ptr(), bytes.len());
            let known = matches!(table, Table::Kept(_)).then(|| placed.get(&key).copied()).flatten();
            let (at, check) = match known {
                Some(known) => known,
                None => {
                    out.resize(out.len().next_multiple_of(4), 0);
                    let new = (u32::try_from(out.len()).ok()?, sum(bytes));
                    out.extend(bytes);
                    if matches!(table, Table::Kept(_)) {
                        placed.insert(key, new);
                    }
                    new
                }
            };
            if tag == b"head" {
                first_head = first_head.or(Some(at as usize));
            }
            let record = start + 12 + k * 16;
            out[record..record + 4].copy_from_slice(tag);
            for (slot, n) in [4, 8, 12].into_iter().zip([check, at, bytes.len() as u32]) {
                out[record + slot..record + slot + 4].copy_from_slice(&n.to_be_bytes());
            }
        }
    }
    out.resize(out.len().next_multiple_of(4), 0);
    if let Some(head) = first_head.filter(|_| !set) {
        let whole = 0xB1B0_AFBA_u32.wrapping_sub(sum(&out));
        out[head + 8..head + 12].copy_from_slice(&whole.to_be_bytes());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{directories, naming};

    /// 一份小字体：名字、几张数表、一张当字形的
    fn small(family: &str) -> Vec<u8> {
        let wide: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut name = vec![0, 0, 0, 2, 0, 30];
        for (id, length) in [(0_u16, wide.len()), (1, wide.len())] {
            for n in [3, 1, ENGLISH, id, length as u16, 0] {
                name.extend(n.to_be_bytes());
            }
        }
        name.extend(&wide);
        let mut head = vec![0; 54];
        put(&mut head, 18, 1000);
        let tables: [(&[u8; 4], Vec<u8>); 5] =
            [(b"OS/2", vec![0; 78]), (b"glyf", vec![7; 9]), (b"head", head), (b"hhea", vec![0; 36]), (b"name", name)];
        let mut out = vec![0, 1, 0, 0, 0, 5, 0, 64, 0, 2, 0, 16];
        let mut at = 12 + tables.len() * 16;
        for (tag, bytes) in &tables {
            out.extend(*tag);
            for n in [0, at as u32, bytes.len() as u32] {
                out.extend(n.to_be_bytes());
            }
            at += bytes.len().next_multiple_of(4);
        }
        for (_, bytes) in tables {
            out.extend(&bytes);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    }

    fn read(data: &[u8]) -> Vec<Directory> {
        directories(&mut |at, n| data.get(at as usize..at as usize + n).map(<[u8]>::to_vec))
    }

    fn called(data: &[u8], directory: &Directory) -> crate::font::Naming {
        let table = |tag: &[u8; 4]| directory.find(tag).map(|(at, n)| &data[at as usize..(at + n) as usize]);
        naming(table(b"name").unwrap(), table(b"OS/2"), table(b"head")).unwrap()
    }

    fn row(file: &str, place: usize) -> Row {
        rows().filter(|r| r.file == file).nth(place).unwrap()
    }

    #[test]
    fn a_set_shares_what_was_not_touched() {
        let data = small("Hiragino Sans GB");
        let from = read(&data);
        let faces: Vec<_> =
            (0..2).map(|i| Face { data: &data, directory: &from[0], row: row("msyh.ttc", i) }).collect();
        let made = build(&faces).unwrap();
        let got = read(&made);
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|d| d.fits(made.len() as u64)));
        assert_eq!(called(&made, &got[0]).families, ["Microsoft YaHei", "微软雅黑"]);
        assert_eq!(called(&made, &got[1]).family, "Microsoft YaHei UI");
        assert_eq!(called(&made, &got[1]).weight, 400);
        // 字形只放一份，名字各放各的
        assert_eq!(got[0].find(b"glyf"), got[1].find(b"glyf"));
        assert_ne!(got[0].find(b"name"), got[1].find(b"name"));
        // 原来的版权那条还在
        let (at, n) = got[0].find(b"name").unwrap();
        assert_eq!(
            crate::font::name_string(&made[at as usize..(at + n) as usize], 0).as_deref(),
            Some("Hiragino Sans GB")
        );
        // 行高照 Windows 的，按这份字体一格多少换算：2167/2048 × 1000
        let (at, _) = got[0].find(b"hhea").unwrap();
        assert_eq!(u16_at(&made, at as usize + 4), Some(1058));
        assert_eq!(u16_at(&made, at as usize + 6), Some(-262_i16 as u16));
    }

    #[test]
    fn a_single_one_adds_up() {
        let data = small("Helvetica Neue");
        let from = read(&data);
        let made = build(&[Face { data: &data, directory: &from[0], row: row("segoeuiz.ttf", 0) }]).unwrap();
        // 规格「checkSumAdjustment」：整份加起来正好是这个数
        assert_eq!(sum(&made), 0xB1B0_AFBA);
        let got = read(&made);
        let name = called(&made, &got[0]);
        assert_eq!((name.family.as_str(), name.weight, name.italic), ("Segoe UI", 700, true));
    }

    #[test]
    fn the_table_reads() {
        let all: Vec<Row> = rows().collect();
        assert!(all.iter().all(|r| !r.family.is_empty() && !r.postscript.is_empty() && r.weight >= 100));
        assert!(all.iter().filter(|r| r.lines.is_none()).all(|r| r.file.starts_with("sim")));
        assert_eq!(row("segoeuil.ttf", 0).typographic, ["Segoe UI", "Light"]);
        assert!(row("consolai.ttf", 0).italic());
    }
}
