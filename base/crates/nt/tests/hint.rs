// SPDX-License-Identifier: MIT
//! 微调和涂点阵，照自己造的三个小字体（tools/nt-answers/hint/make.py）一题题和真 Windows 的答案比：one 是一条条指令，
//! two 是舍入，draw 是怎么涂。每行是题目、字形号、格式、多少字节、GLYPHMETRICS、数据。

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

/// 题目的名字 → 哪个字体、要什么样的、变换
fn asked(tag: &str) -> (&'static str, LogFont, Matrix) {
    let split = tag.find(|c: char| c.is_ascii_digit()).unwrap_or(tag.len());
    let (kind, size) = (&tag[..split], tag[split..].parse().unwrap_or(16));
    let lf = LogFont { height: -size, weight: 400, char_set: 1, ..LogFont::default() };
    let m = |a: f64, b: f64, c: f64, d: f64| Matrix { a, b, c, d };
    match kind {
        "one" => ("one.ttf", lf, Matrix::SAME),
        "two" => ("two.ttf", lf, Matrix::SAME),
        "draw" => ("draw.ttf", lf, Matrix::SAME),
        "turn" => ("draw.ttf", lf, m(0.0, 1.0, -1.0, 0.0)),
        "flip" => ("draw.ttf", lf, m(1.0, 0.0, 0.0, -1.0)),
        "lean" => ("draw.ttf", lf, m(1.0, 0.0, 0.25, 1.0)),
        "half" => ("draw.ttf", lf, m(0.5, 0.0, 0.0, 0.5)),
        "bold" => ("draw.ttf", LogFont { weight: 700, ..lf }, Matrix::SAME),
        "slant" => ("draw.ttf", LogFont { italic: 1, ..lf }, Matrix::SAME),
        "narrow" => ("draw.ttf", LogFont { width: 6, ..lf }, Matrix::SAME),
        _ => panic!("不认得的题：{tag}"),
    }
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
];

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

fn fonts() -> BTreeMap<&'static str, Font> {
    ["one.ttf", "two.ttf", "draw.ttf"].map(|name| (name, Font::open(data(name)).unwrap())).into()
}

#[test]
fn glyphs_match_windows() {
    let fonts = fonts();
    let known = |tag: &str, glyph: u16, format: &str| {
        NOT_YET.iter().any(|k| k.0 == tag && k.1.contains(&glyph) && k.2 == format)
    };
    let mut other = Vec::new();
    let mut count = 0;
    for line in String::from_utf8(data("windows-2025.tsv")).unwrap().lines() {
        let words: Vec<_> = line.splitn(4, ' ').collect();
        let [tag, glyph, format, answer] = words[..] else { panic!("看不懂的一行：{line}") };
        let (glyph, asked_format) = (glyph.parse().unwrap(), u32::from_str_radix(format, 16).unwrap());
        let (font, lf, matrix) = asked(tag);
        let mine = told(fonts[font].shape(&lf, &matrix, asked_format, glyph), asked_format);
        count += 1;
        // 以前不对、现在对了的也要说：从 NOT_YET 里拿掉
        if (mine == answer) == known(tag, glyph, format) {
            other.push(format!("{tag} {glyph} {format}：我们 {mine}，真 Windows {answer}"));
        }
    }
    assert_eq!(count, 1348);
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
    for round in 0..240 {
        let mut bytes = data(["one.ttf", "two.ttf", "draw.ttf"][round % 3]);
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
        let lf = LogFont { height: -[1, 9, 16, 200][next(4)], weight, char_set: 1, ..LogFont::default() };
        let matrix = asked(["draw", "turn", "lean", "half"][next(4)]).2;
        for _ in 0..12 {
            let glyph = next(usize::from(font.face.glyphs) + 2) as u16;
            for format in [0, 1, 2, 3, 6] {
                told(font.shape(&lf, &matrix, format, glyph), format);
            }
        }
    }
    assert!(opened > 120, "只读得出 {opened} 个，改得太狠");
}
