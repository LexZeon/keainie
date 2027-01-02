// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文字（ADR 0284）：字体对象（文档「LOGFONTW」）、库存字体、字体文件里的表（OpenType 规范公开的 head、hhea、maxp、OS/2、
//! hmtx、hdmx、VDMX、cmap、name、post），由它们算 GDI 的度量（文档「TEXTMETRICW」）、一个字多宽、一串字的格子摆在哪。
//!
//! 照真 Windows 的答案（`tools/nt-answers/window/` 的 `Window/text_*`；同一个字体文件 Mac 也带着的 Arial、Courier New、
//! Microsoft Sans Serif 算出来一个数不差）：
//! - 字高给负的是一个 em 多少像素；给正的是整格多高：VDMX 表里有正好这么高的取最小的那个字号，没有就取比它矮的最大的那个，
//!   表里没有的按 usWinAscent + usWinDescent 的比例四舍五入；给 0 的当 -16（Window/text_sizes_*）；
//! - lfWidth 不是 0 的横着拉：平均宽就是它，每个字、最宽照 hmtx、外框乘 lfWidth / xAvgCharWidth 四舍五入（Window/text_flags）；
//! - 上、下多高照 VDMX 表，表里没有这个字号的照 OS/2 的 usWinAscent、usWinDescent 按比例四舍五入；
//! - 一个字多宽照 hdmx 表，表里没有这个字号的照 hmtx 按比例四舍五入；
//! - 平均宽、最宽照 OS/2 的 xAvgCharWidth、head 的外框宽按比例四舍五入；
//! - 要粗体（lfWeight 到 600）字体文件不是粗的：加粗一点，每个字、平均宽、最宽都多 1，tmWeight 答 700；
//! - 外部行距是 hhea 的行距减去 Win 的上下比 hhea 多出来的那段，不少于 0；
//! - 顶着 Windows 的字体用的（Mac 上没有 Segoe UI，拿别的顶），上面这些都照被顶的那个（[`Face::standing_for`]）。
//!
//! 字形怎么画（Mac 的 CoreText）在 host；这里只管数，所以在 arm64 上就能测。

use std::collections::HashSet;

use crate::hint::{Look, Size};
use crate::metrics::{less, plus};
use crate::outline::{self, Fit, Matrix, Reach};
use crate::standin::{self, Measures};

/// LOGFONTW 多少字节（64 位、32 位程序一样）
pub const LOGFONT_SIZE: usize = 92;
/// TEXTMETRICW 多少字节：11 个 LONG、4 个 WCHAR、5 个 BYTE，对齐到 4
pub const TEXTMETRIC_SIZE: usize = 60;
/// lfFaceName 最多几个 WCHAR（含结尾的 0）
pub const FACE_LENGTH: usize = 32;

/// 文档「SetTextAlign」
pub const TA_UPDATECP: u32 = 1;
pub const TA_RIGHT: u32 = 2;
pub const TA_CENTER: u32 = 6;
pub const TA_BOTTOM: u32 = 8;
pub const TA_BASELINE: u32 = 24;
/// 文档「ExtTextOutW」
pub const ETO_OPAQUE: u32 = 2;
pub const ETO_CLIPPED: u32 = 4;
pub const ETO_GLYPH_INDEX: u32 = 0x10;
pub const ETO_PDY: u32 = 0x2000;
/// 文档「LOGFONTW」的 lfQuality
pub const NONANTIALIASED_QUALITY: u8 = 3;
/// 文档「LOGFONTW」的 lfWeight
pub const FW_NORMAL: i32 = 400;
pub const FW_SEMIBOLD: i32 = 600;
pub const FW_BOLD: i32 = 700;
/// 文档「LOGFONTW」的 lfCharSet
pub const ANSI_CHARSET: u8 = 0;
pub const DEFAULT_CHARSET: u8 = 1;
pub const MAC_CHARSET: u8 = 77;
pub const SHIFTJIS_CHARSET: u8 = 128;
pub const HANGUL_CHARSET: u8 = 129;
pub const GB2312_CHARSET: u8 = 134;
pub const CHINESEBIG5_CHARSET: u8 = 136;
pub const THAI_CHARSET: u8 = 222;
/// 文档「LOGFONTW」的 lfPitchAndFamily 低两位
pub const FIXED_PITCH: u8 = 1;
/// 文档「TEXTMETRICW」的 tmPitchAndFamily
pub const TMPF_FIXED_PITCH: u8 = 1;
pub const TMPF_VECTOR: u8 = 2;
pub const TMPF_TRUETYPE: u8 = 4;
pub const FF_ROMAN: u8 = 0x10;
pub const FF_SWISS: u8 = 0x20;
pub const FF_MODERN: u8 = 0x30;
pub const FF_SCRIPT: u8 = 0x40;
pub const FF_DECORATIVE: u8 = 0x50;

/// 程序要的字体没有，换成哪个（文档「LOGFONTW」：照字符集、宽窄、家族挑）。答案照真 Windows 的 `Window/nofont_*`。
/// FF_SCRIPT、FF_DECORATIVE 在别的西文字符集里真 Windows 给 Segoe Script、Gabriola，Mac 没有像的，还给 Arial
pub fn stand_in(char_set: u8, pitch_and_family: u8) -> &'static str {
    let (pitch, family) = (pitch_and_family & 3, pitch_and_family & 0xf0);
    let roman = family == FF_ROMAN;
    // 说了 FF_MODERN 又说不等宽的，西文、中日韩当没说 FF_MODERN，别的字符集还是给等宽的
    let common = matches!(
        char_set,
        ANSI_CHARSET | DEFAULT_CHARSET | SHIFTJIS_CHARSET | HANGUL_CHARSET | GB2312_CHARSET | CHINESEBIG5_CHARSET
    );
    let fixed = pitch == FIXED_PITCH || family == FF_MODERN && (pitch == 0 || !common);
    match char_set {
        SYMBOL_CHARSET if pitch == FIXED_PITCH && family != FF_MODERN => "Webdings",
        SYMBOL_CHARSET if roman => "Symbol",
        SYMBOL_CHARSET => "Wingdings",
        SHIFTJIS_CHARSET | HANGUL_CHARSET | GB2312_CHARSET | CHINESEBIG5_CHARSET if roman && fixed => "NSimSun",
        SHIFTJIS_CHARSET | HANGUL_CHARSET | GB2312_CHARSET | CHINESEBIG5_CHARSET if roman => "PMingLiU",
        SHIFTJIS_CHARSET => ["MS PGothic", "MS Gothic"][usize::from(fixed)],
        HANGUL_CHARSET => ["Gulim", "GulimChe"][usize::from(fixed)],
        GB2312_CHARSET => ["SimSun", "NSimSun"][usize::from(fixed)],
        CHINESEBIG5_CHARSET => ["PMingLiU", "MingLiU"][usize::from(fixed)],
        THAI_CHARSET if fixed => "MingLiU",
        THAI_CHARSET => ["Leelawadee UI", "PMingLiU"][usize::from(roman)],
        _ if fixed => "Courier New",
        _ if roman => "Times New Roman",
        _ => "Arial",
    }
}

/// 一个字体对象（文档「LOGFONTW」）：程序给什么存什么，GetObject 原样给回去（真 Windows 的 Window/text_create）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LogFont {
    pub height: i32,
    pub width: i32,
    pub escapement: i32,
    pub orientation: i32,
    pub weight: i32,
    pub italic: u8,
    pub underline: u8,
    pub strike_out: u8,
    pub char_set: u8,
    pub out_precision: u8,
    pub clip_precision: u8,
    pub quality: u8,
    pub pitch_and_family: u8,
    pub face: [u16; FACE_LENGTH],
}

impl Default for LogFont {
    fn default() -> LogFont {
        LogFont::from_bytes(&[0; LOGFONT_SIZE]).unwrap_or_else(|| unreachable!())
    }
}

impl LogFont {
    /// 从程序给的字节读：不到 92 个字节答 None
    pub fn from_bytes(b: &[u8]) -> Option<LogFont> {
        let b = b.get(..LOGFONT_SIZE)?;
        let long = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let mut face = [0u16; FACE_LENGTH];
        for (i, c) in face.iter_mut().enumerate() {
            *c = u16::from_le_bytes([b[28 + 2 * i], b[29 + 2 * i]]);
        }
        Some(LogFont {
            height: long(0),
            width: long(4),
            escapement: long(8),
            orientation: long(12),
            weight: long(16),
            italic: b[20],
            underline: b[21],
            strike_out: b[22],
            char_set: b[23],
            out_precision: b[24],
            clip_precision: b[25],
            quality: b[26],
            pitch_and_family: b[27],
            face,
        })
    }

    pub fn to_bytes(&self) -> [u8; LOGFONT_SIZE] {
        let mut b = [0u8; LOGFONT_SIZE];
        for (i, v) in [self.height, self.width, self.escapement, self.orientation, self.weight].iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[20..28].copy_from_slice(&[
            self.italic,
            self.underline,
            self.strike_out,
            self.char_set,
            self.out_precision,
            self.clip_precision,
            self.quality,
            self.pitch_and_family,
        ]);
        for (i, c) in self.face.iter().enumerate() {
            b[28 + 2 * i..30 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
        b
    }

    /// 字体名（到第一个 0 为止）
    pub fn face_name(&self) -> String {
        let n = self.face.iter().position(|&c| c == 0).unwrap_or(FACE_LENGTH);
        String::from_utf16_lossy(&self.face[..n])
    }

    /// 换个字体名（最多 31 个 WCHAR）
    pub fn with_face(mut self, name: &str) -> LogFont {
        self.face = [0; FACE_LENGTH];
        for (slot, c) in self.face.iter_mut().zip(name.encode_utf16().take(FACE_LENGTH - 1)) {
            *slot = c;
        }
        self
    }
}

/// 库存字体（文档「GetStockObject」10～14、16、17）的 LOGFONTW，照真 Windows 的 Window/text_stock
pub fn stock_font(index: u32) -> Option<LogFont> {
    // 高、宽、粗细、字符集、输出精度、裁剪精度、质量、字距和家族、名字
    let (height, width, weight, char_set, out, clip, quality, pitch, face) = match index {
        10 => (12, 8, 400, 255, 1, 2, 2, 0x31, "Terminal"),
        11 => (12, 9, 400, 0, 0, 2, 2, 0x01, "Courier"),
        12 => (12, 9, 400, 0, 0, 2, 2, 0x02, "MS Sans Serif"),
        13 | 14 => (16, 7, 700, 0, 1, 2, 2, 0x22, "System"),
        16 => (15, 8, 400, 0, 1, 2, 2, 0x31, "Fixedsys"),
        17 => (-11, 0, 400, 0, 0, 0, 0, 0, "MS Shell Dlg"),
        _ => return None,
    };
    Some(
        LogFont {
            height,
            width,
            weight,
            char_set,
            out_precision: out,
            clip_precision: clip,
            quality,
            pitch_and_family: pitch,
            ..LogFont::default()
        }
        .with_face(face),
    )
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// 字体文件里一个字体的表目录：每张表的标签、从文件第几个字节起、多长
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Directory {
    /// 字体集里第几个（单个字体的 0）
    pub place: u16,
    /// 字体集里的，这一套从文件第几个字节起；单个字体的 `None`
    pub start: Option<u32>,
    pub tables: Vec<([u8; 4], u32, u32)>,
}

impl Directory {
    pub fn find(&self, tag: &[u8; 4]) -> Option<(u32, u32)> {
        self.tables.iter().find(|t| &t.0 == tag).map(|t| (t.1, t.2))
    }

    /// 每张表都在 `length` 个字节的文件里：真 Windows 不收少了一截的（Window/memfont_bad_cut_tail）
    pub fn fits(&self, length: u64) -> bool {
        self.tables.iter().all(|t| u64::from(t.1) + u64::from(t.2) <= length)
    }
}

/// 一个字体文件里每个字体的表目录：字体集（开头是 `ttcf`）有几个答几个，单个字体答一个。`read(从哪, 几个字节)` 读文件；
/// 读不全、不是字体文件答空的
pub fn directories(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Vec<Directory> {
    let Some(head) = read(0, 12) else { return Vec::new() };
    let set = head.get(..4) == Some(b"ttcf");
    let starts: Vec<u32> = if set {
        let count = u32_at(&head, 8).unwrap_or(0).min(256) as usize;
        let Some(offsets) = read(12, count * 4) else { return Vec::new() };
        (0..count).filter_map(|i| u32_at(&offsets, i * 4)).collect()
    } else {
        vec![0]
    };
    let mut out = Vec::new();
    for (place, start) in (0..).zip(starts) {
        let Some(top) = read(u64::from(start), 12) else { continue };
        let version = u32_at(&top, 0).unwrap_or(0);
        if !matches!(version, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
            continue;
        }
        let count = usize::from(u16_at(&top, 4).unwrap_or(0)).min(512);
        let Some(records) = read(u64::from(start) + 12, count * 16) else { continue };
        let tables = (0..count)
            .filter_map(|i| {
                let r = records.get(i * 16..i * 16 + 16)?;
                Some(([r[0], r[1], r[2], r[3]], u32_at(r, 8)?, u32_at(r, 12)?))
            })
            .collect();
        out.push(Directory { place, start: set.then_some(start), tables });
    }
    out
}

/// 认字体用的：name 表里的家族名（各种语言都要，程序可能给中文名），英文的家族名（GetTextFaceW 答它），PostScript 名，
/// 粗细，是不是斜体
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Naming {
    pub families: Vec<String>,
    /// 把粗细写进家族名的字体（冬青黑体的「Hiragino Sans GB W3」）合起来的家族名（name 表第 16 项），没有的是空的
    pub typographic: Vec<String>,
    pub family: String,
    pub postscript: String,
    pub weight: i32,
    pub italic: bool,
}

/// name 表里认得的一条，字还没解
struct Name<'a> {
    platform: u16,
    language: u16,
    id: u16,
    bytes: &'a [u8],
}

impl Name<'_> {
    fn text(&self) -> String {
        if self.platform == 1 {
            return String::from_utf8_lossy(self.bytes).into_owned();
        }
        let units = self.bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c));
        char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
    }
}

/// 一个字体能有几百条（苹果的几十种语言各一份），用得到的往往只有一条：先只认，挑中了再解
fn names(name: &[u8]) -> impl Iterator<Item = Name<'_>> {
    let (count, base) = (u16_at(name, 2).unwrap_or(0), usize::from(u16_at(name, 4).unwrap_or(0)));
    let rows = name.get(6..).unwrap_or_default().as_chunks::<12>().0;
    rows.iter().take(count.into()).filter_map(move |row| {
        let [platform, encoding, language, id, length, offset] =
            [0, 2, 4, 6, 8, 10].map(|at| u16::from_be_bytes([row[at], row[at + 1]]));
        let start = base + usize::from(offset);
        let bytes = name.get(start..start + usize::from(length))?;
        // Mac 平台 Roman：只要 ASCII 的
        let known =
            matches!((platform, encoding), (0, _) | (3, 0 | 1 | 10) | (1, 0)) && (platform != 1 || bytes.is_ascii());
        known.then_some(Name { platform, language, id, bytes })
    })
}

/// 由 name、OS/2、head 表认字体
pub fn naming(name: &[u8], os2: Option<&[u8]>, head: Option<&[u8]>) -> Option<Naming> {
    let family = name_string(name, 1)?;
    let every = |id: u16| {
        let mut found: Vec<String> = Vec::new();
        for text in names(name).filter(|n| n.id == id).map(|n| n.text()) {
            if !found.contains(&text) {
                found.push(text);
            }
        }
        found
    };
    let (families, typographic) = (every(1), every(16));
    let weight = match os2.and_then(|o| u16_at(o, 4)).map(i32::from) {
        // 有的字体照 1～9 写
        Some(w @ 1..=9) => w * 100,
        Some(w @ 1..) => w,
        _ if head.and_then(|h| u16_at(h, 44)).unwrap_or(0) & 1 != 0 => FW_BOLD,
        _ => FW_NORMAL,
    };
    let italic = os2.and_then(|o| u16_at(o, 62)).map(|s| s & 1 != 0).unwrap_or(false)
        || head.and_then(|h| u16_at(h, 44)).unwrap_or(0) & 2 != 0;
    Some(Naming { families, typographic, family, postscript: name_string(name, 6).unwrap_or_default(), weight, italic })
}

/// 苹果自带的字体，cmap 的目录里常常只登 Unicode 平台（0），真 Windows 自带的都登了微软平台（3，`cmapdir.c`）。自己解析字表的程序
/// 有的只认后者，有的不认平台 0 的编码 4（Qt 5 的 `QFontEngine::getCMap`），于是当成点阵字体，字全成了方框。
/// 没有微软平台的，把 Unicode 平台那几栏改登成微软的：格式 4 是编码 1，格式 12 是编码 10。答改好的开头一段（和原来一样长，
/// 后面的子表不动）；本来就有的、没什么可改的答 `None`。
pub fn microsoft_cmap(cmap: &[u8]) -> Option<Vec<u8>> {
    let count = usize::from(u16_at(cmap, 2)?);
    let head = cmap.get(..4 + count * 8)?;
    let mut rows: Vec<[u8; 8]> = head[4..].as_chunks().0.to_vec();
    if rows.iter().any(|row| row[..2] == [0, 3]) {
        return None;
    }
    for (format, encoding) in [(4, 1), (12, 10)] {
        // 几栏都能改的取编码最大的一栏，别的留着
        let fits = |row: &&mut [u8; 8]| {
            let at = u32::from_be_bytes([row[4], row[5], row[6], row[7]]) as usize;
            row[..2] == [0, 0] && u16_at(cmap, at) == Some(format)
        };
        if let Some(row) = rows.iter_mut().rfind(fits) {
            row[..4].copy_from_slice(&[0, 3, 0, encoding]);
        }
    }
    // OpenType「cmap」：目录照平台、编码从小到大排
    rows.sort();
    let new = [&head[..4], rows.as_flattened()].concat();
    (new != head).then_some(new)
}

/// cmap 表里挑出来的一张：字（Unicode）→ 字形号
#[derive(Debug, Clone, Default)]
pub struct Cmap {
    /// 格式 4：每段的结尾、开头、加多少、idRangeOffset，后面的 glyphIdArray
    segments: Vec<(u16, u16, i16, u16)>,
    glyph_ids: Vec<u16>,
    /// 格式 12：每组的开头、结尾、第一个字形号
    groups: Vec<(u32, u32, u32)>,
    /// 符号字体（平台 3 编码 0）：字放在 0xF000 往后
    symbol: bool,
}

impl Cmap {
    /// 挑一张：先 Windows 的完整 Unicode（格式 12），再 Windows 的 BMP（格式 4），再 Unicode 平台的，最后符号的
    pub fn parse(cmap: &[u8]) -> Cmap {
        let count = usize::from(u16_at(cmap, 2).unwrap_or(0));
        let mut found: Vec<(u16, u16, usize)> = Vec::new();
        for i in 0..count {
            let at = 4 + i * 8;
            let (Some(platform), Some(encoding), Some(offset)) =
                (u16_at(cmap, at), u16_at(cmap, at + 2), u32_at(cmap, at + 4))
            else {
                break;
            };
            found.push((platform, encoding, offset as usize));
        }
        let rank = |&(platform, encoding, _): &(u16, u16, usize)| match (platform, encoding) {
            (3, 10) => 0,
            (0, 4 | 6) => 1,
            (3, 1) => 2,
            (0, _) => 3,
            (3, 0) => 4,
            _ => 9,
        };
        found.sort_by_key(rank);
        for entry in found.iter().filter(|e| rank(e) < 9) {
            let table = &cmap[entry.2.min(cmap.len())..];
            let parsed = match u16_at(table, 0) {
                Some(4) => Cmap::format4(table),
                Some(12) => Cmap::format12(table),
                _ => None,
            };
            if let Some(mut parsed) = parsed {
                parsed.symbol = entry.0 == 3 && entry.1 == 0;
                return parsed;
            }
        }
        Cmap::default()
    }

    /// Mac 的 Symbol 字体：没有 Windows 的符号表，那套编号在 Mac 平台的表里（平台 1 编码 0，格式 0，一个字节一个字形）。
    /// 照真 Windows 摆到 0xF000 往后，字母也认（`Window/marlett_symbol_private_use`：'6' 和 0xF036 是同一个字形）
    pub fn of_symbol(cmap: &[u8]) -> Option<Cmap> {
        let count = usize::from(u16_at(cmap, 2)?);
        let mac =
            (0..count).map(|i| 4 + i * 8).find(|&at| u16_at(cmap, at) == Some(1) && u16_at(cmap, at + 2) == Some(0));
        let table = cmap.get(u32_at(cmap, mac? + 4)? as usize..)?;
        let glyphs = table.get(6..6 + 256).filter(|_| u16_at(table, 0) == Some(0))?;
        let known = (0x20u32..0x100).map(|c| (0xF000 + c, u32::from(glyphs[c as usize])));
        let groups = known.filter(|&(_, glyph)| glyph != 0).map(|(c, glyph)| (c, c, glyph)).collect();
        Some(Cmap { groups, symbol: true, ..Cmap::default() })
    }

    fn format4(t: &[u8]) -> Option<Cmap> {
        // OpenType cmap 格式 4：length 包括表头，segCountX2 是每排 WORD 占的字节数。
        let t = t.get(..usize::from(u16_at(t, 2)?))?;
        let twice = usize::from(u16_at(t, 6)?);
        if twice == 0 || twice % 2 != 0 {
            return None;
        }
        let count = twice / 2;
        let ends = 14;
        let starts = ends + twice + 2;
        let deltas = starts + twice;
        let ranges = deltas + twice;
        let array = t.get(ranges + twice..)?;
        let mut segments = Vec::with_capacity(count);
        for i in 0..count {
            segments.push((
                u16_at(t, ends + i * 2)?,
                u16_at(t, starts + i * 2)?,
                i16_at(t, deltas + i * 2)?,
                u16_at(t, ranges + i * 2)?,
            ));
        }
        let glyph_ids = array.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c)).collect();
        Some(Cmap { segments, glyph_ids, ..Cmap::default() })
    }

    fn format12(t: &[u8]) -> Option<Cmap> {
        // OpenType cmap 格式 12：只在 length 以内读完整的 nGroups 组。残表交回 parse 继续选。
        let t = t.get(..u32_at(t, 4)? as usize)?;
        let count = u32_at(t, 12)? as usize;
        let records = t.get(16..)?.as_chunks::<12>().0;
        let groups = records
            .get(..count)?
            .iter()
            .map(|g| Some((u32_at(g, 0)?, u32_at(g, 4)?, u32_at(g, 8)?)))
            .collect::<Option<_>>()?;
        Some(Cmap { groups, ..Cmap::default() })
    }

    /// 字 `c` 的字形号；没有答 0（.notdef）
    pub fn glyph(&self, c: u32) -> u16 {
        let found = self.lookup(c);
        if found == 0 && self.symbol && c < 0x100 {
            return self.lookup(0xF000 + c);
        }
        found
    }

    fn lookup(&self, c: u32) -> u16 {
        if !self.groups.is_empty() {
            let i = self.groups.partition_point(|g| g.1 < c);
            return match self.groups.get(i) {
                Some(&(start, _, first)) if start <= c => Self::group_glyph(first, c - start),
                _ => 0,
            };
        }
        let Ok(c) = u16::try_from(c) else { return 0 };
        let i = self.segments.partition_point(|s| s.0 < c);
        let Some(&(_, start, delta, range)) = self.segments.get(i) else { return 0 };
        if start > c {
            return 0;
        }
        self.segment_glyph(i, start, delta, range, c)
    }

    // OpenType cmap 格式 12：起始号加上组内偏移，坏表不能绕回另一个字形。
    fn group_glyph(first: u32, offset: u32) -> u16 {
        first.checked_add(offset).and_then(|g| u16::try_from(g).ok()).unwrap_or(0)
    }

    fn segment_glyph(&self, i: usize, start: u16, delta: i16, range: u16, c: u16) -> u16 {
        if range == 0 {
            return c.wrapping_add(delta as u16);
        }
        // OpenType cmap 格式 4：idRangeOffset 从自己这一格往后数字节，必须落在 WORD 边界。
        if !range.is_multiple_of(2) {
            return 0;
        }
        let at = i + usize::from(range / 2) + usize::from(c - start);
        match at.checked_sub(self.segments.len()).and_then(|j| self.glyph_ids.get(j)) {
            Some(&0) | None => 0,
            Some(&g) => g.wrapping_add(delta as u16),
        }
    }
}

/// 算度量要的那几张表里的数
#[derive(Debug, Clone, Default)]
pub struct Face {
    /// 英文的家族名
    pub family: String,
    /// 每 em 多少单位
    pub units: i32,
    pub win_ascent: i32,
    pub win_descent: i32,
    /// hhea 的上、下（下是负的）、行距
    pub ascender: i32,
    pub descender: i32,
    pub line_gap: i32,
    pub average: i32,
    /// hhea 的最小左边空、最小右边空（多是负的：字出了自己的格子最多多少）
    pub least_room: (i32, i32),
    pub x_min: i32,
    pub x_max: i32,
    /// `head` 里整个字体的框的上、下（下是负的）：斜着的字照它算字高（[`crate::turned`]）
    pub y_min: i32,
    pub y_max: i32,
    pub weight: i32,
    pub italic: bool,
    pub first: u16,
    pub last: u16,
    pub default_char: u16,
    pub break_char: u16,
    /// PANOSE 的家族、衬线、比例
    pub panose: [u8; 3],
    /// 图形字体（ulCodePageRange1 的符号那一位）：Marlett、Wingdings、Symbol
    pub symbol: bool,
    /// post 表说是等宽的
    pub fixed: bool,
    /// 有 glyf 表（TrueType 轮廓）
    pub truetype: bool,
    /// post 的下划线位置（基线往上是正的）、粗细；OS/2 的删除线粗细、位置
    pub underline: (i32, i32),
    pub strikeout: (i32, i32),
    /// VDMX：字号、上、下（下是负的），照字号排
    vdmx: Vec<(u16, i16, i16)>,
    /// hdmx：每个字号一条，从 `hdmx_data` 第几个字节起
    hdmx: Vec<(u8, usize)>,
    hdmx_data: Vec<u8>,
    /// LTSH：每个字形从多大的字号起字宽就是照比例放大的
    linear: Vec<u8>,
    advances: Vec<u16>,
    /// `head` 的标志说字形的程序会改字宽（位 4）
    moves_advance: bool,
    /// 顶替别的字体的（[`Self::standing_for`]）
    stand: Option<Stand>,
    pub glyphs: u16,
    pub cmap: Cmap,
}

/// 顶替别的字体：照那个字体的度量（[`crate::standin`]）
#[derive(Debug, Clone, Default)]
struct Stand {
    /// 每个字形自己有多宽
    natural: Vec<u16>,
    /// 被顶替的字体明确没有的码点
    missing: Vec<u32>,
    /// 真机有字宽，主替身没有字形或和另一个宽度不同的字共用字形
    need: Vec<u32>,
    widest: i32,
    pitch_and_family: Option<u8>,
    /// 字号、字形号、多宽：和照比例的不一样的，从小到大排
    odd: Vec<(u16, u16, u16)>,
}

/// 文档「TEXTMETRICW」里一个字体在某个字号下的样子
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sized {
    pub ppem: i32,
    /// 程序给的 lfWidth（0 是不拉）：横着每 em 是 `width` × 每 em 单位 / xAvgCharWidth 像素
    pub width: i32,
    pub ascent: i32,
    pub descent: i32,
    pub external: i32,
    pub average: i32,
    pub widest: i32,
    pub weight: i32,
    /// 字体文件不粗、要粗的：加粗一点
    pub bold: bool,
    pub italic: bool,
    /// 字体文件不斜、要斜的：画的时候斜过去
    pub slant: bool,
    pub underline: bool,
    pub strike_out: bool,
    pub pitch_and_family: u8,
    pub char_set: u8,
    pub first: u16,
    pub last: u16,
    pub default_char: u16,
    pub break_char: u16,
}

impl Sized {
    pub fn height(&self) -> i32 {
        self.ascent + self.descent
    }
}

/// `v` 个单位在每 em `units` 单位、`ppem` 像素时多少像素，四舍五入
fn scale(v: i32, ppem: i32, units: i32) -> i32 {
    if units <= 0 {
        return 0;
    }
    (f64::from(v) * f64::from(ppem) / f64::from(units) + 0.5).floor() as i32
}

/// 真 Windows（Server 2025）的 GetCharWidthInfo 答 0 的字体，不管 hhea 里写了多少：家族、是不是只有粗的那份。为什么不知道，
/// 别的 98 个字体都照 hhea 答（考题 edit/margin.c）
const NO_LEAST_ROOM: [(&str, bool); 2] = [("Microsoft Sans Serif", false), ("Tahoma", true)];

/// 字号最大多少：量字、取轮廓的会给到每 em 单位数那么大（再大的只为不溢出）
const MAX_PPEM: i32 = 16384;

impl Face {
    /// 从表读：`table(标签)` 给整张表。少了 head、hhea、maxp、hmtx 答 None
    pub fn parse(family: String, table: &mut dyn FnMut(&[u8; 4]) -> Option<Vec<u8>>) -> Option<Face> {
        let head = table(b"head")?;
        let hhea = table(b"hhea")?;
        let maxp = table(b"maxp")?;
        let os2 = table(b"OS/2");
        let post = table(b"post");
        let units = i32::from(u16_at(&head, 18)?);
        if units == 0 {
            return None;
        }
        let glyphs = u16_at(&maxp, 4)?;
        let metrics_count = usize::from(u16_at(&hhea, 34)?);
        let hmtx = table(b"hmtx")?;
        let mut advances: Vec<u16> = (0..metrics_count).map_while(|i| u16_at(&hmtx, i * 4)).collect();
        let last = advances.last().copied().unwrap_or(0);
        advances.resize(usize::from(glyphs).max(advances.len()), last);
        let (ascender, descender, line_gap) =
            (i32::from(i16_at(&hhea, 4)?), i32::from(i16_at(&hhea, 6)?), i32::from(i16_at(&hhea, 8)?));
        let o = |at: usize| os2.as_deref().and_then(|b| u16_at(b, at));
        let os_version = o(0).unwrap_or(0);
        let mut face = Face {
            family,
            units,
            win_ascent: o(74).map(i32::from).unwrap_or(ascender),
            win_descent: o(76).map(i32::from).unwrap_or(-descender),
            ascender,
            descender,
            line_gap,
            least_room: (i32::from(i16_at(&hhea, 12)?), i32::from(i16_at(&hhea, 14)?)),
            average: o(2).map(|v| i32::from(v as i16)).unwrap_or(units / 2),
            x_min: i32::from(i16_at(&head, 36)?),
            x_max: i32::from(i16_at(&head, 40)?),
            y_min: i32::from(i16_at(&head, 38)?),
            y_max: i32::from(i16_at(&head, 42)?),
            weight: match o(4).map(i32::from) {
                Some(w @ 1..=9) => w * 100,
                Some(w @ 1..) => w,
                _ => FW_NORMAL,
            },
            italic: o(62).map(|s| s & 1 != 0).unwrap_or(false) || u16_at(&head, 44).unwrap_or(0) & 2 != 0,
            first: o(64).unwrap_or(32),
            last: o(66).unwrap_or(0xFFFF),
            default_char: if os_version >= 2 { o(90).unwrap_or(0) } else { 0 },
            break_char: if os_version >= 2 { o(92).unwrap_or(32) } else { 32 },
            panose: os2.as_deref().and_then(|b| b.get(32..36)).map(|p| [p[0], p[1], p[3]]).unwrap_or_default(),
            symbol: os_version >= 1
                && os2.as_deref().and_then(|b| u32_at(b, 78)).is_some_and(|pages| pages & CSB_SYMBOL != 0),
            fixed: post.as_deref().and_then(|p| u32_at(p, 12)).unwrap_or(0) != 0,
            truetype: table(b"glyf").is_some(),
            underline: post
                .as_deref()
                .and_then(|p| Some((i32::from(i16_at(p, 8)?), i32::from(i16_at(p, 10)?))))
                .unwrap_or((-units / 10, units / 20)),
            strikeout: (
                o(26).map(i32::from).unwrap_or(units / 20),
                o(28).map(|v| i32::from(v as i16)).unwrap_or(units / 4),
            ),
            advances,
            moves_advance: u16_at(&head, 16)? & 1 << 4 != 0,
            glyphs,
            ..Face::default()
        };
        if let Some(v) = table(b"VDMX") {
            face.vdmx = vdmx(&v);
        }
        // 文档「LTSH」：版本、几个字形，后面一个字形一个字节；个数和 maxp 对不上的不用
        if let Some(mut t) =
            table(b"LTSH").filter(|t| u16_at(t, 2) == Some(glyphs) && t.len() >= 4 + usize::from(glyphs))
        {
            t.drain(..4);
            face.linear = t;
        }
        if let Some(h) = table(b"hdmx") {
            let records = usize::from(u16_at(&h, 2).unwrap_or(0));
            let size = u32_at(&h, 4).unwrap_or(0) as usize;
            if size >= 2 + usize::from(glyphs) {
                face.hdmx = (0..records).filter_map(|i| Some((*h.get(8 + i * size)?, 8 + i * size + 2))).collect();
                face.hdmx.retain(|&(_, at)| at + usize::from(glyphs) <= h.len());
                face.hdmx_data = h;
            }
        }
        if let Some(c) = table(b"cmap") {
            face.cmap = Cmap::parse(&c);
        }
        Some(face)
    }

    /// 顶着 Windows 的那个字体用时的样子：行高、平均宽、每个字多宽照 `m`，字形还是自己的，照新的宽拉窄或者居中
    /// （[`Self::placed`]）。字体文件自己的 VDMX、hdmx、LTSH 说的是它自己，不用；单位换成 `m` 的
    pub fn standing_for(&self, m: &Measures) -> Face {
        let to = |v: i32| scale(v, standin::EM, self.units);
        let mut face = self.clone();
        (face.win_ascent, face.win_descent) = m.win;
        face.vdmx.clone_from(&m.heights);
        let mut stand = Stand { widest: m.widest, ..Stand::default() };
        stand.missing.clone_from(&m.missing);
        if m.same {
            // glyphs/standin 的 Tahoma 常规、粗体 M 行和 W 行。旧版末字不同，也少了一些标点。
            face.last = m.characters[1];
            stand.need = m.characters_wide().filter_map(|(c, _)| (self.glyph(c) == 0).then_some(c)).collect();
            face.stand = Some(stand);
            return face;
        }
        face.units = standin::EM;
        (face.ascender, face.descender, face.line_gap) = m.lines;
        face.average = m.average;
        face.least_room = (to(self.least_room.0), to(self.least_room.1));
        (face.x_min, face.x_max) = (to(self.x_min), to(self.x_max));
        (face.y_min, face.y_max) = (to(self.y_min), to(self.y_max));
        face.underline = (to(self.underline.0), to(self.underline.1));
        face.strikeout = (to(self.strikeout.0), to(self.strikeout.1));
        [face.first, face.last, face.default_char, face.break_char] = m.characters;
        (face.hdmx, face.hdmx_data, face.linear, face.moves_advance) = Default::default();
        stand.pitch_and_family = Some(m.pitch_and_family);
        stand.natural = self.advances.iter().map(|&w| to(w.into()) as u16).collect();
        face.advances.clone_from(&stand.natural);
        if m.other != 0 {
            face.advances.iter_mut().filter(|w| **w != 0).for_each(|w| *w = m.other);
        }
        // glyphs/standin 的 W 2010 行。两个字共用一个字形，先照前一个的宽；
        // 后一个宽不同的和缺字一起找单独的轮廓，找不到仍能画原字。
        let mut given = HashSet::new();
        for (c, wide) in m.characters_wide() {
            let glyph = face.glyph(c);
            if let Some(w) = face.advances.get_mut(usize::from(glyph)).filter(|_| glyph != 0 && given.insert(glyph)) {
                *w = wide;
            } else if glyph == 0 || face.units_wide(glyph) != wide {
                stand.need.push(c);
            }
        }
        let odd = m.odd.iter().map(|(&(ppem, c), &w)| (ppem, face.glyph(c), w));
        stand.odd = odd.filter(|odd| odd.1 != 0).collect();
        stand.odd.sort_unstable();
        face.stand = Some(stand);
        face
    }

    /// 顶着别的字体用的，字宽照那个字体
    pub fn stands(&self) -> bool {
        self.stand.as_ref().is_some_and(|stand| !stand.natural.is_empty())
    }

    /// 要从本机别的字体补的码点，顺序同度量表。
    pub fn needed_glyphs(&self) -> &[u32] {
        self.stand.as_ref().map_or(&[], |s| &s.need)
    }

    /// 顶替别的字体时，字形 `glyph` 横着拉多少、再往右挪多少（字体单位）：自己比给的格子宽的拉窄，窄的在格子里居中。
    /// 不是顶替的、照原样的答 None
    pub fn placed(&self, glyph: u16) -> Option<(f64, f64)> {
        let own = f64::from(*self.stand.as_ref()?.natural.get(usize::from(glyph))?);
        let given = f64::from(self.units_wide(glyph));
        match own - given {
            0.0 => None,
            more if more > 0.0 => Some((given / own, 0.0)),
            less => Some((1.0, -less / 2.0)),
        }
    }

    /// 所有的字里左边、右边空得最少的各多少像素（负的是出了格子），gdi32 的 GetCharWidthInfo 答的（没有文档；编辑框照它定
    /// 默认的边距，文档「EM_SETMARGINS」的 EC_USEFONTINFO）。照真 Windows（考题 edit/margin.c，174 种字体、字号里 167 种照这个
    /// 算一个不差）：hhea 写的两个数照字号缩放、四舍五入；要斜着画的，左边再出去下沉那么高斜过去的、右边再出去上升那么高的。
    /// 剩下的 7 种是 [`NO_LEAST_ROOM`] 那两个字体。点阵字体答 0
    pub fn least_room(&self, sized: &Sized) -> (i32, i32) {
        if sized.pitch_and_family & (TMPF_VECTOR | TMPF_TRUETYPE) == 0 {
            return (0, 0);
        }
        let bold = self.weight >= FW_SEMIBOLD;
        let none = NO_LEAST_ROOM.iter().any(|&(name, only_bold)| self.family == name && (bold || !only_bold));
        let (left, right) = if none { (0, 0) } else { self.least_room };
        let em = match sized.width {
            0 => f64::from(sized.ppem) / f64::from(self.units),
            w => f64::from(w) / f64::from(self.average.max(1)),
        };
        let lean = if sized.slant { outline::SLANT * f64::from(sized.ppem) / f64::from(self.units) } else { 0.0 };
        let near = |room: i32, tall: i32| (f64::from(room) * em - f64::from(tall) * lean + 0.5).floor() as i32;
        (near(left, self.win_descent), near(right, self.win_ascent))
    }

    /// 字高（文档「LOGFONTW」的 lfHeight）对应每 em 多少像素
    pub fn ppem_for(&self, height: i32) -> i32 {
        let height = if height == 0 { -16 } else { height };
        if height < 0 {
            return height.saturating_neg().min(MAX_PPEM);
        }
        let mut under = None;
        for &(ppem, y_max, y_min) in &self.vdmx {
            let cell = i32::from(y_max) - i32::from(y_min);
            if cell == height {
                return i32::from(ppem);
            }
            if cell > height {
                if let Some(p) = under {
                    return p;
                }
                break;
            }
            under = Some(i32::from(ppem));
        }
        let total = self.win_ascent + self.win_descent;
        if total <= 0 {
            return height.min(MAX_PPEM);
        }
        scale(height, self.units, total).clamp(1, MAX_PPEM)
    }

    /// 同 [`Self::ppem_for`]，转过来的字用：不看 VDMX（那是微调过的多高），给正的字高时每 em 的像素也不取整
    /// （`Window/tn_metrics_*` 的 h24、h50：Arial 高 50 是 44.755，宽 243.7 答 244，取整成 45 就是 245 了）
    pub fn linear_ppem_for(&self, height: i32) -> f64 {
        let total = self.win_ascent + self.win_descent;
        let most = f64::from(MAX_PPEM);
        match height {
            0 => 16.0,
            1.. if total > 0 => (f64::from(height) * f64::from(self.units) / f64::from(total)).clamp(1.0, most),
            _ => f64::from(height).abs().min(most),
        }
    }

    /// 照程序要的字体（字高、粗细、斜体、下划线、删除线、字符集）算度量
    pub fn size(&self, lf: &LogFont) -> Sized {
        let ppem = self.ppem_for(lf.height);
        let s = |v: i32| scale(v, ppem, self.units);
        let total = self.win_ascent + self.win_descent;
        let (ascent, descent) = match self.vdmx.iter().find(|v| i32::from(v.0) == ppem) {
            Some(&(_, y_max, y_min)) => (i32::from(y_max), -i32::from(y_min)),
            // 字高给正的、VDMX 里没有这个字号（没有表，或者比表里最小的还矮）：整格就是要的高，
            // 上面照 usWinAscent 占的比例四舍五入，下面是剩下的（Window/text_sizes_arialblack、_comic）
            None if lf.height > 0 && total > 0 => {
                let up = scale(lf.height, self.win_ascent, total);
                (up, lf.height - up)
            }
            None => (s(self.win_ascent), s(self.win_descent)),
        };
        let bold = lf.weight >= FW_SEMIBOLD && self.weight < FW_SEMIBOLD;
        let extra = i32::from(bold);
        let gap = self.line_gap - ((self.win_ascent + self.win_descent) - (self.ascender - self.descender));
        let family = match self.panose {
            [2, _, 9] => FF_MODERN,
            [2, 11..=13, _] => FF_SWISS,
            [2, _, _] => FF_ROMAN,
            [3, _, _] => FF_SCRIPT,
            [4, _, _] => FF_DECORATIVE,
            // 图形字体照衬线那一格：Wingdings 没填，答 0；Webdings、Symbol 填了有衬线的（真 Windows 的 `Window/marlett_*_listed`）
            [5, 0 | 1, _] => 0,
            [5, _, _] => FF_ROMAN,
            _ if self.fixed => FF_MODERN,
            _ => 0,
        };
        // lfWidth 给了的：横着照它拉（平均宽正好是它）。给的就是不拉时的平均宽，等于没给：字宽照样用微调过的那份
        // （真 Windows：twenty/synbold.cpp 的 width 段，Arial 十一像素高给 5，十个字还是 54，不是拉出来的 56）
        let width = lf.width.saturating_abs();
        let width = if self.average > 0 && width != s(self.average) { width } else { 0 };
        let across = |v: i32| scale(v, width, self.average);
        let widest = self.stand.as_ref().map_or(self.x_max - self.x_min, |stand| stand.widest);
        let pitch_and_family = self.stand.as_ref().and_then(|stand| stand.pitch_and_family);
        Sized {
            ppem,
            width,
            ascent,
            descent,
            external: s(gap).max(0),
            average: if width > 0 { width } else { s(self.average) } + extra,
            widest: if width > 0 { across(widest) } else { s(widest) } + extra,
            weight: if bold { FW_BOLD } else { self.weight },
            bold,
            italic: lf.italic != 0,
            slant: lf.italic != 0 && !self.italic,
            underline: lf.underline != 0,
            strike_out: lf.strike_out != 0,
            pitch_and_family: pitch_and_family.unwrap_or(
                family
                    | if self.fixed { 0 } else { TMPF_FIXED_PITCH }
                    | TMPF_VECTOR
                    | if self.truetype { TMPF_TRUETYPE } else { 0 },
            ),
            char_set: match lf.char_set {
                // 图形字体要哪个字符集都是它（`Window/marlett_*_cs*`）
                _ if self.symbol => SYMBOL_CHARSET,
                DEFAULT_CHARSET | MAC_CHARSET => ANSI_CHARSET,
                asked => asked,
            },
            first: self.first,
            last: self.last,
            default_char: if self.default_char != 0 { self.default_char } else { 0x1f },
            break_char: if self.break_char != 0 { self.break_char } else { 0x20 },
        }
    }

    /// OpenType maxp 的 numGlyphs 是个数。给替身的字形接着编号前，先在各自字体里检查，缺字答 0。
    pub fn glyph(&self, c: u32) -> u16 {
        self.checked_glyph(self.cmap.glyph(c))
    }

    /// 真 Windows 的 glyphs/standin 用 GetGlyphIndicesW 问选中的字体有没有这个字。
    /// 没有的字仍可以借本机字形来画，不能据此说原字体有。
    pub fn listed_glyph(&self, c: u32) -> u16 {
        self.listed_index(c, self.cmap.glyph(c))
    }

    fn listed_index(&self, c: u32, glyph: u16) -> u16 {
        if self.stand.as_ref().is_some_and(|s| s.missing.binary_search(&c).is_ok()) {
            return 0;
        }
        self.checked_glyph(glyph)
    }

    fn checked_glyph(&self, glyph: u16) -> u16 {
        if glyph < self.glyphs {
            glyph
        } else {
            0
        }
    }

    /// OpenType cmap 格式 4、12 的段按码点排好，列 GLYPHSET 时只走有段的地方。
    /// 符号表有低位别名，乱序、重叠的表也仍按逐字查询的结果列。
    pub fn glyph_set(&self) -> Vec<u8> {
        let map = &self.cmap;
        let slow = || glyph_set(|c| self.listed_glyph(c));
        if map.symbol {
            return slow();
        }
        if !map.groups.is_empty() {
            let groups = &map.groups;
            if groups.iter().any(|g| g.0 > g.1) || groups.windows(2).any(|w| w[0].1 >= w[1].0) {
                return slow();
            }
            return mapped_set(groups.iter().flat_map(|&(start, end, first)| {
                (start..=end.min(0xffff)).map(move |c| (c, self.listed_index(c, Cmap::group_glyph(first, c - start))))
            }));
        }
        let segments = &map.segments;
        if segments.iter().any(|s| s.1 > s.0) || segments.windows(2).any(|w| w[0].0 >= w[1].1) {
            return slow();
        }
        mapped_set(segments.iter().enumerate().flat_map(|(i, &(end, start, delta, range))| {
            (start..=end)
                .map(move |c| (u32::from(c), self.listed_index(c.into(), map.segment_glyph(i, start, delta, range, c))))
        }))
    }

    /// `hdmx` 里这个字号的那一条从第几个字节起
    fn recorded(&self, sized: &Sized) -> Option<usize> {
        let ppem = u8::try_from(sized.ppem).ok().filter(|_| sized.width == 0)?;
        self.hdmx.iter().find(|h| h.0 == ppem).map(|h| h.1)
    }

    /// 字宽要不要跑字形的微调程序才知道（[`crate::hint`]）：字体自己说程序会改字宽，`hdmx` 里又没记这个字号的。没说的，程序改了
    /// 真 Windows 也不认，照 `hmtx` 的（自己造的字体，`head` 的标志各写一种问的）。lfWidth 给了的也照 `hmtx`
    pub fn asks_program(&self, sized: &Sized) -> bool {
        self.truetype && self.moves_advance && sized.width == 0 && self.recorded(sized).is_none()
    }

    /// 字形 `glyph` 到了这个字号就照比例放大（LTSH 表），微调过的宽不算：真 Windows 八个自带字体、30 个字号、94 个字，
    /// 照不照它宽不一样的 2300 多个全照它。假的粗体照没加粗的字号查、照没变小的字号放大（Webdings 2048 像素的 g 答 2049）
    pub fn is_linear(&self, sized: &Sized, glyph: u16) -> bool {
        self.linear.get(usize::from(glyph)).is_some_and(|&from| sized.ppem >= i32::from(from))
    }

    /// 字形 `glyph` 的宽，字体单位
    pub fn units_wide(&self, glyph: u16) -> u16 {
        self.advances.get(usize::from(glyph)).or(self.advances.last()).copied().unwrap_or(0)
    }

    /// lfWidth 给了的时候一个字体单位横着多少像素：16.16 的定点（真 Windows：照这个舍入，两个字体、100 种 lfWidth 和字高的
    /// 19200 个字宽一个不差；直接照 lfWidth ÷ 平均宽算有 124 个差 1）
    fn across(&self, sized: &Sized) -> i64 {
        let average = i64::from(self.average.max(1));
        ((i64::from(sized.width) << 17) + average).div_euclid(average * 2)
    }

    /// 要的样子照什么微调、调完再怎么变：`matrix` 是程序给的，`format` 是 GetGlyphOutlineW 的（带着 GGO_UNHINTED）
    pub fn fit(&self, sized: &Sized, matrix: &Matrix, format: u32) -> Fit {
        /// 假的粗体每大这么多像素再加粗一个像素
        const THICKER: f64 = 50.0;
        let units = self.units.max(1);
        let down = ((i64::from(sized.ppem) << 17) + i64::from(units)).div_euclid(i64::from(units) * 2);
        let across = if sized.width > 0 { self.across(sized) } else { down };
        // 一个字体单位多少像素，四个数都落在 16.16 的定点上（真 Windows：转 30 度的轮廓照没落过的算，点差 1/64）
        let grid = |one: i64, by: f64| (one as f64 * by + 0.5).floor();
        let (across, down) =
            ([grid(across, matrix.a), grid(across, matrix.b)], [grid(down, matrix.c), grid(down, matrix.d)]);
        let all = Matrix { a: across[0], b: across[1], c: down[0], d: down[1] };
        let em = (f64::from(units) / 65536.0, f64::from(units) / 65536.0);
        let (_, turn) = all.split(em);
        // 假的斜体是在放大以前斜的：横着拉窄了的，斜得也少
        let slant = if sized.slant { outline::SLANT } else { 0.0 };
        let leaned = Matrix { c: slant, ..Matrix::SAME }.then(&all);
        let ((x, y), rest) = leaned.split(em);
        let whole = |v: f64| (v + 0.5).floor().clamp(1.0, 32767.0) as i32;
        let stretched = x != y;
        let format = format & !outline::GGO_GLYPH_INDEX;
        // GGO_UNHINTED 真 Windows 只在要轮廓的时候管，要点阵、只要框的照样微调
        let plain = matches!(format & !outline::GGO_UNHINTED, outline::GGO_NATIVE | outline::GGO_BEZIER);
        let plain = plain && format & outline::GGO_UNHINTED != 0;
        let look = match format & !outline::GGO_UNHINTED {
            outline::GGO_GRAY2_BITMAP | outline::GGO_GRAY4_BITMAP | outline::GGO_GRAY8_BITMAP => Look::Gray,
            _ => Look::Mono,
        };
        // 假的粗体往右、往上加粗几个像素照字多高（MAT2 斜的顺着斜的量），51 像素起每 50 多 1。变换的四个数各自少那么多个像素，照少过的
        // 微调；斜出去的那个不到 51 像素就不少，所以又加粗又斜的斜得多一点点（真 Windows：一根 15 个 em 高的柱子，16 到 500 像素、
        // 六种变换，点差不到 5/64；MAT2 斜的 51、500 像素，转 60 度的 250 像素差 1 个像素，没弄清）
        let steps = |v: f64| ((v - 1.0) / THICKER).floor().max(0.0);
        let more = if sized.bold { steps(whole(em.1 * all.c.hypot(all.d)).into()) } else { 0.0 };
        // 竖着不到 51 像素的一个也不少，横着放大到 80 像素的也是（真 Windows）
        let fewer = |v: f64| if more > 0.0 { steps(v) } else { 0.0 };
        let least = |v: f64| v - fewer(whole(v).into());
        let less = |v: f64, most: f64| match v.abs() {
            // 大的那个就是字号
            1.0 => v,
            one => (one * most - fewer(one * most)).copysign(v) / least(most),
        };
        let row = |(a, b): (f64, f64), most: f64| (less(a, most), less(b, most));
        let ((a, b), (c, d)) = (row((rest.a, rest.b), x), row((rest.c, rest.d), y));
        let slant = slant * x / y;
        let mut reach = self.reach(sized, matrix.c.abs().max(matrix.d.abs()), (x, y), slant, turn);
        if sized.bold {
            // 太低的点提到字体下线（真 Windows：mast.ttf，十种样子、18 个字号；换个程序问，偶尔
            // 又不提，docs/adr/0284-text.md）。MAT2 斜的不提，转 45 度以内的照它，没问过
            let down = reach.lines.1;
            reach.floor = if turn.d == 0.0 {
                (-down - y / 64.0).floor()
            } else if turn.is_square() {
                -(down + 0.5).floor()
            } else if turn.c.abs() > turn.d.abs() {
                (-f64::from(self.win_descent) * least(y) / f64::from(units)).floor()
            } else {
                f64::MIN
            };
        }
        Fit {
            size: Size { ppem: (whole(least(x)), whole(least(y))), stretched, rotated: !turn.is_square(), look },
            plain,
            rest: Matrix { a, b, c, d },
            tuned_advance: !stretched && turn == Matrix::SAME,
            across: (all.a / 65536.0, all.b / 65536.0),
            bold: if sized.bold { (more as i32 + 1, more as i32) } else { (0, 0) },
            reach,
        }
    }

    /// 字形占的地方（[`Reach`]）；`times` 是程序又竖着放大了多少（[`crate::outline::Matrix::split`]），`em` 是每 em 横着、竖着多少像素
    fn reach(&self, sized: &Sized, times: f64, em: (f64, f64), slant: f64, turn: Matrix) -> Reach {
        let units = f64::from(self.units.max(1));
        let exact = |v: i32| f64::from(v) * f64::from(sized.ppem) / units;
        let (up, down) = (exact(self.win_ascent), exact(self.win_descent));
        // VDMX 另说了的照它
        let same = (up + 0.5).floor() as i32 == sized.ascent && (down + 0.5).floor() as i32 == sized.descent;
        let (up, down) = if same { (up, down) } else { (sized.ascent.into(), sized.descent.into()) };
        let span = |a: i32, b: i32, em: f64| (f64::from(a) * em / units, f64::from(b) * em / units);
        // 左边不比右边小的，真 Windows 整个字体一个字形都不给（GDI_ERROR）；我们照画，不切
        let around =
            (self.x_min < self.x_max).then(|| [span(self.x_min, self.x_max, em.0), span(self.y_min, self.y_max, em.1)]);
        Reach { lines: (up * times, down * times), around, em, slant, turn, floor: f64::MIN }
    }

    /// 字形 `glyph` 在 `sized` 下多宽（像素），不管微调程序（[`Self::asks_program`]）
    pub fn advance(&self, sized: &Sized, glyph: u16) -> i32 {
        let g = usize::from(glyph);
        let units = self.units_wide(glyph);
        if sized.width > 0 {
            let wide = (i64::from(units) * self.across(sized) + (1 << 15)) >> 16;
            return i32::try_from(wide).unwrap_or(i32::MAX - 1) + i32::from(sized.bold);
        }
        let odd = self.stand.as_ref().and_then(|stand| {
            let key = (u16::try_from(sized.ppem).ok()?, glyph);
            // 量字每个字都要问一回，多数字号一个也没有
            let last = stand.odd.last().filter(|last| last.0 >= key.0);
            let at = last.and_then(|_| stand.odd.binary_search_by_key(&key, |odd| (odd.0, odd.1)).ok())?;
            Some(stand.odd[at].2)
        });
        let from_table = self.recorded(sized).and_then(|at| self.hdmx_data.get(at + g)).map(|&w| i32::from(w));
        let from_table = odd.map(i32::from).or(from_table);
        let width = from_table.unwrap_or_else(|| scale(i32::from(units), sized.ppem, self.units));
        width + i32::from(sized.bold)
    }

    /// 字形 `glyph` 每 em `ppem` 像素时多宽，不取整、不看微调的表（[`crate::turned`]）：要假的粗体的多一个像素，lfWidth 给了的横着拉
    pub fn linear_advance(&self, sized: &Sized, glyph: u16, ppem: f64) -> f64 {
        f64::from(self.units_wide(glyph)) * ppem * self.stretch(sized) / f64::from(self.units.max(1))
            + f64::from(u8::from(sized.bold))
    }

    /// 横着拉了多少（画字形时用）：lfWidth 给了的是横着每 em 的像素比竖着的
    pub fn stretch(&self, sized: &Sized) -> f64 {
        if sized.width > 0 && self.average > 0 && sized.ppem > 0 {
            f64::from(sized.width) * f64::from(self.units) / (f64::from(self.average) * f64::from(sized.ppem))
        } else {
            1.0
        }
    }

    /// 下划线：基线往下第几行起、几行粗；删除线：基线往上第几行、几行粗
    pub fn lines(&self, sized: &Sized) -> ((i32, i32), (i32, i32)) {
        let s = |v: i32| scale(v, sized.ppem, self.units);
        ((-s(self.underline.0), s(self.underline.1).max(1)), (s(self.strikeout.1), s(self.strikeout.0).max(1)))
    }
}

/// VDMX 表里 1:1 那一组的每条：字号、上、下
fn vdmx(t: &[u8]) -> Vec<(u16, i16, i16)> {
    let ratios = usize::from(u16_at(t, 4).unwrap_or(0));
    let mut out = Vec::new();
    for i in 0..ratios {
        let Some(r) = t.get(6 + i * 4..10 + i * 4) else { break };
        let (x, y_start, y_end) = (r[1], r[2], r[3]);
        // 0:0:0 是哪种比例都行；不然 1:1 要落在 yStart/x 到 yEnd/x 之间
        if !((x == 0 && y_start == 0 && y_end == 0) || (y_start <= x && x <= y_end && x != 0)) {
            continue;
        }
        let Some(group) = u16_at(t, 6 + ratios * 4 + i * 2).map(usize::from) else { break };
        let count = usize::from(u16_at(t, group).unwrap_or(0));
        for j in 0..count {
            let at = group + 4 + j * 6;
            if let (Some(ppem), Some(y_max), Some(y_min)) = (u16_at(t, at), i16_at(t, at + 2), i16_at(t, at + 4)) {
                out.push((ppem, y_max, y_min));
            }
        }
        break;
    }
    out.sort_by_key(|v| v.0);
    out
}

/// TEXTMETRICW 的字节：`sized` 加上内部行距（字高减字号）、横竖分辨率和 DC 一样（文档「TEXTMETRICW」）
pub fn text_metrics(sized: &Sized) -> [u8; TEXTMETRIC_SIZE] {
    let mut b = [0u8; TEXTMETRIC_SIZE];
    let longs = [
        sized.height(),
        sized.ascent,
        sized.descent,
        sized.height() - sized.ppem,
        sized.external,
        sized.average,
        sized.widest,
        sized.weight,
        0,
        crate::metrics::process_dpi() as i32,
        crate::metrics::process_dpi() as i32,
    ];
    for (i, v) in longs.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (i, v) in [sized.first, sized.last, sized.default_char, sized.break_char].iter().enumerate() {
        b[44 + i * 2..46 + i * 2].copy_from_slice(&v.to_le_bytes());
    }
    let flag = |on: bool| if on { 0xff } else { 0 };
    b[52..57].copy_from_slice(&[
        flag(sized.italic),
        flag(sized.underline),
        flag(sized.strike_out),
        sized.pitch_and_family,
        sized.char_set,
    ]);
    b
}

/// 文档「SetTextAlign」：宽 `width` 的一串字，参考点在 (`x`, `y`)，答字格的左上角
pub fn place(align: u32, (x, y): (i32, i32), width: i32, ascent: i32, height: i32) -> (i32, i32) {
    let left = match align & TA_CENTER {
        // 单数宽的往左多半个（Window/text_extra 的 center_odd）
        TA_CENTER => width - width / 2,
        TA_RIGHT => width,
        _ => 0,
    };
    let up = match align & TA_BASELINE {
        TA_BASELINE => ascent,
        TA_BOTTOM => height,
        _ => 0,
    };
    less((x, y), (left, up))
}

/// TA_UPDATECP 画完以后的当前位置：靠左的往右挪一串字宽，靠右的往左挪，居中的不动
pub fn advance_position(align: u32, (x, y): (i32, i32), width: i32) -> (i32, i32) {
    match align & TA_CENTER {
        TA_CENTER => (x, y),
        TA_RIGHT => less((x, y), (width, 0)),
        _ => plus((x, y), (width, 0)),
    }
}

/// 两端对齐（文档「SetTextJustification」）：多出来的 `extra` 分给 `count` 个空格，第 k 个空格以前一共多出 k · extra / count
/// 四舍五入；一串里的空格比 `count` 多的接着照这么多，空格再窄也不窄过 0（真 Windows 的 `Window/sc_justify`）
pub fn justify(units: &[u16], widths: &mut [i32], extra: i32, count: i32) {
    if count == 0 {
        return;
    }
    let to = |k: i64| {
        let v = f64::from(extra) * k as f64 / f64::from(count);
        v.round() as i64
    };
    let spaces = units.iter().zip(widths).filter(|(unit, _)| **unit == u16::from(b' '));
    for (k, (_, width)) in (0i64..).zip(spaces) {
        let more = to(k + 1) - to(k);
        *width = (i64::from(*width) + more).clamp(0, i64::from(i32::MAX)) as i32;
    }
}

/// 文档「GetTextExtentExPointW」：每个字到哪（累加），放得下 `max` 的有几个
pub fn extents(widths: &[i32], max: i32) -> (Vec<i32>, usize) {
    let mut total = 0i32;
    let out: Vec<i32> = widths
        .iter()
        .map(|&w| {
            total = total.saturating_add(w);
            total
        })
        .collect();
    let fit = out.iter().take_while(|&&t| t <= max).count();
    (out, fit)
}

/// OUTLINETEXTMETRICW 在 64 位程序里多大（不算后面的字）：TEXTMETRICW 60 个字节以后接着排，最后四个是指针（这里放的是
/// 从结构开头数的字节数），按 8 个字节对齐
pub const OUTLINE_METRICS_SIZE: usize = 232;

/// name 表里第 `id` 项：先要英语的 Windows 平台的，再要 Windows 平台别的语言的，再要别的平台的。
/// GetOutlineTextMetrics 每问一次要四项，编辑器、Uniscribe 一句话问好几回，只解挑中的那一条
pub fn name_string(name: &[u8], id: u16) -> Option<String> {
    let all = || names(name).filter(|n| n.id == id);
    let windows = || all().filter(|n| n.platform == 3);
    windows().find(|n| n.language == 0x409).or_else(|| windows().next()).or_else(|| all().next()).map(|n| n.text())
}

/// 算轮廓字体度量要的几张表（没有的给 None）和四个名字：家族、字体、样式、全名
pub struct OutlineSource<'a> {
    /// 顶替字体的行度量，单位可以和文件里的不同
    pub stand: Option<&'a Face>,
    pub os2: Option<&'a [u8]>,
    pub head: Option<&'a [u8]>,
    pub hhea: Option<&'a [u8]>,
    pub post: Option<&'a [u8]>,
    pub names: [String; 4],
}

/// 文档「OUTLINETEXTMETRICW」的字节（64 位程序的排法）：TEXTMETRICW 和 GetTextMetricsW 的一样；PANOSE、fsSelection、fsType、
/// 上下、行距、x 高、大写高、下标上标、删除线下划线照 OS/2、hhea、post 表按字号缩放；EM 方格、最小字号、外框照 head 表；
/// 斜体角度是十分之一度；四个名字放在结构后面（UTF-16，带结尾的 0），指针那几格放从开头数的字节数，otmSize 是一共多大
pub fn outline_text_metrics(sized: &Sized, units: i32, src: &OutlineSource) -> Vec<u8> {
    let s = |v: i32| scale(v, sized.ppem, units);
    let i16_of = |t: Option<&[u8]>, at: usize| t.and_then(|t| i16_at(t, at)).map(i32::from).unwrap_or(0);
    let u16_of = |t: Option<&[u8]>, at: usize| t.and_then(|t| u16_at(t, at)).map(u32::from).unwrap_or(0);
    let os2_version = u16_of(src.os2, 0);
    let mut b = vec![0u8; OUTLINE_METRICS_SIZE];
    b[4..4 + TEXTMETRIC_SIZE].copy_from_slice(&text_metrics(sized));
    if let Some(panose) = src.os2.and_then(|t| t.get(32..42)) {
        b[65..75].copy_from_slice(panose);
    }
    let mut put = |at: usize, v: i32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(76, u16_of(src.os2, 62) as i32);
    put(80, u16_of(src.os2, 8) as i32);
    put(84, i16_of(src.hhea, 18));
    put(88, i16_of(src.hhea, 20));
    let angle = src.post.and_then(|t| u32_at(t, 4)).map_or(0, |v| v as i32);
    put(92, ((i64::from(angle) * 10) >> 16) as i32);
    put(96, units);
    put(100, s(i16_of(src.os2, 68)));
    put(104, s(i16_of(src.os2, 70)));
    put(108, s(i16_of(src.os2, 72)));
    put(112, if os2_version >= 2 { s(i16_of(src.os2, 88)) } else { 0 });
    put(116, if os2_version >= 2 { s(i16_of(src.os2, 86)) } else { 0 });
    put(120, s(i16_of(src.head, 36)));
    put(124, s(i16_of(src.head, 42)));
    put(128, s(i16_of(src.head, 40)));
    put(132, s(i16_of(src.head, 38)));
    // 真 Windows 的 glyphs/standin 的 H 行。三项行度量照被顶替的字体缩放，
    // 轮廓、斜度和 EM 方格还是实际字形的，不能连它们的单位一起换。
    let lines = match src.stand {
        Some(face) => [face.ascender, face.descender, face.line_gap].map(|n| scale(n, sized.ppem, face.units)),
        None => [4, 6, 8].map(|at| s(i16_of(src.hhea, at))),
    };
    for (i, value) in lines.into_iter().enumerate() {
        put(136 + i * 4, value);
    }
    put(148, u16_of(src.head, 46) as i32);
    for (i, at) in [10, 12, 14, 16, 18, 20, 22, 24].iter().enumerate() {
        put(152 + i * 4, s(i16_of(src.os2, *at)));
    }
    put(184, s(i16_of(src.os2, 26)).max(1));
    put(188, s(i16_of(src.os2, 28)));
    put(192, s(i16_of(src.post, 10)).max(1));
    put(196, s(i16_of(src.post, 8)));
    for (i, name) in src.names.iter().enumerate() {
        let at = b.len() as u64;
        b[200 + i * 8..208 + i * 8].copy_from_slice(&at.to_le_bytes());
        b.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    let size = b.len() as u32;
    b[0..4].copy_from_slice(&size.to_le_bytes());
    b
}

/// 宽的调用没给一串时要问的那几个：问字形号的（GetCharABCWidthsI、GetCharWidthI，借来的 gdi32 带 INDICES 标志）
/// 第二个数是几个，从 `first` 起连着的号；问字的是从 `first` 到 `last`，倒过来的答 None（真 Windows 的 `Window/glyph_abc_reversed`）
pub fn asked_codes(first: u32, last: u32, indices: bool) -> Option<Vec<u16>> {
    if indices {
        return (last <= 0x1_0000).then(|| (0..last).map(|i| first.wrapping_add(i) as u16).collect());
    }
    if last < first || last - first >= 0x1_0000 {
        return None;
    }
    Some((first..=last).map(|c| c as u16).collect())
}

/// 文档「GetGlyphIndicesW」：没有的字标成 0xFFFF
pub const GGI_MARK_NONEXISTING_GLYPHS: u32 = 1;
/// 文档「GetFontData」等失败时答的
pub const GDI_ERROR: u32 = u32::MAX;
/// NtGdiGetCharABCWidthsW、NtGdiGetCharWidthW 的标志（Wine 的 ntgdi.h，线索）：答整数（不给是浮点）、给的是字形号
pub const ABC_INT: u32 = 0x01;
pub const ABC_INDICES: u32 = 0x02;
pub const WIDTH_INT: u32 = 0x02;
pub const WIDTH_INDICES: u32 = 0x08;

/// 文档「GetFontUnicodeRanges」「GLYPHSET」「WCRANGE」：四个 DWORD 后面每段是起点和长度，
/// 都是 16 位。只收单个 WCHAR 能表示的 Unicode 字符。字形号 0 是 OpenType 的 .notdef。
pub fn glyph_set(glyph: impl Fn(u32) -> u16) -> Vec<u8> {
    mapped_set((0..0xd800).chain(0xe000..0x10000).map(|c| (c, glyph(c))))
}

// 输入按码点递增，限于基本多文种平面。相邻两段可以接成一段，段内也可能有缺字。
fn mapped_set(mapped: impl Iterator<Item = (u32, u16)>) -> Vec<u8> {
    const GS_8BIT_INDICES: u32 = 1;
    let mut out = vec![0; 16];
    let mut flags = GS_8BIT_INDICES;
    let mut total = 0u32;
    let mut append = |start: u32, next: u32| {
        if start < next {
            out.extend_from_slice(&(start as u16).to_le_bytes());
            out.extend_from_slice(&((next - start) as u16).to_le_bytes());
        }
    };
    let (mut start, mut next) = (0, 0);
    for (c, id) in mapped {
        if id == 0 || (0xd800..0xe000).contains(&c) {
            continue;
        }
        if c != next {
            append(start, next);
            start = c;
        }
        next = c + 1;
        total += 1;
        if id > 255 {
            flags = 0;
        }
    }
    append(start, next);
    let bytes = out.len() as u32;
    let header = [bytes, flags, total, (bytes - 16) / 4].map(u32::to_le_bytes);
    out[..16].copy_from_slice(header.as_flattened());
    out
}

/// 文档「FONTSIGNATURE」：OS/2 表的 ulUnicodeRange1～4（第 42 个字节起）、ulCodePageRange1～2（第 78 个字节起，版本 1 起才有）。
/// 没有 OS/2 表的全 0
pub fn font_signature(os2: Option<&[u8]>) -> [u8; 24] {
    let mut out = [0u8; 24];
    let Some(t) = os2 else { return out };
    for i in 0..4 {
        out[i * 4..i * 4 + 4].copy_from_slice(&u32_at(t, 42 + i * 4).unwrap_or(0).to_le_bytes());
    }
    if u16_at(t, 0).unwrap_or(0) >= 1 {
        for i in 0..2 {
            out[16 + i * 4..20 + i * 4].copy_from_slice(&u32_at(t, 78 + i * 4).unwrap_or(0).to_le_bytes());
        }
    }
    out
}

/// 列字体时的一种字符集：LOGFONTW 的 lfCharSet、OS/2 表 ulCodePageRange1 里的哪一位（借来的 gdi32 也照这个号换成「Western」
/// 这样的名字，它的 `resource.h`；OEM 是 32）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Script {
    pub char_set: u8,
    pub bit: u16,
}

const fn script(char_set: u8, bit: u16) -> Script {
    Script { char_set, bit }
}

pub const SYMBOL_CHARSET: u8 = 2;
pub const OEM_CHARSET: u8 = 255;

/// 次序是真 Windows 列的次序（Window/fontlist_arial、fontlist_cjk_MS_Gothic）。韩文 Johab、繁体、泰文没问到，放在同类的旁边
const SCRIPTS: [Script; 15] = [
    script(0, 0),
    script(128, 17),
    script(129, 19),
    script(130, 21),
    script(134, 18),
    script(136, 20),
    script(177, 5),
    script(178, 6),
    script(161, 3),
    script(162, 4),
    script(186, 7),
    script(238, 1),
    script(204, 2),
    script(222, 16),
    script(163, 8),
];

/// ulCodePageRange1 里的「符号」、中日韩那几位
pub const CSB_SYMBOL: u32 = 1 << 31;
pub const CSB_ASIAN: u32 = 0b1_1111 << 17;

/// 一个字体（`code_pages` 是 ulCodePageRange1）照程序要的字符集 `wanted` 列哪几条（文档「EnumFontFamiliesExW」）：
/// DEFAULT_CHARSET 有几种列几条，OEM_CHARSET 明着要才有，别的只列那一种、没有就不列；符号字体只有一条，要 ANSI 也给
/// （Window/fontlist_arial_cs*、fontlist_symbol_*）。一位也没填的字体当西文
pub fn scripts(code_pages: u32, wanted: u8) -> Vec<Script> {
    if code_pages & CSB_SYMBOL != 0 {
        let fits = matches!(wanted, DEFAULT_CHARSET | ANSI_CHARSET | SYMBOL_CHARSET);
        return if fits { vec![script(SYMBOL_CHARSET, 31)] } else { Vec::new() };
    }
    if wanted == OEM_CHARSET {
        return vec![script(OEM_CHARSET, 32)];
    }
    let known = SCRIPTS.iter().fold(0, |bits, s| bits | 1 << s.bit);
    let bits = if code_pages & known == 0 { 1 } else { code_pages };
    SCRIPTS
        .into_iter()
        .filter(|s| bits >> s.bit & 1 == 1 && (wanted == DEFAULT_CHARSET || s.char_set == wanted))
        .collect()
}

/// 列字体给程序的一条里字体的那一半
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    /// 家族名、全名、样式名
    pub family: String,
    pub full: String,
    pub style: String,
    /// 点阵字体（RASTER_FONTTYPE），不然是 TrueType
    pub raster: bool,
    pub sized: Sized,
    pub units: i32,
    /// usWinAscent 加 usWinDescent、xAvgCharWidth（字体单位）
    pub cell: i32,
    pub average: i32,
    pub signature: [u8; 24],
    /// 文件里有数字签名（`DSIG` 表）
    pub signed: bool,
}

/// `NtGdiEnumFonts` 给 gdi32 的一条多大（Wine 的 `include/ntgdi.h` 的 `font_enum_entry`）：类型 4、ENUMLOGFONTEXW 348、
/// NEWTEXTMETRICEXW 100
pub const ENUM_ENTRY_SIZE: usize = 4 + 348 + 100;

impl Listed {
    /// ulCodePageRange1
    pub fn code_pages(&self) -> u32 {
        u32::from_le_bytes([self.signature[16], self.signature[17], self.signature[18], self.signature[19]])
    }

    /// 一条的字节：里头的数是真 Windows 的 Window/fontlist_arial_regular 那几行的写法
    pub fn entry(&self, script: Script) -> Vec<u8> {
        const RASTER_FONTTYPE: u32 = 1;
        const TRUETYPE_FONTTYPE: u32 = 4;
        const NTM_ITALIC: u32 = 0x1;
        const NTM_BOLD: u32 = 0x20;
        const NTM_REGULAR: u32 = 0x40;
        // TrueType 轮廓的、PostScript（CFF）轮廓的 OpenType 分两位（文档「NEWTEXTMETRICW」）
        const NTM_TT_OPENTYPE: u32 = 0x4_0000;
        const NTM_PS_OPENTYPE: u32 = 0x2_0000;
        const NTM_DSIG: u32 = 0x20_0000;
        let sized = Sized { char_set: script.char_set, ..self.sized };
        let pitch = if sized.pitch_and_family & TMPF_FIXED_PITCH != 0 { 2 } else { 1 };
        let lf = LogFont {
            height: sized.height(),
            width: sized.average,
            weight: sized.weight,
            italic: if sized.italic { 0xff } else { 0 },
            char_set: script.char_set,
            // OUT_STROKE_PRECIS（点阵的 OUT_STRING_PRECIS）、CLIP_STROKE_PRECIS、DRAFT_QUALITY
            out_precision: if self.raster { 1 } else { 3 },
            clip_precision: 2,
            quality: 1,
            pitch_and_family: sized.pitch_and_family & 0xf0 | pitch,
            ..LogFont::default()
        }
        .with_face(&self.family);
        let mut out = Vec::with_capacity(ENUM_ENTRY_SIZE);
        out.extend(if self.raster { RASTER_FONTTYPE } else { TRUETYPE_FONTTYPE }.to_le_bytes());
        out.extend(lf.to_bytes());
        for (text, room) in [(&self.full, 64), (&self.style, 32)] {
            let mut units: Vec<u16> = text.encode_utf16().take(room - 1).collect();
            units.resize(room, 0);
            out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        }
        out.extend(script.bit.to_le_bytes());
        out.resize(4 + 348, 0);
        out.extend(text_metrics(&sized));
        if self.raster {
            out.resize(ENUM_ENTRY_SIZE, 0);
            return out;
        }
        let bold = sized.weight >= FW_SEMIBOLD;
        let flags = if sized.italic { NTM_ITALIC } else { 0 }
            | if bold { NTM_BOLD } else { 0 }
            | if !bold && !sized.italic { NTM_REGULAR } else { 0 }
            | match (self.signed, sized.pitch_and_family & TMPF_TRUETYPE != 0) {
                (false, _) => 0,
                (true, true) => NTM_DSIG | NTM_TT_OPENTYPE,
                (true, false) => NTM_DSIG | NTM_PS_OPENTYPE,
            };
        for v in [flags, self.units as u32, self.cell as u32, self.average as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(self.signature);
        out
    }
}

/// GetFontData 从一张表（或整个文件）`data` 第 `offset` 个字节起取 `wanted` 个：`wanted` 是 0（或不给地方）答还剩多少、不拷；
/// 给了答拷了几个（剩的不够就拷剩的）。起点到了末尾就答 GDI_ERROR（真 Windows 的 `Window/glyph_font_data`、`ttcdata.c`）
pub fn font_data(data: &[u8], offset: u32, wanted: u32) -> Result<&[u8], u32> {
    let taken = font_data_part(data.len() as u64, offset, wanted)?;
    Ok(&data[offset as usize..][..taken as usize])
}

/// [`font_data`] 只问大小、不拿内容：一共 `size` 个字节的，从 `offset` 起拷几个
pub fn font_data_part(size: u64, offset: u32, wanted: u32) -> Result<u32, u32> {
    let left = size.checked_sub(offset.into()).filter(|&left| left != 0).ok_or(GDI_ERROR)?;
    // 答的是 32 位的，最大的那个是「不成」
    let left = u32::try_from(left).unwrap_or(GDI_ERROR).min(GDI_ERROR - 1);
    if wanted == 0 {
        Err(left)
    } else {
        Ok(left.min(wanted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OpenType「name — Naming Table」。挑哪一条、认不得的跳过、写坏的长度不越界
    #[test]
    fn one_name_is_picked_without_reading_the_rest() {
        let wide = |t: &str| t.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let table = |rows: &[(u16, u16, u16, u16, Vec<u8>)]| {
            let (mut head, mut text) = (Vec::<u8>::new(), Vec::<u8>::new());
            for n in [0, rows.len() as u16, 6 + 12 * rows.len() as u16] {
                head.extend(n.to_be_bytes());
            }
            for (platform, encoding, language, id, bytes) in rows {
                for n in [*platform, *encoding, *language, *id, bytes.len() as u16, text.len() as u16] {
                    head.extend(n.to_be_bytes());
                }
                text.extend(bytes);
            }
            head.extend(text);
            head
        };
        let rows = [
            (3, 5, 0x409, 1, wide("认不得的编码")),
            (1, 0, 0, 1, b"Mac".to_vec()),
            (1, 0, 0, 2, vec![0x80]),
            (3, 1, 0x804, 1, wide("宋体")),
            (3, 1, 0x409, 1, wide("Sim😀Sun")),
            (0, 3, 0, 4, wide("Full")),
            (3, 10, 0x411, 6, vec![0xd8, 0, 0, 0x41]),
        ];
        let all = table(&rows);
        let named = |id| name_string(&all, id);
        assert_eq!(named(1).as_deref(), Some("Sim😀Sun"));
        assert_eq!((named(2), named(3)), (None, None));
        assert_eq!((named(4).as_deref(), named(6).as_deref()), (Some("Full"), Some("\u{fffd}A")));
        assert_eq!(name_string(&table(&rows[..4]), 1).as_deref(), Some("宋体"));
        assert_eq!(name_string(&table(&rows[..3]), 1).as_deref(), Some("Mac"));
        assert_eq!(naming(&all, None, None).unwrap().families, ["Mac", "宋体", "Sim😀Sun"]);
        for cut in 0..all.len() {
            let _ = (name_string(&all[..cut], 1), naming(&all[..cut], None, None));
        }
    }

    #[test]
    fn justification_spreads_like_windows() {
        // Window/sc_justify：「a b c d」每个字到哪（a 9、空格 4、b 9、c 8、d 9 像素），最后一个是一共多宽
        // （GetTextExtentPoint32；GetTextExtentExPoint 数组的最后一格在 10/3、11/3 时少 1，没跟）
        let units: Vec<u16> = "a b c d".encode_utf16().collect();
        for (extra, count, to) in [
            (9, 3, [9, 16, 25, 32, 40, 47, 56]),
            (10, 3, [9, 16, 25, 33, 41, 48, 57]),
            (11, 3, [9, 17, 26, 33, 41, 49, 58]),
            (10, 0, [9, 13, 22, 26, 34, 38, 47]),
            (-7, 3, [9, 11, 20, 21, 29, 31, 40]),
            (2, 5, [9, 13, 22, 27, 35, 39, 48]),
            (100, 1, [9, 113, 122, 226, 234, 338, 347]),
        ] {
            let mut widths = [9, 4, 9, 4, 8, 4, 9];
            justify(&units, &mut widths, extra, count);
            let mut sum = 0;
            let got = widths.map(|w| {
                sum += w;
                sum
            });
            assert_eq!(got, to, "{extra}/{count}");
        }
        let mut widths = [9, 4, 9, 4, 8, 4, 9];
        justify(&units, &mut widths, 9, -1);
        assert_eq!(widths.iter().sum::<i32>(), 35, "空格最窄是 0");
    }

    // GLYPHSET 统计的是每段的字符数。同一个字形用在几个码点也要各算一个。
    #[test]
    fn glyph_set_keeps_gaps_and_singletons() {
        let small = glyph_set(|c| match c {
            32 => 1,
            65 | 66 => 255,
            _ => 0,
        });
        let want = [24u32, 1, 3, 2, 0x10020, 0x20041].map(u32::to_le_bytes);
        assert_eq!(small, want.as_flattened());
        let all = glyph_set(|c| if c == 0xffff { 256 } else { 1 });
        let want = [24u32, 0, 0xf800, 2, 0xd800_0000, 0x2000_e000].map(u32::to_le_bytes);
        assert_eq!(all, want.as_flattened());
    }

    /// glyphs/standin，Segoe UI 常规的 W 2010 行。2022 有，2023 没有，2027 没问。
    #[test]
    fn reported_coverage_distinguishes_missing_from_unmeasured() {
        let m = standin::measures("Segoe UI", 400, false).unwrap();
        for cmap in [
            Cmap { groups: vec![(0x2022, 0x2027, 1)], ..Cmap::default() },
            Cmap { segments: vec![(0x2027, 0x2022, 1 - 0x2022, 0)], ..Cmap::default() },
        ] {
            let face = Face { cmap, glyphs: 7, ..Face::default() }.standing_for(m);
            assert_eq!(face.listed_glyph(0x2022), 1);
            assert_eq!(face.listed_glyph(0x2023), 0);
            assert_eq!(face.glyph(0x2023), 2);
            assert_eq!(face.listed_glyph(0x2027), 6);
            assert_eq!(face.glyph_set(), glyph_set(|c| face.listed_glyph(c)));
        }
    }

    // OpenType cmap 4 的 glyphIdArray 中间可以有缺字，不能只看段的首尾。
    #[test]
    fn glyph_set_uses_the_mapped_indices() {
        let map = Cmap {
            segments: vec![(0x44, 0x41, 1, 4), (0x45, 0x45, -1, 0)],
            glyph_ids: vec![2, 0, 3, 4],
            ..Cmap::default()
        };
        let set = glyph_set(|c| map.glyph(c));
        let want = [24u32, 1, 4, 2, 0x10041, 0x30043].map(u32::to_le_bytes);
        assert_eq!(set, want.as_flattened());
    }

    #[test]
    fn glyph_set_skips_overflow_and_supplementary_groups() {
        let map = Cmap {
            groups: vec![(1, 9, u32::MAX), (10, 11, 256), (12, 12, 65537), (0x10000, 0x10100, 1)],
            ..Cmap::default()
        };
        let set = glyph_set(|c| map.glyph(c));
        let want = [20u32, 0, 2, 1, 0x2000a].map(u32::to_le_bytes);
        assert_eq!(set, want.as_flattened());
    }

    // 文档 GLYPHSET、WCRANGE。按 GetGlyphIndicesW 的办法逐字查，再把各段展开，
    // 独立核对顺序、空洞、首尾、段数、字符数和 GS_8BIT_INDICES。
    fn check_ranges(cmap: Cmap, glyphs: u16) {
        let face = Face { cmap, glyphs, ..Face::default() };
        let set = face.glyph_set();
        let expected: Vec<_> = (0..=0xffff).filter(|&c| char::from_u32(c).is_some() && face.glyph(c) != 0).collect();
        let small = expected.iter().all(|&c| face.glyph(c) <= 255);
        let mut codes = Vec::new();
        let (pairs, tail) = set[16..].as_chunks::<4>();
        assert!(tail.is_empty());
        for pair in pairs {
            let start = u32::from(u16::from_le_bytes([pair[0], pair[1]]));
            let count = u32::from(u16::from_le_bytes([pair[2], pair[3]]));
            assert!(count > 0 && codes.last().is_none_or(|&c| c + 1 < start));
            codes.extend(start..start + count);
        }
        assert_eq!(codes, expected);
        let header = [set.len() as u32, u32::from(small), expected.len() as u32, (set.len() as u32 - 16) / 4];
        assert_eq!(&set[..16], header.map(u32::to_le_bytes).as_flattened());
        assert_eq!(set, glyph_set(|c| face.glyph(c)));
    }

    #[test]
    fn glyph_set_walks_segments_and_groups() {
        // cmap 4：头一个码点、相邻段、数组里的 0、奇偏移、短数组、回绕到 0 和最后一个码点。
        let segments = vec![(2, 0, 1, 0), (6, 3, 1, 8), (9, 7, 0, 3), (14, 10, 0, 12), (65535, 65532, 3, 0)];
        let glyph_ids = vec![254, 0, 255, 256, 1, 2];
        let map = Cmap { segments, glyph_ids, ..Cmap::default() };
        for limit in [0, 2, 256, 257, u16::MAX] {
            check_ranges(map.clone(), limit);
        }
        // cmap 12：跨过代理区，组内溢出，跨出基本平面，补充平面的长组不能按组长循环。
        let groups = vec![
            (0, 0xd7ff, 1),
            (0xd800, 0xe001, 1),
            (0xe002, 0xe004, u32::MAX),
            (0xfffe, 0x10010, 255),
            (0x10020, u32::MAX, 1),
        ];
        check_ranges(Cmap { groups, ..Cmap::default() }, u16::MAX);
        check_ranges(Cmap::default(), 8);
    }

    #[test]
    fn glyph_set_preserves_aliases_and_lookup_order() {
        let groups = vec![(0xf020, 0xf07e, 1)];
        check_ranges(Cmap { groups, symbol: true, ..Cmap::default() }, 128);
        for groups in [vec![(40, 60, 1), (60, 70, 0)], vec![(80, 90, 1), (40, 70, 2)], vec![(51, 50, 3)]] {
            check_ranges(Cmap { groups, ..Cmap::default() }, 64);
        }
        for segments in [vec![(60, 40, 0, 0), (70, 60, -60, 0)], vec![(90, 80, 0, 0), (70, 40, 0, 0)]] {
            check_ranges(Cmap { segments, ..Cmap::default() }, 128);
        }
    }

    // OpenType cmap 格式 12 的 length 从格式号起算，nGroups 个组每个 12 字节。
    // 第一张表不完整时仍能选第二张，不能借后面的字节拼出一个字形。
    #[test]
    fn cmap12_respects_its_own_length() {
        let mut data = [2u32, 0x3000a, 20, 0x30001, 60, 12 << 16, 40, 0, 2, 65, 65, 2, 0x10000, 0x10001, 7]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>();
        // 格式 4 只有 B 和结束段。
        data.extend(
            [4u16, 32, 0, 4, 4, 1, 0, 66, 65535, 0, 66, 65535, 3u16.wrapping_sub(66), 1, 0, 0]
                .into_iter()
                .flat_map(u16::to_be_bytes),
        );
        let ids = |bytes: &[u8]| {
            let map = Cmap::parse(bytes);
            [65, 66, 0x10000, 0x10001].map(|c| map.glyph(c))
        };
        assert_eq!(ids(&data), [2, 0, 7, 8]);
        for length in (0u32..40).chain([73, u32::MAX]) {
            data[24..28].copy_from_slice(&length.to_be_bytes());
            assert_eq!(ids(&data), [0, 3, 0, 0], "length={length}");
        }
        data[24..28].copy_from_slice(&40u32.to_be_bytes());
        for end in 20..60 {
            assert_eq!(ids(&data[..end]), [0; 4], "截在 {end}");
        }
        for count in [3u32, u32::MAX] {
            data[32..36].copy_from_slice(&count.to_be_bytes());
            assert_eq!(ids(&data), [0, 3, 0, 0]);
        }
    }

    // OpenType cmap 格式 4 的 segCountX2 是段数的两倍，idRangeOffset 按字节指到一个 WORD。
    #[test]
    fn cmap4_does_not_round_down_offsets_or_counts() {
        let words = [4u16, 36, 0, 4, 4, 1, 0, 66, 65535, 0, 65, 65535, 0, 1, 4, 0, 2, 3];
        let ids = |words: [u16; 18]| {
            let bytes = words.map(u16::to_be_bytes);
            let map = Cmap::format4(bytes.as_flattened()).unwrap_or_default();
            [map.glyph(65), map.glyph(66)]
        };
        assert_eq!(ids(words), [2, 3]);
        for (index, value) in [(1, 38), (3, 5), (14, 5)] {
            let mut bad = words;
            bad[index] = value;
            assert_eq!(ids(bad), [0, 0], "第 {index} 个 WORD 改成 {value}");
        }
    }

    // OpenType maxp.numGlyphs 包括 0 号字形。查一个字和列整张表都不能用到它以后的号。
    #[test]
    fn cmap_indices_fit_the_face() {
        let groups = vec![(65, 66, 3), (67, 67, 65535), (68, 68, 2)];
        let segments = vec![(66, 65, -62, 0), (67, 67, -68, 0), (68, 68, -66, 0)];
        for cmap in [Cmap { groups, ..Cmap::default() }, Cmap { segments, ..Cmap::default() }] {
            let face = Face { glyphs: 4, cmap, ..Face::default() };
            assert_eq!([65, 66, 67, 68].map(|c| face.glyph(c)), [3, 0, 0, 2]);
            let want = [24u32, 1, 2, 2, 0x10041, 0x10044].map(u32::to_le_bytes);
            assert_eq!(glyph_set(|c| face.glyph(c)), want.as_flattened());
        }
    }

    /// FONTSIGNATURE 照 OS/2 表的位置取；版本 0 的没有代码页那两格
    #[test]
    fn a_font_signature_comes_from_os2() {
        let mut os2 = vec![0u8; 96];
        os2[0..2].copy_from_slice(&1u16.to_be_bytes());
        os2[42..46].copy_from_slice(&0x8000_0003u32.to_be_bytes());
        os2[54..58].copy_from_slice(&0x0000_0009u32.to_be_bytes());
        os2[78..82].copy_from_slice(&0x0000_0001u32.to_be_bytes());
        os2[82..86].copy_from_slice(&0xffff_0000u32.to_be_bytes());
        let fs = font_signature(Some(&os2));
        assert_eq!(&fs[0..4], &0x8000_0003u32.to_le_bytes());
        assert_eq!(&fs[12..16], &9u32.to_le_bytes());
        assert_eq!(&fs[16..20], &1u32.to_le_bytes());
        assert_eq!(&fs[20..24], &0xffff_0000u32.to_le_bytes());
        os2[0..2].copy_from_slice(&0u16.to_be_bytes());
        assert_eq!(&font_signature(Some(&os2))[16..24], &[0u8; 8]);
        assert_eq!(font_signature(None), [0u8; 24]);
    }

    /// 按字形号问的第二个数是几个（7zFM 的地址栏：Uniscribe 一段段问 first=0x41、last=1），按字问的是范围
    #[test]
    fn index_calls_give_a_count_and_char_calls_give_a_range() {
        assert_eq!(asked_codes(0x41, 1, true), Some(vec![0x41]));
        assert_eq!(asked_codes(3, 3, true), Some(vec![3, 4, 5]));
        assert_eq!(asked_codes(0x41, 0x43, false), Some(vec![0x41, 0x42, 0x43]));
        assert_eq!(asked_codes(0x43, 0x41, false), None, "倒过来的");
        assert_eq!(asked_codes(7, 0, true), Some(vec![]));
    }

    /// OUTLINETEXTMETRICW：大小写在开头、TEXTMETRICW 原样、EM 方格、按字号缩放、名字放在结构后面、指针那格是偏移
    #[test]
    fn outline_metrics_are_laid_out_like_the_documented_structure() {
        let sized = Sized { ppem: 16, ascent: 15, descent: 3, weight: 400, ..Sized::default() };
        let mut os2 = vec![0u8; 96];
        os2[0..2].copy_from_slice(&2u16.to_be_bytes());
        os2[32] = 2;
        os2[68..70].copy_from_slice(&1854i16.to_be_bytes());
        os2[70..72].copy_from_slice(&(-434i16).to_be_bytes());
        os2[86..88].copy_from_slice(&1062i16.to_be_bytes());
        let mut head = vec![0u8; 54];
        head[42..44].copy_from_slice(&1854i16.to_be_bytes());
        let src = OutlineSource {
            stand: None,
            os2: Some(&os2),
            head: Some(&head),
            hhea: None,
            post: None,
            names: ["Arial".into(), "Arial".into(), "Regular".into(), "Arial".into()],
        };
        let b = outline_text_metrics(&sized, 2048, &src);
        let at = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        assert_eq!(at(0) as usize, b.len());
        assert_eq!(b.len(), OUTLINE_METRICS_SIZE + 2 * (6 + 6 + 8 + 6));
        assert_eq!(&b[4..64], &text_metrics(&sized));
        assert_eq!(b[65], 2, "PANOSE");
        assert_eq!(at(96), 2048);
        assert_eq!((at(100), at(104)), (14, -3), "上下按字号缩放");
        assert_eq!(at(116), 8, "x 高");
        assert_eq!(at(124), 14, "外框的上");
        let family = u64::from_le_bytes(b[200..208].try_into().unwrap()) as usize;
        assert_eq!(family, OUTLINE_METRICS_SIZE);
        assert_eq!(&b[family..family + 4], &[b'A', 0, b'r', 0]);
        let style = u64::from_le_bytes(b[216..224].try_into().unwrap()) as usize;
        assert_eq!(&b[style..style + 2], &[b'R', 0]);
    }

    /// glyphs/standin 的 Consolas 常规体，替身每 em 1000 单位，行度量每 em 2048 单位。
    #[test]
    fn outline_uses_the_stand_in_line_metrics_in_their_own_units() {
        let face = Face { units: 1000, advances: vec![500], ..Face::default() };
        let m = standin::measures("Consolas", 400, false).unwrap();
        let stand = face.standing_for(m);
        assert!(stand.stands());
        let mut hhea = [0u8; 10];
        hhea[4..6].copy_from_slice(&750i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-250i16).to_be_bytes());
        let mut src = OutlineSource {
            stand: Some(&stand),
            os2: None,
            head: None,
            hhea: Some(&hhea),
            post: None,
            names: Default::default(),
        };
        let read = |src: &OutlineSource, ppem| {
            let sized = Sized { ppem, ..Sized::default() };
            let b = outline_text_metrics(&sized, face.units, src);
            [96, 136, 140, 144].map(|i| i32::from_le_bytes(b[i..i + 4].try_into().unwrap()))
        };
        assert_eq!(read(&src, 2048), [1000, 1521, -527, 350]);
        assert_eq!(read(&src, 16), [1000, 12, -4, 3]);
        src.stand = None;
        assert_eq!(read(&src, 16), [1000, 12, -4, 0]);
    }

    /// 目录里只登 Unicode 平台的改登微软平台：格式 4 是编码 1，格式 12 是编码 10；偏移、长度不变，别的栏不动
    #[test]
    fn unicode_rows_are_listed_for_microsoft() {
        // 每栏：平台、编码、子表的格式。子表只写格式，一张四个字节
        let table = |rows: &[(u16, u16, u16)]| {
            let mut b = [[0, 0], (rows.len() as u16).to_be_bytes()].concat();
            for (i, &(platform, encoding, _)) in rows.iter().enumerate() {
                let at = (4 + rows.len() * 8 + i * 4) as u32;
                b.extend([&platform.to_be_bytes()[..], &encoding.to_be_bytes(), &at.to_be_bytes()].concat());
            }
            b.extend(rows.iter().flat_map(|row| [row.2.to_be_bytes(), [0, 0]].concat()));
            b
        };
        let after = |rows: &[(u16, u16, u16)]| {
            let old = table(rows);
            let new = microsoft_cmap(&old)?;
            assert_eq!(new.len(), 4 + rows.len() * 8, "只换目录");
            assert_eq!(new[..4], old[..4]);
            let listed = |row: &[u8]| {
                let at = u32_at(row, 4).unwrap() as usize;
                (u16_at(row, 0).unwrap(), u16_at(row, 2).unwrap(), u16_at(&old, at).unwrap())
            };
            Some(new[4..].chunks(8).map(listed).collect::<Vec<_>>())
        };
        assert_eq!(after(&[(0, 4, 12)]), Some(vec![(3, 10, 12)]), "苹果的表情字体");
        assert_eq!(after(&[(0, 3, 4), (1, 0, 6)]), Some(vec![(1, 0, 6), (3, 1, 4)]), "照平台从小到大排");
        assert_eq!(after(&[(0, 1, 4), (0, 3, 4), (0, 4, 12)]), Some(vec![(0, 1, 4), (3, 1, 4), (3, 10, 12)]));
        assert_eq!(after(&[(0, 3, 4), (3, 1, 4)]), None, "本来就有的不动");
        assert_eq!(after(&[(0, 3, 4), (3, 0, 4)]), None, "符号字体也算有");
        assert_eq!(after(&[(0, 4, 13), (0, 5, 14), (1, 0, 0)]), None, "别的格式没有对应的编码");
        // 说有两栏、只来了一栏的，子表在外头的，空的
        let whole = table(&[(0, 3, 4), (0, 4, 12)]);
        assert_eq!(microsoft_cmap(&whole[..12]), None);
        assert_eq!(microsoft_cmap(&whole[..20]), None);
        assert_eq!(microsoft_cmap(&[]), None);
    }

    /// GetFontData：要多少、拷一部分、拷剩下的、起点到了末尾
    #[test]
    fn font_data_takes_what_is_left() {
        let data = [1u8, 2, 3, 4, 5];
        assert_eq!(font_data(&data, 0, 0), Err(5));
        assert_eq!(font_data(&data, 2, 0), Err(3));
        assert_eq!(font_data(&data, 1, 2), Ok(&data[1..3]));
        assert_eq!(font_data(&data, 3, 10), Ok(&data[3..]));
        assert_eq!(font_data(&data, 4, 0), Err(1));
        assert_eq!(font_data(&data, 5, 1), Err(GDI_ERROR));
        assert_eq!(font_data(&data, 5, 0), Err(GDI_ERROR));
        assert_eq!(font_data(&data, 6, 1), Err(GDI_ERROR));
        assert_eq!(font_data_part(200_000_000, 0, 0), Err(200_000_000));
        assert_eq!(font_data_part(200_000_000, 199_999_996, 12), Ok(4));
        assert_eq!(font_data_part(1 << 33, 0, 0), Err(GDI_ERROR - 1));
    }

    const SUPPLEMENTAL: &str = "/System/Library/Fonts/Supplemental/";

    /// 读 Mac 自带的字体文件（底座只在 Mac 上跑，测试也在 Mac 上跑）：答取一张表的
    fn tables(file: &str) -> impl Fn(&[u8; 4]) -> Option<Vec<u8>> + use<> {
        let data = std::fs::read(format!("{SUPPLEMENTAL}{file}")).expect("Mac 自带的字体");
        let mut read = |at: u64, n: usize| data.get(at as usize..at as usize + n).map(<[u8]>::to_vec);
        let directory = directories(&mut read).remove(0);
        move |tag| {
            let (at, n) = directory.find(tag)?;
            data.get(at as usize..(at + n) as usize).map(<[u8]>::to_vec)
        }
    }

    fn face(file: &str) -> Face {
        let mut table = tables(file);
        let name = table(b"name").unwrap();
        let named = naming(&name, table(b"OS/2").as_deref(), table(b"head").as_deref()).unwrap();
        Face::parse(named.family, &mut table).unwrap()
    }

    fn font(height: i32, weight: i32) -> LogFont {
        LogFont { height, weight, char_set: DEFAULT_CHARSET, ..LogFont::default() }
    }

    /// 高、上、下、内部行距、外部行距、平均宽、最宽、粗细
    fn numbers(face: &Face, lf: &LogFont) -> [i32; 8] {
        let s = face.size(lf);
        [s.height(), s.ascent, s.descent, s.height() - s.ppem, s.external, s.average, s.widest, s.weight]
    }

    fn width(face: &Face, lf: &LogFont, text: &str) -> i32 {
        let s = face.size(lf);
        text.chars().map(|c| face.advance(&s, face.glyph(c as u32))).sum()
    }

    /// 每个字多宽，要跑微调程序的跑（host 的 `Picked::advance`）
    fn tuned(file: &str, height: i32, weight: i32, text: &str) -> Vec<i32> {
        let (face, mut table) = (face(file), tables(file));
        let sized = face.size(&font(height, weight));
        let program = crate::hint::Program::parse(&mut table).unwrap();
        let strike = program.strike(face.fit(&sized, &Matrix::SAME, outline::GGO_METRICS).size).unwrap();
        let glyf = table(b"glyf").unwrap();
        let mut read = |at: u32, n: usize| glyf.get(at as usize..at as usize + n).map(<[u8]>::to_vec);
        let mut one = |c: char| {
            let g = face.glyph(c as u32);
            if !face.asks_program(&sized) || face.is_linear(&sized, g) {
                return face.advance(&sized, g);
            }
            program.glyph(&strike, g, &mut read).unwrap().pixels() + i32::from(sized.bold)
        };
        text.chars().map(&mut one).collect()
    }

    /// 字宽从三处来：`hdmx` 记着的（17）、LTSH 说到了这个字号就照比例的（45 的 C、D、H）、跑一遍微调程序的（26、45 的 b）。
    /// 真 Windows 2025 的 GetCharWidth32W，照比例的数在注释里
    #[test]
    fn widths_come_from_three_places() {
        assert_eq!(tuned("Arial.ttf", -17, 400, "GHMN"), [12, 11, 13, 11]); // 13 12 14 12
        assert_eq!(tuned("Arial.ttf", -26, 400, "!IMWYb"), [8, 6, 21, 26, 16, 15]); // 7 7 22 25 17 14
        assert_eq!(tuned("Arial.ttf", -45, 400, "CDHNRU"), [32; 6]); // 程序跑出来都是 33
        assert_eq!(tuned("Times New Roman.ttf", -26, 400, "!\"':?A"), [8, 10, 4, 6, 11, 18]); // 9 11 5 7 12 19
        assert_eq!(tuned("Times New Roman.ttf", -70, 400, "AVX"), [51; 3]); // 程序跑出来都是 50
        assert_eq!(tuned("Tahoma.ttf", -26, 400, "hnu{}"), [15, 15, 15, 13, 13]); // 14 14 14 12 12
                                                                                  // 9 像素（字高 12）的 Hello：Window/text_sizes_arial
        assert_eq!(tuned("Arial.ttf", 12, 400, "Hello").iter().sum::<i32>(), 21); // 20
                                                                                  // 假的粗体照没变小的字号放大：Window/outline_info_bold
        assert_eq!(tuned("Webdings.ttf", -2048, 700, "\u{f067}"), [2049]);
    }

    /// 微调用多大的字号、调完再乘什么：假的粗体 51 像素起小 1；拉宽的、变了形的；GGO_UNHINTED 只在要轮廓的时候管
    #[test]
    fn sizes_to_tune_at() {
        let face = face("Webdings.ttf");
        let fit = |lf: &LogFont, m: &Matrix, format: u32| face.fit(&face.size(lf), m, format);
        let plain = |ppem: (i32, i32)| Size { ppem, ..Size::default() };
        let native = outline::GGO_NATIVE;
        let f = fit(&font(-16, 400), &Matrix::SAME, native);
        assert_eq!(
            (f.size, f.rest, f.bold, f.tuned_advance, f.plain),
            (plain((16, 16)), Matrix::SAME, (0, 0), true, false)
        );
        for (size, at, bold) in [(50, 50, (1, 0)), (51, 50, (2, 1)), (100, 99, (2, 1)), (101, 99, (3, 2))] {
            let f = fit(&font(-size, 700), &Matrix::SAME, native);
            assert_eq!((f.size.ppem, f.bold), ((at, at), bold), "{size} 像素");
        }
        let half = Matrix { a: 0.5, b: 0.0, c: 0.0, d: 0.5 };
        let f = fit(&font(-16, 400), &half, outline::GGO_GRAY8_BITMAP);
        assert_eq!((f.size, f.rest), (Size { look: Look::Gray, ..plain((8, 8)) }, Matrix::SAME));
        let turn = Matrix { a: 0.8, b: 0.6, c: -0.6, d: 0.8 };
        let f = fit(&font(-16, 400), &turn, native);
        assert!(f.size.rotated && !f.tuned_advance && f.size.ppem == (13, 13));
        // 拉窄的取整以后一样大，也记着不一样；假的斜体照拉窄的比例少斜
        let narrow = LogFont { width: face.size(&font(-16, 400)).average - 1, italic: 1, ..font(-16, 400) };
        let f = fit(&narrow, &Matrix::SAME, native);
        assert!(f.size.stretched && !f.size.rotated && !f.tuned_advance);
        assert!(f.size.ppem.0 < 16 && f.size.ppem.1 == 16 && f.rest.c < outline::SLANT && f.rest.c > 0.2);
        let unhinted = |format: u32| fit(&font(-16, 400), &Matrix::SAME, format | outline::GGO_UNHINTED).plain;
        assert_eq!([0, 1, 2, 3, 6, 0x82].map(unhinted), [false, false, true, true, false, true]);
    }

    #[test]
    fn logfont_round_trips() {
        let mut lf = font(-13, 700).with_face("Some Face");
        lf.width = 5;
        lf.escapement = 900;
        lf.orientation = 450;
        lf.italic = 1;
        lf.char_set = 134;
        let bytes = lf.to_bytes();
        assert_eq!(LogFont::from_bytes(&bytes), Some(lf));
        assert_eq!(lf.face_name(), "Some Face");
        assert_eq!(LogFont::from_bytes(&bytes[..91]), None);
    }

    /// 真 Windows 的 Window/text_stock
    #[test]
    fn stock_fonts_match_windows() {
        let system = stock_font(13).unwrap();
        assert_eq!((system.height, system.width, system.weight, system.out_precision), (16, 7, 700, 1));
        assert_eq!((system.clip_precision, system.quality, system.pitch_and_family), (2, 2, 0x22));
        assert_eq!(system.face_name(), "System");
        assert_eq!(stock_font(14), Some(system));
        let gui = stock_font(17).unwrap();
        assert_eq!((gui.height, gui.weight, gui.face_name().as_str()), (-11, 400, "MS Shell Dlg"));
        assert_eq!(stock_font(10).unwrap().char_set, 255);
        assert_eq!(stock_font(10).unwrap().face_name(), "Terminal");
        assert_eq!(stock_font(16).unwrap().height, 15);
        assert_eq!(stock_font(15), None);
    }

    /// 真 Windows 的 Window/text_metrics_arial、_courier、_mssans：字高负 16、正 16、粗 -11
    #[test]
    fn metrics_match_windows() {
        let arial = face("Arial.ttf");
        assert_eq!(arial.family, "Arial");
        assert_eq!(numbers(&arial, &font(-16, 400)), [18, 15, 3, 2, 1, 7, 43, 400]);
        assert_eq!(numbers(&arial, &font(16, 400)), [16, 13, 3, 3, 0, 6, 35, 400]);
        assert_eq!(numbers(&face("Arial Bold.ttf"), &font(-11, 700)), [14, 11, 3, 3, 0, 5, 29, 700]);
        let courier = face("Courier New.ttf");
        assert_eq!(numbers(&courier, &font(-16, 400)), [18, 14, 4, 2, 0, 10, 12, 400]);
        assert_eq!(numbers(&courier, &font(16, 400)), [16, 12, 4, 3, 0, 8, 10, 400]);
        let sans = face("Microsoft Sans Serif.ttf");
        assert_eq!(numbers(&sans, &font(-16, 400)), [20, 16, 4, 4, 0, 7, 33, 400]);
        // 没有粗的字体文件：加粗一点，平均宽、最宽多 1
        assert_eq!(numbers(&sans, &font(-11, 700)), [13, 11, 2, 2, 0, 6, 24, 700]);
        let s = arial.size(&font(-16, 400));
        assert_eq!((s.first, s.last, s.default_char, s.break_char, s.pitch_and_family), (32, 65532, 31, 32, 0x27));
        assert_eq!(courier.size(&font(-16, 400)).pitch_and_family, 0x36);
        assert_eq!(face("Times New Roman.ttf").size(&font(-16, 400)).pitch_and_family, 0x17);
    }

    /// 真 Windows 的 Window/text_extent_*：A、AB、iiii、WWWW、空格、Hello, World、0123456789
    #[test]
    fn widths_match_windows() {
        let texts = ["A", "AB", "iiii", "WWWW", " ", "Hello, World", "0123456789"];
        let all = |f: &Face, lf: &LogFont| texts.iter().map(|t| width(f, lf, t)).collect::<Vec<_>>();
        let arial = face("Arial.ttf");
        assert_eq!(all(&arial, &font(-16, 400)), [11, 22, 16, 60, 4, 84, 90]);
        assert_eq!(all(&arial, &font(16, 400)), [9, 18, 12, 52, 4, 71, 70]);
        assert_eq!(all(&face("Arial Bold.ttf"), &font(-11, 700)), [8, 15, 12, 40, 3, 65, 60]);
        let courier = face("Courier New.ttf");
        assert_eq!(all(&courier, &font(-16, 400)), [10, 20, 40, 40, 10, 120, 100]);
        assert_eq!(all(&courier, &font(16, 400)), [8, 16, 32, 32, 8, 96, 80]);
        let sans = face("Microsoft Sans Serif.ttf");
        assert_eq!(all(&sans, &font(-16, 400)), [11, 22, 12, 60, 4, 85, 90]);
        assert_eq!(all(&sans, &font(-11, 700)), [8, 16, 12, 48, 4, 70, 70]);
        assert_eq!(all(&face("Times New Roman.ttf"), &font(-16, 400)), [11, 21, 12, 60, 4, 79, 80]);
    }

    /// 真 Windows 的 GetCharWidthInfo（考题 edit/margin.c）：照 hhea 缩放；没有斜的字体文件、斜着画的两边再出去；两个字体答 0
    #[test]
    fn least_rooms_match_windows() {
        let room = |name: &str, lf: LogFont| {
            let face = face(name);
            face.least_room(&face.size(&lf))
        };
        let slanted = |height| LogFont { italic: 1, ..font(height, 400) };
        assert_eq!(room("Arial.ttf", font(-96, 400)), (-64, -66));
        assert_eq!(room("Tahoma.ttf", font(-96, 400)), (-58, -66));
        assert_eq!(room("Arial Black.ttf", font(-96, 400)), (-19, -19));
        assert_eq!(room("Arial Black.ttf", slanted(-48)), (-14, -27));
        assert_eq!(room("Microsoft Sans Serif.ttf", font(-13, 400)), (0, 0));
        assert_eq!(room("Microsoft Sans Serif.ttf", slanted(-48)), (-3, -15));
        assert_eq!(room("Tahoma Bold.ttf", font(-48, 700)), (0, 0));
    }

    /// 真 Windows 的 Window/text_out_align：两个空格 8×18，参考点 (30, 20)，Arial 字高负 16（上 15）
    #[test]
    fn alignment_matches_windows() {
        let at = |align| place(align, (30, 20), 8, 15, 18);
        assert_eq!(at(0), (30, 20));
        assert_eq!(at(TA_BASELINE), (30, 5));
        assert_eq!(at(TA_BOTTOM), (30, 2));
        assert_eq!(at(TA_CENTER), (26, 20));
        assert_eq!(at(TA_RIGHT), (22, 20));
        assert_eq!(at(TA_BOTTOM | TA_RIGHT), (22, 2));
        assert_eq!(advance_position(TA_UPDATECP, (3, 4), 8), (11, 4));
        assert_eq!(advance_position(TA_UPDATECP | TA_RIGHT, (60, 4), 8), (52, 4));
    }

    /// 真 Windows 的 Window/text_extent_ex：Hello World 放进 40 宽，放得下 6 个
    #[test]
    fn extents_match_windows() {
        let arial = face("Arial.ttf");
        let lf = font(-16, 400);
        let s = arial.size(&lf);
        let widths: Vec<i32> = "Hello World".chars().map(|c| arial.advance(&s, arial.glyph(c as u32))).collect();
        let (each, fit) = extents(&widths, 40);
        assert_eq!(&each[..5], [11, 20, 23, 26, 35]);
        assert_eq!((fit, each[10]), (6, 80));
        assert_eq!(extents(&widths, 0).1, 0);
    }

    /// 真 Windows 的 Window/text_sizes_arial、text_flags：字高 0 当 -16；lfWidth 横着拉
    #[test]
    fn sizes_and_widths_match_windows() {
        let arial = face("Arial.ttf");
        let short = |lf: &LogFont| {
            let s = arial.size(lf);
            [s.height(), s.ascent, s.descent, s.height() - s.ppem, s.average, s.widest, width(&arial, lf, "Hello")]
        };
        assert_eq!(short(&font(0, 400)), [18, 15, 3, 2, 7, 43, 35]);
        assert_eq!(short(&font(-12, 400)), [15, 12, 3, 3, 5, 32, 29]);
        assert_eq!(short(&font(-24, 400)), [27, 21, 6, 3, 11, 64, 55]);
        // 字号 9 hdmx 表里没有，字宽要跑微调程序（`widths_come_from_three_places`），这里只比度量
        assert_eq!(short(&font(12, 400))[..6], [12, 9, 3, 3, 4, 24]);
        assert_eq!(short(&font(24, 400)), [24, 19, 5, 3, 9, 56, 46]);
        assert_eq!(short(&font(72, 400)), [72, 58, 14, 8, 28, 171, 146]);
        for (w, want) in
            [(4, [18, 15, 3, 2, 4, 24, 21]), (10, [18, 15, 3, 2, 10, 60, 52]), (20, [18, 15, 3, 2, 20, 121, 103])]
        {
            assert_eq!(short(&LogFont { width: w, ..font(-16, 400) }), want, "lfWidth {w}");
        }
        // 没有 VDMX 表的：整格是要的高，上面照 usWinAscent 的比例（Window/text_sizes_arialblack）
        let black = face("Arial Black.ttf");
        let cell = |h: i32| {
            let s = black.size(&font(h, 400));
            [s.height(), s.ascent, s.descent, s.height() - s.ppem]
        };
        assert_eq!(
            [cell(8), cell(12), cell(20), cell(72)],
            [[8, 6, 2, 2], [12, 9, 3, 3], [20, 16, 4, 6], [72, 56, 16, 21]]
        );
        assert_eq!(place(TA_CENTER, (30, 2), 9, 15, 18), (25, 2));
    }

    #[test]
    fn cmap_finds_glyphs() {
        let arial = face("Arial.ttf");
        assert_ne!(arial.glyph('A' as u32), 0);
        assert_ne!(arial.glyph('A' as u32), arial.glyph('B' as u32));
        assert_eq!(arial.glyph(0x4e2d), 0, "Arial 没有中文");
        assert_eq!(arial.glyph(0x10_ffff), 0);
    }

    /// 真 Windows 的 `Window/marlett_symbol_*`、`marlett_webdings_*`、`marlett_wingdings_*`：图形字体要哪个字符集都答 2；
    /// PANOSE 是 5 的照衬线那一格答家族
    #[test]
    fn picture_fonts_are_symbols_whatever_was_asked() {
        for (file, family) in [("Webdings.ttf", FF_ROMAN), ("Wingdings.ttf", 0)] {
            let pictures = face(file);
            assert!(pictures.symbol, "{file}");
            for asked in [ANSI_CHARSET, DEFAULT_CHARSET, SYMBOL_CHARSET, SHIFTJIS_CHARSET] {
                let sized = pictures.size(&LogFont { char_set: asked, ..font(-16, 400) });
                assert_eq!((sized.char_set, sized.pitch_and_family & 0xf0), (SYMBOL_CHARSET, family), "{file} {asked}");
            }
        }
        let arial = face("Arial.ttf");
        assert!(!arial.symbol);
        let set = |asked| arial.size(&LogFont { char_set: asked, ..font(-16, 400) }).char_set;
        assert_eq!([set(DEFAULT_CHARSET), set(MAC_CHARSET), set(SHIFTJIS_CHARSET)], [0, 0, 128]);
    }

    /// Mac 的 Symbol 只有 Mac 平台的表：字母和 0xF000 往后的是同一个字形，没有的字答 0；写坏的表不认
    #[test]
    fn symbols_come_from_the_mac_table() {
        let mut glyphs = [0u8; 256];
        (glyphs[0x61], glyphs[0x36], glyphs[0x05]) = (9, 7, 3);
        let mut cmap = vec![0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 12, 0, 0, 1, 6, 0, 0];
        cmap.extend(glyphs);
        let found = Cmap::of_symbol(&cmap).unwrap();
        let at = |c: u32| found.glyph(c);
        assert_eq!([at(0x61), at(0xf061), at(0x36), at(0xf036)], [9, 9, 7, 7]);
        assert_eq!([at(0x62), at(0x05), at(0xf005), at(0x4e2d)], [0; 4]);
        for cut in [0, 3, 11, 13, 200] {
            assert!(Cmap::of_symbol(&cmap[..cut]).is_none(), "{cut}");
        }
        cmap[5] = 3;
        assert!(Cmap::of_symbol(&cmap).is_none(), "没有 Mac 平台的表");
    }

    /// 真 Windows 的 `Window/nofont_missing_*`，每行的字符集次序照题
    #[test]
    fn a_missing_font_is_stood_in_for() {
        let row = |pitch: u8| [0, 1, 2, 128, 129, 134, 136, 204, 222].map(|set| stand_in(set, pitch));
        let plain =
            ["Arial", "Arial", "Wingdings", "MS PGothic", "Gulim", "SimSun", "PMingLiU", "Arial", "Leelawadee UI"];
        assert_eq!(row(0), plain);
        assert_eq!(row(2 | FF_SWISS), plain);
        let (mono, ming) = ("Courier New", "PMingLiU");
        let fixed = [mono, mono, "Webdings", "MS Gothic", "GulimChe", "NSimSun", "MingLiU", mono, "MingLiU"];
        assert_eq!(row(FIXED_PITCH), fixed);
        assert_eq!(row(FF_MODERN), [mono, mono, "Wingdings", fixed[3], fixed[4], fixed[5], fixed[6], mono, fixed[8]]);
        assert_eq!(row(FIXED_PITCH | FF_MODERN), row(FF_MODERN));
        let times = "Times New Roman";
        assert_eq!(row(FF_ROMAN), [times, times, "Symbol", ming, ming, ming, ming, times, ming]);
        let nsim = "NSimSun";
        assert_eq!(row(FIXED_PITCH | FF_ROMAN), [mono, mono, "Webdings", nsim, nsim, nsim, nsim, mono, "MingLiU"]);
        assert_eq!(row(2 | FF_MODERN)[..7], plain[..7]);
        assert_eq!(row(2 | FF_MODERN)[7..], [mono, "MingLiU"]);
    }

    /// 真 Windows 的 Window/fontlist_arial*、fontlist_symbol_*：照字符集一条条列，次序照它
    #[test]
    fn scripts_follow_windows() {
        let sets = |bits: u32, wanted: u8| scripts(bits, wanted).iter().map(|s| s.char_set).collect::<Vec<_>>();
        assert_eq!(sets(0x4000_01ff, DEFAULT_CHARSET), [0, 177, 178, 161, 162, 186, 238, 204, 163]);
        assert_eq!(sets(0x4002_009f, DEFAULT_CHARSET), [0, 128, 161, 162, 186, 238, 204]);
        assert_eq!(sets(0x4004_0001, DEFAULT_CHARSET), [0, 134]);
        assert_eq!(sets(0x4000_01ff, 204), [204]);
        assert_eq!(sets(0x4000_01ff, 134), [0u8; 0]);
        assert_eq!(sets(0x4000_01ff, 77), [0u8; 0]);
        assert_eq!(sets(0x4000_01ff, OEM_CHARSET), [255]);
        for wanted in [DEFAULT_CHARSET, ANSI_CHARSET, SYMBOL_CHARSET] {
            assert_eq!(sets(CSB_SYMBOL, wanted), [2]);
        }
        assert_eq!(sets(CSB_SYMBOL, 204), [0u8; 0]);
        assert_eq!(sets(0, DEFAULT_CHARSET), [0], "一位也没填的当西文");
    }

    /// 真 Windows 的 Window/fontlist_arial_bold：每一格在第几个字节、斜体是 255、等不等宽 LOGFONT 和 TEXTMETRIC 两种写法
    #[test]
    fn an_entry_is_laid_out_like_the_headers() {
        let sized = Sized {
            ppem: 32,
            ascent: 29,
            descent: 7,
            average: 15,
            weight: 700,
            italic: true,
            pitch_and_family: 0x27,
            ..Sized::default()
        };
        let mut signature = [0u8; 24];
        signature[16..20].copy_from_slice(&0x4000_01ffu32.to_le_bytes());
        let listed = Listed {
            family: "Arial".into(),
            full: "Arial Bold Italic".into(),
            style: "Bold Italic".into(),
            sized,
            units: 2048,
            cell: 2288,
            average: 980,
            signature,
            signed: true,
            ..Listed::default()
        };
        assert_eq!(listed.code_pages(), 0x4000_01ff);
        let b = listed.entry(script(204, 2));
        assert_eq!(b.len(), ENUM_ENTRY_SIZE);
        let long = |at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        assert_eq!((long(0), long(4), long(8), long(20)), (4, 36, 15, 700));
        assert_eq!(&b[24..32], &[255, 0, 0, 204, 3, 2, 1, 0x22]);
        let text = |at: usize| {
            let units: Vec<u16> = b[at..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units[..units.iter().position(|&u| u == 0).unwrap()])
        };
        assert_eq!((text(32), text(96), text(224)), ("Arial".into(), "Arial Bold Italic".into(), "Bold Italic".into()));
        assert_eq!(u16::from_le_bytes([b[288], b[289]]), 2, "哪种文字");
        assert_eq!((long(352), long(352 + 4), b[352 + 55], b[352 + 56]), (36, 29, 0x27, 204));
        assert_eq!((long(412), long(416), long(420), long(424)), (0x24_0021, 2048, 2288, 980));
        assert_eq!(long(428 + 16), 0x4000_01ff);
        assert_eq!(Listed { raster: true, ..listed }.entry(script(0, 0))[..4], [1, 0, 0, 0]);
    }

    /// 顶着 Segoe UI 用的：行高、字宽照它（真 Windows 的 `glyphs/standin.windows-2025.txt`：12 像素上 12、下 3，s 宽 5、m 宽 11），
    /// 字形比格子宽的拉窄、窄的居中。以前照顶上来的那个字体自己的，s 要 7 个像素，C:\\Users 画成 C:\\Us ers
    #[test]
    fn a_stand_in_takes_the_measures_of_the_font_it_stands_for() {
        let segment = (0x7E, 0x20, -0x1F, 0);
        let own = Face {
            units: 1000,
            win_ascent: 950,
            win_descent: 200,
            average: 500,
            advances: vec![500; 100],
            moves_advance: true,
            truetype: true,
            glyphs: 100,
            cmap: Cmap { segments: vec![segment], ..Cmap::default() },
            ..Face::default()
        };
        let m = standin::measures("Segoe UI", 400, false).unwrap();
        let face = own.standing_for(m);
        let sized = face.size(&LogFont { height: -12, weight: 400, ..LogFont::default() });
        assert_eq!((sized.ascent, sized.descent, sized.average, sized.widest), (12, 3, 6, 31));
        assert!(!face.asks_program(&sized) && face.stands() && !own.stands());
        let wide = |c: char| face.advance(&sized, face.glyph(c.into()));
        assert_eq!((wide('s'), wide('m'), wide('i'), wide('M')), (5, 11, 3, 11));
        let (narrow, none) = face.placed(face.glyph('s'.into())).unwrap();
        assert!((narrow - 869.0 / 1024.0).abs() < 1e-9 && none == 0.0);
        assert_eq!(
            face.placed(face.glyph('m'.into())),
            Some((1.0, f64::from(face.units_wide(face.glyph('m'.into())) - 1024) / 2.0))
        );
        // Tahoma 只是老一版：行高换掉，别的照旧
        let old = own.standing_for(standin::measures("Tahoma", 400, false).unwrap());
        assert_eq!((old.units, old.stands(), old.placed(5)), (1000, false, None));
    }
}
