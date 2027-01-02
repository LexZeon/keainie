// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 上的字体文件（ADR 0284）：头一回要字时把系统字体文件夹里的字体认一遍（name 表的各种语言的家族名、粗细、斜体），
//! 程序要的字体名照 Windows 的替换（文档「Font Substitutes」那一类：MS Shell Dlg 换 Microsoft Sans Serif 这种）换成 Mac 有的，
//! 挑粗细、斜体最接近的那个，读它算度量要的表（[`base_nt::font`]）。认不得的名字和空名字用 Arial（真 Windows 的 Window/text_faces）。
//!
//! 只读 `/System/Library/Fonts`、`/System/Library/Fonts/Supplemental`、`/Library/Fonts`，以及用户的 ~/Library/Fonts（ADR 0348）；
//! 底座不带微软的字体文件。字体里没有的字（Arial 里的中文）依次找几个 Mac 自带的、字多的字体。

pub(crate) mod catalog;
pub mod own;

use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use base_nt::font::{self, Directory, Face, Listed, LogFont, Naming, Sized};
use base_nt::hint::{Glyph, Program, Size, Strike};
use base_nt::outline::{self, Gaps, Matrix, Shape, Step};
use base_nt::standin::{self, Measures};

use crate::glyphs;

const FOLDERS: [&str; 3] = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts"];

/// 苹果「Font Book」的本用户安装位置。只认直属的普通字体文件，不让自建的链接指到别的地方。
fn user_folder() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).map(|p| p.join("Library/Fonts"))
}

fn folders() -> Vec<PathBuf> {
    let mut paths = FOLDERS.map(PathBuf::from).to_vec();
    paths.extend(user_folder().filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir())));
    paths
}

fn allowed(path: &Path) -> bool {
    is_font_file(path)
        && (path.parent() != user_folder().as_deref() || path.symlink_metadata().is_ok_and(|m| m.is_file()))
}

/// 一张表最多读多大（再大的不是正常的字体）
const LARGEST_TABLE: u32 = 64 << 20;

/// 中文宋体、黑体在 Mac 上依次试的
const SONG: &[&str] = &["Songti SC", "STSong", "Hiragino Sans GB", "Heiti SC"];
const HEI: &[&str] = &["PingFang SC", "Hiragino Sans GB", "Heiti SC", "STHeiti"];
const HEI_TC: &[&str] = &["PingFang TC", "Heiti TC", "Hiragino Sans GB"];
const GOTHIC: &[&str] = &["Hiragino Sans", "Hiragino Kaku Gothic ProN"];
const KOREAN: &[&str] = &["Apple SD Gothic Neo"];
const MING: &[&str] = &["Songti TC", "Songti SC", "PingFang TC"];

/// 替换表里的名字在 Windows 上是什么
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// 登记表 FontSubstitutes 里的别名：明着要才列，列的是程序给的名字（Window/fontlist_name_*）
    Alias,
    /// 点阵字体：有这几个字高、这一种字符集（只有字高的题）
    Raster(&'static [i32], u8),
    /// 点阵字体的别名
    RasterAlias(&'static [i32]),
    /// 真机还量了每档的字格。第二项是别名指向的完整名。
    Cells(&'static [Cell], Option<&'static str>),
    /// 真有的字体：支持这些代码页（ulCodePageRange1；0 是照顶上来的那个字体算），有没有粗的，tmPitchAndFamily
    /// （问过真 Windows 的才写，Window/fontlist_cjk_*；0 是照顶上来的那个字体）
    Font(u32, bool, u8),
}
use Kind::{Alias, Cells, Font, Raster, RasterAlias};

/// 真 Windows fontedge.c --raster，按枚举顺序。字高、基线上、内部行距、平均宽、最大宽。
/// 同样的 LOGFONT 只能选回一种字格。第 7 项和第 2 项完全一样，保留；第 8、10 项
/// 与第 3、5 项同高同宽，最大宽或内部行距却不同，先不列这两项。Courier 重复的两项度量都一样。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    height: i32,
    ascent: i32,
    leading: i32,
    average: i32,
    widest: i32,
}

const fn cell(height: i32, ascent: i32, leading: i32, average: i32, widest: i32) -> Cell {
    Cell { height, ascent, leading, average, widest }
}

const SANS: &[Cell] = &[
    cell(13, 11, 2, 5, 11),
    cell(16, 13, 3, 7, 14),
    cell(20, 16, 4, 8, 16),
    cell(24, 19, 6, 9, 19),
    cell(29, 23, 5, 12, 24),
    cell(37, 29, 5, 16, 32),
    cell(16, 13, 3, 7, 14),
    cell(25, 20, 5, 10, 21),
    cell(36, 29, 6, 15, 30),
    cell(46, 37, 6, 20, 40),
];
const COURIER: &[Cell] = &[
    cell(13, 11, 0, 8, 8),
    cell(16, 13, 0, 9, 9),
    cell(20, 16, 0, 12, 12),
    cell(16, 13, 0, 9, 9),
    cell(20, 16, 0, 12, 12),
    cell(25, 20, 0, 15, 15),
];

/// 简体中文：西文加 GB2312，雅黑还有希腊、土耳其、中欧、西里尔（Window/fontlist_cjk_*）
const GB: u32 = 1 << 18 | 1;
const YAHEI: u32 = 1 << 18 | 0b1_1111;
const SHIFT_JIS: u32 = 1 << 17 | 0b1001_1111;
const HANGUL: u32 = 1 << 19 | 1;
const BIG5: u32 = 1 << 20 | 1;

/// Windows 的字体名（第一个是答给程序的名字，比的时候不分大小写）→ Mac 上依次试的家族
const SUBSTITUTES: &[(&[&str], &[&str], Kind)] = &[
    (&["MS Shell Dlg"], &["Microsoft Sans Serif"], Alias),
    (&["MS Shell Dlg 2"], &["Tahoma"], Alias),
    (&["MS Sans Serif"], &["Microsoft Sans Serif"], Cells(SANS, None)),
    (&["Helv"], &["Microsoft Sans Serif"], Cells(SANS, Some("MS Sans Serif"))),
    (&["MS Serif"], &["Times New Roman"], Raster(&[13, 16, 19], 0)),
    (&["Tms Rmn"], &["Times New Roman"], RasterAlias(&[13, 16, 19])),
    (&["Small Fonts"], &["Microsoft Sans Serif"], Raster(&[3, 5, 6], 0)),
    (&["System"], &["Microsoft Sans Serif"], Raster(&[16], 0)),
    (&["Terminal"], &["Courier New"], Raster(&[12], font::OEM_CHARSET)),
    (&["Fixedsys"], &["Courier New"], Raster(&[15], 0)),
    (&["Courier"], &["Courier New"], Cells(COURIER, None)),
    (&["Arial Baltic"], &["Arial"], Alias),
    (&["Arial CE"], &["Arial"], Alias),
    (&["Arial CYR"], &["Arial"], Alias),
    (&["Arial Greek"], &["Arial"], Alias),
    (&["Arial TUR"], &["Arial"], Alias),
    // Mac 自己有这两个字体，Windows 上它们是别名（Window/fontlist_name_Helvetica、_Times 都是 34 条，和 Arial 一样）
    (&["Helvetica"], &["Arial"], Alias),
    (&["Times"], &["Times New Roman"], Alias),
    (&["Segoe UI"], &["Helvetica Neue", "Arial"], Font(0, true, 0)),
    // 只有西文、没有粗的（真 Windows 的 glyphs/families_*）
    (&["Segoe UI Emoji"], &["Apple Color Emoji"], Font(1, false, SWISS)),
    (&["Segoe UI Symbol"], &["Apple Symbols", "Arial Unicode MS"], Font(1, false, SWISS)),
    (&["Segoe MDL2 Assets"], &[ICONS_FAMILY], Font(1, false, 0)),
    (&["Segoe Fluent Icons"], &[ICONS_FAMILY], Font(1, false, 0)),
    (&["Consolas"], &["Menlo", "Courier New"], Font(0, true, 0)),
    (&["Lucida Console"], &["Menlo", "Courier New"], Font(0, false, 0)),
    (&["SimSun", "宋体"], SONG, Font(GB, false, font::TMPF_FIXED_PITCH | font::TMPF_VECTOR | font::TMPF_TRUETYPE)),
    (&["NSimSun", "新宋体"], SONG, Font(GB, false, 0)),
    (&["SimHei", "黑体"], HEI, Font(GB, false, 0)),
    (&["Microsoft YaHei", "微软雅黑"], HEI, Font(YAHEI, true, 0)),
    (&["Microsoft YaHei UI"], HEI, Font(YAHEI, true, 0)),
    (&["KaiTi", "楷体"], &["Kaiti SC", "STKaiti", "Songti SC"], Font(GB, false, 0)),
    (&["FangSong", "仿宋"], &["STFangsong", "Songti SC"], Font(GB, false, 0)),
    (&["MS Gothic", "ＭＳ ゴシック"], GOTHIC, Font(SHIFT_JIS, false, FIXED_GOTHIC)),
    (&["MS PGothic", "ＭＳ Ｐゴシック"], GOTHIC, Font(SHIFT_JIS, false, 0)),
    (&["MS UI Gothic"], GOTHIC, Font(SHIFT_JIS, false, 0)),
    (&["Meiryo", "メイリオ"], GOTHIC, Font(SHIFT_JIS, true, 0)),
    (&["Yu Gothic", "游ゴシック"], GOTHIC, Font(SHIFT_JIS, true, 0)),
    (&["Yu Gothic UI"], GOTHIC, Font(SHIFT_JIS, true, 0)),
    (&["Malgun Gothic", "맑은 고딕"], KOREAN, Font(HANGUL, true, 0)),
    (&["Microsoft JhengHei", "微軟正黑體"], HEI_TC, Font(BIG5, true, 0)),
    (&["Microsoft JhengHei UI"], HEI_TC, Font(BIG5, true, 0)),
    (&["Gulim", "굴림"], KOREAN, Font(HANGUL, false, 0)),
    (&["GulimChe", "굴림체"], KOREAN, Font(HANGUL, false, 0)),
    (&["Dotum", "돋움"], KOREAN, Font(HANGUL, false, 0)),
    (&["PMingLiU", "新細明體"], MING, Font(BIG5, false, 0)),
    (&["MingLiU", "細明體"], MING, Font(BIG5, false, 0)),
];

/// 没有衬线、字宽不一样的
const SWISS: u8 = font::FF_SWISS | font::TMPF_VECTOR | font::TMPF_TRUETYPE | font::TMPF_FIXED_PITCH;
/// MS Gothic 是等宽的（TMPF_FIXED_PITCH 那一位是反的：有是不等宽）
const FIXED_GOTHIC: u8 = font::FF_MODERN | font::TMPF_VECTOR | font::TMPF_TRUETYPE;

type Substitute = (&'static [&'static str], &'static [&'static str], Kind);

/// 替换表里叫 `name` 的头一行。每个家族都要查，表里的名字只转一次小写。
/// Window/fontlist_cjk 的「ＭＳ ゴシック」全角字母也要转。
fn substitute(name: &str) -> Option<&'static Substitute> {
    static BY_NAME: OnceLock<HashMap<String, &'static Substitute>> = OnceLock::new();
    let by_name = BY_NAME.get_or_init(|| {
        let mut names = HashMap::new();
        for row in SUBSTITUTES {
            for alias in row.0 {
                names.entry(alias.to_lowercase()).or_insert(row);
            }
        }
        names
    });
    by_name.get(&name.to_lowercase()).copied()
}

/// 借来的 dwrite 的系统回退表（IDWriteFontFallback::MapCharacters：这个字该用哪个字体）点名要的家族 → Mac 上依次试的。
/// 那张表写的是 Noto，Mac 只有其中冷门文字的那些；中日韩这些不换过来，MapCharacters 就答没有字体，画出来是方框
const DIRECT_WRITE: &[(&str, &[&str])] = &[
    ("Noto Sans CJK SC", HEI),
    ("Noto Sans CJK TC", HEI_TC),
    ("Noto Sans CJK JP", GOTHIC),
    ("Noto Sans CJK KR", KOREAN),
    ("Noto Sans Arabic", &["Geeza Pro", "Arial"]),
    ("Noto Sans Hebrew", &["Arial Hebrew", "Arial"]),
    ("Noto Sans Devanagari", &["Kohinoor Devanagari", "Devanagari Sangam MN"]),
    ("Noto Sans Bengali", &["Kohinoor Bangla", "Bangla Sangam MN", "Arial Unicode MS"]),
    ("Noto Sans Gurmukhi", &["Mukta Mahee", "Gurmukhi Sangam MN"]),
    ("Noto Sans Gujarati", &["Kohinoor Gujarati", "Gujarati Sangam MN"]),
    ("Noto Sans Tamil", &["Tamil Sangam MN"]),
    ("Noto Sans Telugu", &["Kohinoor Telugu", "Telugu Sangam MN"]),
    ("Noto Sans Malayalam", &["Malayalam Sangam MN"]),
    ("Noto Sans Sinhala", &["Sinhala Sangam MN"]),
    ("Noto Sans Thai", &["Thonburi", "Ayuthaya"]),
    ("Noto Sans Lao", &["Lao Sangam MN"]),
    ("Noto Serif Tibetan", &["Kailasa", "Kokonor"]),
    ("Noto Sans Georgian", &["Arial Unicode MS"]),
    ("Noto Sans Symbols 2", &["Zapf Dingbats", "Apple Symbols", "Arial Unicode MS"]),
    // Noto Sans Symbols 2 里没有的符号，它再找的
    ("Cambria Math", &["STIX Two Math", "Apple Symbols"]),
];

/// 字体里没有的字依次在这几个里找
const FALLBACK: &[&str] = &[
    "Hiragino Sans GB",
    "PingFang SC",
    "Heiti SC",
    "Hiragino Sans",
    "Apple SD Gothic Neo",
    "Arial Unicode MS",
    "Apple Symbols",
    "Zapf Dingbats",
    "STIX Two Math",
    EMOJI,
];

/// Mac 自带的表情字体：一个字形一张 PNG，只在这台机器上读
const EMOJI: &str = "Apple Color Emoji";

/// 认出来的一个字体：在哪个文件、表目录、名字
pub struct Known {
    pub path: PathBuf,
    pub directory: Directory,
    pub naming: Naming,
    /// 全名、样式名、字体签名、有没有数字签名：列字体用
    full: String,
    style: String,
    signature: [u8; 24],
    signed: bool,
    /// 底座自己带的（[`ICONS`]）：整份字节，不读盘上的
    held: Option<&'static [u8]>,
    outline: OnceLock<Arc<Outline>>,
    /// 有多少个字形（maxp），读不出的是 `None`
    glyphs: OnceLock<Option<u16>>,
    /// 给程序看的 cmap 开头从文件第几个字节起、是什么；`None` 是照原样（[`font::microsoft_cmap`]）
    cmap: OnceLock<Option<(u64, Vec<u8>)>>,
}

/// GetOutlineTextMetrics 每问一次都要的：OS/2、head、hhea、post 四张表和家族、样式、全名。编辑器、Uniscribe 一句话问好几回，
/// 字体文件不变，头一回读了就留着（一个字体几百个字节），不再每回开五次文件
#[derive(Debug, Default)]
pub struct Outline {
    pub tables: [Option<Vec<u8>>; 4],
    pub names: [String; 3],
}

fn read_at(file: &File, at: u64, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    file.read_exact_at(&mut b, at).ok()?;
    Some(b)
}

/// `read(从哪, 几个字节)` 读文件
fn table(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>, d: &Directory, tag: &[u8; 4]) -> Option<Vec<u8>> {
    let (at, n) = d.find(tag)?;
    if n > LARGEST_TABLE {
        return None;
    }
    read(u64::from(at), n as usize)
}

impl Known {
    /// 照表目录认一个字体；没有名字的答 None
    fn parse(path: &Path, directory: Directory, read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Known> {
        let name = table(read, &directory, b"name")?;
        let os2 = table(read, &directory, b"OS/2");
        let head = table(read, &directory, b"head");
        let naming = font::naming(&name, os2.as_deref(), head.as_deref())?;
        let full = font::name_string(&name, 4).unwrap_or_else(|| naming.family.clone());
        let style = font::name_string(&name, 2).unwrap_or_default();
        let mut signature = font::font_signature(os2.as_deref());
        // Mac 的 Symbol 没写自己是符号字体，真 Windows 的写了（Window/fontlist_symbol_Symbol 的 cs2）
        if is_symbol(&naming.family) {
            signature[16..20].copy_from_slice(&font::CSB_SYMBOL.to_le_bytes());
        }
        let signed = directory.find(b"DSIG").is_some();
        Some(Known {
            path: path.to_path_buf(),
            directory,
            naming,
            full,
            style,
            signature,
            signed,
            held: None,
            outline: OnceLock::new(),
            glyphs: OnceLock::new(),
            cmap: OnceLock::new(),
        })
    }

    /// 从文件的第几个字节读几个，`None` 是文件开不了
    fn reader(&self) -> Option<Read> {
        if let Some(bytes) = self.held {
            return Some(Box::new(move |at, n| own::read(bytes, at, n)));
        }
        let file = File::open(&self.path).ok()?;
        Some(Box::new(move |at, n| read_at(&file, at, n)))
    }

    /// 说自己写得了中日韩文字的（OS/2 的代码页位）
    fn asian(&self) -> bool {
        let [.., a, b, c, d, _, _, _, _] = self.signature;
        u32::from_le_bytes([a, b, c, d]) & font::CSB_ASIAN != 0
    }

    fn glyphs(&self) -> Option<u16> {
        *self.glyphs.get_or_init(|| {
            let read = self.reader()?;
            let maxp = table(&mut |at, n| read(at, n), &self.directory, b"maxp")?;
            maxp.get(4..6).map(|n| u16::from_be_bytes([n[0], n[1]]))
        })
    }

    /// 整个文件
    fn whole(&self) -> Option<Vec<u8>> {
        self.held.map(<[u8]>::to_vec).or_else(|| std::fs::read(&self.path).ok())
    }
}

/// 一个字体：Mac 装好的，或者程序自己带来的（[`own`]）
enum Of {
    Installed(&'static Known),
    Own(Arc<own::Own>),
}

impl std::ops::Deref for Of {
    type Target = Known;
    fn deref(&self) -> &Known {
        match self {
            Of::Installed(known) => known,
            Of::Own(own) => &own.known,
        }
    }
}

impl Of {
    fn table(&self, tag: &[u8; 4]) -> Option<Vec<u8>> {
        match self {
            Of::Installed(known) => {
                let read = known.reader()?;
                table(&mut |at, n| read(at, n), &known.directory, tag)
            }
            Of::Own(own) => table(&mut |at, n| own.read(at, n), &own.known.directory, tag),
        }
    }

    /// 装好的字体没有微软平台那一栏的，给程序看的 cmap 开头换成有的。程序自己带来的照原样给
    fn cmap(&self) -> Option<&'static (u64, Vec<u8>)> {
        let Of::Installed(known) = self else { return None };
        if let Some(seen) = known.cmap.get() {
            return seen.as_ref();
        }
        // 文件开不了的不记，下一回再试
        let whole = self.table(b"cmap")?;
        let new = font::microsoft_cmap(&whole).zip(known.directory.find(b"cmap"));
        known.cmap.get_or_init(|| new.map(|(head, (at, _))| (at.into(), head))).as_ref()
    }

    /// 给程序的一张表
    fn handed_table(&self, tag: &[u8; 4]) -> Option<Vec<u8>> {
        let mut data = self.table(tag)?;
        if let Some((_, head)) = (tag == b"cmap").then(|| self.cmap()).flatten() {
            data[..head.len()].copy_from_slice(head);
        }
        Some(data)
    }

    /// 给程序的整个文件：里头的 cmap 和 [`Self::handed_table`] 给的是同一份
    fn handed_file(&self) -> Option<(u64, Read)> {
        let (size, read) = self.file()?;
        let Some((from, head)) = self.cmap() else { return Some((size, read)) };
        let read = move |at: u64, n: usize| {
            let mut data = read(at, n)?;
            let (start, end) = (at.max(*from), (at + n as u64).min(from + head.len() as u64));
            if start < end {
                data[(start - at) as usize..(end - at) as usize]
                    .copy_from_slice(&head[(start - from) as usize..(end - from) as usize]);
            }
            Some(data)
        };
        Some((size, Box::new(read)))
    }

    /// 文件开不了的答 `None`，下一回再试
    fn outline(&self) -> Option<Arc<Outline>> {
        if let Some(known) = self.outline.get() {
            return Some(known.clone());
        }
        let (_, read) = self.file()?;
        let table = |tag: &[u8; 4], most: u32| {
            let (at, n) = self.directory.find(tag)?;
            (n <= LARGEST_TABLE).then(|| read(u64::from(at), n.min(most) as usize)).flatten()
        };
        // post 后面跟着每个字形的名字，能有几百 KB，度量只用开头 32 个字节
        let tables = [(b"OS/2", u32::MAX), (b"head", u32::MAX), (b"hhea", u32::MAX), (b"post", 32)];
        let name = table(b"name", u32::MAX);
        let named = |id| name.as_deref().and_then(|name| font::name_string(name, id)).unwrap_or_default();
        let made = Outline { tables: tables.map(|(tag, most)| table(tag, most)), names: [1, 2, 4].map(named) };
        Some(self.outline.get_or_init(|| Arc::new(made)).clone())
    }

    /// 整个文件多大、怎么读里头的一段
    fn file(&self) -> Option<(u64, Read)> {
        match self {
            Of::Installed(Known { held: Some(bytes), .. }) => {
                Some((bytes.len() as u64, Box::new(move |at, n| own::read(bytes, at, n))))
            }
            Of::Installed(known) => {
                let file = File::open(&known.path).ok()?;
                Some((file.metadata().ok()?.len(), Box::new(move |at, n| read_at(&file, at, n))))
            }
            Of::Own(own) => {
                let glyphs = own.glyphs.clone();
                Some((glyphs.bytes.len() as u64, Box::new(move |at, n| own::read(&glyphs.bytes, at, n))))
            }
        }
    }

    /// 算度量要的几样；`tables` 给每张表
    fn parse(&self, tables: &mut dyn FnMut(&[u8; 4]) -> Option<Vec<u8>>) -> Option<Face> {
        let mut face = Face::parse(self.naming.family.clone(), &mut |tag| match tag {
            // glyf 只看有没有，不读（中文字体的有几十 MB）
            b"glyf" => self.directory.find(tag).map(|_| Vec::new()),
            _ => tables(tag),
        })?;
        // Mac 的 Symbol 没写自己是图形字体，照真 Windows 的那份填：字符集、有衬线、'a' 是 α（`Window/marlett_symbol_*`）
        if is_symbol(&self.naming.family) && !face.symbol {
            (face.symbol, face.panose) = (true, [5, 5, 1]);
            if let Some(cmap) = tables(b"cmap").and_then(|c| font::Cmap::of_symbol(&c)) {
                face.cmap = cmap;
            }
        }
        // Mac 的表情字体没填 usWinAscent、usWinDescent（真 Windows 的 GDI 不用这样的字体），照它顶着的 Segoe UI Emoji 填：
        // 每 em 2048，上 2210、下 514（`glyphs/families_*`）
        if self.naming.family == EMOJI && face.win_ascent + face.win_descent == 0 {
            (face.win_ascent, face.win_descent) = (face.units * 2210 / 2048, face.units * 514 / 2048);
        }
        Some(face)
    }

    /// 图形字体，Symbol 除外
    fn is_pictures(&self) -> bool {
        let pages =
            u32::from_le_bytes([self.signature[16], self.signature[17], self.signature[18], self.signature[19]]);
        pages & font::CSB_SYMBOL != 0 && !is_symbol(&self.naming.family)
    }

    /// 从哪里画它的字形：Mac 装好的叫名字，运行时带的（[`BROUGHT`]）、程序自己带来的从文件的字节建
    fn source(&self) -> glyphs::Source {
        static MADE: Mutex<Vec<(PathBuf, Arc<glyphs::Data>)>> = Mutex::new(Vec::new());
        let known = match self {
            Of::Installed(known) => known,
            Of::Own(own) => return glyphs::Source::Own(own.glyphs.clone()),
        };
        let postscript = known.naming.postscript.clone();
        if known.held.is_none() && BROUGHT_FROM.get().is_none_or(|from| known.path.parent() != Some(from)) {
            return glyphs::Source::Installed(postscript);
        }
        let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, data)) = made.iter().find(|(path, _)| *path == known.path) {
            return glyphs::Source::Own(data.clone());
        }
        let Some(bytes) = known.whole() else { return glyphs::Source::Installed(postscript) };
        let data = Arc::new(glyphs::Data::new(Arc::new(bytes), 0, postscript));
        made.push((known.path.clone(), data.clone()));
        glyphs::Source::Own(data)
    }
}

/// 第 `i` 个字体（[`known`] 里的，或者 [`own`] 的号）
fn at(i: usize) -> Option<Of> {
    known().get(i).map(Of::Installed).or_else(|| own::at(i).map(Of::Own))
}

/// Windows 都有、Mac 没有、也没有像的能顶上来的字体，运行时的 `share/wine/fonts` 里带着：Marlett 是窗口上那些小图形（下拉箭头、
/// 最大化、关闭、勾），程序写一个字母画一个图形，换成别的字体就真的画出字母来
const BROUGHT: &[&str] = &["marlett.ttf"];
static BROUGHT_FROM: OnceLock<PathBuf> = OnceLock::new();

/// 「Segoe MDL2 Assets」「Segoe Fluent Icons」（窗口按钮、箭头、齿轮这些图标）是微软的，不能带；这一份是自己照公开文档里的
/// 码点和名字画的（`tools/icon-font`），顶它们两个
const ICONS: &[u8] = include_bytes!("fonts/icons.ttf");
const ICONS_FAMILY: &str = "Keainie Icons";
const ICONS_FILE: &str = "KeainieIcons.ttf";

/// 运行时带的字体在哪个文件夹。头一回认字体以前说
pub fn bring_from(folder: PathBuf) {
    let _ = BROUGHT_FROM.set(folder);
}

/// 运行时带的那几个文件
fn brought() -> Vec<PathBuf> {
    let folder = BROUGHT_FROM.get().into_iter();
    folder.flat_map(|folder| BROUGHT.iter().map(|name| folder.join(name))).filter(|path| path.is_file()).collect()
}

/// 认 `folders` 里的字体。同一个字体（PostScript 名、全名都一样）只算一个，先来的算：Mac 上几个文件夹里能有好几份，
/// `/Library/Fonts/Arial Unicode.ttf` 就是指着系统那一份的链接，不去重的话 EnumFontFamiliesExW 每个样式都列两遍。
/// 真 Windows（Server 2025）同一个文件加几遍也只列一遍，装好的字体记在登记表里、值名是全名（[`registered`]），一个全名只有一条。
/// （程序自己加的几个文件里是同一个字体，它各列一遍；那不是装好的，这里不管。）
/// 只看全名不够：Mac 的「.SF Compact」正的、斜的是两个文件，全名一样
fn scan(folders: &[&Path]) -> Vec<Known> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| allowed(p)).collect();
        paths.sort();
        for path in paths {
            for known in faces_in(&path) {
                if seen.insert((known.naming.postscript.clone(), known.full.to_lowercase())) {
                    out.push(known);
                }
            }
        }
    }
    out
}

static KNOWN: OnceLock<Vec<Known>> = OnceLock::new();

/// Mac 上认出来的字体（头一回调时认）
pub fn known() -> &'static [Known] {
    KNOWN.get_or_init(|| {
        catalog::remember_source();
        scan_all()
    })
}

fn scan_all() -> Vec<Known> {
    let mut all = scan(&folders().iter().map(PathBuf::as_path).collect::<Vec<_>>());
    // Mac 上真装了的用装的
    let brought = brought();
    let brought = brought.iter().flat_map(|path| faces_in(path)).collect::<Vec<_>>();
    all.extend(brought.into_iter().filter(|b| styles(&all, &b.naming.family).is_empty()).collect::<Vec<_>>());
    let mut read = |at, n| own::read(ICONS, at, n);
    for directory in font::directories(&mut read) {
        let icons = Known::parse(Path::new(ICONS_FILE), directory, &mut read);
        all.extend(icons.map(|icons| Known { held: Some(ICONS), ..icons }));
    }
    all
}

/// 一个文件里的字体
fn faces_in(path: &Path) -> Vec<Known> {
    let Ok(file) = File::open(path) else { return Vec::new() };
    let mut read = |at, n| read_at(&file, at, n);
    let directories = font::directories(&mut read);
    directories.into_iter().filter_map(|directory| Known::parse(path, directory, &mut read)).collect()
}

/// 第 `i` 个字体的表（读过的留着）
fn face_of(i: usize) -> Option<Arc<Face>> {
    let of = at(i)?;
    let parse = || of.parse(&mut |tag| of.table(tag)).map(Arc::new);
    if let Of::Own(own) = &of {
        return own.face.get_or_init(parse).clone();
    }
    static FACES: OnceLock<Mutex<HashMap<usize, Option<Arc<Face>>>>> = OnceLock::new();
    let faces = FACES.get_or_init(Default::default);
    if let Some(found) = faces.lock().unwrap_or_else(PoisonError::into_inner).get(&i) {
        return found.clone();
    }
    let face = parse();
    faces.lock().unwrap_or_else(PoisonError::into_inner).insert(i, face.clone());
    face
}

/// 第 `i` 个字体照 `m` 的度量用时的样子（算过的留着）：顶着 Mac 上没有的 Windows 字体，或者 Mac 上的是老一版
fn standing(i: usize, m: &'static Measures) -> Option<Arc<Face>> {
    type Kept = HashMap<(usize, usize), Arc<Face>>;
    static STANDING: Mutex<Option<Kept>> = Mutex::new(None);
    let kept = || STANDING.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (i, std::ptr::from_ref(m) as usize);
    if let Some(face) = kept().get_or_insert_default().get(&key) {
        return Some(face.clone());
    }
    let source = face_of(i)?;
    // T 行的本名字体保留原有微调。替它补字的另一个字体才要换字宽。
    let adjusted;
    let measures = if m.same && !source.family.eq_ignore_ascii_case(&m.family) {
        adjusted = Measures { same: false, ..m.clone() };
        &adjusted
    } else {
        m
    };
    let face = Arc::new(source.standing_for(measures));
    Some(kept().get_or_insert_default().entry(key).or_insert(face).clone())
}

fn is_symbol(family: &str) -> bool {
    family.eq_ignore_ascii_case("Symbol")
}

/// LOGFONT 里的字体名放得下几个 UTF-16 单位（后面还要一个 0）
const NAME_ROOM: usize = font::FACE_LENGTH - 1;

/// 名字的头 `room` 个 UTF-16 单位，不分大小写
fn cut(name: &str, room: usize) -> String {
    // 字节数不比 UTF-16 单位少，几乎都从这里走
    if name.len() <= room {
        return name.to_lowercase();
    }
    let units: Vec<u16> = name.encode_utf16().take(room).collect();
    String::from_utf16_lossy(&units).to_lowercase()
}

/// 程序给的字体名（竖排的带着 `@`）认不认得出字体自己的名字。LOGFONT 放得下的那 31 个字一样就是，`@` 也占一个，不分大小写。
/// 问过真 Windows（Server 2025，程序现拼的字体）：31 个字的家族名，和它后面再加「 Medium」「 Condensed」的几个家族算一个，
/// 一起列、一起挑粗细，GetTextFaceW 答挑中的那个完整的名字；30 个字的只认一模一样的；全名也这样比
struct Wanted {
    whole: String,
    seen: String,
    room: usize,
}

impl Wanted {
    fn new(name: &str) -> Wanted {
        let (name, room) = match name.strip_prefix('@') {
            Some(rest) => (rest, NAME_ROOM - 1),
            None => (name, NAME_ROOM),
        };
        Wanted { whole: name.to_lowercase(), seen: cut(name, room), room }
    }
    fn is(&self, own: &str) -> bool {
        // 没给名字的谁都不是，坏字体的家族名可能是空的
        !self.seen.is_empty() && cut(own, self.room) == self.seen
    }
    /// 整个名字都一样，不是截短了才一样
    fn is_whole(&self, own: &str) -> bool {
        own.to_lowercase() == self.whole
    }
}

/// 拿字体自己的哪种名字比
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Called {
    Family,
    /// 合起来的家族名（name 表第 16 项）
    Typographic,
    Full,
}

impl Called {
    fn names(self, known: &Known) -> &[String] {
        match self {
            Called::Family => &known.naming.families,
            Called::Typographic => &known.naming.typographic,
            Called::Full => std::slice::from_ref(&known.full),
        }
    }
}

/// LOGFONTW、Window/text_faces：横竖排截断的地方不同。程序只问横排家族名时，
/// 不必把竖排、合并家族名和全名的索引也建好。六张表各在第一次用到时建。
type ByName = HashMap<String, Vec<usize>>;
struct Index<'a> {
    all: &'a [Known],
    family: [OnceLock<ByName>; 2],
    typographic: [OnceLock<ByName>; 2],
    full: [OnceLock<ByName>; 2],
}

/// 挑字体的几样只看名字、粗细、斜体，装好的和程序自己带来的一样挑
trait Named {
    fn known(&self) -> &Known;

    // 真 Windows fontedge.c：私有字体有安装次序，粗斜同样合适时先装的优先。
    // 系统目录只有文件名次序，仍优先选全名相同的。
    fn tie(&self, want: &Wanted, which: Called) -> usize {
        usize::from(!which.names(self.known()).iter().any(|n| want.is_whole(n)))
    }

    /// `all` 有没有现成的索引
    fn index(_: &[Self]) -> Option<&'static Index<'static>>
    where
        Self: std::marker::Sized,
    {
        None
    }
}

impl Named for Known {
    fn known(&self) -> &Known {
        self
    }

    /// 装好的有上千个，列一遍字体要按每个家族找一回：挨个比名字的话，GDI+ 程序（.NET 的窗体都是）头一回要字体得等半秒
    fn index(all: &[Known]) -> Option<&'static Index<'static>> {
        static INDEX: OnceLock<Index<'static>> = OnceLock::new();
        // 还没认完的、只有一部分的，挨个比
        let known = KNOWN.get()?;
        std::ptr::eq(known.as_slice(), all).then(|| INDEX.get_or_init(|| index(known)))
    }
}

fn index(all: &[Known]) -> Index<'_> {
    Index { all, family: Default::default(), typographic: Default::default(), full: Default::default() }
}

impl Named for (usize, Arc<own::Own>) {
    fn tie(&self, _: &Wanted, _: Called) -> usize {
        self.0
    }

    fn known(&self) -> &Known {
        &self.1.known
    }
}

fn looked_up(index: &Index, want: &Wanted, which: Called) -> Vec<usize> {
    let pair = match which {
        Called::Family => &index.family,
        Called::Typographic => &index.typographic,
        Called::Full => &index.full,
    };
    // 竖排的 @ 占一个字；空名字不匹配。截短后相同的别名只收一次，仍按字体原来的次序。
    let slot = &pair[usize::from(want.room < NAME_ROOM)];
    let by_name = slot.get_or_init(|| {
        let mut names = ByName::new();
        for (i, known) in index.all.iter().enumerate() {
            for name in which.names(known).iter().filter(|name| !name.is_empty()) {
                let found = names.entry(cut(name, want.room)).or_default();
                if found.last() != Some(&i) {
                    found.push(i);
                }
            }
        }
        names
    });
    by_name.get(&want.seen).cloned().unwrap_or_default()
}

/// `all` 里哪几个（下标，从小到大）叫 `want`
fn called<T: Named>(all: &[T], want: &Wanted, which: Called) -> Vec<usize> {
    match T::index(all) {
        Some(index) => looked_up(index, want, which),
        None => (0..all.len()).filter(|&i| which.names(all[i].known()).iter().any(|n| want.is(n))).collect(),
    }
}

/// 家族 `family`（哪种语言的名字都行，不分大小写）里粗细、斜体最接近的那个。Windows 的家族是 name 表第 1 项
/// （Segoe UI Semibold 自己是一个家族，Window/fontlist_info_names），合起来的名字（第 16 项）第 1 项里没有才看。
/// 装好的和程序自己带来的一样合适，用自己带来的（Window/memfont_arial）
fn member(family: &str, weight: i32, italic: bool) -> Option<usize> {
    let installed = ranked(known(), family, weight, italic);
    let all = own::all();
    match (ranked(&all, family, weight, italic), installed) {
        (Some((own, k)), Some((other, _))) if own <= other => Some(all[k].0),
        (Some((_, k)), None) => Some(all[k].0),
        (_, installed) => installed.map(|(_, i)| i),
    }
}

/// 同 [`member`]，只看装好的
fn closest<T: Named>(all: &[T], family: &str, weight: i32, italic: bool) -> Option<usize> {
    ranked(all, family, weight, italic).map(|(_, i)| i)
}

/// `all` 里最合适的是第几个、差多远（家族名对不上只对上合起来的名字、斜体和粗细差多少）
fn ranked<T: Named>(all: &[T], family: &str, weight: i32, italic: bool) -> Option<((bool, i32), usize)> {
    let want = Wanted::new(family);
    let among = |which: Called| {
        let far = |i: usize| {
            let naming = &all[i].known().naming;
            (
                which == Called::Typographic,
                (i32::from(naming.italic != italic) * 10_000) + (naming.weight - weight).abs(),
            )
        };
        let mut found = called(all, &want, which);
        // 一家有好几档粗细的，里头可能混着字少的：冬青黑体的 W0、W7 到 W9 没有「你」「們」，顶「Yu Gothic」的粗体时
        // 平常写得出的字一加粗就没了。真 Windows 的粗体和常规体字一样多（twenty/boldhan.c），字少一截的不挑。
        // 西文的家族不用比，也就不用为它多开几份文件
        if found.len() > 1 && found.iter().all(|&i| all[i].known().asian()) {
            let most = found.iter().filter_map(|&i| all[i].known().glyphs()).max().unwrap_or(0);
            found.retain(|&i| all[i].known().glyphs().is_none_or(|n| n >= most / 4 * 3));
        }
        found.into_iter().min_by_key(|&i| (far(i), all[i].tie(&want, which))).map(|i| (far(i), i))
    };
    among(Called::Family).or_else(|| among(Called::Typographic))
}

/// 程序给的名字 `raw`（LOGFONT 里原样的）在真有的字体里是哪个。先原样找（长名字可能正好截在空格后面），再去掉两头的空格
fn installed(find: impl Fn(&str) -> Option<usize>, raw: &str) -> Option<usize> {
    find(raw).or_else(|| find(raw.trim()))
}

pub type Read = Box<dyn Fn(u64, usize) -> Option<Vec<u8>> + Send + Sync>;

/// 一个字体文件的微调程序（[`base_nt::hint`]）：几张表读一次，每个字号的 `prep` 跑一次，每个字形在每个字号下跑一次
struct Hinter {
    program: Program,
    /// 读字体文件的 `(从哪, 几个字节)`：装好的读盘上的，程序自己带来的读内存里那份
    read: Read,
    /// `glyf` 表在文件里哪儿、多大：用到哪个字形读哪个（中文字体的有几十 MB）
    glyf: (u32, u32),
    /// 照什么调，还是一个程序也不跑
    tuned: Mutex<HashMap<(Size, bool), Arc<Tuned>>>,
}

/// 一个字号：跑过的字形、问过的字宽留着
struct Tuned {
    strike: Strike,
    glyphs: Mutex<HashMap<u16, Option<Arc<Glyph>>>>,
    advances: Advances,
}

/// 问过的字宽：256 个字形一页，用到才建；没问过的是 [`UNASKED`]
struct Advances(Box<[OnceLock<Box<[AtomicI32; 256]>>]>);

const UNASKED: i32 = i32::MIN;

impl Advances {
    fn new(glyphs: u16) -> Advances {
        Advances(std::iter::repeat_with(OnceLock::new).take(usize::from(glyphs).div_ceil(256)).collect())
    }

    /// 字形 `glyph` 多宽，没问过的用 `ask` 算；没有这个字形、算不出答 None
    fn get(&self, glyph: u16, ask: impl FnOnce() -> Option<i32>) -> Option<i32> {
        let page = self.0.get(usize::from(glyph) / 256)?;
        let page = page.get_or_init(|| Box::new([const { AtomicI32::new(UNASKED) }; 256]));
        let slot = &page[usize::from(glyph) % 256];
        let known = slot.load(Ordering::Relaxed);
        if known != UNASKED {
            return Some(known);
        }
        let advance = ask()?;
        slot.store(advance, Ordering::Relaxed);
        Some(advance)
    }
}

/// 第 `i` 个字体（[`at`]）的微调程序。不是 TrueType 轮廓的、可变字体、`fpgm` 写坏了的没有：轮廓用 CoreText 的，字宽照表。
/// 程序自己带来的跟着它自己留着，拿走了一起没
fn hinter(i: usize) -> Option<Arc<Hinter>> {
    static HINTERS: Mutex<Option<HashMap<usize, Option<Arc<Hinter>>>>> = Mutex::new(None);
    let hinters = || HINTERS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = hinters().get_or_insert_default().get(&i) {
        return found.clone();
    }
    match at(i)? {
        Of::Installed(k) => {
            let made = k.reader().and_then(|read| Hinter::parse(k, read));
            hinters().get_or_insert_default().entry(i).or_insert(made).clone()
        }
        Of::Own(own) => {
            let make = || {
                let glyphs = own.glyphs.clone();
                Hinter::parse(&own.known, Box::new(move |at, n| own::read(&glyphs.bytes, at, n)))
            };
            own.hinter.get_or_init(make).clone()
        }
    }
}

impl Hinter {
    fn parse(known: &Known, read: Read) -> Option<Arc<Hinter>> {
        let glyf = known.directory.find(b"glyf").filter(|_| known.directory.find(b"fvar").is_none())?;
        let program = Program::parse(&mut |tag| table(&mut |at, n| read(at, n), &known.directory, tag))?;
        Some(Arc::new(Hinter { program, read, glyf, tuned: Mutex::default() }))
    }

    /// `plain` 是一个程序也不跑；`prep` 写坏了的也不跑
    fn tuned(&self, size: Size, plain: bool, glyphs: u16) -> Arc<Tuned> {
        /// 最多留多少个字号
        const MOST: usize = 64;
        let kept = || self.tuned.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = kept().get(&(size, plain)) {
            return found.clone();
        }
        let strike = if plain { None } else { self.program.strike(size) };
        let strike = strike.unwrap_or_else(|| self.program.plain(size.ppem));
        let made = Arc::new(Tuned { strike, glyphs: Mutex::default(), advances: Advances::new(glyphs) });
        let mut kept = kept();
        if kept.len() >= MOST {
            kept.clear();
        }
        kept.entry((size, plain)).or_insert(made).clone()
    }

    /// 字形 `glyph` 调好的样子；数据坏了答 None
    fn glyph(&self, tuned: &Tuned, glyph: u16) -> Option<Arc<Glyph>> {
        /// 一个字号最多留多少个字形
        const MOST: usize = 1024;
        let kept = || tuned.glyphs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = kept().get(&glyph) {
            return found.clone();
        }
        let mut read = |at: u32, n: usize| {
            let end = u64::from(at) + n as u64;
            (end <= u64::from(self.glyf.1)).then(|| (self.read)(u64::from(self.glyf.0) + u64::from(at), n))?
        };
        let made = self.program.glyph(&tuned.strike, glyph, &mut read).map(Arc::new);
        let mut kept = kept();
        if kept.len() >= MOST {
            kept.clear();
        }
        kept.entry(glyph).or_insert(made).clone()
    }

    /// 字形 `glyph` 跑过程序以后多宽（像素）；没有这个字形、数据坏了答 None
    fn advance(&self, tuned: &Tuned, glyph: u16) -> Option<i32> {
        tuned.advances.get(glyph, || Some(self.glyph(tuned, glyph)?.pixels()))
    }
}

/// 选中的一个字体文件和它在这个字号下的样子
pub struct Picked {
    pub face: Arc<Face>,
    pub source: glyphs::Source,
    pub sized: Sized,
    /// 按真机的点阵字格排字、画字。
    pub(crate) cells: bool,
    /// 字形是彩色的图片（OpenType 的 `sbix` 表）
    pub pictures: bool,
    /// 程序自己带来的
    own: bool,
    /// 第几个字体（[`at`]）
    index: usize,
    /// 字宽要跑微调程序才知道的（[`Face::asks_program`]），头一回问字宽时挑好；None 是照表
    asked: OnceLock<Option<(Arc<Hinter>, Arc<Tuned>)>>,
    /// 顶替别的字体的（[`Face::stands`]），问过的字宽
    given: Option<Advances>,
    /// 字宽差到一个像素的字形怎么拉（[`Self::fitted`]），算过的
    fits: Mutex<HashMap<u16, Option<(f64, f64)>>>,
}

impl Picked {
    /// 字形 `glyph` 多宽（像素）
    pub fn advance(&self, glyph: u16) -> i32 {
        // fontedge.c --raster 的 tmMaxCharWidth 也是排字的上限。等宽的非空格子都一样宽。
        if self.cells {
            let width = self.face.advance(&self.sized, glyph);
            return if width != 0 && self.sized.average == self.sized.widest {
                self.sized.average
            } else {
                width.min(self.sized.widest)
            };
        }
        if let Some(given) = &self.given {
            let wide = || self.face.advance(&self.sized, glyph);
            return given.get(glyph, || Some(wide())).unwrap_or_else(wide);
        }
        let asked = self.asked.get_or_init(|| {
            let hinter = self.face.asks_program(&self.sized).then(|| hinter(self.index))??;
            let fit = self.face.fit(&self.sized, &Matrix::SAME, outline::GGO_METRICS);
            let tuned = hinter.tuned(fit.size, fit.plain, self.face.glyphs);
            Some((hinter, tuned))
        });
        let own = asked.as_ref().filter(|_| !self.face.is_linear(&self.sized, glyph));
        let own = own.and_then(|(hinter, tuned)| hinter.advance(tuned, glyph));
        own.map_or_else(|| self.face.advance(&self.sized, glyph), |w| w + i32::from(self.sized.bold))
    }

    /// 画字形 `glyph`（字宽 `width`）时横着拉多少、往右挪几个像素；`smooth` 是要不要抗锯齿。
    /// - 顶替别的字体的照它给的格子拉窄、居中（[`Face::placed`]）；
    /// - 字宽是微调程序挪过点的，CoreText 抗锯齿时画的却是没微调的轮廓：两边的宽差到一个像素的（11 像素的 Microsoft Sans Serif，
    ///   反斜杠本来 3 个、微调成 5 个），左右边照微调过的摆，不然后面空出一块（考题 edit/slash.c）。不抗锯齿的画的已经是微调过的
    pub fn way(&self, glyph: u16, width: i32, smooth: bool) -> (f64, f64) {
        let sized = &self.sized;
        let across = self.face.stretch(sized);
        // 同上。替身轮廓按实际分到的格宽缩放，不能只改 GetCharWidth 的答案。
        if self.cells && width > 0 {
            let natural = self.face.linear_advance(sized, glyph, f64::from(sized.ppem));
            if natural > 0.0 {
                return (across * f64::from(width) / natural, 0.0);
            }
        }
        if let Some((stretch, shift)) = self.face.placed(glyph) {
            let em = f64::from(sized.ppem) * across / f64::from(self.face.units.max(1));
            return (stretch * across, shift * em);
        }
        let plain_wide = || self.face.linear_advance(sized, glyph, f64::from(sized.ppem));
        if !smooth || sized.width != 0 || self.pictures || (f64::from(width) - plain_wide()).abs() < 1.0 {
            return (across, 0.0);
        }
        let mut fits = self.fits.lock().unwrap_or_else(PoisonError::into_inner);
        fits.entry(glyph).or_insert_with(|| self.fit_sides(glyph)).unwrap_or((across, 0.0))
    }

    /// 没微调的轮廓横着拉多少、再挪几个像素，左右边就到了微调过的地方；没有微调程序、什么也不画的答 None
    fn fit_sides(&self, glyph: u16) -> Option<(f64, f64)> {
        let upright = Sized { slant: false, bold: false, ..self.sized };
        let size = self.face.fit(&upright, &Matrix::SAME, outline::GGO_METRICS).size;
        let hinter = hinter(self.index)?;
        let sides = |plain: bool| {
            let steps = hinter.glyph(&hinter.tuned(size, plain, self.face.glyphs), glyph)?.steps();
            outline::sides(&steps).filter(|(left, right)| left < right)
        };
        let ((from, to), (left, right)) = (sides(true)?, sides(false)?);
        let stretch = (right - left) / (to - from);
        Some((stretch, left - from * stretch))
    }

    /// 字形 `glyph` 照程序给的 `matrix` 变过、照 `format`（GetGlyphOutlineW 的，带着 GGO_UNHINTED）调好的样子
    pub fn shape(&self, glyph: u16, matrix: &Matrix, format: u32) -> Option<Shape> {
        let fit = self.face.fit(&self.sized, matrix, format);
        let units = self.face.units_wide(glyph);
        let by_table = || (f64::from(units) * fit.across.0 + 0.5).floor() as i32;
        let traced = |steps: &[Step]| {
            let only_picture = self.pictures && outline::is_hollow(steps);
            only_picture.then(|| self.traced(glyph, fit.size.ppem)).flatten()
        };
        // 顶替别的字体的：照它给的格子摆，微调过的是照自己的宽摆的，不用
        let placed = self.face.placed(glyph);
        let to_pixels = f64::from(fit.size.ppem.0) / f64::from(self.face.units.max(1));
        let place = |steps: Vec<Step>| match placed {
            Some((stretch, shift)) => outline::spread(&steps, (stretch, shift * to_pixels)),
            None => steps,
        };
        let mut shape = match hinter(self.index) {
            Some(h) if self.face.stands() => {
                let g = h.glyph(&h.tuned(fit.size, true, self.face.glyphs), glyph)?;
                let steps = g.steps();
                let steps = traced(&steps).unwrap_or(steps);
                fit.shape(place(steps), Gaps::NONE, by_table(), units)
            }
            Some(h) => {
                let tuned = h.tuned(fit.size, fit.plain, self.face.glyphs);
                let g = h.glyph(&tuned, glyph)?;
                let steps = g.steps();
                match traced(&steps) {
                    Some(steps) => fit.shape(steps, Gaps::NONE, by_table(), units),
                    None => fit.shape(steps, g.gaps(&fit.size, &fit.rest), g.pixels(), units),
                }
            }
            None => {
                let em = f64::from(self.face.units.max(1));
                let ppem = (f64::from(fit.size.ppem.0) / em, f64::from(fit.size.ppem.1) / em);
                let drawn = self.drawn(glyph)?;
                let steps = traced(&drawn).unwrap_or_else(|| outline::scale(&drawn, ppem));
                fit.shape(place(steps), Gaps::of(4), by_table(), units)
            }
        };
        // 没变过的照 GetCharWidth32W 说的（hdmx、LTSH 也算）
        let asks = self.face.asks_program(&self.sized) && !self.face.is_linear(&self.sized, glyph);
        if *matrix == Matrix::SAME && !fit.plain && !asks {
            shape.advance = (self.advance(glyph).into(), 0.0);
        }
        Some(shape)
    }

    /// CoreText 给的字形 `glyph` 的轮廓，坐标是字体单位（不是 TrueType 轮廓的字体用）。取过就留着：程序会先问大小再要，
    /// 排字的一个字问好几遍
    fn drawn(&self, glyph: u16) -> Option<Arc<Vec<Step>>> {
        type Kept = HashMap<(usize, u16), Arc<Vec<Step>>>;
        /// 最多留多少个
        const MOST: usize = 8192;
        static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
        let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (self.index, glyph);
        if let Some(steps) = kept().get_or_insert_default().get(&key) {
            return Some(steps.clone());
        }
        let steps = Arc::new(glyphs::outline(&self.source, self.face.units, glyph)?);
        let mut kept = kept();
        let kept = kept.get_or_insert_default();
        if kept.len() >= MOST {
            kept.clear();
        }
        kept.insert(key, steps.clone());
        Some(steps)
    }

    /// 程序自己带来的字体里没有轮廓的字形（只有图的也是）：GDI 画不出来
    fn is_empty(&self, glyph: u16) -> bool {
        self.own && self.drawn(glyph).is_none_or(|steps| outline::is_hollow(&steps))
    }

    /// 只有图、没有轮廓的字形（Mac 的表情）在这个字号下的轮廓：照平放着画的那个样子（[`glyphs::draw`] 换过的深浅）描一圈。
    /// 真 Windows 的 Segoe UI Emoji 有轮廓，转过的字、GetGlyphOutlineW、BeginPath 都画得出（`glyphs/mono_*`）。
    /// `ppem` 是每 em 横着、竖着多少像素；描过的留着
    fn traced(&self, glyph: u16, ppem: (i32, i32)) -> Option<Vec<Step>> {
        type Kept = HashMap<(usize, u16, i32), Arc<Vec<Step>>>;
        /// 再大的照这么大的描完放大
        const LARGEST: i32 = 256;
        /// 最多留多少个：最大的一个几十 KB
        const MOST: usize = 256;
        static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
        let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        let drawn_at = ppem.1.clamp(1, LARGEST);
        let to_size = (f64::from(ppem.0) / f64::from(drawn_at), f64::from(ppem.1) / f64::from(drawn_at));
        let key = (self.index, glyph, drawn_at);
        if let Some(steps) = kept().get_or_insert_default().get(&key) {
            return Some(outline::scale(steps, to_size));
        }
        let run = glyphs::Run {
            source: &self.source,
            ppem: drawn_at,
            slant: false,
            bold: false,
            pictures: true,
            glyphs: &[glyphs::Placed { glyph, at: 0, way: (1.0, 0.0) }],
        };
        let wide = i32::from(self.face.units_wide(glyph)) * drawn_at / self.face.units.max(1);
        let mask = glyphs::draw(&[run], drawn_at, &glyphs::reach(drawn_at, wide, drawn_at), true)?;
        let corner = outline::Point { x: mask.left.into(), y: (drawn_at - mask.top).into() };
        let steps = Arc::new(outline::trace(&mask.alpha, mask.width, corner));
        let mut kept = kept();
        let kept = kept.get_or_insert_default();
        if kept.len() >= MOST {
            kept.clear();
        }
        kept.insert(key, steps.clone());
        Some(outline::scale(&steps, to_size))
    }

    /// 字体文件里的一张表（GetFontData）；`None` 是没有这张表
    pub fn table(&self, tag: &[u8; 4]) -> Option<Vec<u8>> {
        at(self.index)?.handed_table(tag)
    }

    /// 算 OUTLINETEXTMETRICW 要的（[`Outline`]）；字体文件开不了的都是空的
    pub fn outline(&self) -> Arc<Outline> {
        at(self.index).and_then(|of| of.outline()).unwrap_or_default()
    }

    /// 整个字体文件：多大、怎么读里头的一段、这一套从第几个字节起（不是字体集的 `None`）。
    /// 不先读进来：Mac 的表情字体将近 200 MB
    pub fn file(&self) -> Option<(u64, Read, Option<u32>)> {
        let of = at(self.index)?;
        let (size, read) = of.handed_file()?;
        Some((size, read, of.directory.start))
    }

    /// 这个字体的号（[`numbered`] 认它），和字体集里排第几个
    pub fn number(&self) -> (u32, u16) {
        let number = match self.index.checked_sub(own::FIRST) {
            Some(own) => OWN_NUMBER | own as u32,
            None => self.index as u32 + 1,
        };
        (number, at(self.index).map_or(0, |of| of.directory.place))
    }
}

/// 程序自己带来的字体，号的最高一位是 1；装好的从 1 起
const OWN_NUMBER: u32 = 1 << 31;

/// 号是 `number`（[`Picked::number`]）的字体：文件在 Mac 上哪里（内存里来的是空的）、是不是装好的、多大、怎么读里头的一段
pub fn numbered(number: u32) -> Option<(PathBuf, bool, (u64, Read))> {
    let i = match number & OWN_NUMBER {
        0 => (number as usize).checked_sub(1)?,
        _ => own::FIRST + (number & !OWN_NUMBER) as usize,
    };
    let of = at(i)?;
    Some((of.path.clone(), matches!(of, Of::Installed(_)), of.handed_file()?))
}

/// 第 `i` 个字体照 `lf` 用时的样子；`like` 是照哪个 Windows 字体的度量（[`standing`]），没有照它自己
fn pick(i: usize, lf: &LogFont, like: Option<&'static Measures>) -> Option<Picked> {
    let face = like.map_or_else(|| face_of(i), |m| standing(i, m))?;
    let sized = face.size(lf);
    let of = at(i)?;
    let source = of.source();
    // 从字节建的画的是轮廓（[`glyphs::Data`]）
    let pictures = matches!(source, glyphs::Source::Installed(_)) && of.directory.find(b"sbix").is_some();
    let own = matches!(of, Of::Own(_));
    let given = face.stands().then(|| Advances::new(face.glyphs));
    let (asked, fits) = (OnceLock::new(), Mutex::default());
    Some(Picked { source, face, sized, cells: false, pictures, own, index: i, asked, given, fits })
}

/// 程序要的字体在 Mac 上是哪个
pub struct Chosen {
    /// GetTextFaceW 答的名字
    pub name: String,
    pub main: Picked,
    lf: LogFont,
    first: Option<First>,
    fallbacks: OnceLock<Vec<Picked>>,
    like: Option<&'static Measures>,
    supplement: OnceLock<Supplement>,
    ranges: OnceLock<Box<[u8]>>,
}

/// glyphs/standin 的 W 行。真机在选中的字体里找得到、有实测宽度，主替身却没有的字，
/// 从本机的其他轮廓字体补。按码点排，字形号从 0xfffe 倒着编，避开主字体、First 和 0xffff。
#[derive(Default)]
struct Supplement {
    fonts: Vec<Picked>,
    glyphs: Vec<(u32, usize, u16)>,
}

/// 0 是主字体，后面留给 First 和 FALLBACK，再往后是补的字。
const SUPPLEMENT: usize = 2 + FALLBACK.len();

/// 顶着 Windows 字体的那个 Mac 字体里，有一类字没有，或者不是那个样子：这一类先到 `family` 里找，不看主字体。
/// 它是 [`Chosen::fallbacks`] 的头一个，它的字形号接在主字体的后面编（[`Chosen::glyph_of`]）
struct First {
    family: &'static str,
    /// 照哪个 Windows 字体的度量
    like: Option<&'static Measures>,
    is: fn(u32) -> bool,
}

/// 它的私用区里有图标，和「Segoe MDL2 Assets」里同一个码点的一样（文档「Segoe MDL2 Assets icons」的 E0-、E1- 那些老码点）。
/// Mac 上顶它的字体没有这些，从 [`ICONS`] 拿
const SYMBOL: &str = "Segoe UI Symbol";

/// 真 Windows 的这个字体里有西文，和 Segoe UI 的一样宽（`glyphs/mono_wide_*`）。Mac 的表情字体里空格、数字、「#」「*」
/// 都有表情那么宽，字母没有
const EMOJI_ASKED: &str = "Segoe UI Emoji";

/// 真 Windows 的 Segoe UI Emoji 有的西文和标点（问的 GetFontUnicodeRanges）。「©」「®」是图，不算
fn is_letter(code: u32) -> bool {
    matches!(code, 0x20..=0x7E | 0xA0..=0xA8 | 0xAA..=0xAD | 0xAF..=0xFF | 0x131 | 0x141..=0x142 | 0x152..=0x153)
        || matches!(code, 0x160..=0x161 | 0x178 | 0x17D..=0x17E | 0x192 | 0x2C6..=0x2C7 | 0x2C9 | 0x2D8..=0x2DD)
        || matches!(code, 0x2002..=0x2003 | 0x2005 | 0x2013..=0x2014 | 0x2018..=0x201A | 0x201C..=0x201E)
        || matches!(code, 0x2020..=0x2022 | 0x2026 | 0x2030 | 0x2039..=0x203A | 0x2044 | 0x20AC | 0xFB01..=0xFB02)
}

/// 真 Windows 的 Segoe UI Symbol 在私用区里有的图标（问的 GetFontUnicodeRanges：到 E2FE 为止，E700 往后没有）
fn is_symbol_icon(code: u32) -> bool {
    matches!(code, 0xE000..=0xE2FF)
}

/// 箭头、图形、表情这些。真 Windows 按字写它们时不用程序自己带来的字体，换成系统的（自己造的字体里七十几个字挨个问的；
/// 「€」「〰」「㊗」、私用区的照用）
fn is_drawing(code: u32) -> bool {
    matches!(code, 0x203C | 0x2100..=0x2BFF | 0x1F000..=0x1FAFF)
}

/// 私用区（Unicode 的「Private Use Area」）：放什么由每个字体自己定，别的字体里同一个码点是别的东西
fn is_private(code: u32) -> bool {
    matches!(code, 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD)
}

impl Chosen {
    fn supplement(&self) -> &Supplement {
        self.supplement.get_or_init(|| {
            let mut extra = Supplement::default();
            let Some(m) = self.like else { return extra };
            let reserved = self.first.as_ref().and_then(|_| self.fallbacks().first()).map_or(0, |p| p.face.glyphs);
            let room = u16::MAX.saturating_sub(self.main.face.glyphs).saturating_sub(reserved);
            let lf = LogFont { height: -self.main.sized.ppem, ..self.lf };
            let mut need = self.main.face.needed_glyphs().to_vec();
            if let Some(first) = &self.first {
                need.retain(|&c| !(first.is)(c));
            }
            // 只借已安装的字体。程序带的同名字体不能改变这个系统字体的字形号。
            for family in [
                "Arial",
                "Times New Roman",
                "STIX Two Math",
                "Apple Symbols",
                "Arial Unicode MS",
                "Helvetica Neue",
                "Menlo",
                "STIXGeneral",
                "Lucida Grande",
                "Noto Sans",
            ] {
                if need.is_empty() || extra.glyphs.len() >= usize::from(room) {
                    break;
                }
                let Some(index) = installed_member(family, weight_of(&lf), lf.italic != 0) else { continue };
                if index == self.main.index {
                    continue;
                }
                let Some(face) = face_of(index) else { continue };
                if !need.iter().any(|&c| face.glyph(c) != 0) {
                    continue;
                }
                let Some(mut font) = pick(index, &lf, Some(m)) else { continue };
                // W 行已经是所选字重的宽，不能再给借来的常规体加一个像素。
                font.sized.bold = self.main.sized.bold;
                let which = SUPPLEMENT + extra.fonts.len();
                need.retain(|&c| {
                    let glyph = face.glyph(c);
                    if glyph == 0 || font.face.needed_glyphs().binary_search(&c).is_ok() {
                        return true;
                    }
                    extra.glyphs.push((c, which, glyph));
                    false
                });
                if extra.glyphs.last().is_some_and(|&(_, n, _)| n == which) {
                    extra.fonts.push(font);
                }
            }
            extra.glyphs.sort_unstable();
            extra.glyphs.truncate(usize::from(room));
            extra
        })
    }

    /// 只查真机给过宽度的字。普通替换（例如西文字体里写汉字）不算它自己的字。
    fn added(&self, code: u32) -> Option<u16> {
        self.main.face.needed_glyphs().binary_search(&code).ok()?;
        let i = self.supplement().glyphs.binary_search_by_key(&code, |g| g.0).ok()?;
        Some(0xfffe - i as u16)
    }

    /// 度量（[`base_nt::font::text_metrics`] 用的）
    pub fn sized(&self) -> &Sized {
        &self.main.sized
    }

    /// 没有的字去找的那几个：字号和主字体一样
    fn fallbacks(&self) -> &[Picked] {
        self.fallbacks.get_or_init(|| {
            let lf = LogFont { height: -self.main.sized.ppem, ..self.lf };
            let italic = self.lf.italic != 0;
            let first = self.first.as_ref().map(|first| (first.family, first.like));
            first
                .into_iter()
                .chain(FALLBACK.iter().map(|family| (*family, None)))
                .filter_map(|(family, like)| pick(member(family, weight_of(&self.lf), italic)?, &lf, like))
                .collect()
        })
    }

    /// 一串 UTF-16 的字（或 `glyph_index` 时是字形号）每个摆成：用哪个字体（0 是主字体，往后是 [`Self::fallbacks`]）、字形号、多宽。
    /// 代理对的后一半宽是 0、不画
    pub fn layout(&self, units: &[u16], glyph_index: bool) -> Vec<(usize, u16, i32)> {
        let main = &self.main;
        if glyph_index {
            let of = |&glyph: &u16| {
                let (which, glyph) = self.resolve(glyph);
                (which, glyph, self.picked(which).advance(glyph))
            };
            return units.iter().map(of).collect();
        }
        let mut out = Vec::with_capacity(units.len());
        for c in char::decode_utf16(units.iter().copied()) {
            let (code, wide) = match c {
                Ok(c) => (c as u32, c.len_utf16() == 2),
                Err(e) => (u32::from(e.unpaired_surrogate()), false),
            };
            let private = is_private(code);
            let first = self.first.as_ref().is_some_and(|first| (first.is)(code));
            let mut found = (0, if first { 0 } else { main.face.glyph(code) });
            if !first {
                if let Some(glyph) = self.added(code) {
                    found = self.resolve(glyph);
                }
            }
            if found.1 != 0 && is_drawing(code) && self.picked(found.0).is_empty(found.1) {
                found.1 = 0;
            }
            if found.1 == 0 && code >= 0x20 && (first || !private) {
                // 私用区的不到别的字体里找：真 Windows 也不找（`glyphs/families_*` 的 icons_map_*_e700），找来的是不相干的图
                let among = if private { 1 } else { usize::MAX };
                if let Some((i, g)) = self
                    .fallbacks()
                    .iter()
                    .take(among)
                    .enumerate()
                    .find_map(|(i, p)| Some((i + 1, p.face.glyph(code))).filter(|f| f.1 != 0))
                {
                    found = (i, g);
                }
            }
            let picked = self.picked(found.0);
            out.push((found.0, found.1, picked.advance(found.1)));
            if wide {
                out.push((found.0, 0, 0));
            }
        }
        out
    }

    /// 字 `code` 的字形号（GetGlyphIndicesW 答的），这个字体没有答 0。先问的那个字体（[`First`]）里的接在主字体后面编，
    /// 程序拿着它来画、来问宽时 [`Self::resolve`] 认得回来
    pub fn glyph_of(&self, code: u32) -> u16 {
        let first = self.first.as_ref().filter(|first| (first.is)(code)).and_then(|_| self.fallbacks().first());
        let Some(first) = first else {
            return self.added(code).unwrap_or_else(|| self.main.face.listed_glyph(code));
        };
        let glyph = Some(first.face.glyph(code)).filter(|&g| g != 0);
        // 0xFFFF 是「没有」
        glyph.and_then(|g| self.main.face.glyphs.checked_add(g)).filter(|&g| g != u16::MAX).unwrap_or(0)
    }

    /// 文档「GetFontUnicodeRanges」：只问选中的字体。和 GetGlyphIndicesW 一样算进替身自带的那部分，
    /// 不把排字时临时借来的字算进去。常见的先问大小再取表只算一次，增删字体时跟着 choose 的结果一起换。
    pub(crate) fn unicode_ranges(&self) -> &[u8] {
        self.ranges.get_or_init(|| {
            let set = if self.first.is_some() || self.like.is_some() && !self.supplement().glyphs.is_empty() {
                font::glyph_set(|c| self.glyph_of(c))
            } else {
                self.main.face.glyph_set()
            };
            set.into_boxed_slice()
        })
    }

    /// 字形号 `glyph` 是第几个字体（同 [`Self::picked`]）里的几号
    pub fn resolve(&self, glyph: u16) -> (usize, u16) {
        if glyph >= self.main.face.glyphs && glyph != u16::MAX && self.like.is_some() {
            if let Some(&(_, which, g)) = self.supplement().glyphs.get(usize::from(0xfffe - glyph)) {
                return (which, g);
            }
        }
        let more = glyph.checked_sub(self.main.face.glyphs).filter(|_| self.first.is_some());
        match more.filter(|&g| self.fallbacks().first().is_some_and(|p| g < p.face.glyphs)) {
            Some(g) => (1, g),
            None => (0, glyph),
        }
    }

    /// [`Self::layout`] 给的第几个字体
    pub fn picked(&self, which: usize) -> &Picked {
        if which >= SUPPLEMENT {
            return self.supplement().fonts.get(which - SUPPLEMENT).unwrap_or(&self.main);
        }
        which.checked_sub(1).and_then(|i| self.fallbacks().get(i)).unwrap_or(&self.main)
    }
}

fn weight_of(lf: &LogFont) -> i32 {
    if lf.weight <= 0 {
        font::FW_NORMAL
    } else {
        lf.weight
    }
}

/// 顶上来的 Windows 字体，粗的那个的完整名后面这一截
const BOLD: &str = " Bold";

/// 完整名（「Arial Bold」，不分大小写）是 `name` 的：家族在 Windows 上叫什么、是哪个。顶上来的 Windows 字体列出来只有平常的和粗的
/// （[`listed_substitute`]），粗的也认得出
fn full_named(name: &str) -> Option<(String, usize)> {
    let own = own::all();
    let want = Wanted::new(name);
    let mine = called(&own, &want, Called::Full).first().map(|&k| own[k].0);
    if let Some(i) = mine.or_else(|| called(known(), &want, Called::Full).first().copied()) {
        return Some((at(i)?.naming.family.clone(), i));
    }
    let at = name.len().checked_sub(BOLD.len())?;
    let family = name.get(..at).filter(|_| name[at..].eq_ignore_ascii_case(BOLD))?;
    match substitute(family) {
        Some((names, families, Font(_, true, _))) => {
            let i = families.iter().find_map(|f| member(f, font::FW_BOLD, false))?;
            Some((names[0].to_string(), i))
        }
        _ => None,
    }
}

// 真 Windows fontedge.c 的 list20～24、face/Arial CE：字符集别名列出来带后缀，
// GetTextFaceW 答本名。顺序也是老接口在每个样式下列别名的顺序。
const CHARSET_NAMES: [(&str, u8); 5] = [("Baltic", 186), ("CE", 238), ("CYR", 204), ("Greek", 161), ("TUR", 162)];

fn alias_charset(name: &str) -> Option<u8> {
    let (_, suffix) = name.rsplit_once(' ')?;
    CHARSET_NAMES.iter().find(|(s, _)| suffix.eq_ignore_ascii_case(s)).map(|(_, set)| *set)
}

/// 照 Windows 的替换表、Mac 上有的字体挑一个
fn choose_now(lf: &LogFont) -> Option<Chosen> {
    let raw = lf.face_name();
    let asked = raw.trim();
    // 竖排用的「@字体名」：字还没有转过来，先照横的画
    let (vertical, asked) = match asked.strip_prefix('@') {
        Some(rest) => ("@", rest),
        None => ("", asked),
    };
    let (weight, italic) = (weight_of(lf), lf.italic != 0);
    // 图形字体只在没说字符集、明说要符号的时候给，要 ANSI、日文的当没有这个字体；Symbol 要什么都给
    // （真 Windows 的 `Window/marlett_*_cs0`、`_cs128`）
    let any_set = matches!(lf.char_set, font::DEFAULT_CHARSET | font::SYMBOL_CHARSET);
    let fits = |&i: &usize| any_set || !at(i).is_some_and(|of| of.is_pictures());
    let family = |i: usize| at(i).map(|k| k.naming.family.clone()).unwrap_or_default();
    // 叫 `asked` 的：答给程序的名字、是哪个；`real` 是真装了的那个
    let called = |asked: &str, real: Option<usize>| match substitute(asked) {
        // 真装了这个字体的用它自己
        Some((_, _, Font(..))) if exists(asked) => real.map(|i| (family(i), i)),
        Some((_, families, Alias)) if alias_charset(asked).is_some() => {
            families.iter().find_map(|f| member(f, weight, italic)).map(|i| (family(i), i))
        }
        Some((names, families, _)) => {
            families.iter().find_map(|f| member(f, weight, italic)).map(|i| (names[0].to_string(), i))
        }
        None => real.map(|i| (family(i), i)),
    };
    let real = installed(|name| member(name, weight, italic), &raw).filter(fits);
    let whole = || full_named(raw.trim()).filter(|(_, i)| fits(i));
    // `shown`：GetTextFaceW 答的，照完整名要的就是程序写的那个名字（考题 fullname.c）
    let (name, i, shown) = match called(asked, real) {
        Some((name, i)) => (format!("{vertical}{name}"), i, None),
        None => match whole() {
            Some((name, i)) => (format!("{vertical}{name}"), i, Some(raw.trim().to_string())),
            None => {
                // 程序自己带来的 Arial 不顶这个（Window/memfont_arial 的 unknown）
                let real = |name: &str| installed_member(name, weight, italic);
                let instead = font::stand_in(lf.char_set, lf.pitch_and_family);
                let arial = || real("Arial").or_else(|| (!known().is_empty()).then_some(0)).map(|i| (family(i), i));
                let (name, i) = called(instead, real(instead)).or_else(arial)?;
                (name, i, None)
            }
        },
    };
    // 照完整名要的，粗细、斜不斜跟着那个字体：缺的字到别的字体里找时也照它
    let own = at(i).filter(|_| shown.is_some());
    let own = own.map_or((0, false), |of| (of.naming.weight, of.naming.italic));
    let (weight, italic) = (weight.max(own.0), italic || own.1);
    let lf = &if shown.is_some() { LogFont { weight, italic: italic.into(), ..*lf } } else { *lf };
    let system = name == "System";
    // 系统字体在 Windows 上是点阵字体，只有一个字号，Mac 上没有：Microsoft Sans Serif 字高 16 加粗以后高、上、下、平均宽都一样，
    // 别的几样照真 Windows 的 Window/text_metrics_system；要多大都是这个字号（Window/text_faces）
    // 库存的 SYSTEM_FONT 带着 lfWidth 7，点阵字体不照它横着拉
    let sized_as = if system { LogFont { height: 16, width: 0, weight: font::FW_BOLD, ..*lf } } else { *lf };
    let plain = name.trim_start_matches('@');
    // 真装了这个字体的照它自己；Mac 上有、只是老一版的（Tahoma）照新的行高、末字补上缺字，程序自己带来的不改
    let instead = matches!(substitute(plain), Some((_, _, Font(..)))) && !exists(plain);
    let asked_like = if instead { plain.to_string() } else { family(i) };
    let like = standin::measures(&asked_like, weight, italic);
    let like = like.filter(|m| instead != m.same && (instead || matches!(at(i), Some(Of::Installed(_)))));
    let mut main = pick(i, &sized_as, like)?;
    if system {
        main.sized.widest = 14;
        main.sized.last = 8482;
        main.sized.default_char = 8364;
        main.sized.pitch_and_family = font::FF_SWISS | font::TMPF_FIXED_PITCH;
    } else if is_raster(&name) {
        main.sized.pitch_and_family &= !OUTLINED;
        // 真 Windows fontedge.c --raster 和文档 LOGFONTW、TEXTMETRICW：只套在量过的常规档。
        // 竖向按字高减内部行距画，横向按平均宽拉。未量的字号、粗斜和自定宽仍用替身。
        if let Some((_, _, Cells(cells, _))) = substitute(&name) {
            let matches = |c: &&Cell| lf.height == c.height && (lf.width == 0 || lf.width == c.average);
            if let Some(c) = cells.iter().find(matches).filter(|_| weight == font::FW_NORMAL && !italic && !main.own) {
                main.cells = true;
                main.sized = Sized {
                    ppem: c.height - c.leading,
                    ascent: c.ascent,
                    descent: c.height - c.ascent,
                    width: c.average,
                    average: c.average,
                    widest: c.widest,
                    ..main.sized
                };
            }
        }
    }
    let has = |family: &&'static str| member(family, weight, italic).is_some();
    let first = match name.as_str() {
        SYMBOL if !exists(SYMBOL) => Some(First { family: ICONS_FAMILY, like: None, is: is_symbol_icon }),
        EMOJI_ASKED if !exists(EMOJI_ASKED) => {
            let letters = substitute("Segoe UI").and_then(|(_, families, _)| families.iter().copied().find(has));
            let like = standin::measures("Segoe UI", weight, italic);
            letters.map(|family| First { family, like, is: is_letter })
        }
        _ => None,
    };
    let first = first.filter(|first| has(&first.family));
    Some(Chosen {
        name: shown.unwrap_or(name),
        main,
        lf: sized_as,
        first,
        like,
        supplement: OnceLock::new(),
        fallbacks: OnceLock::new(),
        ranges: OnceLock::new(),
    })
}

/// 程序要的字体（[`LogFont`]）在 Mac 上是哪个；挑过的留着。一个字体也认不出答 None
pub fn choose(lf: &LogFont) -> Option<Arc<Chosen>> {
    /// 挑的时候程序自己带来的字体改过几回，挑过的
    type Kept = (u64, HashMap<LogFont, Arc<Chosen>>);
    static CHOSEN: Mutex<Option<Kept>> = Mutex::new(None);
    let chosen = || CHOSEN.lock().unwrap_or_else(PoisonError::into_inner);
    let changes = own::changes();
    if let Some(found) = chosen().as_ref().filter(|kept| kept.0 == changes).and_then(|kept| kept.1.get(lf)) {
        return Some(found.clone());
    }
    let made = Arc::new(choose_now(lf)?);
    let mut kept = chosen();
    let kept = kept.get_or_insert_default();
    // 加了、拿走了自己带来的字体，早就建好的 HFONT 也重挑（Window/memfont_use、_remove 的 early）；程序一直建新字号的也不会越攒越多
    if kept.0 < changes || kept.1.len() >= 4096 {
        *kept = (changes, HashMap::new());
    }
    if kept.0 == changes {
        kept.1.insert(*lf, made.clone());
    }
    Some(made)
}

/// 列字体时的字号：真 Windows 列的是每 em 32 个像素（Window/fontlist_arial_regular：字高 36，内部行距 4）
const LISTED_EM: i32 = 32;

// Window/memfont_file_0：同一文件的字体一起加、一起撤。列举从头到尾都用同一批，
// 否则拿到编号后再查活表，另一条线程卸载时会只列出文件的前几个字体。
type Snapshot<'a> = &'a [(usize, Arc<own::Own>)];

/// 第 `i` 个字体列出来的样子（算过的留着）
fn listed(own: Snapshot<'_>, i: usize) -> Option<Listed> {
    static LISTED: OnceLock<Vec<OnceLock<Option<Listed>>>> = OnceLock::new();
    let of = if i < own::FIRST {
        Of::Installed(known().get(i)?)
    } else {
        // enumerable 按加入顺序，编号只增不复用。
        let k = own.binary_search_by_key(&i, |f| f.0).ok()?;
        Of::Own(own[k].1.clone())
    };
    match &of {
        Of::Own(own) => own.row.get_or_init(|| row(&of)).clone(),
        Of::Installed(_) => {
            let all = LISTED.get_or_init(|| known().iter().map(|_| OnceLock::new()).collect());
            all.get(i)?.get_or_init(|| row(&of)).clone()
        }
    }
}

/// 只读算度量要的几张小表：几百个字体一口气列，每个字多宽、有哪些字用不上
fn row(k: &Of) -> Option<Listed> {
    let face = k.parse(&mut |tag| match tag {
        b"hmtx" => Some(Vec::new()),
        // VDMX 也不看：真 Windows 列的字高照 usWinAscent、usWinDescent 直接算（Window/fontlist_arial_bold）
        b"cmap" | b"hdmx" | b"VDMX" => None,
        _ => k.table(tag),
    })?;
    let asked = LogFont { height: -LISTED_EM, italic: k.naming.italic.into(), ..LogFont::default() };
    let cell = face.win_ascent + face.win_descent;
    let mut sized = face.size(&asked);
    // 真 Windows 列的字高是上下一起四舍五入，下面那半自己四舍五入，上面是剩下的（Window/fontlist_courier_new_numbers：
    // 26.6 加 9.6 是 26 加 10，fontlist_times_numbers：28.5 加 6.9 是 28 加 7）
    sized.ascent = (cell * LISTED_EM * 2 + face.units) / (face.units * 2) - sized.descent;
    Some(Listed {
        family: k.naming.family.clone(),
        full: k.full.clone(),
        style: k.style.clone(),
        raster: false,
        sized,
        units: face.units,
        cell,
        average: face.average,
        signature: k.signature,
        signed: k.signed,
    })
}

/// 叫 `name` 的替换字体列出来的样子：顶上来的字体换成 Windows 的名字。真字体有 Regular，顶上来的有粗的文件时还有 Bold；
/// 别名照被替换的那个字体有几个样式列几个；点阵字体一个字高一条，样式是空的
fn listed_substitute(own: Snapshot<'_>, name: &str, families: &[&str], kind: Kind) -> Vec<(Listed, Option<u8>)> {
    let Some(family) = families.iter().find(|f| installed_member(f, font::FW_NORMAL, false).is_some()) else {
        return Vec::new();
    };
    let named = |found: &Listed| Listed { family: name.to_string(), ..found.clone() };
    match kind {
        Alias => {
            members(own, family).into_iter().filter_map(|i| listed(own, i)).map(|found| (named(&found), None)).collect()
        }
        Cells(cells, alias) => cells
            .iter()
            .filter_map(|c| {
                let lf = LogFont { height: c.height, width: c.average, weight: font::FW_NORMAL, ..LogFont::default() };
                let chosen = choose(&lf.with_face(name))?;
                let sized = *chosen.sized();
                let (family, full) = (name.to_string(), alias.unwrap_or(name).to_string());
                chosen.main.cells.then_some((
                    Listed { family, full, raster: true, sized, ..Listed::default() },
                    Some(font::ANSI_CHARSET),
                ))
            })
            .collect(),
        Raster(heights, _) | RasterAlias(heights) => {
            let char_set = if let Raster(_, char_set) = kind { char_set } else { font::ANSI_CHARSET };
            let sized = |&height: &i32| {
                let lf = LogFont { height, ..LogFont::default() }.with_face(name);
                let mut sized = *choose(&lf)?.sized();
                sized.ascent = height - sized.descent;
                let (family, full) = (name.to_string(), name.to_string());
                Some((Listed { family, full, raster: true, sized, ..Listed::default() }, Some(char_set)))
            };
            heights.iter().filter_map(sized).collect()
        }
        Font(code_pages, has_bold, pitch_and_family) => {
            let regular = installed_member(family, font::FW_NORMAL, false);
            let bold = installed_member(family, font::FW_BOLD, false).filter(|&i| {
                let heavy = at(i).is_some_and(|k| k.naming.weight >= font::FW_SEMIBOLD);
                has_bold && Some(i) != regular && heavy
            });
            let mut out = Vec::new();
            for (i, style, weight) in [(regular, "Regular", font::FW_NORMAL), (bold, "Bold", font::FW_BOLD)] {
                let Some(found) = i.and_then(|i| listed(own, i)) else { continue };
                let mut made = named(&found);
                made.style = style.to_string();
                made.full = if weight == font::FW_BOLD { format!("{name}{BOLD}") } else { name.to_string() };
                made.sized.weight = weight;
                if pitch_and_family != 0 {
                    made.sized.pitch_and_family = pitch_and_family;
                }
                let pages = if code_pages == 0 { made.code_pages() | 1 } else { code_pages };
                made.signature[16..20].copy_from_slice(&pages.to_le_bytes());
                out.push((made, None));
            }
            out
        }
    }
}

/// 家族 `family` 的每个样式：照真 Windows 的次序，平常的、粗的、粗斜的、斜的（Window/fontlist_arial）
fn members(own: Snapshot<'_>, family: &str) -> Vec<usize> {
    let mut found = styles(known(), family);
    found.extend(styles(own, family).into_iter().map(|k| own[k].0));
    found
}

fn styles<T: Named>(all: &[T], family: &str) -> Vec<usize> {
    let mut found = called(all, &Wanted::new(family), Called::Family);
    found.sort_by_key(|&i| {
        let naming = &all[i].known().naming;
        match (naming.weight >= font::FW_SEMIBOLD, naming.italic) {
            (false, false) => 0,
            (true, false) => 1,
            (true, true) => 2,
            (false, true) => 3,
        }
    });
    found
}

/// 名字「.」开头的是 Mac 界面自己用的，Mac 的字体菜单里也不列。SFNS.ttf 的家族名各种语言叫「System Font」，
/// PostScript 名才是「.SFNS-Regular」，两个都看
fn is_hidden(naming: &font::Naming) -> bool {
    naming.family.starts_with('.') || naming.postscript.starts_with('.')
}

/// 里头全是 [`is_hidden`] 的文件（SFNS.ttf、LastResort.otf）：不摆进 `C:\windows\Fonts`，不登记。程序选不到它们；
/// 自己扫这个文件夹的（带 fontconfig 的 GTK 程序）却会把每个字形读一遍，头一个有几百种变体，第二个每个字符都有一格，
/// Synfig 头一次开花 77 秒，连同挪文件位置那处（ADR 0408）一起改完是 33 秒
fn hidden_files(all: &[Known]) -> std::collections::HashSet<&Path> {
    let mut files: HashMap<&Path, bool> = HashMap::new();
    for k in all {
        *files.entry(&k.path).or_insert(true) &= is_hidden(&k.naming);
    }
    files.into_iter().filter_map(|(path, hidden)| hidden.then_some(path)).collect()
}

/// 不给名字时列哪些家族：每个家族头一个字体的下标。31 个字以后才不同的算一个家族（[`Wanted`]），真 Windows 也只列一条
fn families<T: Named>(all: &[T]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    (0..all.len())
        .filter(|&i| {
            let naming = &all[i].known().naming;
            let family = &naming.family;
            // Mac 界面自己用的不给人选（[`is_hidden`]）；和点阵字体重名的（Courier）列过了；在 Windows 上是别名的
            // （Helvetica）只有明着要才列
            let taken = matches!(substitute(family), Some((.., kind)) if !matches!(kind, Font(..)));
            !is_hidden(naming) && seen.insert(cut(family, NAME_ROOM)) && !taken
        })
        .collect()
}

/// 真有这个家族：装好的，或者程序自己带来的（列不出来的也算）
fn exists(family: &str) -> bool {
    !styles(known(), family).is_empty() || !styles(&own::all(), family).is_empty()
}

/// 同 [`member`]，只在装好的里头挑：列字体、登记表用，程序自己带来的不顶替
fn installed_member(family: &str, weight: i32, italic: bool) -> Option<usize> {
    closest(known(), family, weight, italic)
}

/// `NtGdiEnumFonts`（文档「EnumFontFamiliesExW」）给程序的一条条，接在一起（[`Listed::entry`]）。`name` 是空的列每个家族一个样式，
/// 不然列叫这个名字（家族名、全名，哪种语言都行，一个字都不能多）的每个样式；每个样式照 `wanted` 一种字符集一条。
/// 名字前面带 `@` 的是竖排的，中日韩的字体才有
pub fn enumerate(name: &str, wanted: u8) -> Arc<Vec<u8>> {
    entries(name, wanted, false)
}

/// Window/fontlist_families_all、_families_arial、_fonts_arial：老接口一个样式只列一次，
/// 点名列的还带别名。与补丁 0373 配对，和 Ex 分开。
pub fn family_list(name: &str) -> Arc<Vec<u8>> {
    entries(name, font::DEFAULT_CHARSET, true)
}

/// gdi32 先给 32 条的地方，放不下就照答的大小再来。只留全列的两份，装好的字体和
/// [`known`] 一样在进程里不变。程序加、撤字体照 [`choose`] 用修改次数认，换过的不再用。
fn entries(name: &str, wanted: u8, old: bool) -> Arc<Vec<u8>> {
    type Building = Arc<OnceLock<Arc<Vec<u8>>>>;
    type List = Mutex<Option<(u64, Building)>>;
    static OLD: List = Mutex::new(None);
    static EX: List = Mutex::new(None);
    if !name.is_empty() || wanted != font::DEFAULT_CHARSET {
        return Arc::new(list_now(name, wanted, old));
    }
    let kept = if old { &OLD } else { &EX };
    // 同一版名单只算一次。换版时另开一份，旧的即使更晚算完也写不到新的一份里。
    // 松开锁再读字体或等另一条线程算完。
    let building = {
        let mut slot = kept.lock().unwrap_or_else(PoisonError::into_inner);
        let changes = own::changes();
        let (at, cell) = slot.get_or_insert_with(|| (changes, Building::default()));
        if *at != changes {
            *at = changes;
            *cell = Building::default();
        }
        if let Some(data) = cell.get() {
            return data.clone();
        }
        cell.clone()
    };
    building.get_or_init(|| Arc::new(list_now(name, wanted, old))).clone()
}

fn list_now(name: &str, wanted: u8, old: bool) -> Vec<u8> {
    let own = own::enumerable();
    let mut out = Vec::new();
    let mut add = |one: &Listed, char_set: Option<u8>| {
        let scripts = match char_set {
            Some(own) if wanted == own || wanted == font::DEFAULT_CHARSET => font::scripts(1, own),
            Some(_) => Vec::new(),
            // 符号字体明着叫它的名字，要 ANSI 也给；没给名字的不给（Window/fontlist_symbol_*、fontlist_all_ansi）
            None if name.is_empty() && wanted == font::ANSI_CHARSET => {
                font::scripts(one.code_pages(), wanted).into_iter().filter(|s| s.char_set == wanted).collect()
            }
            None => font::scripts(one.code_pages(), wanted),
        };
        if old {
            // Window/fontlist_families_all、fontedge.c 的 list20～24：按完整名点名也列家族别名。
            // 按字符集别名要的，每行家族名都用这个别名，首行用指定的字符集。
            let requested = alias_charset(name).filter(|_| matches!(substitute(name), Some((.., Alias))));
            let family = if requested.is_some() {
                one.family.rsplit_once(' ').map_or(one.family.as_str(), |p| p.0)
            } else {
                &one.family
            };
            if let Some(script) = scripts.first() {
                out.extend(one.entry(font::Script { bit: u16::MAX, char_set: requested.unwrap_or(script.char_set) }));
            }
            if !name.is_empty() && matches!(family, "Arial" | "Times New Roman" | "Courier New") {
                let mut alias = |label: String, set| {
                    if let Some(script) = scripts.iter().find(|s| s.char_set == set) {
                        let family = if requested.is_some() { one.family.clone() } else { label };
                        out.extend(Listed { family, ..one.clone() }.entry(*script));
                    }
                };
                if family == "Arial" {
                    alias("Arabic Transparent".into(), 0);
                }
                for (suffix, set) in CHARSET_NAMES {
                    alias(format!("{family} {suffix}"), set);
                }
            }
            return;
        }
        for script in scripts {
            out.extend(one.entry(script));
        }
    };
    let upright =
        |one: &Listed| Listed { family: format!("@{}", one.family), full: format!("@{}", one.full), ..one.clone() };
    let asian = |one: &Listed| one.code_pages() & font::CSB_ASIAN != 0;
    if name.is_empty() {
        for (names, families, kind) in SUBSTITUTES.iter().filter(|(.., kind)| !is_alias(*kind)) {
            // 真装了这个字体的，下面列它自己
            if matches!(kind, Font(..)) && !members(&own, names[0]).is_empty() {
                continue;
            }
            let all = listed_substitute(&own, names[0], families, *kind);
            if let Some((one, char_set)) = all.first() {
                add(one, *char_set);
                if asian(one) {
                    add(&upright(one), *char_set);
                }
            }
        }
        let mut each = |family: &String, i: Option<usize>| {
            let Some(one) = i.and_then(|i| listed(&own, i)) else { return };
            // 换成这个家族自己的名字：合起来的家族名对上的可能是别的家族
            let one = &Listed { family: family.clone(), ..one };
            add(one, None);
            if asian(one) {
                add(&upright(one), None);
            }
        };
        for i in families(known()) {
            let family = &known()[i].naming.family;
            each(family, installed_member(family, font::FW_NORMAL, false));
        }
        // 程序从文件里加的（Window/memfont_file_0、_10）
        for i in families(&own) {
            let family = &own[i].known().naming.family;
            if styles(known(), family).is_empty() {
                each(family, closest(&own, family, font::FW_NORMAL, false).map(|k| own[k].0));
            }
        }
        return out;
    }
    let mut found: Vec<(Listed, Option<u8>)> = Vec::new();
    let mine = members(&own, name);
    let wanted_name = Wanted::new(name);
    let (vertical, name) = match name.strip_prefix('@') {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    match substitute(name) {
        Some((names, families, kind)) if mine.is_empty() || !matches!(kind, Font(..)) => {
            // 真字体答正式的名字，别名答程序给的
            let shown = if is_alias(*kind) { name } else { names[0] };
            found = listed_substitute(&own, shown, families, *kind);
        }
        _ => {
            let full = || {
                let mine = called(&own, &wanted_name, Called::Full);
                let mut found = called(known(), &wanted_name, Called::Full);
                found.extend(mine.into_iter().map(|k| own[k].0));
                found
            };
            let which = if mine.is_empty() { full() } else { mine };
            found.extend(which.into_iter().filter_map(|i| listed(&own, i)).map(|one| (one, None)));
        }
    }
    for (one, char_set) in &found {
        match vertical {
            true if asian(one) => add(&upright(one), *char_set),
            true => {}
            false => add(one, *char_set),
        }
    }
    out
}

fn is_alias(kind: Kind) -> bool {
    matches!(kind, Alias | RasterAlias(_) | Cells(_, Some(_)))
}

/// TEXTMETRIC 的 tmPitchAndFamily 里说「有轮廓、能随便缩放」的两位，点阵字体没有（Window/text_metrics_system 的 21）
const OUTLINED: u8 = font::TMPF_VECTOR | font::TMPF_TRUETYPE;

pub fn is_raster(name: &str) -> bool {
    matches!(substitute(name), Some((.., Raster(..) | RasterAlias(_) | Cells(..))))
}

/// Windows 的字体文件名 → Mac 上的文件：有的程序不问系统，直接开 `C:\windows\Fonts\arialbd.ttf`。
/// 中日韩和 Segoe UI 这些 Mac 没有的，给顶上来的那个字体的文件
const WINDOWS_FILES: &[(&str, &str)] = &[
    ("arialbd.ttf", "Arial Bold.ttf"),
    ("ariali.ttf", "Arial Italic.ttf"),
    ("arialbi.ttf", "Arial Bold Italic.ttf"),
    ("ariblk.ttf", "Arial Black.ttf"),
    ("times.ttf", "Times New Roman.ttf"),
    ("timesbd.ttf", "Times New Roman Bold.ttf"),
    ("timesi.ttf", "Times New Roman Italic.ttf"),
    ("timesbi.ttf", "Times New Roman Bold Italic.ttf"),
    ("cour.ttf", "Courier New.ttf"),
    ("courbd.ttf", "Courier New Bold.ttf"),
    ("couri.ttf", "Courier New Italic.ttf"),
    ("courbi.ttf", "Courier New Bold Italic.ttf"),
    ("verdanab.ttf", "Verdana Bold.ttf"),
    ("verdanai.ttf", "Verdana Italic.ttf"),
    ("verdanaz.ttf", "Verdana Bold Italic.ttf"),
    ("tahomabd.ttf", "Tahoma Bold.ttf"),
    ("georgiab.ttf", "Georgia Bold.ttf"),
    ("georgiai.ttf", "Georgia Italic.ttf"),
    ("georgiaz.ttf", "Georgia Bold Italic.ttf"),
    ("trebuc.ttf", "Trebuchet MS.ttf"),
    ("trebucbd.ttf", "Trebuchet MS Bold.ttf"),
    ("trebucit.ttf", "Trebuchet MS Italic.ttf"),
    ("trebucbi.ttf", "Trebuchet MS Bold Italic.ttf"),
    ("comic.ttf", "Comic Sans MS.ttf"),
    ("comicbd.ttf", "Comic Sans MS Bold.ttf"),
    ("micross.ttf", "Microsoft Sans Serif.ttf"),
    ("wingding.ttf", "Wingdings.ttf"),
    ("segoeui.ttf", "HelveticaNeue.ttc"),
    ("segoeuib.ttf", "HelveticaNeue.ttc"),
    ("segoeuii.ttf", "HelveticaNeue.ttc"),
    ("segoeuiz.ttf", "HelveticaNeue.ttc"),
    ("segoeuil.ttf", "HelveticaNeue.ttc"),
    ("segoeuisl.ttf", "HelveticaNeue.ttc"),
    ("seguisb.ttf", "HelveticaNeue.ttc"),
    ("seguisym.ttf", "Apple Symbols.ttf"),
    ("seguiemj.ttf", "Apple Color Emoji.ttc"),
    ("seguisym.ttf", "Apple Symbols.ttf"),
    ("segmdl2.ttf", ICONS_FILE),
    ("SegoeIcons.ttf", ICONS_FILE),
    ("consola.ttf", "Menlo.ttc"),
    ("consolab.ttf", "Menlo.ttc"),
    ("consolai.ttf", "Menlo.ttc"),
    ("consolaz.ttf", "Menlo.ttc"),
    ("lucon.ttf", "Menlo.ttc"),
    ("simsun.ttc", "Songti.ttc"),
    ("simhei.ttf", "Hiragino Sans GB.ttc"),
    ("simkai.ttf", "Songti.ttc"),
    ("simfang.ttf", "Songti.ttc"),
    ("msyh.ttc", "Hiragino Sans GB.ttc"),
    ("msyhbd.ttc", "Hiragino Sans GB.ttc"),
    ("msyhl.ttc", "Hiragino Sans GB.ttc"),
    ("msjh.ttc", "Hiragino Sans GB.ttc"),
    ("msjhbd.ttc", "Hiragino Sans GB.ttc"),
    ("msgothic.ttc", "ヒラギノ角ゴシック W4.ttc"),
    ("YuGothR.ttc", "ヒラギノ角ゴシック W4.ttc"),
    ("YuGothM.ttc", "ヒラギノ角ゴシック W4.ttc"),
    ("YuGothB.ttc", "ヒラギノ角ゴシック W6.ttc"),
    ("malgun.ttf", "AppleSDGothicNeo.ttc"),
    ("malgunbd.ttf", "AppleSDGothicNeo.ttc"),
    ("gulim.ttc", "AppleSDGothicNeo.ttc"),
];

/// 现拼的替身字体文件放在家里的这个文件夹
const DRESSED: &str = "fonts";

/// 程序要开 `C:\windows\Fonts`（`fonts`）里的 `name`：是 Windows 自带的那些名字、还只是一个指着 Mac 字体的链接的，
/// 现拼一份写着 Windows 名字的（[`base_nt::renamed`]），链接改指着它。只在头一次开时拼：全套 188 MB，多半的程序只问系统，
/// 一份也不开。拼不成照旧给 Mac 那份。
pub(crate) fn dress(fonts: &Path, name: &[u16]) {
    static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let Ok(name) = String::from_utf16(name) else { return };
    let Some(&(file, _)) = WINDOWS_FILES.iter().find(|(file, _)| file.eq_ignore_ascii_case(&name)) else { return };
    // 拼着的时候别的线程等着：它们要开的是拼好的那份
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if !done.iter().any(|d| d == file) {
        let rows = base_nt::renamed::rows().filter(|r| r.file == file).collect();
        let _ = dress_with(fonts, file, rows, known());
        done.push(file.to_string());
    }
}

fn dress_with(fonts: &Path, file: &str, rows: Vec<base_nt::renamed::Row>, all: &[Known]) -> Option<()> {
    use base_nt::renamed::{build, Face};
    let link = fonts.join(file);
    // `C:\windows\Fonts` 是家里的 drive_c/windows/Fonts
    let folder = fonts.ancestors().nth(3)?.join(DRESSED);
    let now = std::fs::read_link(&link).ok()?;
    if now.parent() == Some(&folder) && link.exists() {
        return Some(());
    }
    if !is_placed(&link) {
        return None; // 程序自己装的
    }
    if rows.is_empty() {
        return None; // 图标字体、Emoji（一份 190 MB）、本来就叫这个名字的
    }
    // 每个字体拿谁顶：和平常问系统时顶上来的是同一个。那一个的文件太大的（黑体-繁，一份 55 MB）换下一个，
    // 翻一遍文件夹的程序会把每份都拼出来
    const LARGE: u64 = 32 << 20;
    let small = |i: &usize| std::fs::metadata(&all[*i].path).is_ok_and(|m| m.len() <= LARGE);
    let (mut chosen, mut last) = (Vec::new(), None);
    for row in rows {
        // 「DotumChe」替换表里没有，跟着同一个文件里的前一个
        let found = substitute(row.family).or_else(|| substitute(row.typographic[0])).or(last)?;
        last = Some(found);
        let (names, families, _) = found;
        if !styles(all, names[0]).is_empty() {
            return None; // Mac 上真装了它，列出来的就是它自己的文件
        }
        let mut stand = families.iter().filter_map(|f| closest(all, f, row.weight.into(), row.italic()));
        let first = stand.next()?;
        let at = Some(first).filter(small).or_else(|| stand.find(small)).unwrap_or(first);
        chosen.push((at, row));
    }
    let mut files: HashMap<&Path, Vec<u8>> = HashMap::new();
    for (at, _) in &chosen {
        let path = all[*at].path.as_path();
        if !files.contains_key(path) {
            files.insert(path, std::fs::read(path).ok()?);
        }
    }
    let faces: Vec<_> = chosen
        .into_iter()
        .map(|(at, row)| Face { data: &files[all[at].path.as_path()], directory: &all[at].directory, row })
        .collect();
    let made = build(&faces)?;
    // 写好了再换名、再改链接：别的进程看不到写了一半的
    std::fs::create_dir_all(&folder).ok()?;
    let (to, mine) = (folder.join(file), std::process::id());
    let (part, new) = (folder.join(format!("{file}.{mine}")), fonts.join(format!("{file}.{mine}")));
    let placed = std::fs::write(&part, made)
        .and_then(|()| std::fs::rename(&part, &to))
        .and_then(|()| std::os::unix::fs::symlink(&to, &new))
        .and_then(|()| std::fs::rename(&new, &link));
    if placed.is_err() {
        let _ = (std::fs::remove_file(&part), std::fs::remove_file(&new));
    }
    placed.ok()
}

/// 往 `C:\windows\Fonts`（`into`）里摆指着 Mac 字体文件的链接（原来的名字和 [`WINDOWS_FILES`] 的名字都有）。它是个能写的真文件夹，
/// 安装程序往里放的字体也在这里，同名的不盖。几个系统字体文件夹变了（装了新字体、更新了系统）才重摆，照着哪一份摆的记在
/// `stamp` 里；重摆时只收走自己摆的、现在断了的链接。底座自己带的图标字体（[`ICONS`]）写在 `stamp` 旁边，也摆一个链接。摆不成照样跑
pub fn place_links(into: &Path, stamp: &Path) {
    use std::os::unix::fs::MetadataExt;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: i64| hash = (hash ^ v as u64).wrapping_mul(0x0000_0100_0000_01b3);
    // 名字表、挑哪些摆的规矩（[`hidden_files`]）改了也要重摆
    mix(1);
    mix(WINDOWS_FILES.iter().map(|(a, b)| a.len() * 1000 + b.len()).sum::<usize>() as i64);
    for m in folders().iter().filter_map(|folder| std::fs::metadata(folder).ok()) {
        mix(m.ino() as i64);
        mix(m.mtime());
        mix(m.mtime_nsec());
    }
    let icons = stamp.with_file_name(ICONS_FILE);
    ICONS.chunks(8).for_each(|c| mix(c.iter().fold(0, |all, &b| all << 8 | i64::from(b))));
    // 运行时带的：换了地方、换了文件也要重摆
    let brought = brought();
    let from: Vec<_> = brought.iter().chain([&icons]).map(|path| path.to_string_lossy()).collect();
    let now = format!("{hash:016x} {}", from.join(" "));
    if std::fs::read_to_string(stamp).is_ok_and(|placed| placed == now) && into.is_dir() && icons.is_file() {
        return;
    }
    // 几个进程一起摆也没关系：摆的是同样的链接，有了就跳过；图标字体写好了再换名，别的进程看不到写了一半的
    let part = stamp.with_file_name(format!("{ICONS_FILE}.{}", std::process::id()));
    let _ = std::fs::write(&part, ICONS).and_then(|()| std::fs::rename(&part, &icons));
    if link_all(into, &icons).is_ok() {
        let _ = std::fs::write(stamp, now);
    }
}

/// 自己摆的链接：指着系统字体文件夹里的、运行时带的、底座自己的图标字体
fn is_ours(link: &Path) -> bool {
    let brought = |to: &Path| {
        to.ends_with("share/wine/fonts") || BROUGHT_FROM.get().is_some_and(|from| to == from)
        // 运行时换了地方的也收走
    };
    // 环境整个搬了家，以前拼的那份路不对了，也收走
    let dressed = |to: &Path| {
        let name =
            to.file_name().filter(|name| to.parent().is_some_and(|p| p.ends_with(DRESSED)) && link.ends_with(name));
        name.and_then(|n| n.to_str()).is_some_and(|name| base_nt::renamed::rows().any(|r| r.file == name))
    };
    std::fs::read_link(link).is_ok_and(|to| {
        to.ends_with(ICONS_FILE)
            || dressed(&to)
            || to.parent().is_some_and(|p| {
                FOLDERS.iter().any(|f| p == Path::new(f)) || user_folder().as_deref() == Some(p) || brought(p)
            })
    })
}

/// 链接 `link` 是不是照现在的摆法摆的：指着的就是那几处的字体（`icons` 是图标字体在哪）。程序从别处挪进来的不是，
/// 哪怕那头也叫这些名字
fn is_placed_from(link: &Path, icons: &Path) -> bool {
    std::fs::read_link(link).is_ok_and(|to| placed_from(&to, icons))
}

fn placed_from(to: &Path, icons: &Path) -> bool {
    let known = |folder: &Path| {
        FOLDERS.iter().any(|f| folder == Path::new(f))
            || (user_folder().as_deref() == Some(folder)
                && folder.symlink_metadata().is_ok_and(|m| m.is_dir())
                && allowed(to))
            || BROUGHT_FROM.get().is_some_and(|f| folder == f)
    };
    to == icons || is_dressed(to) || to.parent().is_some_and(known)
}

/// 现拼的替身（[`dress`]）
fn is_dressed(file: &Path) -> bool {
    let home = || crate::base_folder_from(|name| std::env::var_os(name));
    file.parent().is_some_and(|p| p.ends_with(DRESSED) && home().is_some_and(|home| p == home.join(DRESSED)))
}

/// [`is_placed_from`]，这个环境的 `C:\windows\Fonts` 里的
pub(crate) fn is_placed(link: &Path) -> bool {
    placed_target(link).is_some()
}

/// ADR 0320：认过的那一份，开的时候不用再走一回可能已被换掉的链接。
pub(crate) fn placed_target(link: &Path) -> Option<PathBuf> {
    let to = std::fs::read_link(link).ok()?;
    let home = crate::base_folder_from(|name| std::env::var_os(name)).unwrap_or_default();
    placed_from(&to, &home.join(ICONS_FILE)).then_some(to)
}

fn link_all(into: &Path, icons: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(into)?;
    let folders = folders();
    let all = scan(&folders.iter().map(PathBuf::as_path).collect::<Vec<_>>());
    let hidden = hidden_files(&all);
    for old in std::fs::read_dir(into)?.flatten().map(|e| e.path()) {
        // 指着换下来的运行时、环境原来在的地方的也重摆
        let to = std::fs::read_link(&old).ok();
        let unwanted = to.as_ref().is_some_and(|to| hidden.contains(to.as_path()));
        let dressed = to.filter(|to| is_dressed(to));
        if dressed.is_some() || is_ours(&old) && (unwanted || !(old.exists() && is_placed_from(&old, icons))) {
            let _ = std::fs::remove_file(&old);
        }
        // 字体变了，照旧字体拼的替身不能留，用到时再拼
        if let Some(to) = dressed {
            let _ = std::fs::remove_file(to);
        }
    }
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let paths = entries.filter_map(|e| e.ok().map(|e| e.path()));
        for path in paths.filter(|p| allowed(p) && !hidden.contains(p.as_path())) {
            let Some(name) = path.file_name() else { continue };
            // 同名的先来的算
            let _ = std::os::unix::fs::symlink(&path, into.join(name));
        }
    }
    for path in brought().into_iter().chain([icons.to_path_buf()]) {
        let Some(name) = path.file_name() else { continue };
        let _ = std::os::unix::fs::symlink(&path, into.join(name));
    }
    for (windows, mac) in WINDOWS_FILES {
        if let Ok(target) = std::fs::read_link(into.join(mac)) {
            let _ = std::os::unix::fs::symlink(target, into.join(windows));
        }
    }
    Ok(())
}

fn is_font_file(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    matches!(ext.as_deref(), Some("ttf" | "ttc" | "otf" | "otc"))
}

/// 登记表 `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Fonts` 的值：名字是「全名 (TrueType)」，一个文件里几个字体的
/// 用「 & 」照文件里的次序连着，内容是 `C:\windows\Fonts` 里的文件名（程序照它从字体名找文件，VLC 的字幕就是）。
/// Windows 自带的那些文件（[`dress`]）照真 Windows 登记（`twenty/fontfiles.c` 的 keys）。别的顶替 Windows 字体的文件多登记一条，
/// 把顶上去的那个字体的名字换成 Windows 的。Mac 有的文件里十几个字体，连起来的名字太长
/// （程序多半拿 256、260 个字的地方接，放不下就当列完了），一个字体登记一条
pub fn registered() -> Vec<(String, String)> {
    registered_in(known())
}

fn registered_in(all: &[Known]) -> Vec<(String, String)> {
    const LONGEST: usize = 255;
    let mut files: Vec<(&Path, Vec<usize>)> = Vec::new();
    let hidden = hidden_files(all);
    for (i, k) in all.iter().enumerate().filter(|(_, k)| !hidden.contains(k.path.as_path())) {
        match files.last_mut() {
            Some((path, faces)) if *path == k.path => faces.push(i),
            _ => files.push((&k.path, vec![i])),
        }
    }
    let join = |names: Vec<String>| format!("{} (TrueType)", names.join(" & "));
    let windows = windows_files(all);
    let covered = |name: &str| windows.iter().flat_map(|(_, rows)| rows).any(|r| r.family == name);
    // 每个 Windows 的名字由第几个字体顶着
    let standing: Vec<(&str, usize)> = SUBSTITUTES
        .iter()
        // 真装了这个字体的登记它自己的文件
        .filter(|(names, _, kind)| matches!(kind, Font(..)) && !covered(names[0]) && styles(all, names[0]).is_empty())
        .filter_map(|(names, families, _)| {
            Some((names[0], families.iter().find_map(|f| closest(all, f, font::FW_NORMAL, false))?))
        })
        .collect();
    let mut out = Vec::new();
    for (path, faces) in &files {
        let Some(file) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let mut add = |names: Vec<String>, alone: Vec<String>| {
            let all = join(names);
            if all.encode_utf16().count() <= LONGEST {
                out.push((all, file.to_string()));
            } else {
                out.extend(alone.into_iter().map(|name| (join(vec![name]), file.to_string())));
            }
        };
        let own: Vec<String> = faces.iter().map(|&i| all[i].full.clone()).collect();
        add(own.clone(), own.clone());
        for (windows, standing) in &standing {
            if let Some(at) = faces.iter().position(|i| i == standing) {
                let mut names = own.clone();
                names[at] = windows.to_string();
                add(names, vec![windows.to_string()]);
            }
        }
    }
    let full = |rows: Vec<base_nt::renamed::Row>| join(rows.iter().map(|r| r.full.to_string()).collect());
    out.extend(windows.into_iter().map(|(file, rows)| (full(rows), file.to_string())));
    // 真机按名字排，「Segoe UI (TrueType)」排在「Segoe UI Bold」「Segoe UI Emoji」前头（twenty/fontorder.c）：
    // 照次序取头一个开头相符的程序（Simutrans）才拿得到常规体
    out.sort_by_cached_key(|(name, _)| name.to_lowercase());
    out
}

/// 有替身的 Windows 字体文件和里头的字体：顶它的 Mac 字体在，Mac 上又没真装它
fn windows_files(all: &[Known]) -> Vec<(&'static str, Vec<base_nt::renamed::Row>)> {
    let mut files: Vec<(&str, Vec<base_nt::renamed::Row>)> = Vec::new();
    for row in base_nt::renamed::rows() {
        match files.last_mut() {
            Some((file, rows)) if *file == row.file => rows.push(row),
            _ => files.push((row.file, vec![row])),
        }
    }
    files.retain(|(file, rows)| {
        let mac = WINDOWS_FILES.iter().find(|(windows, _)| windows == file);
        mac.is_some_and(|(_, mac)| folders().iter().any(|f| f.join(mac).is_file()))
            && rows.iter().all(|r| styles(all, r.family).is_empty())
    });
    files
}

/// 借来的 dwrite 从 `i` 所在的家族（它照 name 表第 1 项分，「Hiragino Sans GB W3」和「… W6」是两个）里给不给得出粗的：
/// 有 600 以上的，或者最粗的在 350 到 550 之间，它拿来合成；再细的（W3 是 300）不合成，要粗的也给细的
fn has_bold(all: &[Known], i: usize) -> bool {
    let weights = styles(all, &all[i].naming.family).into_iter().map(|i| all[i].naming.weight);
    matches!(weights.max(), Some(350..=550 | font::FW_SEMIBOLD..))
}

/// 借来的 dwrite 按它给系统字体集添家族（[`base_nt::registry::REPLACEMENTS_KEY`]）：Windows 有、Mac 没有的
/// （[`SUBSTITUTES`] 里真有的那种字体，微软雅黑、Segoe UI）和 [`DIRECT_WRITE`]。它挑名字的办法和 GDI 不一样
/// （「Hiragino Sans GB W3」还是「Hiragino Sans GB」），顶上来的字体每一种叫法都给，它认得哪个用哪个。
/// 它只用头一个认得的，所以要粗的给不出粗的家族（[`has_bold`]）往后排：真 Windows 的雅黑有单独的 700，标题加粗得看得出来
pub fn replacements() -> Vec<(String, Vec<String>)> {
    replacements_in(known())
}

fn replacements_in(all: &[Known]) -> Vec<(String, Vec<String>)> {
    let windows = SUBSTITUTES.iter().filter(|(.., kind)| matches!(kind, Font(..))).map(|&(names, f, _)| (names[0], f));
    windows
        .chain(DIRECT_WRITE.iter().copied())
        .filter(|(name, _)| styles(all, name).is_empty())
        .filter_map(|(name, families)| {
            let mut own: Vec<String> = Vec::new();
            let mut members: Vec<usize> =
                families.iter().filter_map(|f| closest(all, f, font::FW_NORMAL, false)).collect();
            members.sort_by_key(|&i| !has_bold(all, i));
            for i in members {
                let naming = &all[i].naming;
                let all = std::iter::once(&naming.family).chain(&naming.families).chain(&naming.typographic);
                for one in all {
                    if !own.contains(one) {
                        own.push(one.clone());
                    }
                }
            }
            (!own.is_empty()).then(|| (name.to_string(), own))
        })
        .collect()
}

// 只给单独跑的画字计时用。和 font_list_cold 一样，不扫系统字体。
#[cfg(test)]
pub(crate) fn only_test_font() {
    assert!(KNOWN.set(Vec::new()).is_ok());
    assert!(own::add_memory(include_bytes!("fonts/kqone.ttf").to_vec()).is_some());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照完整名要（真 Windows 的 fullname.c）：挑中的就是那一个，不分大小写，名字答程序写的；顶上来的 Windows 字体的粗的也认得；
    /// 家族名先认；PostScript 名不认
    #[test]
    fn full_names_pick_that_very_font() {
        let ask = |name: &str, weight| {
            let chosen = choose(&LogFont { weight, ..named(name, -20) }).unwrap();
            (chosen.name.clone(), chosen.sized().weight, chosen.sized().italic, chosen.sized().bold)
        };
        let is = |name: &str, weight, italic| (name.to_string(), weight, italic, false);
        assert_eq!(ask("Arial Bold", 0), is("Arial Bold", 700, false));
        assert_eq!(ask("Arial Bold", 700), is("Arial Bold", 700, false));
        assert_eq!(ask("arial bold", 400), is("arial bold", 700, false));
        assert_eq!(ask("Arial Bold Italic", 400), is("Arial Bold Italic", 700, true));
        assert_eq!(ask("Arial", 700), is("Arial", 700, false));
        assert_eq!(ask("Arial-BoldMT", 400), is("Arial", 400, false));
        assert_eq!(ask("Segoe UI Bold", 400), is("Segoe UI Bold", 700, false));
        let [bold, by_full] = [("Segoe UI", 700), ("Segoe UI Bold", 400)]
            .map(|(name, weight)| choose(&LogFont { weight, ..named(name, -20) }).unwrap());
        assert_eq!(by_full.main.index, bold.main.index);
        assert_eq!(by_full.sized(), bold.sized(), "照 Segoe UI 的度量");
    }

    /// 字体的号认得回同一个文件，字体集里第几个也对
    #[test]
    fn a_numbered_font_is_found_again() {
        for (name, weight) in [("Arial", 700), ("Segoe UI", 700), ("SimSun", 400), ("Segoe MDL2 Assets", 400)] {
            let picked = &choose(&LogFont { weight, ..named(name, -20) }).unwrap().main;
            let (number, place) = picked.number();
            let (path, installed, (size, read)) = numbered(number).unwrap();
            assert!(installed && size == picked.file().unwrap().0, "{name}");
            assert_eq!(path, at(picked.index).unwrap().path);
            let directories = font::directories(&mut |at, n| read(at, n));
            let same = directories.iter().find(|d| d.place == place).unwrap();
            assert_eq!(*same, at(picked.index).unwrap().directory, "{name}");
        }
        assert!(numbered(0).is_none() && numbered(u32::MAX).is_none() && numbered(OWN_NUMBER - 1).is_none());
    }

    /// dwrite 的换名单：中日韩、常用的 Windows 字体都有真的 Mac 字体顶着，Mac 自己有的不换
    #[test]
    fn direct_write_gets_families_that_exist() {
        let all = replacements();
        for name in ["Noto Sans CJK SC", "Noto Sans CJK TC", "Noto Sans CJK JP", "Noto Sans CJK KR", "Noto Sans Thai"] {
            let (_, families) = all.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} 没有顶上来的"));
            assert!(families.iter().all(|f| member(f, 400, false).is_some()), "{name}：{families:?}");
        }
        for name in [
            "Microsoft YaHei",
            "SimSun",
            "Segoe UI",
            "MS Gothic",
            "Segoe UI Emoji",
            "Segoe UI Symbol",
            "Segoe MDL2 Assets",
            "Segoe Fluent Icons",
        ] {
            assert!(all.iter().any(|(n, f)| n == name && !f.is_empty()), "{name}");
        }
        assert!(!all.iter().any(|(n, _)| n == "Arial" || n == "MS Shell Dlg"), "Mac 有的、只是别名的不进名单");
        // 要粗的给得出粗的：头一个认得出的家族（dwrite 只看它）里有 600 以上的，或者最粗的不太细（真 Windows 的雅黑有单独的 700）
        for name in ["Microsoft YaHei", "Microsoft YaHei UI", "SimHei", "Noto Sans CJK SC"] {
            let (_, families) = all.iter().find(|(n, _)| n == name).unwrap();
            let heaviest = styles(known(), &families[0]).into_iter().map(|i| known()[i].naming.weight).max().unwrap();
            assert!(matches!(heaviest, 350..=550 | 600..), "{name} 头一个 {}：最粗 {heaviest}", families[0]);
        }
        // 顶中文的真有中文字
        let (_, chinese) = all.iter().find(|(n, _)| n == "Noto Sans CJK SC").unwrap();
        let face = face_of(member(&chinese[0], 400, false).unwrap()).unwrap();
        assert_ne!(face.glyph('测' as u32), 0);
    }

    /// 微软的两个图标字体换成自己画的：真 Windows 的 `glyphs/families_*`、`seen_icon_*`，每 em 1000 高 1000、每个图一个 em 宽，
    /// 常用的都真画了、墨框和真的差不多
    #[test]
    fn icon_fonts_have_icons() {
        // 码点，千分之一 em 的左、上、宽、高
        let boxes = [
            (0xE921, [0, 600, 1000, 100]),
            (0xE922, [0, 1000, 1000, 1000]),
            (0xE923, [0, 1000, 1000, 1000]),
            (0xE8BB, [0, 1000, 1000, 1000]),
            (0xE700, [0, 750, 1000, 565]),
            (0xE70D, [125, 688, 750, 407]),
            (0xE76C, [312, 875, 407, 750]),
            (0xE711, [125, 875, 688, 688]),
            (0xE713, [27, 1000, 946, 1000]),
            (0xE73E, [125, 750, 750, 531]),
            (0xE10A, [119, 881, 762, 762]),
        ];
        for name in ["Segoe MDL2 Assets", "Segoe Fluent Icons"] {
            let icons = choose(&named(name, -1000)).unwrap();
            let s = icons.sized();
            assert_eq!((icons.name.as_str(), s.height(), s.ascent, s.pitch_and_family), (name, 1000, 1000, 0x17));
            // 文档里列着、还没画的都是同一个小圆点
            let dot = icons.main.face.glyph(0xF8C4);
            assert_ne!(dot, 0);
            for (code, want) in boxes {
                let glyph = icons.main.face.glyph(code);
                assert!(glyph != 0 && glyph != dot, "{name} {code:X}");
                assert_eq!(icons.main.advance(glyph), 1000);
                let steps = icons.main.drawn(glyph).unwrap();
                let points = steps.iter().flat_map(|step| match *step {
                    Step::Move(a) | Step::Line(a) => vec![a],
                    Step::Quad(a, b) | Step::Bend(a, b) => vec![a, b],
                    Step::Cubic(a, b, c) => vec![a, b, c],
                });
                let (mut x, mut y) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
                for p in points {
                    (x, y) = ((x.0.min(p.x), x.1.max(p.x)), (y.0.min(p.y), y.1.max(p.y)));
                }
                let got = [x.0, y.1, x.1 - x.0, y.1 - y.0].map(|v| (v * 1000.0 / 2048.0) as i32);
                let near = got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 80);
                assert!(near, "{name} {code:X}：{got:?}，真的是 {want:?}");
            }
        }
        let rows = read(&enumerate("Segoe Fluent Icons", font::DEFAULT_CHARSET));
        assert_eq!(rows, [("Segoe Fluent Icons".to_string(), "Regular".to_string(), 0, 4)]);
    }

    /// 私用区的字不到别的字体里找（真 Windows 的 icons_map_*_e700）；顶 Segoe UI Symbol 的没有它的图标，从图标字体拿
    #[test]
    fn private_use_characters_do_not_wander() {
        let arial = choose(&named("Arial", -16)).unwrap();
        for code in [0xE700, 0xE100, 0xF000] {
            let laid = arial.layout(&[code], false);
            assert_eq!((laid[0].0, laid[0].1), (0, 0), "{code:X}");
        }
        let symbol = choose(&named("Segoe UI Symbol", -16)).unwrap();
        let icons = choose(&named("Segoe MDL2 Assets", -16)).unwrap();
        let (which, glyph, wide) = symbol.layout(&[0xE10A], false)[0];
        assert_eq!((which, glyph, wide), (1, icons.main.face.glyph(0xE10A), 16));
        assert_ne!(symbol.layout(&[0x2713], false)[0].1, 0, "勾");
    }

    /// 表情：度量照真 Windows 的 Segoe UI Emoji（`glyphs/families_*`：高 1330、上 1079），画出来有深有浅、不是一团
    #[test]
    fn emoji_are_drawn_in_shades() {
        let emoji = choose(&named("Segoe UI Emoji", -1000)).unwrap();
        let s = emoji.sized();
        assert_eq!((emoji.name.as_str(), s.ascent, s.height() / 10), ("Segoe UI Emoji", 1079, 132));
        assert!(emoji.main.pictures && !choose(&named("Arial", -16)).unwrap().main.pictures);
        // 别的字体里没有的表情也找得到
        for face in ["Segoe UI Emoji", "Arial"] {
            let chosen = choose(&named(face, -32)).unwrap();
            let (which, glyph, wide) = chosen.layout(&[0xD83D, 0xDE00], false)[0];
            let picked = chosen.picked(which);
            assert!(glyph != 0 && picked.pictures && wide >= 32, "{face}");
            let run = glyphs::Run {
                source: &picked.source,
                ppem: picked.sized.ppem,
                slant: false,
                bold: false,
                pictures: picked.pictures,
                glyphs: &[glyphs::Placed { glyph, at: 0, way: (1.0, 0.0) }],
            };
            let ascent = chosen.sized().ascent;
            let mask = glyphs::draw(&[run], ascent, &glyphs::reach(32, wide, 43), true).unwrap();
            let count = |from: u8, to: u8| mask.alpha.iter().filter(|a| (from..=to).contains(a)).count();
            let (pale, dark) = (count(20, 120), count(180, 255));
            assert!(pale > 200 && dark > 20, "{face}：浅的 {pale}，深的 {dark}");
        }
    }

    /// 只有图的字形描出来的轮廓：和平放着画的在一处，转过来也有；有轮廓的字（数字）不描
    #[test]
    fn emoji_have_outlines() {
        for (face, code) in [("Segoe UI Emoji", 0x2764), ("Segoe UI Emoji", 0x1F600), ("Arial", 0x1F600)] {
            let chosen = choose(&named(face, -32)).unwrap();
            let mut units = [0; 2];
            let units = char::from_u32(code).unwrap().encode_utf16(&mut units);
            let (which, glyph, wide) = chosen.layout(units, false)[0];
            let picked = chosen.picked(which);
            assert!(picked.pictures, "{face} {code:x}");
            let quarter = Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0 };
            let [flat, turned] =
                [Matrix::SAME, quarter].map(|m| picked.shape(glyph, &m, outline::GGO_GRAY8_BITMAP).unwrap());
            let around = |steps: &[Step]| {
                let points = steps.iter().map(|s| match *s {
                    Step::Move(p) | Step::Line(p) => p,
                    _ => panic!("描出来的都是直线"),
                });
                points.fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |[l, r, b, t], p| {
                    [l.min(p.x), r.max(p.x), b.min(p.y), t.max(p.y)]
                })
            };
            let ([l, r, b, t], [l2, r2, b2, t2]) = (around(&flat.steps), around(&turned.steps));
            assert!(
                r - l > 20.0 && t - b > 20.0 && l > -2.0 && r < f64::from(wide) + 2.0,
                "{face} {code:x} {l} {r} {b} {t}"
            );
            assert!((r2 - l2 - (t - b)).abs() < 1.5 && (t2 - b2 - (r - l)).abs() < 1.5, "{l2} {r2} {b2} {t2}");
        }
        let emoji = &choose(&named("Segoe UI Emoji", -32)).unwrap().main;
        let hash = emoji.shape(emoji.face.glyph(0x33), &Matrix::SAME, outline::GGO_GRAY8_BITMAP).unwrap();
        assert!(hash.steps.iter().any(|s| !matches!(s, Step::Move(_) | Step::Line(_))));
    }

    /// 选着 Segoe UI Emoji 写西文和 Segoe UI 一样宽，按字形号写也一样；表情还是它自己的
    #[test]
    fn letters_in_the_emoji_font_are_narrow() {
        let [emoji, plain] = ["Segoe UI Emoji", "Segoe UI"].map(|f| choose(&named(f, -32)).unwrap());
        let text: Vec<u16> = "Open the 12 files #* ~".encode_utf16().collect();
        let wide = |laid: Vec<(usize, u16, i32)>| laid.iter().map(|l| l.2).collect::<Vec<_>>();
        assert_eq!(wide(emoji.layout(&text, false)), wide(plain.layout(&text, false)));
        let glyphs: Vec<u16> = text.iter().map(|&c| emoji.glyph_of(c.into())).collect();
        assert!(glyphs.iter().all(|&g| g > emoji.main.face.glyphs), "{glyphs:?}");
        assert_eq!(emoji.layout(&glyphs, true), emoji.layout(&text, false));
        let heart = emoji.glyph_of(0x2764);
        assert_eq!((emoji.resolve(heart), emoji.layout(&[0x2764], false)[0].1), ((0, heart), heart));
        // 没有的字、号太大的
        assert_eq!(emoji.glyph_of(0xE700), 0);
        let symbol = choose(&named("Segoe UI Symbol", -32)).unwrap();
        let found = [0xE100, 0xE700].map(|c| (symbol.glyph_of(c.into()), symbol.layout(&[c], false)[0].1));
        assert!(found[0].0 != 0 && found[0].1 != 0 && found[1] == (0, 0), "{found:?}");
        assert_eq!(emoji.resolve(0xFFFE).0, 0);
        assert_eq!(plain.resolve(plain.main.face.glyphs + 5), (0, plain.main.face.glyphs + 5));
    }

    /// glyphs/standin 的 Segoe UI 常规 W 2190 行。让主替身只剩下缺字符，
    /// 验证补进来的箭头有轮廓，按字形号排也用原来的格宽，没问过的字不补进来。
    #[test]
    fn measured_glyphs_can_come_from_another_outline_font() {
        let mut chosen = choose_now(&named("Segoe UI", -2048)).unwrap();
        chosen.like = standin::measures("Segoe UI", 400, false);
        let mut face = chosen.main.face.as_ref().clone();
        face.glyphs = 1;
        chosen.main.face = Arc::new(face.standing_for(chosen.like.unwrap()));
        let arrow = chosen.glyph_of(0x2190);
        assert!(arrow > 0 && arrow < u16::MAX);
        let (which, glyph) = chosen.resolve(arrow);
        assert!(which >= SUPPLEMENT);
        let picked = chosen.picked(which);
        assert_eq!(glyph, picked.face.glyph(0x2190));
        assert!(!picked.shape(glyph, &Matrix::SAME, outline::GGO_BEZIER).unwrap().steps.is_empty());
        assert_eq!(chosen.layout(&[arrow], true), [(which, glyph, 1767)]);
        assert_eq!(chosen.layout(&[0x2190], false), chosen.layout(&[arrow], true));
        assert_eq!(chosen.glyph_of(0x2023), 0);
        assert_eq!(chosen.glyph_of(0x2027), 0);
        assert_eq!(chosen.resolve(u16::MAX), (0, u16::MAX));
        assert_eq!(chosen.unicode_ranges(), font::glyph_set(|c| chosen.glyph_of(c)));
    }

    /// GetFontData 要整个文件：先答多大，只读要的那一段
    #[test]
    fn whole_files_are_read_in_parts() {
        for face in ["Segoe UI Emoji", "Arial", "Segoe MDL2 Assets"] {
            let picked = &choose(&named(face, -16)).unwrap().main;
            let (size, read, start_of_face) = picked.file().unwrap();
            assert_eq!(start_of_face.is_some(), read(0, 4).as_deref() == Some(b"ttcf"), "{face}");
            assert!(size > 10_000, "{face}");
            let start = read(0, 4).unwrap();
            assert!([&b"ttcf"[..], b"true", b"OTTO", &[0, 1, 0, 0]].contains(&&start[..]), "{face} {start:?}");
            assert_eq!(read(size - 4, 4).map(|b| b.len()), Some(4), "{face}");
            assert_eq!(read(size - 4, 5), None, "{face}");
        }
    }

    /// 装好的字体，给程序的字表都登了微软平台，挑出来的字形和原来一样；整个文件里的和单给的是同一份，怎么切着读都是
    #[test]
    fn installed_fonts_list_a_microsoft_cmap() {
        let mut changed = 0;
        for known in known() {
            let of = Of::Installed(known);
            let Some((old, new)) = of.table(b"cmap").zip(of.handed_table(b"cmap")) else { continue };
            assert_eq!(old.len(), new.len());
            if old == new {
                continue;
            }
            changed += 1;
            let name = &known.naming.family;
            assert!(font::microsoft_cmap(&new).is_none(), "{name}：换完就有了");
            let [before, after] = [&old, &new].map(|table| font::Cmap::parse(table));
            assert!([0x20, 0x41, 0x2713, 0x4E00, 0x1F600].iter().all(|&c| before.glyph(c) == after.glyph(c)), "{name}");
            let (from, n) = known.directory.find(b"cmap").unwrap();
            let (size, read) = of.handed_file().unwrap();
            assert!(size >= u64::from(from) + u64::from(n));
            assert_eq!(read(from.into(), n as usize).as_ref(), Some(&new), "{name}");
            // 从表前两个字节起、三个三个地读，跨过开头和目录的末尾
            let pieces: Vec<u8> = (0..14).flat_map(|i| read(u64::from(from) - 2 + i * 3, 3).unwrap()).collect();
            assert_eq!(pieces[2..], new[..40], "{name}");
        }
        assert!(changed > 0, "Mac 自带的表情字体就没有");
    }

    fn named(face: &str, height: i32) -> LogFont {
        LogFont { height, weight: 400, char_set: font::DEFAULT_CHARSET, ..LogFont::default() }.with_face(face)
    }

    /// 只算每张表已用的键值对、名字和下标，不算空槽、预留空间或分配器开销。
    /// 先只找横排家族名，再像原来那样把六张全建好。用局部索引，别的测试不影响计数。
    #[test]
    fn index_space_follows_the_kinds_of_names_used() {
        // 固定一千零二十四种名字，结果不随机器装了哪些字体变化。
        let fonts: Vec<_> = (0..1024)
            .map(|i| {
                let mut font = made(&format!("家族{i}"), &format!("全名{i}"), 400);
                font.naming.typographic.push(format!("合并{}", i / 2));
                font
            })
            .collect();
        let local = index(&fonts);
        let bytes = || {
            local
                .family
                .iter()
                .chain(&local.typographic)
                .chain(&local.full)
                .filter_map(OnceLock::get)
                .flatten()
                .map(|(name, ids)| {
                    size_of::<(String, Vec<usize>)>() + name.len() + std::mem::size_of_val(ids.as_slice())
                })
                .sum::<usize>()
        };
        assert_eq!(bytes(), 0);
        let plain = Wanted::new("家族1");
        let first = looked_up(&local, &plain, Called::Family);
        assert_eq!(first, [1]);
        assert!(local.family[0].get().is_some() && local.family[1].get().is_none());
        assert!(local.full.iter().chain(&local.typographic).all(|slot| slot.get().is_none()));
        let one = bytes();
        for which in [Called::Family, Called::Typographic, Called::Full] {
            for name in ["家族1", "@家族1", "全名1", "@全名1", "合并1", "@合并1"] {
                let want = Wanted::new(name);
                let compared: Vec<_> =
                    (0..fonts.len()).filter(|&i| which.names(&fonts[i]).iter().any(|n| want.is(n))).collect();
                assert_eq!(looked_up(&local, &want, which), compared);
            }
        }
        assert_eq!(looked_up(&local, &plain, Called::Family), first);
        assert!(bytes() > one && one != 0);
        eprintln!("字体索引已用字节：六张 {}，横排家族名 {one}", bytes());
    }

    /// 真 Windows 的 Window/text_faces：替换的答程序给的那个名字，中文名答英文名，认不得的、空的答 Arial
    /// 索引答的和挨个比的一样：每个字体的每种名字、截到 30 和 31 个字的、带 `@` 的、大小写换过的、没有的
    #[test]
    fn the_index_finds_what_comparing_finds() {
        let all = known();
        assert!(Known::index(all).is_some() && Known::index(&all[1..]).is_none());
        let mut names: Vec<String> = ["", "@", " ", "没有这个", "ARIAL", "@arial"].map(String::from).to_vec();
        for known in all {
            for which in [Called::Family, Called::Typographic, Called::Full] {
                names.extend(
                    which.names(known).iter().flat_map(|n| [n.clone(), format!("@{n}"), cut(n, 30), cut(n, 31)]),
                );
            }
        }
        names.sort();
        names.dedup();
        for name in names.iter().step_by(7) {
            let want = Wanted::new(name);
            for which in [Called::Family, Called::Typographic, Called::Full] {
                let compared: Vec<usize> =
                    (0..all.len()).filter(|&i| which.names(&all[i]).iter().any(|n| want.is(n))).collect();
                assert_eq!(called(all, &want, which), compared, "{name:?} {which:?}");
            }
        }
        // 装好的里头没有的两种：两个名字截短了一样的只答一回，没有名字的谁都找不到
        let long = "KQ Alpha Display Semi Condensed";
        let mut twice = made(&format!("{long} One"), "", 400);
        twice.naming.families.push(format!("{long} Two"));
        let fonts = [made("", "", 400), twice];
        let (made, want) = (index(&fonts), Wanted::new(long));
        assert_eq!(looked_up(&made, &want, Called::Family), [1]);
        assert!(made.family[0].get().is_some() && made.family[1].get().is_none());
        assert!(made.full.iter().chain(&made.typographic).all(|slot| slot.get().is_none()));
        assert!(looked_up(&made, &Wanted::new(""), Called::Family).is_empty());
        assert!(looked_up(&made, &Wanted::new("@"), Called::Full).is_empty());
    }

    #[test]
    fn names_follow_windows() {
        let name = |face: &str| choose(&named(face, -12)).map(|c| c.name.clone());
        assert_eq!(name("Arial").as_deref(), Some("Arial"));
        assert_eq!(name("arial").as_deref(), Some("Arial"));
        assert_eq!(name("MS Shell Dlg").as_deref(), Some("MS Shell Dlg"));
        assert_eq!(name("MS Shell Dlg 2").as_deref(), Some("MS Shell Dlg 2"));
        assert_eq!(name("宋体").as_deref(), Some("SimSun"));
        assert_eq!(name("微软雅黑").as_deref(), Some("Microsoft YaHei"));
        assert_eq!(name("No Such Font 123").as_deref(), Some("Arial"));
        assert_eq!(name("").as_deref(), Some("Arial"));
        assert_eq!(name("Courier New").as_deref(), Some("Courier New"));
    }

    /// 真 Windows 的 `Window/nofont_*`：没有的字体照字符集、宽窄换；答的字符集是程序要的那个
    #[test]
    fn missing_fonts_are_stood_in_for() {
        let got = |char_set: u8, pitch_and_family: u8, face: &str| {
            let chosen = choose(&LogFont { char_set, pitch_and_family, ..named(face, -16) }).unwrap();
            (chosen.name.clone(), chosen.sized().char_set)
        };
        for face in ["KeainieNoSuchFont", ""] {
            assert_eq!(got(0, font::FIXED_PITCH, face), ("Courier New".into(), 0));
            assert_eq!(got(1, font::FF_ROMAN, face), ("Times New Roman".into(), 0));
            assert_eq!(got(128, 0, face), ("MS PGothic".into(), 128));
            assert_eq!(got(134, font::FF_MODERN, face), ("NSimSun".into(), 134));
            assert_eq!(got(136, 0, face), ("PMingLiU".into(), 136));
            assert_eq!(got(2, 0, face), ("Wingdings".into(), 2));
        }
    }

    /// 真 Windows 的 `Window/marlett_wingdings_cs0`、`marlett_symbol_*`：图形字体要西文时当没有；Symbol 要什么都给，字母是希腊字母
    #[test]
    fn picture_fonts_answer_only_when_symbols_are_wanted() {
        let got = |face: &str, char_set: u8| choose(&LogFont { char_set, ..named(face, -16) }).unwrap();
        assert_eq!([got("Wingdings", 1).name.as_str(), got("Wingdings", 2).name.as_str()], ["Wingdings"; 2]);
        assert_eq!([got("Wingdings", 0).name.as_str(), got("Webdings", 0).name.as_str()], ["Arial"; 2]);
        let symbol = got("Symbol", 0);
        assert_eq!((symbol.name.as_str(), symbol.sized().char_set), ("Symbol", 2));
        let face = &symbol.main.face;
        assert_ne!(face.glyph('a' as u32), 0);
        assert_eq!(face.glyph('a' as u32), face.glyph(0xF061));
    }

    /// 粗体挑粗的文件；系统字体照真 Windows 的 Window/text_metrics_system
    #[test]
    fn picks_weight_and_system_font() {
        let bold = choose(&LogFont { weight: 700, ..named("Arial", -11) }).unwrap();
        assert_eq!((bold.sized().weight, bold.sized().bold), (700, false));
        let system = choose(&base_nt::font::stock_font(13).unwrap()).unwrap();
        let s = system.sized();
        assert_eq!(system.name, "System");
        assert_eq!((s.height(), s.ascent, s.descent, s.height() - s.ppem, s.external), (16, 13, 3, 3, 0));
        assert_eq!((s.average, s.widest, s.weight, s.first, s.last, s.default_char), (7, 14, 700, 32, 8482, 8364));
        assert_eq!(s.pitch_and_family, 0x21);
    }

    /// Arial 里没有的中文到别的字体里找
    #[test]
    fn missing_characters_fall_back() {
        let arial = choose(&named("Arial", -16)).unwrap();
        let laid = arial.layout(&[0x41, 0x4e2d], false);
        assert_eq!(laid[0].0, 0);
        assert_eq!(laid[0].2, 11);
        assert_ne!(laid[1].0, 0, "中文不在 Arial 里");
        assert_ne!(laid[1].1, 0);
        assert!(laid[1].2 > 8);
        let pair = arial.layout(&[0xd83d, 0xde00], false);
        assert_eq!(pair.len(), 2);
        assert_eq!(pair[1].2, 0);
    }

    /// 一条里的家族名、样式、字符集、类型
    fn read(entries: &[u8]) -> Vec<(String, String, u8, u32)> {
        let text = |b: &[u8]| {
            let units: Vec<u16> =
                b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            String::from_utf16_lossy(&units)
        };
        assert_eq!(entries.len() % font::ENUM_ENTRY_SIZE, 0);
        entries
            .chunks(font::ENUM_ENTRY_SIZE)
            .map(|b| (text(&b[32..96]), text(&b[224..288]), b[27], u32::from(b[0])))
            .collect()
    }

    /// Window/fontlist_families_all、_families_arial、_fonts_arial。老接口全列只报一次，
    /// 点名列才带字符集别名。Ex 的每种字符集仍然都在。
    #[test]
    fn old_families_and_extended_scripts_are_separate() {
        let all = read(&family_list(""));
        let mut seen = std::collections::HashSet::new();
        for (name, _, _, _) in &all {
            assert!(seen.insert(name.to_lowercase()), "{name}");
        }
        assert!(seen.contains("arial") && !seen.contains("arial ce"));
        let arial = read(&family_list("arial"));
        assert_eq!(arial.len(), 28);
        for group in arial.as_chunks::<7>().0 {
            assert_eq!(group.iter().map(|entry| entry.2).collect::<Vec<_>>(), [0, 0, 186, 238, 204, 161, 162]);
            assert_eq!(group[0].0, "Arial");
            assert_eq!(group[3].0, "Arial CE");
        }
        assert_eq!(read(&family_list("Arial Bold")).len(), 7);
        let ce = read(&family_list("Arial CE"));
        assert_eq!(ce.len(), 28);
        assert!(ce.iter().all(|row| row.0 == "Arial CE"));
        assert_eq!(ce[0].2, 238);
        for family in ["Times New Roman", "Courier New"] {
            assert_eq!(read(&family_list(family)).len(), 24);
        }
        assert_eq!(read(&enumerate("Arial", font::DEFAULT_CHARSET)).len(), 34);
        assert!(family_list("No Such Font 123").is_empty());
    }

    /// 真 Windows 的 Window/fontlist_arial*、fontlist_name_*、fontlist_cjk_*
    #[test]
    fn listing_follows_windows() {
        let count = |name: &str, wanted: u8| read(&enumerate(name, wanted)).len();
        let styles: Vec<String> = read(&enumerate("Arial", 0)).into_iter().map(|e| e.1).collect();
        assert_eq!(styles.len(), 4);
        for style in ["Regular", "Bold", "Italic", "Bold Italic"] {
            assert!(styles.iter().any(|s| s == style), "{style}");
        }
        assert_eq!(count("Arial", font::DEFAULT_CHARSET), 34);
        assert_eq!(count("Arial Bold", font::DEFAULT_CHARSET), 9);
        for (name, wanted) in [("Arial", 134), ("Arial", 2), ("Arial ", 1), ("Arial,Bold", 1), ("No Such Font 123", 1)]
        {
            assert_eq!(count(name, wanted), 0, "{name} {wanted}");
        }
        let first = |name: &str| read(&enumerate(name, font::DEFAULT_CHARSET)).swap_remove(0);
        assert_eq!(first("ARIAL").0, "Arial");
        assert_eq!(first("Arial CE").0, "Arial CE");
        assert_eq!(first("ＭＳ ゴシック").0, "MS Gothic");
        assert_eq!(first("ｍｓ ゴシック").0, "MS Gothic");
        assert_eq!(first("Helv").0, "Helv");
        assert_eq!(first("System"), ("System".into(), String::new(), 0, 1));
        assert_eq!(first("Terminal"), ("Terminal".into(), String::new(), 255, 1));
        let song = read(&enumerate("宋体", font::DEFAULT_CHARSET));
        assert_eq!(
            song.iter().filter(|e| e.1 == "Regular").map(|e| (e.0.as_str(), e.2)).collect::<Vec<_>>(),
            [("SimSun", 0), ("SimSun", 134)]
        );
        assert!(read(&enumerate("@SimSun", 134)).iter().all(|e| e.0 == "@SimSun"));
        assert_eq!(count("@Arial", font::DEFAULT_CHARSET), 0, "西文字体没有竖排的");
        for (name, wanted, answer) in [("Helvetica", 1, 34), ("Times", 1, 34), ("Symbol", 1, 1), ("Symbol", 2, 1)] {
            assert_eq!(count(name, wanted), answer, "{name} {wanted}");
        }
        let pitch = |name: &str| enumerate(name, font::DEFAULT_CHARSET)[31];
        assert_eq!([pitch("Symbol"), pitch("SimSun"), pitch("MS Gothic")], [0x12, 0x02, 0x31]);
    }

    /// 列出来的名字截到 31 个字，拿它再要还是那个字体，横的竖的、列和画都一样
    #[test]
    fn long_names_come_back() {
        let long = known().iter().map(|k| &k.naming.family).find(|f| f.encode_utf16().count() > 31);
        let Some(long) = long else { return };
        let cut: String = long.chars().take(31).collect();
        assert!(!enumerate(&cut, font::DEFAULT_CHARSET).is_empty(), "{cut}");
        assert_eq!(choose(&named(&cut, -12)).map(|c| known()[c.main.index].naming.family.clone()).as_ref(), Some(long));
        assert!(Wanted::new("Avenir Next Condensed Ultra Lig").is("Avenir Next Condensed Ultra Light"));
        assert!(
            !Wanted::new("Avenir Next Condensed Ultra Li").is("Avenir Next Condensed Ultra Light"),
            "30 个字的没截过"
        );
        assert!(!Wanted::new("Avenir Next").is("Avenir Next Condensed"));
    }

    /// 假的字体：家族名、全名、粗细
    fn made(family: &str, full: &str, weight: i32) -> Known {
        let naming = Naming {
            families: vec![family.into()],
            typographic: Vec::new(),
            family: family.into(),
            postscript: full.replace(' ', ""),
            weight,
            italic: false,
        };
        let (path, directory) = (PathBuf::new(), Directory::default());
        Known {
            path,
            directory,
            naming,
            full: full.into(),
            style: String::new(),
            signature: [0; 24],
            signed: false,
            held: None,
            outline: OnceLock::new(),
            glyphs: OnceLock::new(),
            cmap: OnceLock::new(),
        }
    }

    /// 长名字（真 Windows Server 2025，程序现拼的字体）：LOGFONT 放得下的 31 个字一样就是同一个家族，一起列、一起挑粗细；
    /// 30 个字的放得下，多一个字都不是。竖排的 `@` 占一个字
    #[test]
    fn families_are_told_apart_by_what_fits_in_a_logfont() {
        let (long, short) = ("KQ Alpha Display Semi Condensed", "KQ Bravo Display SemiCondensed");
        assert_eq!((long.len(), short.len()), (31, 30));
        // 照文件名排，名字更长的在前面
        let fonts = |base: &str| {
            let named = |more: &str, weight| made(&format!("{base}{more}"), &format!("{base}{more}"), weight);
            vec![
                named(" Condensed", 400),
                named(" Medium", 500),
                named("", 400),
                made(base, &format!("{base} Bold"), 700),
            ]
        };
        let picks =
            |all: &[Known], name: &str| [400, 500, 700].map(|w| installed(|name| closest(all, name, w, false), name));

        let all = fonts(long);
        assert_eq!(styles(&all, long), [0, 1, 2, 3]);
        // 一样近的真 Windows 挑先装的；底座没有先后，挑名字正好的
        assert_eq!(picks(&all, long), [Some(2), Some(1), Some(3)]);
        assert_eq!(styles(&all[..2], long), [0, 1], "正好叫这个名字的没装也一样");
        assert_eq!(families(&all), [0], "不给名字时只列一条");

        let all = fonts(short);
        assert_eq!(styles(&all, short), [2, 3]);
        assert_eq!(picks(&all, short), [Some(2), Some(2), Some(3)]);
        assert_eq!((styles(&all[..2], short), picks(&all[..2], short)), (vec![], [None; 3]));
        // 截出来带着末尾空格的是另一个家族，拿它再要还找得到
        let cut = format!("{short} ");
        assert_eq!(styles(&all, &cut), [0, 1]);
        assert_eq!(picks(&all, &cut), [Some(0), Some(1), Some(1)]);
        assert_eq!(families(&all), [0, 2]);
        assert_eq!(picks(&all, &format!("@{short}")), [Some(2), Some(1), Some(3)], "竖排的只剩 30 个字的地方");
        assert_eq!(styles(&all, &format!("@{short}")), [0, 1, 2, 3]);
        let shorter = "KQ India Display SemiCondense";
        assert_eq!(picks(&fonts(shorter), &format!("@{shorter}")), [Some(2), Some(2), Some(3)]);

        let nameless = [made("", "", 400)];
        assert_eq!(["", "@", " "].map(|name| installed(|name| closest(&nameless, name, 400, false), name)), [None; 3]);

        // 全名也只比 31 个字
        let all = [made("KQ A", long, 400), made("KQ B", &format!("{long} Condensed"), 400), made("KQ C", short, 400)];
        let full = |name: &str| called(&all, &Wanted::new(name), Called::Full);
        assert_eq!((full(long), full(short), full(&short[..29])), (vec![0, 1], vec![2], vec![]));
    }

    /// 同一个字体在几个文件夹里（这台 Mac 的 `/Library/Fonts/Arial Unicode.ttf` 就是指着系统那一份的链接）只算一个，
    /// 先来的算；同一家族的别的样式都在
    #[test]
    fn a_font_in_two_folders_counts_once() {
        let home = std::env::temp_dir().join(format!("base-fonts-twice-{}", std::process::id()));
        let (system, mine) = (home.join("system"), home.join("mine"));
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&mine).unwrap();
        let mac = Path::new(FOLDERS[1]);
        std::fs::copy(mac.join("Arial.ttf"), system.join("Arial.ttf")).unwrap();
        std::fs::copy(mac.join("Arial.ttf"), mine.join("arial copy.ttf")).unwrap();
        std::os::unix::fs::symlink(system.join("Arial.ttf"), mine.join("Arial.ttf")).unwrap();
        std::os::unix::fs::symlink(mac.join("Arial Bold.ttf"), mine.join("Arial Bold.ttf")).unwrap();
        let found = scan(&[&system, &mine]);
        let found: Vec<_> = found.iter().map(|k| (k.path.clone(), k.full.as_str())).collect();
        assert_eq!(found, [(system.join("Arial.ttf"), "Arial"), (mine.join("Arial Bold.ttf"), "Arial Bold")]);
        std::fs::remove_dir_all(&home).unwrap();
        // 全名一样、PostScript 名不一样的（「.SF Compact」的正体、斜体）是两个字体
        let italic = Path::new(FOLDERS[0]).join("SFCompactItalic.ttf");
        assert!(!italic.exists() || known().iter().any(|k| k.path == italic));
        // 真列出来的也不重样
        let listed = read(&enumerate("Arial Unicode MS", font::DEFAULT_CHARSET));
        let mut seen = std::collections::HashSet::new();
        assert!(!listed.is_empty() && listed.iter().all(|one| seen.insert(one)), "{listed:?}");
    }

    /// 点阵字体的 tmPitchAndFamily 不说自己有轮廓；真装了的字体名不分大小写
    #[test]
    fn raster_fonts_have_no_outline_bits() {
        for name in ["MS Sans Serif", "Courier", "Fixedsys", "System"] {
            assert_eq!(choose(&named(name, -12)).unwrap().sized().pitch_and_family & OUTLINED, 0, "{name}");
        }
        assert_eq!(choose(&named("COURIER NEW", -12)).unwrap().name, "Courier New");
    }

    /// 不给名字：每个家族、每种字符集一条，不重样；别名、Mac 界面自己用的不列（Window/fontlist_all）
    #[test]
    fn listing_everything_has_no_repeats() {
        let all = read(&enumerate("", font::DEFAULT_CHARSET));
        let mut seen = std::collections::HashSet::new();
        for (family, _, char_set, _) in &all {
            assert!(seen.insert((family.to_lowercase(), *char_set)), "{family} {char_set}");
            assert!(!family.starts_with('.') && family != "MS Shell Dlg" && family != "Arial CE", "{family}");
        }
        for name in ["Arial", "Microsoft YaHei", "@Microsoft YaHei", "SimSun", "Segoe UI", "System"] {
            assert!(all.iter().any(|e| e.0 == name), "{name}");
        }
    }

    /// 冬青黑体把粗细写进家族名：合起来的名字也找得到，粗的挑粗的那个文件
    #[test]
    fn weights_in_family_names_are_found() {
        let (thin, bold) = (member("Hiragino Sans GB", 400, false), member("Hiragino Sans GB", 700, false));
        assert!(thin.is_some() && thin != bold);
        let family = |face: &str| choose(&named(face, -12)).map(|c| known()[c.main.index].naming.family.clone());
        assert_eq!(family("MS Gothic").as_deref(), Some("Hiragino Sans W4"));
        // 粗的不拿字少一截的顶（W7 到 W9 没有「你」）
        let bold = known()[member("Hiragino Sans", 700, false).unwrap()].naming.family.clone();
        assert_eq!(bold, "Hiragino Sans W6");
    }

    /// 字体名从登记表里找得到文件，文件在 Fonts 文件夹里开得了
    #[test]
    fn registered_files_can_be_opened() {
        let home = std::env::temp_dir().join(format!("base-fonts-{}", std::process::id()));
        let (fonts, stamp) = (home.join("Fonts"), home.join("stamp"));
        // 安装程序放的留着、不盖；自己摆的断了的收走，别人的链接不动
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("Arial.ttf"), b"mine").unwrap();
        std::os::unix::fs::symlink("/Library/Fonts/No Such Font.ttf", fonts.join("gone.ttf")).unwrap();
        std::os::unix::fs::symlink("/nowhere/x.ttf", fonts.join("other.ttf")).unwrap();
        // 上一个运行时带的、环境原来在的地方的，那头还在也换成现在的
        let old = home.join("old/share/wine/fonts");
        std::fs::create_dir_all(&old).unwrap();
        for name in ["marlett.ttf", ICONS_FILE] {
            std::fs::write(old.join(name), b"old").unwrap();
            std::os::unix::fs::symlink(old.join(name), fonts.join(name)).unwrap();
        }
        assert!(!is_placed_from(&fonts.join("marlett.ttf"), &home.join(ICONS_FILE)));
        place_links(&fonts, &stamp);
        std::fs::remove_dir_all(home.join("old")).unwrap();
        assert!(is_placed_from(&fonts.join(ICONS_FILE), &home.join(ICONS_FILE)));
        assert!(is_placed_from(&fonts.join("arialbd.ttf"), &home.join(ICONS_FILE)));
        assert!(!is_placed_from(&fonts.join("other.ttf"), &home.join(ICONS_FILE)));
        assert!(std::fs::read(fonts.join("marlett.ttf")).is_ok_and(|now| now != b"old") || brought().is_empty());
        assert_eq!(std::fs::read(fonts.join("Arial.ttf")).unwrap(), b"mine");
        assert!(fonts.join("gone.ttf").symlink_metadata().is_err());
        assert!(fonts.join("other.ttf").symlink_metadata().is_ok());
        // 摆过的不再摆
        std::fs::remove_file(fonts.join("arialbd.ttf")).unwrap();
        place_links(&fonts, &stamp);
        assert!(!fonts.join("arialbd.ttf").exists());
        std::fs::write(&stamp, b"old").unwrap();
        place_links(&fonts, &stamp);
        let values = registered();
        for (name, file) in &values {
            assert!(name.encode_utf16().count() <= 255, "{file} 的名字太长");
        }
        for family in ["Segoe UI", "Arial", "Microsoft YaHei"] {
            let first = values.iter().find(|(name, _)| name.starts_with(family)).unwrap();
            assert!(first.0[family.len()..].starts_with(['&', ' ']) && !first.0.contains("Emoji"), "{first:?}");
        }
        for want in ["Arial (TrueType)", "Arial Bold (TrueType)"] {
            assert!(values.iter().any(|(name, _)| name == want), "{want}");
        }
        assert!(values
            .iter()
            .any(|(name, _)| name.split(" & ").any(|n| n.trim_end_matches(" (TrueType)") == "SimSun")));
        for (name, file) in &values {
            assert!(fonts.join(file).is_file(), "{name} {file}");
        }
        for file in ["arialbd.ttf", "simsun.ttc", "msyh.ttc", "seguiemj.ttf", "seguisym.ttf"] {
            assert!(fonts.join(file).is_file(), "{file}");
        }
        for file in ["segmdl2.ttf", "SegoeIcons.ttf"] {
            assert!(std::fs::read(fonts.join(file)).unwrap() == ICONS, "{file}");
        }
        // Mac 界面自己用的不摆、不登记；以前摆过的收走。一半是的（苹方那样的）照摆
        for file in ["SFNS.ttf", "LastResort.otf"] {
            let mac = Path::new(FOLDERS[0]).join(file);
            assert!(mac.is_file() && !values.iter().any(|(_, f)| f == file), "{file}");
            assert!(fonts.join(file).symlink_metadata().is_err(), "{file}");
            std::os::unix::fs::symlink(mac, fonts.join(file)).unwrap();
        }
        assert!(fonts.join("AppleSDGothicNeo.ttc").is_file());
        std::fs::write(&stamp, b"old").unwrap();
        place_links(&fonts, &stamp);
        assert!(fonts.join("SFNS.ttf").symlink_metadata().is_err());
        // 一个文件登记一条，名字是里头每个字体的全名（真 Windows 的 fontfiles keys）
        for (name, file) in [
            ("Microsoft YaHei & Microsoft YaHei UI (TrueType)", "msyh.ttc"),
            ("Segoe UI Bold Italic (TrueType)", "segoeuiz.ttf"),
        ] {
            assert_eq!(values.iter().filter(|v| v.1 == file).map(|v| &*v.0).collect::<Vec<_>>(), [name]);
        }
        // 图标字体没了再写一份；写了一半的不留下
        std::fs::remove_file(home.join(ICONS_FILE)).unwrap();
        place_links(&fonts, &stamp);
        assert!(std::fs::read(fonts.join("segmdl2.ttf")).unwrap() == ICONS);
        let left = std::fs::read_dir(&home).unwrap().flatten().count();
        assert_eq!(left, 3, "Fonts、stamp、图标字体");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// 开 Windows 自带的字体文件，翻出来的是它自己的名字；程序自己装的同名文件不动
    #[test]
    fn a_windows_font_file_carries_its_own_name() {
        let home = std::env::temp_dir().join(format!("base-fonts-dressed-{}", std::process::id()));
        let fonts = home.join("drive_c/windows/Fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        place_links(&fonts, &home.join("stamp"));
        let rows = |file: &str| base_nt::renamed::rows().filter(|r| r.file == file).collect::<Vec<_>>();
        let named = |file: &str| {
            let (path, mac) = (fonts.join(file), std::fs::read_link(fonts.join(file)).unwrap());
            assert!(dress_with(&fonts, file, rows(file), known()).is_some(), "{file} {mac:?}");
            assert!(path.symlink_metadata().unwrap().is_symlink() && std::fs::read_link(&path).unwrap() != mac);
            faces_in(&path)
                .iter()
                .map(|k| (k.naming.family.clone(), k.naming.weight, k.full.clone()))
                .collect::<Vec<_>>()
        };
        let face = |family: &str, weight, full: &str| (family.to_string(), weight, full.to_string());
        assert_eq!(
            named("msyhbd.ttc"),
            [
                face("Microsoft YaHei", 700, "Microsoft YaHei Bold"),
                face("Microsoft YaHei UI", 700, "Microsoft YaHei UI Bold")
            ]
        );
        assert_eq!(named("consola.ttf"), [face("Consolas", 400, "Consolas")]);
        // 字形还是 Mac 那个字体的：「中」有
        let made = faces_in(&fonts.join("msyhbd.ttc"));
        assert!(made[0].directory.find(b"glyf").or(made[0].directory.find(b"CFF ")).is_some());
        std::fs::remove_file(fonts.join("segoeui.ttf")).unwrap();
        std::fs::write(fonts.join("segoeui.ttf"), b"mine").unwrap();
        assert!(dress_with(&fonts, "segoeui.ttf", rows("segoeui.ttf"), known()).is_none());
        assert_eq!(std::fs::read(fonts.join("segoeui.ttf")).unwrap(), b"mine");
        std::fs::remove_dir_all(&home).unwrap();
    }
}
