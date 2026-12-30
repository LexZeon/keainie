// SPDX-License-Identifier: MIT
//! 顶替的字体照被顶的那个字体的度量：Mac 上没有 Segoe UI、Consolas、微软雅黑这些，拿 Mac 自己的字体顶（host 的 fonts.rs），
//! 字形是 Mac 的，行多高、每个字多宽照 Windows 上那个字体，程序照它排的版才不会挤、不会空。
//!
//! 数都是问真 Windows 的公开调用得来的（`tools/nt-answers/glyphs/standin.c`，表由旁边的 standin.py 生成）：每 em 2048 像素时的
//! GetCharWidthI、各字号的 GetTextMetrics。小字号的字宽由它们四舍五入，不是这样的另记着。
//!
//! `standin.tsv` 一行一样，制表符隔开：
//! - `M` 名字、粗细、斜不斜、usWinAscent、usWinDescent、hhea 的上、下、行距、平均宽、最宽、tmPitchAndFamily、头一个字、末一个字、
//!   没有的字、断行的字、表里没有的字多宽（等宽的字体才有，不然是 0：照顶替的那个字体的）；下面几行都是它的
//! - `V` 4 像素起每个字号上、下多高；没有这一行的照比例四舍五入
//! - `W` 从哪个字（十六进制）起、每个多宽（`561*3` 是连着三个，`-` 是空位，0 是实测零宽）；`=` 是字宽和前面的哪个一样
//! - `N` GetGlyphIndicesW 明确答没有的字（十六进制，按码点排），和没有问过的分开
//! - `O` 哪个字号、哪个字、多宽：微调过的和照比例的不一样的
//! - `T` 格式同 M。Mac 上就有这个字体，只是老一版，保留文件自己的字宽和微调，补字时才用 W

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

/// 表里的数都是每 em 这么多单位
pub const EM: i32 = 2048;
/// `V` 从多大的字号起
const FIRST_SIZE: u16 = 4;

/// 一个 Windows 字体的度量，单位见 [`EM`]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measures {
    pub family: String,
    pub win: (i32, i32),
    /// hhea 的上、下（下是负的）、行距
    pub lines: (i32, i32, i32),
    pub average: i32,
    pub widest: i32,
    pub pitch_and_family: u8,
    /// 头一个字、末一个字、没有的字、断行的字
    pub characters: [u16; 4],
    /// 表里没有的字多宽；0 是照顶替的那个字体
    pub other: u16,
    /// 字号、上、下，同 VDMX；没有的照比例
    pub heights: Vec<(u16, i16, i16)>,
    /// 从哪个字起、每个多宽（None 是空位）
    pub widths: Vec<(u32, Vec<Option<u16>>)>,
    /// 真机答没有的码点，从小到大
    pub missing: Vec<u32>,
    /// （字号、字）→ 多宽
    pub odd: HashMap<(u16, u32), u16>,
    /// 本机装有这个字体的老版本
    pub same: bool,
}

/// 名字、粗细、斜不斜，后面是它的那几行；头一回用到才读
struct Entry {
    name: &'static str,
    weight: i32,
    italic: bool,
    text: &'static str,
    read: OnceLock<Measures>,
}

static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let text = include_str!("standin.tsv");
    let starts = text.match_indices('\n').map(|(at, _)| at + 1).filter(|&at| text[at..].starts_with(['M', 'T']));
    let starts: Vec<usize> = starts.chain([text.len()]).collect();
    let entry = |pair: &[usize]| {
        let text = &text[pair[0]..pair[1]];
        let mut cells = text.lines().next()?.split('\t').skip(1);
        let (name, weight, italic) = (cells.next()?, cells.next()?.parse().ok()?, cells.next()? == "1");
        Some(Entry { name, weight, italic, text, read: OnceLock::new() })
    };
    starts.windows(2).filter_map(entry).collect()
});

/// Windows 的字体 `name`（不分大小写）粗细 `weight`、斜不斜的度量，没有正好的给同名里最接近的（先看斜不斜）；没问过的答 None
pub fn measures(name: &str, weight: i32, italic: bool) -> Option<&'static Measures> {
    let named = ENTRIES.iter().filter(|e| e.name.eq_ignore_ascii_case(name));
    let entry = named.min_by_key(|e| (e.italic != italic, (e.weight - weight).abs()))?;
    Some(entry.read.get_or_init(|| read(entry.text)))
}

fn read(text: &str) -> Measures {
    let mut out = Measures::default();
    for line in text.lines() {
        let mut cells = line.split('\t');
        let kind = cells.next().unwrap_or_default();
        let number = |cell: &str| cell.parse::<i32>().unwrap_or_default();
        match kind {
            "M" | "T" => {
                out.family = cells.next().unwrap_or_default().to_owned();
                out.same = kind == "T";
                let n: Vec<i32> = cells.skip(2).map(number).collect();
                let &[up, down, high, low, gap, average, widest, pitch, first, last, default, space, other] = &n[..]
                else {
                    continue;
                };
                (out.win, out.lines, out.average, out.widest) = ((up, down), (high, low, gap), average, widest);
                out.pitch_and_family = pitch as u8;
                out.characters = [first, last, default, space].map(|v| v as u16);
                out.other = other as u16;
            }
            "V" => {
                let sizes = cells.next().unwrap_or_default().split(' ').zip(FIRST_SIZE..);
                let size = |(cell, size): (&str, u16)| {
                    let (up, down) = cell.split_once('/')?;
                    Some((size, up.parse().ok()?, -down.parse::<i16>().ok()?))
                };
                out.heights = sizes.filter_map(size).collect();
            }
            "N" => {
                let code = |cell| u32::from_str_radix(cell, 16).ok();
                out.missing.extend(cells.next().unwrap_or_default().split(' ').filter_map(code));
            }
            "W" => {
                let first = cells.next().and_then(|c| u32::from_str_radix(c, 16).ok()).unwrap_or_default();
                let each = |cell: &str| {
                    let (width, times) = cell.split_once('*').unwrap_or((cell, "1"));
                    std::iter::repeat_n(width.parse().ok(), number(times) as usize)
                };
                out.widths.push((first, cells.next().unwrap_or_default().split(' ').flat_map(each).collect()));
            }
            "=" => {
                let mut like = cells.next().unwrap_or_default().split('|');
                let (name, weight, italic) = (like.next(), like.next().map(number), like.next() == Some("1"));
                if let Some(same) = measures(name.unwrap_or_default(), weight.unwrap_or_default(), italic) {
                    out.widths.clone_from(&same.widths);
                }
            }
            "O" => {
                let size = cells.next().map(number).unwrap_or_default() as u16;
                let each = |cell: &str| {
                    let (c, width) = cell.split_once(':')?;
                    Some(((size, u32::from_str_radix(c, 16).ok()?), width.parse().ok()?))
                };
                out.odd.extend(cells.next().unwrap_or_default().split(' ').filter_map(each));
            }
            _ => {}
        }
    }
    out
}

impl Measures {
    /// 表里有的字：哪个、多宽
    pub fn characters_wide(&self) -> impl Iterator<Item = (u32, u16)> + '_ {
        self.widths.iter().flat_map(|(first, widths)| (*first..).zip(widths)).filter_map(|(c, w)| w.map(|w| (c, w)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表读得全：每一样都有度量、字宽，和真 Windows 答的几个数对得上（`glyphs/standin.windows-2025.txt`）
    #[test]
    fn every_measure_is_read() {
        assert!(ENTRIES.len() > 20);
        for e in ENTRIES.iter() {
            let m = measures(e.name, e.weight, e.italic).unwrap();
            assert!(m.win.0 > 1000 && m.win.1 > 200 && m.widest > 1000, "{} {m:?}", e.name);
            assert!(m.same || (m.average > 500 && m.characters_wide().count() >= 95), "{}", e.name);
        }
        let segoe = measures("segoe ui", 400, false).unwrap();
        let wide = |m: &Measures, c: char| m.characters_wide().find(|x| x.0 == c.into()).unwrap().1;
        // 真机 W PMingLiU a0 的 0 是字宽，不是缺字；两段间没量过的字也不能补成 0。
        assert_eq!(wide(measures("PMingLiU", 400, false).unwrap(), '\u{a0}'), 0);
        assert!(segoe.characters_wide().all(|(c, _)| c != 0x2023 && c != 0x2027));
        assert_eq!((wide(segoe, 's'), wide(segoe, '9')), (869, 1104));
        assert_eq!(segoe.heights.iter().find(|h| h.0 == 12), Some(&(12, 12, -3)));
        assert_eq!(segoe.odd.get(&(12, 'm'.into())), Some(&11));
        assert_eq!(
            wide(measures("Segoe UI", 900, false).unwrap(), 's'),
            wide(measures("Segoe UI", 700, false).unwrap(), 's')
        );
        assert_eq!(
            wide(measures("Microsoft YaHei UI", 400, false).unwrap(), 'e'),
            wide(measures("Microsoft YaHei", 400, false).unwrap(), 'e')
        );
        assert!(measures("Tahoma", 400, false).unwrap().same && measures("Arial", 400, false).is_none());
    }
}
