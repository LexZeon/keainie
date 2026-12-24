// SPDX-License-Identifier: MIT
//! 微调和涂点阵，照自己造的小字体一题题和真 Windows 的答案比。头一批（tools/nt-answers/hint/make.py）：one 是一条条指令，two 是舍入，
//! draw 是怎么涂；第二批（同一个文件夹的 boxes.py）：path 是圈从哪起，box、boy、low、edge 是框怎么切，mast 是斜率，fat 是假的粗体的
//! 轮廓。每行是题目、字形号、格式、多少字节、GLYPHMETRICS、数据；格式是 abc 的是 GetCharABCWidthsI 和 GetCharWidthI。

use std::collections::BTreeMap;
use std::path::Path;

use base_nt::font::{directories, Directory, Face, LogFont};
use base_nt::hint::Program;
use base_nt::outline::{Matrix, Shape};

fn data(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers/hint").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}：{e}", path.display()))
}

struct Font {
    bytes: Vec<u8>,
    directory: Directory,
    face: Face,
    program: Program,
}

impl Font {
    fn open(bytes: Vec<u8>) -> Option<Font> {
        let directory = directories(&mut |at, n| part(&bytes, at as usize, n)).pop()?;
        let mut table = |tag: &[u8; 4]| directory.find(tag).and_then(|(at, n)| part(&bytes, at as usize, n as usize));
        let face = Face::parse(String::new(), &mut table)?;
        let program = Program::parse(&mut table)?;
        Some(Font { directory, face, program, bytes })
    }

    /// 和底座一样的走法（host 的 `Picked::shape`）
    fn shape(&self, lf: &LogFont, matrix: &Matrix, format: u32, glyph: u16) -> Option<Shape> {
        let fit = self.face.fit(&self.face.size(lf), matrix, format);
        let strike = if fit.plain { None } else { self.program.strike(fit.size) };
        let strike = strike.unwrap_or_else(|| self.program.plain(fit.size.ppem));
        let (from, size) = self.directory.find(b"glyf")?;
        let mut read = |at: u32, n: usize| {
            (at as usize + n <= size as usize).then(|| part(&self.bytes, (from + at) as usize, n)).flatten()
        };
        let g = self.program.glyph(&strike, glyph, &mut read)?;
        Some(fit.shape(g.steps(), g.gaps(&fit.size, &fit.rest), g.pixels(), self.face.units_wide(glyph)))
    }
}

fn part(b: &[u8], at: usize, n: usize) -> Option<Vec<u8>> {
    b.get(at..at.checked_add(n)?).map(<[u8]>::to_vec)
}

/// 题目的名字（字体、变成什么样、几个像素，没写字体的是 draw）→ 哪个字体、要什么样的、变换
fn asked(tag: &str) -> (&'static str, LogFont, Matrix) {
    let split = tag.find(|c: char| c.is_ascii_digit()).unwrap_or(tag.len());
    let (mut kind, size) = (&tag[..split], tag[split..].parse().unwrap_or(16));
    let mut font = "draw.ttf";
    for name in FONTS {
        if let Some(rest) = kind.strip_prefix(name.trim_end_matches(".ttf")) {
            (font, kind) = (name, rest);
        }
    }
    let mut lf = LogFont { height: -size, weight: 400, char_set: 1, ..LogFont::default() };
    let mut matrix = Matrix::SAME;
    let m = |a: f64, b: f64, c: f64, d: f64| Matrix { a, b, c, d };
    if let Some(rest) = kind.strip_prefix("bold") {
        (lf.weight, kind) = (700, rest);
    }
    if let Some(rest) = kind.strip_prefix("slant") {
        (lf.italic, kind) = (1, rest);
    }
    match kind {
        "" => {}
        "narrow" => lf.width = 6,
        // box 的平均字宽是半个 em：横着拉宽一倍
        "spread" => lf.width = size,
        "turn" => matrix = m(0.0, 1.0, -1.0, 0.0),
        "back" => matrix = m(0.0, -1.0, 1.0, 0.0),
        "flip" => matrix = m(1.0, 0.0, 0.0, -1.0),
        "mirror" => matrix = m(-1.0, 0.0, 0.0, 1.0),
        "wide" => matrix = m(2.0, 0.0, 0.0, 1.0),
        "high" => matrix = m(1.0, 0.0, 0.0, 2.0),
        "half" => matrix = m(0.5, 0.0, 0.0, 0.5),
        "lean" => matrix = m(1.0, 0.0, 0.25, 1.0),
        "tilt" => matrix = m(0.5, 56756.0 / 65536.0, 8780.0 / 65536.0 - 1.0, 0.5),
        _ => panic!("不认得的题：{tag}"),
    }
    (font, lf, matrix)
}

/// 还对不上的：题目、字形号、格式
const NOT_YET: &[(&str, &[u16], &str)] = &[
    // 上一个字形写进控制值、暮光区的，真 Windows 留给下一个字形看（谁先画谁后画，结果不一样）；我们每个字形都从 prep 跑完的样子起
    ("one", &[4, 178], "2"),
    // 从暮光区的点量没放大的距离（MDRP），真 Windows 两回答的不一样（11 像素、1 像素）
    ("one", &[175], "2"),
    // 细的弯笔：补不补短茬、补哪一格，差一格；灰度差 1/64～3/64
    ("draw16", &[46], "1"),
    ("draw16", &[6, 12, 42], "6"),
    ("draw11", &[40], "1"),
    ("turn16", &[29, 58], "1"),
    ("flip16", &[30, 46], "1"),
    ("lean16", &[36, 46], "1"),
    ("bold16", &[5, 16, 41, 43, 46, 57], "1"),
    ("slant16", &[11, 46], "1"),
    // 没有直线、全是控制点的小圈：左上角少一个点
    ("path32", &[22, 30, 38, 39], "1"),
    // 灰度差 1/16
    ("boxlean7", &[0, 12], "5"),
    ("boxlean21", &[1, 3, 5, 11], "5"),
    // 假的粗体伸到字体下线以下的，这份答案里 box 没提上来，同一份里的 mast、fat 提了；另外问过五回，四回里的
    // box 都提了。没弄清和什么有关，照多数的提
    ("boxbold7", &[8, 12], "2"),
    ("boxbold16", &[8, 12], "2"),
    ("boxbold21", &[8, 12], "2"),
    ("boxbold51", &[8, 12], "2"),
    ("boxbold60", &[8, 12], "2"),
    ("boxbold101", &[8, 12], "2"),
    ("boxbold151", &[8, 12], "2"),
    ("boxboldslant51", &[8, 12], "2"),
    // 又粗又斜又横着放大：框窄 1 个像素；转了的粗体：框一样，答的字节数差 4
    ("boxboldslantwide51", &[0, 2], "0"),
    ("boxboldturn60", &[0], "0"),
    // MAT2 斜的粗体，正好 51 像素：差 1 个像素
    ("mastboldlean51", &[1, 2, 3], "2"),
    ("mastboldslantlean51", &[1, 2, 3], "2"),
];

/// 两个轮廓的数据里差过 5/64 个像素的数有几个、一共几个；点数、段数不一样的 None
fn far(mine: &str, answer: &str) -> Option<(usize, usize)> {
    let words = |line: &str| -> Vec<i64> {
        let hex = line.rsplit(' ').next().unwrap_or("").as_bytes();
        let word = |w: &[u8]| u32::from_str_radix(std::str::from_utf8(w).unwrap(), 16).unwrap().swap_bytes() as i32;
        hex.chunks(8).map(|w| word(w).into()).collect()
    };
    let (mine, answer) = (words(mine), words(answer));
    let apart = mine.iter().zip(&answer).filter(|(a, b)| (*a - *b).abs() > 5 * 1024).count();
    (mine.len() == answer.len()).then_some((apart, mine.len()))
}

fn told(shape: Option<Shape>, format: u32) -> String {
    let answer = || {
        let shape = shape?;
        let full = shape.metrics(format);
        let n = shape.needed(format, &full)?;
        let data = if format == 0 { Vec::new() } else { shape.data(format, &full)? };
        let m = shape.shown(format, full);
        let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
        Some(format!("{n} {},{},{},{},{},{} {hex}", m.width, m.height, m.left, m.top, m.step.0, m.step.1))
    };
    answer().unwrap_or_else(|| "-1 0,0,0,0,0,0 ".into())
}

/// 和底座的 GetCharABCWidthsI 一样的走法
fn widths(shape: &Shape) -> String {
    let (a, b) = shape.ink();
    let wide = i32::from(shape.metrics(0).step.0);
    format!("1 {a},{b},{} {wide}", wide - a - b)
}

const FONTS: [&str; 10] =
    ["one.ttf", "two.ttf", "draw.ttf", "path.ttf", "box.ttf", "boy.ttf", "low.ttf", "edge.ttf", "mast.ttf", "fat.ttf"];

fn fonts() -> BTreeMap<&'static str, Font> {
    FONTS.map(|name| (name, Font::open(data(name)).unwrap())).into()
}

#[test]
fn glyphs_match_windows() {
    let fonts = fonts();
    let known = |tag: &str, glyph: u16, format: &str| {
        NOT_YET.iter().any(|k| k.0 == tag && k.1.contains(&glyph) && k.2 == format)
    };
    let mut other = Vec::new();
    let mut count = 0;
    let mut fat = (0, 0);
    let answers = [data("windows-2025.tsv"), data("boxes-2025.tsv")].concat();
    for line in String::from_utf8(answers).unwrap().lines() {
        let words: Vec<_> = line.splitn(4, ' ').collect();
        let [tag, glyph, format, answer] = words[..] else { panic!("看不懂的一行：{line}") };
        let glyph = glyph.parse().unwrap();
        let (font, lf, matrix) = asked(tag);
        let shape = |format: u32| fonts[font].shape(&lf, &matrix, format, glyph);
        let mine = if format == "abc" {
            widths(&shape(0).unwrap())
        } else {
            let format = u32::from_str_radix(format, 16).unwrap();
            told(shape(format), format)
        };
        count += 1;
        // 柱子差不到 5/64 个像素就算对；假的粗体的轮廓一处处对不齐，数有多少差得远的
        if tag.starts_with("fat") {
            let (apart, all) = far(&mine, answer).unwrap_or_else(|| panic!("{tag} {glyph}：点数不一样"));
            fat = (fat.0 + apart, fat.1 + all);
            continue;
        }
        let mine =
            if tag.starts_with("mast") && matches!(far(&mine, answer), Some((0, _))) { answer.into() } else { mine };
        // 以前不对、现在对了的也要说：从 NOT_YET 里拿掉
        if (mine == answer) == known(tag, glyph, format) {
            other.push(format!("{tag} {glyph} {format}：我们 {mine}，真 Windows {answer}"));
        }
    }
    assert_eq!(count, 1348 + 3595);
    println!("假的粗体的轮廓：{} 个数里 {} 个差过 5/64 个像素", fat.1, fat.0);
    assert!(fat.0 * 100 <= fat.1 * 8, "假的粗体的轮廓错多了：{fat:?}");
    assert!(other.is_empty(), "{} 行和记着的不一样：\n{}", other.len(), other.join("\n"));
}

/// 坏字体：每回改几个字节，读得出来就把每个字形都调一遍、涂一遍，不许崩、不许挂住
#[test]
fn broken_fonts_do_no_harm() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut opened = 0;
    for round in 0..400 {
        let mut bytes = data(FONTS[round % FONTS.len()]);
        let start = 12 + 16 * usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
        for _ in 0..1 + next(12) {
            // 表的目录不动：动了多半整个读不出来，考不到后面。一半改在 glyf 以外的小表里，那里一个字节管得宽
            let span = if next(2) == 0 { 1200 } else { bytes.len() - start };
            let at = start + next(span.min(bytes.len() - start));
            bytes[at] = [0, 0xff, 0x7f, 0x80, next(256) as u8][next(5)];
        }
        let Some(font) = Font::open(bytes) else { continue };
        opened += 1;
        let weight = [400, 700][next(2)];
        let (height, italic) = (-[1, 9, 16, 60][next(4)], next(2) as u8);
        let lf = LogFont { height, weight, italic, char_set: 1, ..LogFont::default() };
        let matrix = asked(["draw", "turn", "lean", "half", "tilt"][next(5)]).2;
        for _ in 0..12 {
            let glyph = next(usize::from(font.face.glyphs) + 2) as u16;
            for format in [0, 1, 2, 3, 6] {
                let Some(shape) = font.shape(&lf, &matrix, format, glyph) else { continue };
                let full = shape.metrics(format);
                shape.shown(format, full);
                let (needed, data) = (shape.needed(format, &full), shape.data(format, &full));
                // 问大小的和真给的一样多
                if let (Some(n), Some(data), 1..) = (needed, data, format) {
                    assert_eq!(n as usize, data.len(), "字形 {glyph}，格式 {format}");
                }
            }
        }
    }
    assert!(opened > 200, "只读得出 {opened} 个，改得太狠");
}
