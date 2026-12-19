// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 上的字体文件（ADR 0284）：头一回要字时把系统字体文件夹里的字体认一遍（name 表的各种语言的家族名、粗细、斜体），
//! 程序要的字体名照 Windows 的替换（文档「Font Substitutes」那一类：MS Shell Dlg 换 Microsoft Sans Serif 这种）换成 Mac 有的，
//! 挑粗细、斜体最接近的那个，读它算度量要的表（[`base_nt::font`]）。认不得的名字和空名字用 Arial（真 Windows 的 Window/text_faces）。
//!
//! 只读 `/System/Library/Fonts`、`/System/Library/Fonts/Supplemental`、`/Library/Fonts`，不碰用户自己的文件夹；
//! 底座不带微软的字体文件。字体里没有的字（Arial 里的中文）依次找几个 Mac 自带的、字多的字体。

use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use base_nt::font::{self, Directory, Face, LogFont, Naming, Sized};

const FOLDERS: [&str; 3] = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts"];

/// 一张表最多读多大（再大的不是正常的字体）
const LARGEST_TABLE: u32 = 64 << 20;

/// 中文宋体、黑体在 Mac 上依次试的
const SONG: &[&str] = &["Songti SC", "STSong", "Hiragino Sans GB", "Heiti SC"];
const HEI: &[&str] = &["PingFang SC", "Hiragino Sans GB", "Heiti SC", "STHeiti"];

/// Windows 的字体名（第一个是答给程序的名字，比的时候不分大小写）→ Mac 上依次试的家族
const SUBSTITUTES: &[(&[&str], &[&str])] = &[
    (&["MS Shell Dlg"], &["Microsoft Sans Serif"]),
    (&["MS Shell Dlg 2"], &["Tahoma"]),
    (&["MS Sans Serif"], &["Microsoft Sans Serif"]),
    (&["System"], &["Microsoft Sans Serif"]),
    (&["Segoe UI"], &["Helvetica Neue", "Arial"]),
    (&["Terminal"], &["Courier New"]),
    (&["Fixedsys"], &["Courier New"]),
    (&["Courier"], &["Courier New"]),
    (&["Consolas"], &["Menlo", "Courier New"]),
    (&["Lucida Console"], &["Menlo", "Courier New"]),
    (&["SimSun", "宋体"], SONG),
    (&["NSimSun", "新宋体"], SONG),
    (&["SimHei", "黑体"], HEI),
    (&["Microsoft YaHei", "微软雅黑"], HEI),
    (&["Microsoft YaHei UI"], HEI),
    (&["KaiTi", "楷体"], &["Kaiti SC", "STKaiti", "Songti SC"]),
    (&["FangSong", "仿宋"], &["STFangsong", "Songti SC"]),
    (
        &["MS Gothic", "ＭＳ ゴシック", "MS UI Gothic", "Meiryo", "メイリオ", "Yu Gothic"],
        &["Hiragino Sans", "Hiragino Kaku Gothic ProN"],
    ),
    (&["Malgun Gothic", "맑은 고딕", "Gulim", "굴림", "Dotum"], &["Apple SD Gothic Neo"]),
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
];

/// 认出来的一个字体：在哪个文件、表目录、名字
pub struct Known {
    pub path: PathBuf,
    pub directory: Directory,
    pub naming: Naming,
}

fn read_at(file: &File, at: u64, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    file.read_exact_at(&mut b, at).ok()?;
    Some(b)
}

fn table(file: &File, d: &Directory, tag: &[u8; 4]) -> Option<Vec<u8>> {
    let (at, n) = d.find(tag)?;
    if n > LARGEST_TABLE {
        return None;
    }
    read_at(file, u64::from(at), n as usize)
}

fn scan() -> Vec<Known> {
    let mut out = Vec::new();
    for folder in FOLDERS {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                matches!(ext.as_deref(), Some("ttf" | "ttc" | "otf" | "otc"))
            })
            .collect();
        paths.sort();
        for path in paths {
            let Ok(file) = File::open(&path) else { continue };
            for directory in font::directories(&mut |at, n| read_at(&file, at, n)) {
                let Some(name) = table(&file, &directory, b"name") else { continue };
                let os2 = table(&file, &directory, b"OS/2");
                let head = table(&file, &directory, b"head");
                let Some(naming) = font::naming(&name, os2.as_deref(), head.as_deref()) else { continue };
                out.push(Known { path: path.clone(), directory, naming });
            }
        }
    }
    out
}

/// Mac 上认出来的字体（头一回调时认）
pub fn known() -> &'static [Known] {
    static KNOWN: OnceLock<Vec<Known>> = OnceLock::new();
    KNOWN.get_or_init(scan)
}

/// 第 `i` 个认出来的字体的表（读过的留着）
fn face_of(i: usize) -> Option<Arc<Face>> {
    static FACES: OnceLock<Mutex<HashMap<usize, Option<Arc<Face>>>>> = OnceLock::new();
    let faces = FACES.get_or_init(Default::default);
    if let Some(found) = faces.lock().unwrap_or_else(PoisonError::into_inner).get(&i) {
        return found.clone();
    }
    let k = known().get(i)?;
    let face = File::open(&k.path).ok().and_then(|file| {
        Face::parse(k.naming.family.clone(), &mut |tag| table(&file, &k.directory, tag)).map(Arc::new)
    });
    faces.lock().unwrap_or_else(PoisonError::into_inner).insert(i, face.clone());
    face
}

/// 家族 `family`（哪种语言的名字都行，不分大小写）里粗细、斜体最接近的那个
fn member(family: &str, weight: i32, italic: bool) -> Option<usize> {
    let want = family.to_lowercase();
    known()
        .iter()
        .enumerate()
        .filter(|(_, k)| k.naming.families.iter().any(|f| f.to_lowercase() == want))
        .min_by_key(|(_, k)| (i32::from(k.naming.italic != italic) * 10_000) + (k.naming.weight - weight).abs())
        .map(|(i, _)| i)
}

/// 选中的一个字体文件和它在这个字号下的样子
pub struct Picked {
    pub face: Arc<Face>,
    pub postscript: String,
    pub sized: Sized,
    /// [`known`] 里第几个
    index: usize,
}

impl Picked {
    /// 字体文件里的一张表（GetFontData）；`None` 是没有这张表
    pub fn table(&self, tag: &[u8; 4]) -> Option<Vec<u8>> {
        let k = known().get(self.index)?;
        table(&File::open(&k.path).ok()?, &k.directory, tag)
    }

    /// 整个字体文件（GetFontData 的表给 0）
    pub fn file(&self) -> Option<Vec<u8>> {
        let k = known().get(self.index)?;
        let bytes = std::fs::read(&k.path).ok()?;
        (bytes.len() as u64 <= u64::from(LARGEST_TABLE)).then_some(bytes)
    }
}

fn pick(i: usize, lf: &LogFont) -> Option<Picked> {
    let face = face_of(i)?;
    let sized = face.size(lf);
    Some(Picked { postscript: known().get(i)?.naming.postscript.clone(), face, sized, index: i })
}

/// 程序要的字体在 Mac 上是哪个
pub struct Chosen {
    /// GetTextFaceW 答的名字
    pub name: String,
    pub main: Picked,
    lf: LogFont,
    fallbacks: OnceLock<Vec<Picked>>,
}

impl Chosen {
    /// 度量（[`base_nt::font::text_metrics`] 用的）
    pub fn sized(&self) -> &Sized {
        &self.main.sized
    }

    /// 没有的字去找的那几个：字号和主字体一样
    fn fallbacks(&self) -> &[Picked] {
        self.fallbacks.get_or_init(|| {
            let lf = LogFont { height: -self.main.sized.ppem, ..self.lf };
            let italic = self.lf.italic != 0;
            FALLBACK
                .iter()
                .filter_map(|family| member(family, weight_of(&self.lf), italic))
                .filter_map(|i| pick(i, &lf))
                .collect()
        })
    }

    /// 一串 UTF-16 的字（或 `glyph_index` 时是字形号）每个摆成：用哪个字体（0 是主字体，往后是 [`Self::fallbacks`]）、字形号、多宽。
    /// 代理对的后一半宽是 0、不画
    pub fn layout(&self, units: &[u16], glyph_index: bool) -> Vec<(usize, u16, i32)> {
        let main = &self.main;
        if glyph_index {
            return units.iter().map(|&g| (0, g, main.face.advance(&main.sized, g))).collect();
        }
        let mut out = Vec::with_capacity(units.len());
        for c in char::decode_utf16(units.iter().copied()) {
            let (code, wide) = match c {
                Ok(c) => (c as u32, c.len_utf16() == 2),
                Err(e) => (u32::from(e.unpaired_surrogate()), false),
            };
            let mut found = (0, main.face.glyph(code));
            if found.1 == 0 && code >= 0x20 {
                if let Some((i, g)) = self
                    .fallbacks()
                    .iter()
                    .enumerate()
                    .find_map(|(i, p)| Some((i + 1, p.face.glyph(code))).filter(|f| f.1 != 0))
                {
                    found = (i, g);
                }
            }
            let picked = self.picked(found.0);
            out.push((found.0, found.1, picked.face.advance(&picked.sized, found.1)));
            if wide {
                out.push((found.0, 0, 0));
            }
        }
        out
    }

    /// [`Self::layout`] 给的第几个字体
    pub fn picked(&self, which: usize) -> &Picked {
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

/// 照 Windows 的替换表、Mac 上有的字体挑一个
fn choose_now(lf: &LogFont) -> Option<Chosen> {
    let asked = lf.face_name();
    let asked = asked.trim();
    let lower = asked.to_lowercase();
    let (weight, italic) = (weight_of(lf), lf.italic != 0);
    let substitute = SUBSTITUTES.iter().find(|(names, _)| names.iter().any(|n| n.to_lowercase() == lower));
    let (name, i) = match substitute {
        Some((names, families)) => (names[0].to_string(), families.iter().find_map(|f| member(f, weight, italic))),
        None if !asked.is_empty() => match member(asked, weight, italic) {
            Some(i) => (known()[i].naming.family.clone(), Some(i)),
            None => (String::new(), None),
        },
        None => (String::new(), None),
    };
    let (name, i) = match i {
        Some(i) => (name, i),
        None => {
            let i = member("Arial", weight, italic).or_else(|| (!known().is_empty()).then_some(0))?;
            (known()[i].naming.family.clone(), i)
        }
    };
    let system = name == "System";
    // 系统字体在 Windows 上是点阵字体，只有一个字号，Mac 上没有：Microsoft Sans Serif 字高 16 加粗以后高、上、下、平均宽都一样，
    // 别的几样照真 Windows 的 Window/text_metrics_system；要多大都是这个字号（Window/text_faces）
    // 库存的 SYSTEM_FONT 带着 lfWidth 7，点阵字体不照它横着拉
    let sized_as = if system { LogFont { height: 16, width: 0, weight: font::FW_BOLD, ..*lf } } else { *lf };
    let mut main = pick(i, &sized_as)?;
    if system {
        main.sized.widest = 14;
        main.sized.last = 8482;
        main.sized.default_char = 8364;
        main.sized.pitch_and_family = font::FF_SWISS | font::TMPF_FIXED_PITCH;
    }
    Some(Chosen { name, main, lf: sized_as, fallbacks: OnceLock::new() })
}

/// 程序要的字体（[`LogFont`]）在 Mac 上是哪个；挑过的留着。一个字体也认不出答 None
pub fn choose(lf: &LogFont) -> Option<Arc<Chosen>> {
    static CHOSEN: OnceLock<Mutex<HashMap<LogFont, Arc<Chosen>>>> = OnceLock::new();
    let chosen = CHOSEN.get_or_init(Default::default);
    if let Some(found) = chosen.lock().unwrap_or_else(PoisonError::into_inner).get(lf) {
        return Some(found.clone());
    }
    let made = Arc::new(choose_now(lf)?);
    let mut kept = chosen.lock().unwrap_or_else(PoisonError::into_inner);
    // 程序一直建新字号的也不会越攒越多
    if kept.len() >= 4096 {
        kept.clear();
    }
    kept.insert(*lf, made.clone());
    Some(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(face: &str, height: i32) -> LogFont {
        LogFont { height, weight: 400, char_set: font::DEFAULT_CHARSET, ..LogFont::default() }.with_face(face)
    }

    /// 真 Windows 的 Window/text_faces：替换的答程序给的那个名字，中文名答英文名，认不得的、空的答 Arial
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
}
