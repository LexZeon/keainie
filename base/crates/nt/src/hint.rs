// SPDX-License-Identifier: MIT
//! TrueType 字体微调（ADR 0284 的「没做的」那一条）：字体文件里带着的小程序，照字号把轮廓的点挪到像素格上。
//!
//! 照公开的规格写：微软的 OpenType 规格「TrueType instruction set」「Instructing TrueType glyphs」「Graphics state」「glyf」「cvt」「gasp」
//! （learn.microsoft.com/typography/opentype/spec），苹果的「TrueType Reference Manual」（developer.apple.com/fonts/TrueType-Reference-Manual）。
//! 规格没说清的（怎么舍入、暮光区里的点、出了错怎么办、幻影点）拿自己造的小字体问真 Windows，答案是读回来的点和字宽；
//! 哪一条是问出来的，写在旁边。没看任何别人的解释器的源码。
//!
//! 三种程序：`fpgm`（每个字体跑一次，记下函数）、`prep`（每个字号跑一次，算好控制值）、每个字形自己的。坏字体也不许崩、不许挂住：
//! 每次取数都查界，出了错的那个字形当没有程序，指令条数有上限。
//!
//! 单位：点的坐标、控制值是 26.6 定点（1 像素是 64），向量是 2.14 定点（1 是 0x4000）。

use std::borrow::Cow;

use crate::outline::{Gaps, Matrix, Point as Dot, Step};

/// 跑一次 `fpgm`、`prep` 最多多少条指令，一个字形（连着它的部件）最多多少条。Mac 自带的两百多个字体里最多的：`prep` 两万六千条，
/// 字形四千五百条
const MOST_INSTRUCTIONS: u32 = 1 << 20;
const MOST_FOR_GLYPH: u32 = 1 << 18;
/// 函数一层套一层最多几层
const DEEPEST_CALL: usize = 64;
/// 复合字形一层套一层最多几层、一个字形一共最多多少个点
const DEEPEST_PART: usize = 8;
const MOST_POINTS: usize = 1 << 16;
/// `maxp` 里的数再大也只认这么多
const MOST_STACK: usize = 1 << 16;
const ONE: i32 = 0x4000;

/// 程序写坏了：越界、栈空了、认不得的指令、跑太久
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bad;
type Run<T = ()> = Result<T, Bad>;

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

fn bei16(b: &[u8], at: usize) -> Option<i32> {
    be16(b, at).map(|v| i32::from(v as i16))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(be16(b, at)?) << 16 | u32::from(be16(b, at + 2)?))
}

fn narrow(v: i64) -> i32 {
    v.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// `a × b ÷ c` 四舍五入，正好一半的往远离 0 的那边；`c` 是 0 的答最大
fn mul_div(a: i32, b: i32, c: i32) -> i32 {
    let (n, c) = (i64::from(a) * i64::from(b), i64::from(c));
    if c == 0 {
        return if n < 0 { i32::MIN + 1 } else { i32::MAX };
    }
    let (n, c) = if c < 0 { (-n, -c) } else { (n, c) };
    narrow(if n >= 0 { (n + c / 2) / c } else { -((-n + c / 2) / c) })
}

/// 字体单位放大成 26.6，四舍五入，正好一半的往上（真 Windows：1.5 倍下 -1 答 -1、-5 答 -7）
fn grow(v: i32, ppem: i32, units: i32) -> i32 {
    let units = i64::from(units.max(1));
    narrow((i64::from(v) * i64::from(ppem) * 64 + units / 2).div_euclid(units))
}

/// `a × b ÷ c`，加上一半以后往 0 舍：负的正好整除时少 1。真 Windows 沿斜的自由向量横着挪、IUP 夹在中间的点都是这么舍的
fn slide(a: i32, b: i32, c: i32) -> i32 {
    let (n, c) = (i64::from(a) * i64::from(b), i64::from(c));
    if c == 0 {
        return 0;
    }
    narrow((n + c.abs() / 2) / c)
}

/// 最近的整像素，正好一半的往上
fn nearest(v: i32) -> i32 {
    v.wrapping_add(32) & -64
}

/// 除以 2.14 的 1，四舍五入
fn from_unit(v: i64) -> i32 {
    narrow(if v >= 0 { (v + 0x2000) >> 14 } else { -((-v + 0x2000) >> 14) })
}

/// 两个方向的向量（2.14）
type Vector = (i32, i32);

fn dot(x: i32, y: i32, v: Vector) -> i32 {
    match v {
        (ONE, 0) => x,
        (0, ONE) => y,
        // 两半各舍各的（真 Windows：(33, 77) 投到 45 度的向量上答 77，不是 78）
        _ => from_unit(i64::from(x) * i64::from(v.0)).wrapping_add(from_unit(i64::from(y) * i64::from(v.1))),
    }
}

/// 从 (0, 0) 到 (`x`, `y`) 的单位向量；一样的点答 x 轴
fn unit(x: i32, y: i32) -> Vector {
    if x == 0 && y == 0 {
        return (ONE, 0);
    }
    let (x, y) = (f64::from(x), f64::from(y));
    let long = x.hypot(y);
    let part = |v: f64| (v / long * f64::from(ONE)).round() as i32;
    (part(x), part(y))
}

/// 取整的办法（图形状态的 round_state）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Round {
    Off,
    Grid,
    Half,
    Double,
    Down,
    Up,
    /// SROUND：周期、相位、门槛
    Super(i32, i32, i32),
    /// S45ROUND：同上，周期的零头不丢（1/64 像素的 1/65536）
    Diagonal(i64, i64, i64),
}

impl Round {
    /// 正负对称：取绝对值的，取完不许变号
    fn apply(self, v: i32) -> i32 {
        let size = v.saturating_abs();
        let done = match self {
            Round::Off => return v,
            Round::Grid => size.saturating_add(32) & -64,
            Round::Half => (size & -64) + 32,
            Round::Double => size.saturating_add(16) & -32,
            Round::Down => size & -64,
            Round::Up => size.saturating_add(63) & -64,
            // 取完变了号的给相位那么大；0 不管，照算（真 Windows：SROUND 0x51 时 0 答 -48、1 答 16）
            Round::Super(period, phase, threshold) => {
                let done = (size.saturating_sub(phase).saturating_add(threshold) & -period).saturating_add(phase);
                if done < 0 && size != 0 {
                    phase
                } else {
                    done
                }
            }
            Round::Diagonal(period, phase, threshold) => {
                let done = ((i64::from(size) << 16) - phase + threshold).div_euclid(period) * period + phase;
                let done = if done < 0 && size != 0 { phase } else { done };
                narrow((done + 0x8000) >> 16)
            }
        };
        if v < 0 {
            -done
        } else {
            done
        }
    }
}

/// 图形状态里 `prep` 设了就留给每个字形的那些（文档「Graphics State」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kept {
    round: Round,
    min_distance: i32,
    cut_in: i32,
    single_cut_in: i32,
    single: i32,
    delta_base: i32,
    delta_shift: i32,
    auto_flip: bool,
    /// SCANCTRL、SCANTYPE 最后写的
    scan_control: i32,
    scan_type: i32,
    /// INSTCTRL 的 1：不跑字形的程序；2：`prep` 改的图形状态不算
    no_glyph_programs: bool,
    no_prep_state: bool,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept {
            round: Round::Grid,
            min_distance: 64,
            cut_in: 68,
            single_cut_in: 0,
            single: 0,
            delta_base: 9,
            delta_shift: 3,
            auto_flip: true,
            scan_control: 0,
            scan_type: 0,
            no_glyph_programs: false,
            no_prep_state: false,
        }
    }
}

/// 一片点：暮光区，或者正在调的字形
#[derive(Debug, Clone, Default)]
struct Zone {
    /// 没放大的（字体单位；复合字形里是部件调好以后的，26.6）
    raw: Vec<(i32, i32)>,
    /// 放大了、没调的
    original: Vec<(i32, i32)>,
    now: Vec<(i32, i32)>,
    /// 碰过没有：1 是横着，2 是竖着
    touched: Vec<u8>,
    on_curve: Vec<bool>,
    /// 每一圈最后一个点
    ends: Vec<usize>,
}

const TOUCHED_X: u8 = 1;
const TOUCHED_Y: u8 = 2;

impl Zone {
    fn twilight(n: usize) -> Zone {
        let zero = vec![(0, 0); n];
        Zone {
            raw: zero.clone(),
            original: zero.clone(),
            now: zero,
            touched: vec![0; n],
            on_curve: vec![true; n],
            ends: Vec::new(),
        }
    }
    fn len(&self) -> usize {
        self.now.len()
    }
}

/// 一段程序在哪：哪一份、从哪到哪
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Body {
    code: Code,
    from: usize,
    to: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Code {
    Font,
    Prep,
    Glyph,
}

/// 哪种样子的画面要（GETINFO 答的不一样，见 `Machine::info`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Look {
    /// 黑白：每个点亮或者不亮
    #[default]
    Mono,
    /// 灰度
    Gray,
}

/// 照什么调：一个 [`Strike`] 一份
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Size {
    /// 每 em 横着、竖着多少像素
    pub ppem: (i32, i32),
    /// 横竖取整以前不一样大。取整以后一样，GETINFO 也得答不一样（真 Windows，lfWidth 拉到 15.53 × 16 的）
    pub stretched: bool,
    /// 画的时候要转、要斜（转 90 度、翻过来的、假的斜体不算）
    pub rotated: bool,
    pub look: Look,
}

/// 一个字体文件的微调程序和要用的几张表
#[derive(Debug, Clone, Default)]
pub struct Program {
    units: i32,
    glyphs: usize,
    fpgm: Vec<u8>,
    prep: Vec<u8>,
    cvt: Vec<i32>,
    /// 每个字形从 `glyf` 第几个字节起（比字形多一个）
    loca: Vec<u32>,
    /// 前几个字形有自己的宽和左边空多少，后面的宽和最后一个一样
    long_metrics: usize,
    hmtx: Vec<u8>,
    ascender: i32,
    descender: i32,
    /// `head` 的标志说字形的程序会改字宽（位 4）；没说的照 `hmtx` 的（真 Windows）
    moves_advance: bool,
    storage: usize,
    twilight: usize,
    stack: usize,
    functions: Vec<Option<Body>>,
    own_instructions: Vec<(u8, Body)>,
}

/// 一个字号：`prep` 跑完的样子，每个字形从这里起
#[derive(Debug, Clone)]
pub struct Strike {
    size: Size,
    cvt: Vec<i32>,
    storage: Vec<i32>,
    twilight: Zone,
    kept: Kept,
    functions: Vec<Option<Body>>,
    own_instructions: Vec<(u8, Body)>,
    /// 一个程序也不跑（[`Program::plain`]）
    plain: bool,
}

/// 调好的一个字形
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Glyph {
    /// 每个点（26.6，y 往上，原点在基线最左边）、在不在曲线上
    pub points: Vec<(i32, i32, bool)>,
    /// 每一圈最后一个点
    pub ends: Vec<usize>,
    /// 写完往右走多少（26.6）
    pub advance: i32,
    /// SCANCTRL、SCANTYPE 最后写的；没有 `prep` 的字体、没跑程序的 None
    scan: Option<(i32, i32)>,
}

/// 读 `glyf` 表：从第几个字节起、几个字节
pub type Read<'a> = &'a mut dyn FnMut(u32, usize) -> Option<Vec<u8>>;

impl Program {
    /// 从表读：`table(标签)` 给整张表（`glyf` 不读，用的时候再要）。没有 `fpgm`、`prep` 也没有字形程序的字体也读得出来，
    /// 少了哪张要紧的表答 None。`fpgm` 写坏了的也答 None：整个字体不微调
    pub fn parse(table: &mut dyn FnMut(&[u8; 4]) -> Option<Vec<u8>>) -> Option<Program> {
        let (head, maxp, hhea) = (table(b"head")?, table(b"maxp")?, table(b"hhea")?);
        let units = i32::from(be16(&head, 18)?);
        let glyphs = usize::from(be16(&maxp, 4)?);
        if units == 0 || be32(&maxp, 0)? != 0x0001_0000 {
            return None;
        }
        let raw = table(b"loca")?;
        let loca: Vec<u32> = if bei16(&head, 50)? == 0 {
            raw.as_chunks::<2>().0.iter().map(|&c| u32::from(u16::from_be_bytes(c)) * 2).collect()
        } else {
            raw.as_chunks::<4>().0.iter().map(|&c| u32::from_be_bytes(c)).collect()
        };
        let most = |at: usize| usize::from(be16(&maxp, at).unwrap_or(0));
        let mut program = Program {
            units,
            glyphs,
            fpgm: table(b"fpgm").unwrap_or_default(),
            prep: table(b"prep").unwrap_or_default(),
            cvt: table(b"cvt ")
                .unwrap_or_default()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| i32::from(i16::from_be_bytes(c)))
                .collect(),
            loca,
            long_metrics: usize::from(be16(&hhea, 34)?),
            hmtx: table(b"hmtx")?,
            moves_advance: be16(&head, 16)? & 1 << 4 != 0,
            ascender: bei16(&hhea, 4)?,
            descender: bei16(&hhea, 6)?,
            twilight: most(16) + 4,
            storage: most(18),
            stack: (most(24) + 32).min(MOST_STACK),
            functions: vec![None; most(20)],
            own_instructions: Vec::new(),
        };
        if !program.fpgm.is_empty() {
            let strike = program.plain((0, 0));
            let mut machine = Machine::new(&program, &strike, &[], Zone::default(), false);
            machine.run(Code::Font).ok()?;
            let (functions, own) = (machine.functions.into_owned(), machine.own_instructions.into_owned());
            (program.functions, program.own_instructions) = (functions, own);
        }
        Some(program)
    }

    /// 一个程序也不跑的字号（GGO_UNHINTED、`prep` 写坏了的）
    pub fn plain(&self, ppem: (i32, i32)) -> Strike {
        let size = ppem.0.max(ppem.1);
        Strike {
            size: Size { ppem, ..Size::default() },
            cvt: self.cvt.iter().map(|&v| grow(v, size, self.units)).collect(),
            storage: vec![0; self.storage],
            twilight: Zone::twilight(self.twilight),
            kept: Kept { no_glyph_programs: true, ..Kept::default() },
            functions: self.functions.clone(),
            own_instructions: self.own_instructions.clone(),
            plain: true,
        }
    }

    /// 照 `size` 跑一遍 `prep`。写坏了的答 None：这个字号不微调
    pub fn strike(&self, size: Size) -> Option<Strike> {
        if size.ppem.0 <= 0 || size.ppem.1 <= 0 {
            return None;
        }
        let mut strike = Strike { size, kept: Kept::default(), plain: false, ..self.plain(size.ppem) };
        if self.prep.is_empty() {
            return Some(strike);
        }
        let mut machine = Machine::new(self, &strike, &[], Zone::default(), false);
        machine.run(Code::Prep).ok()?;
        let Machine { cvt, storage, functions, own_instructions, kept, zones: [twilight, _], .. } = machine;
        let (cvt, storage, twilight) = (cvt.into_owned(), storage.into_owned(), twilight.into_owned());
        let (functions, own_instructions) = (functions.into_owned(), own_instructions.into_owned());
        let kept = if kept.no_prep_state {
            // INSTCTRL 的 2：别的都回到默认的
            Kept { no_prep_state: true, no_glyph_programs: kept.no_glyph_programs, ..Kept::default() }
        } else {
            kept
        };
        strike = Strike { cvt, storage, twilight, kept, functions, own_instructions, ..strike };
        Some(strike)
    }

    /// 字形 `glyph` 在 `strike` 下调好的样子。没有这个字形、数据坏了答 None；程序写坏了的那个字形照没调过的给
    pub fn glyph(&self, strike: &Strike, glyph: u16, read: Read) -> Option<Glyph> {
        let mut budget = Budget { points: MOST_POINTS, instructions: MOST_FOR_GLYPH };
        let loaded = self.load(strike, usize::from(glyph), read, None, 0, &mut budget)?;
        let left = loaded.phantom[0].0;
        let advance = if self.moves_advance && !strike.plain {
            loaded.phantom[1].0.saturating_sub(left)
        } else {
            nearest(grow(self.metrics(usize::from(glyph)).0, strike.size.ppem.0, self.units))
        };
        let scan = (!self.prep.is_empty() && !strike.plain).then_some(loaded.scan);
        let points =
            loaded.points.iter().zip(&loaded.on_curve).map(|(&(x, y), &on)| (x.saturating_sub(left), y, on)).collect();
        Some(Glyph { points, ends: loaded.ends, advance, scan })
    }

    /// 字形 `glyph` 的宽、左边空多少（字体单位）
    fn metrics(&self, glyph: usize) -> (i32, i32) {
        let Some(last) = self.long_metrics.checked_sub(1) else { return (0, 0) };
        let advance = be16(&self.hmtx, glyph.min(last) * 4).map_or(0, i32::from);
        let side = if glyph <= last { glyph * 4 + 2 } else { self.long_metrics * 4 + (glyph - self.long_metrics) * 2 };
        (advance, bei16(&self.hmtx, side).unwrap_or(0))
    }

    fn scale(&self, strike: &Strike, (x, y): (i32, i32)) -> (i32, i32) {
        (grow(x, strike.size.ppem.0, self.units), grow(y, strike.size.ppem.1, self.units))
    }

    fn load(
        &self,
        strike: &Strike,
        glyph: usize,
        read: Read,
        shape: Option<Shape>,
        depth: usize,
        budget: &mut Budget,
    ) -> Option<Loaded> {
        if glyph >= self.glyphs || depth > DEEPEST_PART {
            return None;
        }
        // 部件套部件的，一个点也没有也算一个：不然坏字体能套出天文数字来
        budget.points = budget.points.checked_sub(1)?;
        let (from, to) = (*self.loca.get(glyph)?, *self.loca.get(glyph + 1)?);
        let (advance, side) = self.metrics(glyph);
        let size = to.saturating_sub(from);
        // 一个部件几十 MB、再套上几万遍的，也算在条数里
        budget.instructions = budget.instructions.checked_sub(size / 64)?;
        let data = if size > 0 { read(from, size as usize)? } else { Vec::new() };
        let left = bei16(&data, 2).unwrap_or(0) - side;
        // 幻影点：原点、写完停的地方；竖着写的上、下（规格「Phantom points」）
        let phantom = [(left, 0), (left + advance, 0), (0, self.ascender), (0, self.descender)];
        let mut loaded = Loaded {
            phantom: phantom.map(|p| self.scale(strike, p)),
            scan: (strike.kept.scan_control, strike.kept.scan_type),
            ..Loaded::default()
        };
        if data.is_empty() {
            for p in &mut loaded.phantom {
                *p = (nearest(p.0), nearest(p.1));
            }
            return Some(loaded);
        }
        let contours = bei16(&data, 0)?;
        if contours >= 0 {
            let (mut raw, on_curve, ends, code) = simple(&data, contours as usize)?;
            budget.points = budget.points.checked_sub(raw.len())?;
            // 真 Windows 先把部件变了形再跑它的程序：程序写死的位置不跟着变
            if let Some(m) = shape {
                for p in &mut raw {
                    *p = m.apply(*p);
                }
            }
            raw.extend(phantom);
            let original: Vec<_> = raw.iter().map(|&p| self.scale(strike, p)).collect();
            loaded.finish(self, strike, raw, original, on_curve, ends, code, false, budget);
            return Some(loaded);
        }
        self.composite(strike, &data, loaded, read, shape, depth, budget)
    }

    /// 复合字形（规格「glyf」的 Composite Glyph Description）：每个部件先照自己的程序调好，再摆上，最后跑整个字形自己的程序
    #[allow(clippy::too_many_arguments)]
    fn composite(
        &self,
        strike: &Strike,
        data: &[u8],
        mut loaded: Loaded,
        read: Read,
        shape: Option<Shape>,
        depth: usize,
        budget: &mut Budget,
    ) -> Option<Loaded> {
        const WORDS: u16 = 1;
        const OFFSETS: u16 = 2;
        const ROUND_OFFSET: u16 = 4;
        const ONE_SCALE: u16 = 8;
        const MORE: u16 = 0x20;
        const TWO_SCALES: u16 = 0x40;
        const MATRIX: u16 = 0x80;
        const INSTRUCTIONS: u16 = 0x100;
        const USE_METRICS: u16 = 0x200;
        const SCALED_OFFSET: u16 = 0x800;
        const UNSCALED_OFFSET: u16 = 0x1000;
        let mut metrics = None;
        let mut at = 10;
        let (mut points, mut on_curve, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        loop {
            let (flags, part) = (be16(data, at)?, be16(data, at + 2)?);
            at += 4;
            let (a, b) = if flags & WORDS != 0 {
                at += 4;
                (be16(data, at - 4)?, be16(data, at - 2)?)
            } else {
                at += 2;
                let wide = |v: u8| if flags & OFFSETS != 0 { v as i8 as i16 as u16 } else { u16::from(v) };
                (wide(*data.get(at - 2)?), wide(*data.get(at - 1)?))
            };
            let unit = |at: &mut usize| {
                *at += 2;
                bei16(data, *at - 2)
            };
            let own = if flags & ONE_SCALE != 0 {
                let s = unit(&mut at)?;
                Some(Shape { xx: s, yx: 0, xy: 0, yy: s })
            } else if flags & TWO_SCALES != 0 {
                Some(Shape { xx: unit(&mut at)?, yx: 0, xy: 0, yy: unit(&mut at)? })
            } else if flags & MATRIX != 0 {
                Some(Shape { xx: unit(&mut at)?, yx: unit(&mut at)?, xy: unit(&mut at)?, yy: unit(&mut at)? })
            } else {
                None
            };
            let whole = match (own, shape) {
                (Some(own), Some(outer)) => Some(own.then(outer)),
                (own, outer) => own.or(outer),
            };
            let found = self.load(strike, usize::from(part), read, whole, depth + 1, budget)?;
            let shift = if flags & OFFSETS != 0 {
                let (mut x, mut y) = (i32::from(a as i16), i32::from(b as i16));
                if let Some(m) = own.filter(|_| flags & (SCALED_OFFSET | UNSCALED_OFFSET) == SCALED_OFFSET) {
                    let long = |v: i32, a: i32, b: i32| {
                        (f64::from(v) * f64::from(a).hypot(f64::from(b)) / f64::from(ONE)).round() as i32
                    };
                    (x, y) = (long(x, m.xx, m.yx), long(y, m.xy, m.yy));
                }
                if let Some(m) = shape {
                    (x, y) = m.apply((x, y));
                }
                let moved = self.scale(strike, (x, y));
                if flags & ROUND_OFFSET != 0 {
                    (Round::Grid.apply(moved.0), Round::Grid.apply(moved.1))
                } else {
                    moved
                }
            } else {
                // 把部件的第 b 个点对到已经摆好的第 a 个点上
                let (to, from) = (points.get(usize::from(a))?, found.points.get(usize::from(b))?);
                let (to, from): (&(i32, i32), &(i32, i32)) = (to, from);
                (to.0.wrapping_sub(from.0), to.1.wrapping_sub(from.1))
            };
            if flags & USE_METRICS != 0 {
                metrics = Some(found.phantom);
            }
            let base = points.len();
            points.extend(found.points.iter().map(|p| (p.0.saturating_add(shift.0), p.1.saturating_add(shift.1))));
            on_curve.extend(found.on_curve);
            ends.extend(found.ends.iter().map(|e| e + base));
            if flags & MORE == 0 {
                let code = if flags & INSTRUCTIONS != 0 {
                    let n = usize::from(be16(data, at)?);
                    data.get(at + 2..at + 2 + n)?
                } else {
                    &[]
                };
                points.extend(loaded.phantom);
                loaded.finish(self, strike, points.clone(), points, on_curve, ends, code, true, budget);
                if let Some(m) = metrics {
                    loaded.phantom = m;
                }
                return Some(loaded);
            }
        }
    }
}

/// 复合字形的部件怎么变形（2.14）：x' = xx·x + xy·y，y' = yx·x + yy·y
#[derive(Debug, Clone, Copy)]
struct Shape {
    xx: i32,
    yx: i32,
    xy: i32,
    yy: i32,
}

impl Shape {
    fn apply(self, (x, y): (i32, i32)) -> (i32, i32) {
        (dot(x, y, (self.xx, self.xy)), dot(x, y, (self.yx, self.yy)))
    }

    /// 先照自己变，再照 `outer` 变
    fn then(self, outer: Shape) -> Shape {
        let (x, y) = (outer.apply((self.xx, self.yx)), outer.apply((self.xy, self.yy)));
        Shape { xx: x.0, yx: x.1, xy: y.0, yy: y.1 }
    }
}

/// 简单字形的点（字体单位）、在不在曲线上、每圈的最后一个点、程序
#[allow(clippy::type_complexity)]
fn simple(data: &[u8], contours: usize) -> Option<(Vec<(i32, i32)>, Vec<bool>, Vec<usize>, &[u8])> {
    let ends: Vec<usize> = (0..contours).map(|i| be16(data, 10 + i * 2).map(usize::from)).collect::<Option<_>>()?;
    if ends.windows(2).any(|w| w[0] > w[1]) {
        return None;
    }
    let count = ends.last().map_or(0, |e| e + 1);
    let mut at = 10 + contours * 2;
    let length = usize::from(be16(data, at)?);
    let code = data.get(at + 2..at + 2 + length)?;
    at += 2 + length;
    let mut flags = Vec::with_capacity(count);
    while flags.len() < count {
        let f = *data.get(at)?;
        at += 1;
        let mut times = 1;
        if f & 8 != 0 {
            times += usize::from(*data.get(at)?);
            at += 1;
        }
        flags.extend(std::iter::repeat_n(f, times.min(count - flags.len())));
    }
    let mut axis = |short: u8, same: u8| -> Option<Vec<i32>> {
        let mut v = 0i32;
        let mut out = Vec::with_capacity(count);
        for f in &flags {
            if f & short != 0 {
                let d = i32::from(*data.get(at)?);
                at += 1;
                v += if f & same != 0 { d } else { -d };
            } else if f & same == 0 {
                v += bei16(data, at)?;
                at += 2;
            }
            // 坐标是 16 位的，坏字体加过了头就绕回来
            v = i32::from(v as i16);
            out.push(v);
        }
        Some(out)
    };
    let x = axis(2, 0x10)?;
    let y = axis(4, 0x20)?;
    let points = x.into_iter().zip(y).collect();
    Some((points, flags.iter().map(|f| f & 1 != 0).collect(), ends, code))
}

/// 一个字形（连着它的部件）还能用多少个点、跑多少条指令
struct Budget {
    points: usize,
    instructions: u32,
}

/// 读进来、调好的字形，还没把原点挪到 0
#[derive(Default)]
struct Loaded {
    points: Vec<(i32, i32)>,
    on_curve: Vec<bool>,
    ends: Vec<usize>,
    phantom: [(i32, i32); 4],
    scan: (i32, i32),
}

impl Loaded {
    /// 点摆好了（最后四个是幻影点），跑程序，收下结果
    ///
    /// 真 Windows 先把原点那个幻影点取整，整个字形跟着挪（没调过的位置也挪），再把写完停的地方、上下两个取整
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        program: &Program,
        strike: &Strike,
        raw: Vec<(i32, i32)>,
        mut original: Vec<(i32, i32)>,
        on_curve: Vec<bool>,
        ends: Vec<usize>,
        code: &[u8],
        composite: bool,
        budget: &mut Budget,
    ) {
        let count = original.len() - 4;
        let left = original[count].0;
        let push = nearest(left).wrapping_sub(left);
        for p in &mut original {
            p.0 = p.0.wrapping_add(push);
        }
        let mut now = original.clone();
        now[count + 1].0 = nearest(now[count + 1].0);
        for p in &mut now[count + 2..] {
            p.1 = nearest(p.1);
        }
        (self.on_curve, self.ends) = (on_curve, ends);
        let before = now.clone();
        if !code.is_empty() && !strike.kept.no_glyph_programs {
            let zone = Zone {
                raw,
                original,
                touched: vec![0; now.len()],
                now,
                on_curve: self.on_curve.iter().copied().chain([true; 4]).collect(),
                ends: self.ends.clone(),
            };
            let mut machine = Machine::new(program, strike, code, zone, composite);
            machine.left = budget.instructions;
            let done = machine.run(Code::Glyph);
            budget.instructions = machine.left;
            now = match done {
                Ok(()) => {
                    self.scan = (machine.kept.scan_control, machine.kept.scan_type);
                    let [_, zone] = machine.zones;
                    let zone = zone.into_owned();
                    self.on_curve = zone.on_curve;
                    self.on_curve.truncate(count);
                    zone.now
                }
                Err(Bad) => before,
            };
        }
        self.phantom.copy_from_slice(&now[count..]);
        now.truncate(count);
        self.points = now;
    }
}

impl Glyph {
    /// 写完往右走多少像素
    pub fn pixels(&self) -> i32 {
        self.advance.saturating_add(32) >> 6
    }

    /// 细笔画断了的地方补不补（规格「SCANCTRL」「SCANTYPE」）：`size` 是微调用的，`rest` 是调好以后再乘的那个变换。
    /// SCANCTRL 的低 8 位是多大为止（0xff 是全部），8、9、10 位各是「不比它大」「转了」「变了形」时补；11 位是比它大就不补。
    /// 12、13 位真 Windows 不管（0x11ff、0x21ff 照样补）。「转了」不算转 90 度、翻过来的，「变了形」是只要不是原样
    /// （自己造的字体里 24 种值各拿 8 种变换画过）。没有 `prep` 的字体补，照 SCANTYPE 0
    pub fn gaps(&self, size: &Size, rest: &Matrix) -> Gaps {
        let Some((control, kind)) = self.scan else { return Gaps::of(0) };
        let tall = size.ppem.0.max(size.ppem.1);
        let most = control & 0xff;
        let small = most == 0xff || tall <= most;
        let rotated = !rest.is_square();
        let stretched = size.stretched || *rest != Matrix::SAME;
        let on = |bit: i32| control & 1 << bit != 0;
        if (on(8) && small || on(9) && rotated || on(10) && stretched) && !(on(11) && !small) {
            Gaps::of(kind)
        } else {
            Gaps::NONE
        }
    }

    /// 轮廓（像素）：两个不在曲线上的点中间补一个正中的（规格「Outlines」）
    pub fn steps(&self) -> Vec<Step> {
        let at = |p: (i32, i32, bool)| Dot { x: f64::from(p.0) / 64.0, y: f64::from(p.1) / 64.0 };
        let mid = |a: Dot, b: Dot| Dot { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 };
        let mut out = Vec::with_capacity(self.points.len() + self.ends.len() * 2);
        let mut from = 0;
        for &end in &self.ends {
            let Some(ring) = self.points.get(from..=end) else { break };
            from = end + 1;
            // 只有一个点的圈不算（真 Windows；字体拿它当锚点）
            if ring.len() < 2 {
                continue;
            }
            // 头一个点在曲线上就从它起，不然末一个在就从末一个起，都不在的从它俩正中起，不管中间有没有在曲线上的
            // （真 Windows：2 到 5 个点、在不在曲线上各种排法的圈，头一个 TTPOLYGONHEADER 的 pfxStart）
            let (first, last) = (ring[0], ring[ring.len() - 1]);
            let (start, rest) = match (first.2, last.2) {
                (true, _) => (at(first), &ring[1..]),
                (false, true) => (at(last), ring),
                (false, false) => (mid(at(last), at(first)), ring),
            };
            out.push(Step::Move(start));
            let mut control: Option<Dot> = None;
            for &p in rest {
                let q = at(p);
                match (control.take(), p.2) {
                    (None, true) => out.push(Step::Line(q)),
                    (Some(c), true) => out.push(Step::Quad(c, q)),
                    (None, false) => control = Some(q),
                    (Some(c), false) => {
                        out.push(Step::Bend(c, mid(c, q)));
                        control = Some(q);
                    }
                }
            }
            match control {
                Some(c) if !first.2 => out.push(Step::Bend(c, start)),
                Some(c) => out.push(Step::Quad(c, start)),
                // 从末一个点起的，走到它那里已经合上了，这一条是零长的：交给程序的时候省掉的是这条，走到末点的那条直线照写
                None => out.push(Step::Line(start)),
            }
        }
        out
    }
}

/// 跑程序的机器
struct Machine<'a> {
    program: &'a Program,
    strike: &'a Strike,
    glyph: &'a [u8],
    composite: bool,
    stack: Vec<i32>,
    // 这几样照 `strike` 的用，要改了才抄一份（[`own`]）：绝大多数字形一样也不改
    cvt: Cow<'a, [i32]>,
    storage: Cow<'a, [i32]>,
    functions: Cow<'a, [Option<Body>]>,
    own_instructions: Cow<'a, [(u8, Body)]>,
    /// 0 是暮光区，1 是字形
    zones: [Cow<'a, Zone>; 2],
    kept: Kept,
    running: Code,
    projection: Vector,
    /// 量没调过的轮廓用的（SDPVTL 才和 `projection` 不一样）
    dual: Vector,
    freedom: Vector,
    /// 自由向量在投影向量上的长（2.14）
    along: i32,
    /// zp0、zp1、zp2
    zp: [usize; 3],
    rp: [usize; 3],
    repeat: i32,
    left: u32,
}

/// 要改 `v` 了：还是借来的就抄一份，照多大从指令条数里扣（坏字体能把控制值、暮光区说得很大，再套上几万个部件）
fn own<'m, T: ToOwned + ?Sized>(v: &'m mut Cow<'_, T>, size: usize, left: &mut u32) -> Run<&'m mut T::Owned> {
    if matches!(v, Cow::Borrowed(_)) {
        *left = left.checked_sub(u32::try_from(size / 16).unwrap_or(u32::MAX)).ok_or(Bad)?;
    }
    Ok(v.to_mut())
}

/// 从哪条指令接着跑
#[derive(Clone, Copy)]
struct Frame {
    body: Body,
    at: usize,
    times: i32,
}

/// 从指令流里往下走 `at` 那条，答下一条在哪
fn after(code: &[u8], at: usize) -> Run<usize> {
    let op = *code.get(at).ok_or(Bad)?;
    let next = match op {
        0x40 => at + 2 + usize::from(*code.get(at + 1).ok_or(Bad)?),
        0x41 => at + 2 + 2 * usize::from(*code.get(at + 1).ok_or(Bad)?),
        0xb0..=0xb7 => at + 2 + usize::from(op - 0xb0),
        0xb8..=0xbf => at + 3 + 2 * usize::from(op - 0xb8),
        _ => at + 1,
    };
    Ok(next)
}

impl<'a> Machine<'a> {
    fn new(program: &'a Program, strike: &'a Strike, glyph: &'a [u8], zone: Zone, composite: bool) -> Machine<'a> {
        Machine {
            program,
            strike,
            glyph,
            composite,
            stack: Vec::with_capacity(256),
            cvt: Cow::Borrowed(&strike.cvt),
            storage: Cow::Borrowed(&strike.storage),
            functions: Cow::Borrowed(&strike.functions),
            own_instructions: Cow::Borrowed(&strike.own_instructions),
            zones: [Cow::Borrowed(&strike.twilight), Cow::Owned(zone)],
            kept: strike.kept,
            running: Code::Glyph,
            projection: (ONE, 0),
            dual: (ONE, 0),
            freedom: (ONE, 0),
            along: ONE,
            zp: [1; 3],
            rp: [0; 3],
            repeat: 1,
            left: MOST_INSTRUCTIONS,
        }
    }

    fn code(&self, code: Code) -> &'a [u8] {
        match code {
            Code::Font => &self.program.fpgm,
            Code::Prep => &self.program.prep,
            Code::Glyph => self.glyph,
        }
    }

    fn pop(&mut self) -> Run<i32> {
        self.stack.pop().ok_or(Bad)
    }

    /// 弹出一个当下标用的数
    fn index(&mut self) -> Run<usize> {
        usize::try_from(self.pop()?).map_err(|_| Bad)
    }

    fn push(&mut self, v: i32) -> Run {
        if self.stack.len() >= self.program.stack {
            return Err(Bad);
        }
        self.stack.push(v);
        Ok(())
    }

    /// 干得多的指令照多少个点扣：坏字体不能拿一条指令拖住
    fn spend(&mut self, n: usize) -> Run {
        self.left = self.left.checked_sub(u32::try_from(n).unwrap_or(u32::MAX)).ok_or(Bad)?;
        Ok(())
    }

    /// 第 `which` 片点，要改的
    fn zone(&mut self, which: usize) -> Run<&mut Zone> {
        let size = self.zones[which].len() * 4;
        own(&mut self.zones[which], size, &mut self.left)
    }

    fn unary(&mut self, f: impl FnOnce(i32) -> i32) -> Run {
        let v = self.pop()?;
        self.push(f(v))
    }

    fn binary(&mut self, f: impl FnOnce(i32, i32) -> i32) -> Run {
        let (b, a) = (self.pop()?, self.pop()?);
        self.push(f(a, b))
    }

    fn set_vectors(&mut self, projection: Option<Vector>, freedom: Option<Vector>) {
        if let Some(p) = projection {
            (self.projection, self.dual) = (p, p);
        }
        if let Some(f) = freedom {
            self.freedom = f;
        }
        let ((px, py), (fx, fy)) = (self.projection, self.freedom);
        self.along = from_unit(i64::from(px) * i64::from(fx) + i64::from(py) * i64::from(fy));
        // 两个向量快要垂直了：照原样挪，不然一挪挪到天边
        if self.along.abs() < 0x400 {
            self.along = ONE;
        }
    }

    fn run(&mut self, code: Code) -> Run {
        self.running = code;
        let whole = |code: Code, n: usize| Body { code, from: 0, to: n };
        let mut frames: Vec<Frame> = Vec::new();
        let mut now = Frame { body: whole(code, self.code(code).len()), at: 0, times: 1 };
        loop {
            let bytes = self.code(now.body.code);
            if now.at >= now.body.to {
                // 函数到头了：还要再来几遍，或者回去
                if now.times > 1 {
                    now.times -= 1;
                    now.at = now.body.from;
                    self.spend(1)?;
                    continue;
                }
                match frames.pop() {
                    Some(back) => now = back,
                    None => return Ok(()),
                }
                continue;
            }
            self.spend(1)?;
            let op = bytes[now.at];
            let next = after(bytes, now.at)?;
            if next > now.body.to {
                return Err(Bad);
            }
            let here = std::mem::replace(&mut now.at, next);
            self.spend((next - here) / 16)?;
            match op {
                0x40 => {
                    for &v in &bytes[here + 2..next] {
                        self.push(i32::from(v))?;
                    }
                }
                0xb0..=0xb7 => {
                    for &v in &bytes[here + 1..next] {
                        self.push(i32::from(v))?;
                    }
                }
                0x41 | 0xb8..=0xbf => {
                    let from = if op == 0x41 { here + 2 } else { here + 1 };
                    for &v in bytes[from..next].as_chunks::<2>().0 {
                        self.push(i32::from(i16::from_be_bytes(v)))?;
                    }
                }
                // IF：不成立的跳到自己那一层的 ELSE 或 EIF 后面
                0x58 => {
                    if self.pop()? == 0 {
                        now.at = self.skip(bytes, next, now.body.to, true)?;
                    }
                }
                // ELSE：成立的那一半跑完了，跳到 EIF 后面
                0x1b => now.at = self.skip(bytes, next, now.body.to, false)?,
                0x59 => {}
                // JMPR、JROT、JROF：从这条指令自己算起
                0x1c | 0x78 | 0x79 => {
                    let go = match op {
                        0x1c => true,
                        _ => (self.pop()? != 0) == (op == 0x78),
                    };
                    let offset = self.pop()?;
                    if go {
                        let to = here as i64 + i64::from(offset);
                        if offset == 0 || to < now.body.from as i64 {
                            return Err(Bad);
                        }
                        // 跳过了头就是跑完了（真 Windows）
                        now.at = to.min(now.body.to as i64) as usize;
                    }
                }
                // FDEF、IDEF：记下从哪到哪
                0x2c | 0x89 => {
                    // 字形的程序里不许（真 Windows）
                    if self.running == Code::Glyph {
                        return Err(Bad);
                    }
                    let which = self.pop()?;
                    let mut at = next;
                    while *bytes.get(at).filter(|_| at < now.body.to).ok_or(Bad)? != 0x2d {
                        // 跳过去的也算一条：不然循环里一遍遍定义一个很长的函数，条数的上限拦不住
                        self.spend(1)?;
                        if matches!(bytes[at], 0x2c | 0x89) {
                            return Err(Bad);
                        }
                        at = after(bytes, at)?;
                    }
                    let body = Body { code: now.body.code, from: next, to: at };
                    now.at = at + 1;
                    if op == 0x2c {
                        let size = self.functions.len();
                        let functions = own(&mut self.functions, size, &mut self.left)?;
                        *usize::try_from(which).ok().and_then(|i| functions.get_mut(i)).ok_or(Bad)? = Some(body);
                    } else {
                        let which = u8::try_from(which).map_err(|_| Bad)?;
                        let all = self.own_instructions.to_mut();
                        all.retain(|o| o.0 != which);
                        all.push((which, body));
                    }
                }
                0x2d => return Err(Bad),
                // LOOPCALL、CALL
                0x2a | 0x2b => {
                    let which = self.index()?;
                    let times = if op == 0x2a { self.pop()? } else { 1 };
                    let body = self.functions.get(which).copied().flatten().ok_or(Bad)?;
                    if times > 0 {
                        if frames.len() >= DEEPEST_CALL {
                            return Err(Bad);
                        }
                        frames.push(std::mem::replace(&mut now, Frame { body, at: body.from, times }));
                    }
                }
                _ => {
                    if !self.step(op)? {
                        // 认不得的：字体自己用 IDEF 定义过的照它跑
                        let body = self.own_instructions.iter().find(|o| o.0 == op).ok_or(Bad)?.1;
                        if frames.len() >= DEEPEST_CALL {
                            return Err(Bad);
                        }
                        frames.push(std::mem::replace(&mut now, Frame { body, at: body.from, times: 1 }));
                    }
                }
            }
        }
    }

    /// 从 `at` 起找这一层的 EIF（`or_else` 时 ELSE 也算），答它后面在哪
    fn skip(&mut self, bytes: &[u8], mut at: usize, end: usize, or_else: bool) -> Run<usize> {
        let mut depth = 0;
        while at < end {
            self.spend(1)?;
            let next = after(bytes, at)?;
            match bytes[at] {
                0x58 => depth += 1,
                0x1b if or_else && depth == 0 => return Ok(next),
                0x59 if depth == 0 => return Ok(next),
                0x59 => depth -= 1,
                _ => {}
            }
            at = next;
        }
        Err(Bad)
    }

    /// 除了跳转和压栈以外的指令；认不得的答 false
    fn step(&mut self, op: u8) -> Run<bool> {
        match op {
            // SVTCA、SPVTCA、SFVTCA
            0x00..=0x05 => {
                let axis = if op & 1 != 0 { (ONE, 0) } else { (0, ONE) };
                self.set_vectors((op < 4).then_some(axis), (!(2..4).contains(&op)).then_some(axis));
            }
            // SPVTL、SFVTL
            0x06..=0x09 => {
                let v = self.line(op & 1 != 0)?;
                if op < 8 {
                    self.set_vectors(Some(v), None);
                } else {
                    self.set_vectors(None, Some(v));
                }
            }
            // SPVFS、SFVFS
            0x0a | 0x0b => {
                let (y, x) = (self.pop()? as i16, self.pop()? as i16);
                // 规格要程序自己给长度是 1 的；真 Windows 给什么用什么
                let v = (x.into(), y.into());
                if op == 0x0a {
                    self.set_vectors(Some(v), None);
                } else {
                    self.set_vectors(None, Some(v));
                }
            }
            // GPV、GFV
            0x0c | 0x0d => {
                let (x, y) = if op == 0x0c { self.projection } else { self.freedom };
                self.push(x)?;
                self.push(y)?;
            }
            0x0e => self.set_vectors(None, Some(self.projection)),
            0x0f => self.intersect()?,
            // SRP0～2、SZP0～2、SZPS
            0x10..=0x12 => self.rp[usize::from(op - 0x10)] = self.index()?,
            0x13..=0x16 => {
                let zone = self.index()?;
                if zone > 1 {
                    return Err(Bad);
                }
                if op == 0x16 {
                    self.zp = [zone; 3];
                } else {
                    self.zp[usize::from(op - 0x13)] = zone;
                }
            }
            0x17 => {
                self.repeat = self.pop()?;
            }
            0x18 => self.kept.round = Round::Grid,
            0x19 => self.kept.round = Round::Half,
            0x3d => self.kept.round = Round::Double,
            0x7a => self.kept.round = Round::Off,
            0x7c => self.kept.round = Round::Up,
            0x7d => self.kept.round = Round::Down,
            // SROUND、S45ROUND
            0x76 | 0x77 => {
                let n = self.pop()?;
                let parts = |period: i64| {
                    let threshold = if n & 15 == 0 { period - 1 } else { (period * i64::from((n & 15) - 4) + 4) >> 3 };
                    ((period * i64::from(n >> 4 & 3)) >> 2, threshold)
                };
                self.kept.round = if op == 0x76 {
                    // 3 是「保留」，真 Windows 当 999，舍的时候照样当 2 的整次方
                    let period = [32, 64, 128, 999][(n >> 6 & 3) as usize];
                    let (phase, threshold) = parts(period.into());
                    Round::Super(period, phase as i32, threshold as i32)
                } else {
                    // √2/2 像素
                    let period = [1_482_910, 2_965_821, 5_931_642, 2_965_821][(n >> 6 & 3) as usize];
                    let (phase, threshold) = parts(period);
                    Round::Diagonal(period, phase, threshold)
                };
            }
            0x1a => self.kept.min_distance = self.pop()?,
            0x1d => self.kept.cut_in = self.pop()?,
            0x1e => self.kept.single_cut_in = self.pop()?,
            // SSW：字体单位的，放大了存
            0x1f => {
                let v = self.pop()?;
                self.kept.single = self.scaled(v);
            }
            0x4d => self.kept.auto_flip = true,
            0x4e => self.kept.auto_flip = false,
            0x5e => self.kept.delta_base = self.pop()?,
            0x5f => {
                self.kept.delta_shift = self.pop()?;
                if !(0..=6).contains(&self.kept.delta_shift) {
                    return Err(Bad);
                }
            }
            // 栈
            0x20 => {
                let v = *self.stack.last().ok_or(Bad)?;
                self.push(v)?;
            }
            0x21 => drop(self.pop()?),
            0x22 => self.stack.clear(),
            0x23 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(b)?;
                self.push(a)?;
            }
            0x24 => self.push(self.stack.len() as i32)?,
            // CINDEX、MINDEX：从栈顶数第几个，1 是栈顶
            0x25 | 0x26 => {
                let k = self.index()?;
                // 0 什么也不做（真 Windows）
                if k > 0 {
                    let i = self.stack.len().checked_sub(k).ok_or(Bad)?;
                    self.spend(if op == 0x25 { 0 } else { k / 64 })?;
                    let v = if op == 0x25 { self.stack[i] } else { self.stack.remove(i) };
                    self.push(v)?;
                }
            }
            0x8a => {
                let i = self.stack.len().checked_sub(3).ok_or(Bad)?;
                self.stack[i..].rotate_left(1);
            }
            // 算术、比较
            0x50 => self.binary(|a, b| (a < b).into())?,
            0x51 => self.binary(|a, b| (a <= b).into())?,
            0x52 => self.binary(|a, b| (a > b).into())?,
            0x53 => self.binary(|a, b| (a >= b).into())?,
            0x54 => self.binary(|a, b| (a == b).into())?,
            0x55 => self.binary(|a, b| (a != b).into())?,
            0x56 | 0x57 => {
                // 规格说照 round_state 取整，真 Windows 不管它、一律取到最近的格（RDTG 下 63 是单数）
                self.unary(|v| ((Round::Grid.apply(v) >> 6 & 1 == 1) == (op == 0x56)).into())?;
            }
            0x5a => self.binary(|a, b| (a != 0 && b != 0).into())?,
            0x5b => self.binary(|a, b| (a != 0 || b != 0).into())?,
            0x5c => self.unary(|v| (v == 0).into())?,
            0x60 => self.binary(i32::wrapping_add)?,
            0x61 => self.binary(i32::wrapping_sub)?,
            0x62 => {
                let (b, a) = (self.pop()?, self.pop()?);
                if b == 0 {
                    return Err(Bad);
                }
                self.push((i64::from(a) * 64 / i64::from(b)) as i32)?;
            }
            // 正好一半的往上，装不下的丢掉高位
            0x63 => self.binary(|a, b| ((i64::from(a) * i64::from(b) + 32) >> 6) as i32)?,
            0x64 => self.unary(i32::wrapping_abs)?,
            0x65 => self.unary(i32::wrapping_neg)?,
            0x66 => self.unary(|v| v & -64)?,
            0x67 => self.unary(|v| v.wrapping_add(63) & -64)?,
            0x68..=0x6b => {
                let round = self.kept.round;
                self.unary(|v| round.apply(v))?;
            }
            0x6c..=0x6f => self.unary(|v| v)?,
            0x8b => self.binary(i32::max)?,
            0x8c => self.binary(i32::min)?,
            // 存东西的地方、控制值
            0x42 => {
                let (v, i) = (self.pop()?, self.index()?);
                let size = self.storage.len();
                *own(&mut self.storage, size, &mut self.left)?.get_mut(i).ok_or(Bad)? = v;
            }
            0x43 => {
                let i = self.index()?;
                self.push(*self.storage.get(i).ok_or(Bad)?)?;
            }
            0x44 | 0x70 => {
                let (v, i) = (self.pop()?, self.index()?);
                let v = if op == 0x44 { self.unstretched(v) } else { self.scaled(v) };
                self.set_control(i, v)?;
            }
            0x45 => {
                let i = self.index()?;
                let v = self.control(i)?;
                self.push(v)?;
            }
            // 量
            0x46 | 0x47 => {
                let i = self.index()?;
                let zone = &self.zones[self.zp[2]];
                let v = if op == 0x46 {
                    let p = *zone.now.get(i).ok_or(Bad)?;
                    self.project(p)
                } else {
                    let p = *zone.original.get(i).ok_or(Bad)?;
                    self.project_dual(p)
                };
                self.push(v)?;
            }
            0x48 => {
                let (v, i) = (self.pop()?, self.index()?);
                let p = self.point(2, i)?;
                let d = v.wrapping_sub(self.project(p));
                self.shift_by(2, i, d)?;
                if self.zp[2] == 0 {
                    let zone = self.zone(0)?;
                    zone.original[i] = zone.now[i];
                }
            }
            0x49 | 0x4a => {
                let (p1, p2) = (self.index()?, self.index()?);
                let v = if op == 0x49 {
                    let (a, b) = (self.point(0, p2)?, self.point(1, p1)?);
                    self.project((a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1)))
                } else {
                    self.span((0, p2), (1, p1))?
                };
                self.push(v)?;
            }
            0x4b => {
                let v = self.size();
                self.push(v)?;
            }
            0x4c => {
                // 磅数：96 DPI（真 Windows：16 像素答 12，不是 26.6 的）
                let v = mul_div(self.strike.size.ppem.1, 72, 96);
                self.push(v)?;
            }
            // 动点
            0x27 => {
                let (p1, p2) = (self.index()?, self.index()?);
                let (a, b) = (self.point(1, p1)?, self.point(0, p2)?);
                let whole = self.project((b.0.wrapping_sub(a.0), b.1.wrapping_sub(a.1)));
                self.shift_by(1, p1, whole >> 1)?;
                self.shift_by(0, p2, (whole >> 1) - whole)?;
            }
            0x29 => {
                let i = self.index()?;
                let mut clear = 0;
                if self.freedom.0 != 0 {
                    clear |= TOUCHED_X;
                }
                if self.freedom.1 != 0 {
                    clear |= TOUCHED_Y;
                }
                *self.zone(self.zp[0])?.touched.get_mut(i).ok_or(Bad)? &= !clear;
            }
            0x2e | 0x2f => {
                let i = self.index()?;
                let at = self.project(self.point(0, i)?);
                let d = if op == 0x2f { self.kept.round.apply(at).wrapping_sub(at) } else { 0 };
                self.shift_by(0, i, d)?;
                (self.rp[0], self.rp[1]) = (i, i);
            }
            0x30 | 0x31 => {
                // 一个点也没有的圈照样要看一眼
                self.spend(self.zones[1].len() + self.zones[1].ends.len())?;
                self.interpolate_untouched(op == 0x31)?;
            }
            0x32 | 0x33 => {
                let (_, _, d) = self.reference(op & 1 != 0)?;
                self.each(|m, i| m.shift_both(2, i, d))?;
            }
            0x34 | 0x35 => {
                let which = self.index()?;
                let (zone, reference, d) = self.reference(op & 1 != 0)?;
                let ends = &self.zones[self.zp[2]].ends;
                let last = *ends.get(which).ok_or(Bad)?;
                let first = which.checked_sub(1).map_or(0, |w| ends[w] + 1);
                self.spend((last + 1).saturating_sub(first))?;
                for i in first..=last {
                    if (self.zp[2], i) != (zone, reference) {
                        self.shift_both(2, i, d)?;
                    }
                }
            }
            0x36 | 0x37 => {
                let which = self.index()?;
                if which > 1 {
                    return Err(Bad);
                }
                let (zone, reference, d) = self.reference(op & 1 != 0)?;
                // 幻影点不动
                let count = if which == 0 { self.zones[0].len() } else { self.zones[1].len().saturating_sub(4) };
                self.spend(count)?;
                let points = self.zone(which)?;
                for (i, p) in points.now[..count].iter_mut().enumerate() {
                    if (which, i) != (zone, reference) {
                        *p = (p.0.wrapping_add(d.0), p.1.wrapping_add(d.1));
                    }
                }
            }
            0x38 => {
                let amount = self.pop()?;
                let d = (
                    from_unit(i64::from(amount) * i64::from(self.freedom.0)),
                    from_unit(i64::from(amount) * i64::from(self.freedom.1)),
                );
                self.each(|m, i| m.shift_both(2, i, d))?;
            }
            0x39 => self.interpolate()?,
            0x3a | 0x3b => {
                let (d, i) = (self.pop()?, self.index()?);
                let from = self.point(0, self.rp[0])?;
                if self.zp[1] == 0 {
                    // 暮光区的点没有原来的位置：从参考点原来的位置走那么远算它原来的
                    let start = *self.zones[self.zp[0]].original.get(self.rp[0]).ok_or(Bad)?;
                    self.plant(i, start, d)?;
                }
                let at = self.point(1, i)?;
                let now = self.project((at.0.wrapping_sub(from.0), at.1.wrapping_sub(from.1)));
                self.shift_by(1, i, d.wrapping_sub(now))?;
                (self.rp[1], self.rp[2]) = (self.rp[0], i);
                if op & 1 != 0 {
                    self.rp[0] = i;
                }
            }
            0x3c => {
                let from = self.point(0, self.rp[0])?;
                self.each(|m, i| {
                    let at = m.point(1, i)?;
                    let d = m.project((at.0.wrapping_sub(from.0), at.1.wrapping_sub(from.1)));
                    m.shift_by(1, i, d.wrapping_neg())
                })?;
            }
            0x3e | 0x3f => {
                let (which, i) = (self.index()?, self.index()?);
                let mut to = self.control(which)?;
                let at = if self.zp[0] == 0 {
                    self.plant(i, (0, 0), to)?;
                    to
                } else {
                    self.project(self.point(0, i)?)
                };
                if op & 1 != 0 {
                    if to.wrapping_sub(at).saturating_abs() > self.kept.cut_in {
                        to = at;
                    }
                    to = self.kept.round.apply(to);
                }
                self.shift_by(0, i, to.wrapping_sub(at))?;
                (self.rp[0], self.rp[1]) = (i, i);
            }
            0xc0..=0xdf => self.move_direct(op)?,
            0xe0..=0xff => self.move_indirect(op)?,
            // DELTAP1～3、DELTAC1～3
            0x5d | 0x71 | 0x72 | 0x73..=0x75 => self.delta(op)?,
            0x80 => self.each(|m, i| {
                let on = m.zone(1)?.on_curve.get_mut(i).ok_or(Bad)?;
                *on = !*on;
                Ok(())
            })?,
            0x81 | 0x82 => {
                let (high, low) = (self.index()?, self.index()?);
                if high < low {
                    return Ok(true);
                }
                self.spend((high - low) / 16)?;
                self.zone(1)?.on_curve.get_mut(low..=high).ok_or(Bad)?.fill(op == 0x81);
            }
            0x85 => self.kept.scan_control = self.pop()?,
            0x8d => self.kept.scan_type = self.pop()?,
            // SDPVTL
            0x86 | 0x87 => {
                let (p1, p2) = (self.index()?, self.index()?);
                let turn = |v: Vector| if op & 1 != 0 { (-v.1, v.0) } else { v };
                let get = |zone: &[(i32, i32)], i: usize| zone.get(i).copied().ok_or(Bad);
                let (a, b) = (get(&self.zones[self.zp[1]].original, p2)?, get(&self.zones[self.zp[2]].original, p1)?);
                let dual = turn(unit(a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1)));
                let (a, b) = (self.point(1, p2)?, self.point(2, p1)?);
                let now = turn(unit(a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1)));
                self.set_vectors(Some(now), None);
                self.dual = dual;
            }
            0x88 => self.unary_info()?,
            0x8e => {
                let (which, v) = (self.pop()?, self.pop()?);
                if self.running == Code::Prep {
                    match which {
                        1 => self.kept.no_glyph_programs = v != 0,
                        2 => self.kept.no_prep_state = v != 0,
                        _ => {}
                    }
                }
            }
            // 规格里没有，真 Windows 当什么也不做；旁边的 0x7b、0x83、0x8f 都算写坏了
            0x28 => {}
            // DEBUG、SANGW、AA：弹一个，什么也不做
            0x4f | 0x7e | 0x7f => drop(self.pop()?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// GETINFO
    fn unary_info(&mut self) -> Run {
        let asked = self.pop()?;
        let v = self.info(asked);
        self.push(v)
    }

    fn info(&self, asked: i32) -> i32 {
        let mut v = 0;
        if asked & 1 != 0 {
            v |= 42;
        }
        let Size { stretched, rotated, look, .. } = self.strike.size;
        v |= i32::from(asked & 1 << 1 != 0 && rotated) << 8 | i32::from(asked & 1 << 2 != 0 && stretched) << 9;
        // 会算可变字体、幻影点有竖着的两个
        v |= (asked & 1 << 3) << 7 | (asked & 1 << 4) << 7;
        if asked & 1 << 5 != 0 && look == Look::Gray {
            v |= 1 << 12;
        }
        v
    }

    fn project(&self, p: (i32, i32)) -> i32 {
        dot(p.0, p.1, self.projection)
    }

    fn project_dual(&self, p: (i32, i32)) -> i32 {
        dot(p.0, p.1, self.dual)
    }

    /// `zp` 第几个指着的那片里第 `i` 个点现在在哪
    fn point(&self, zp: usize, i: usize) -> Run<(i32, i32)> {
        self.zones[self.zp[zp]].now.get(i).copied().ok_or(Bad)
    }

    /// 沿自由向量挪，让它在投影向量上走 `d`；算碰过
    fn shift_by(&mut self, zp: usize, i: usize, d: i32) -> Run {
        let ((fx, fy), along) = (self.freedom, self.along);
        // 横着、竖着的那部分舍得不一样（真 Windows）
        let d = if (fx, fy) == (along, 0) || (fx, fy) == (0, along) {
            (if fx == 0 { 0 } else { d }, if fy == 0 { 0 } else { d })
        } else if along == ONE {
            (from_unit(i64::from(d) * i64::from(fx)), from_unit(i64::from(d) * i64::from(fy)))
        } else {
            (slide(d, fx, along), mul_div(d, fy, along))
        };
        self.shift_both(zp, i, d)
    }

    /// 暮光区的第 `i` 个点：原来的、现在的位置都放到 `from` 沿投影向量走 `d` 的地方（真 Windows：不是沿自由向量）
    fn plant(&mut self, i: usize, from: (i32, i32), d: i32) -> Run {
        let part = |v: i32| from_unit(i64::from(d) * i64::from(v));
        let at = (from.0.wrapping_add(part(self.projection.0)), from.1.wrapping_add(part(self.projection.1)));
        let zone = self.zone(0)?;
        *zone.original.get_mut(i).ok_or(Bad)? = at;
        zone.now[i] = at;
        Ok(())
    }

    /// 横着竖着各挪多少
    fn shift_both(&mut self, zp: usize, i: usize, d: (i32, i32)) -> Run {
        let (fx, fy) = self.freedom;
        let zone = self.zone(self.zp[zp])?;
        let p = zone.now.get_mut(i).ok_or(Bad)?;
        *p = (p.0.wrapping_add(d.0), p.1.wrapping_add(d.1));
        zone.touched[i] |= if fx != 0 { TOUCHED_X } else { 0 } | if fy != 0 { TOUCHED_Y } else { 0 };
        Ok(())
    }

    /// 照 SLOOP 说的次数，每次弹一个点
    fn each(&mut self, mut f: impl FnMut(&mut Self, usize) -> Run) -> Run {
        let times = std::mem::replace(&mut self.repeat, 1);
        for _ in 0..times {
            self.spend(1)?;
            let i = self.index()?;
            f(self, i)?;
        }
        Ok(())
    }

    /// SHP、SHC、SHZ 的参考点：在哪片、第几个、挪了多少
    fn reference(&self, first: bool) -> Run<(usize, usize, (i32, i32))> {
        let (zone, i) = if first { (self.zp[0], self.rp[1]) } else { (self.zp[1], self.rp[2]) };
        let z = &self.zones[zone];
        let (now, before) = (*z.now.get(i).ok_or(Bad)?, z.original[i]);
        let d = self.project((now.0.wrapping_sub(before.0), now.1.wrapping_sub(before.1)));
        let (fx, fy) = self.freedom;
        let part = |f: i32| if f == 0 { 0 } else { mul_div(d, f, self.along) };
        Ok((zone, i, (part(fx), part(fy))))
    }

    /// 从 p1 到 p2 的方向（SPVTL、SFVTL），`turn` 时逆时针转 90 度
    fn line(&mut self, turn: bool) -> Run<Vector> {
        let (p2, p1) = (self.index()?, self.index()?);
        let (a, b) = (self.point(1, p1)?, self.point(2, p2)?);
        let v = unit(a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1));
        Ok(if turn { (-v.1, v.0) } else { v })
    }

    /// 投影向量那个方向每 em 多少像素
    fn size(&self) -> i32 {
        let (x, y) = self.strike.size.ppem;
        if x == y {
            return x;
        }
        mul_div(x.max(y), self.stretch(), ONE)
    }

    /// 横竖每 em 的像素不一样时，投影向量那个方向是大的那个的多少（2.14）
    fn stretch(&self) -> i32 {
        let (x, y) = self.strike.size.ppem;
        if x == y {
            return ONE;
        }
        let most = f64::from(x.max(y));
        let (px, py) = (f64::from(self.projection.0), f64::from(self.projection.1));
        (px * f64::from(x) / most).hypot(py * f64::from(y) / most).round() as i32
    }

    /// 控制值第 `i` 个
    fn control(&self, i: usize) -> Run<i32> {
        let v = *self.cvt.get(i).ok_or(Bad)?;
        Ok(match self.stretch() {
            ONE => v,
            s => mul_div(v, s, ONE),
        })
    }

    fn set_control(&mut self, i: usize, v: i32) -> Run {
        let size = self.cvt.len();
        *own(&mut self.cvt, size, &mut self.left)?.get_mut(i).ok_or(Bad)? = v;
        Ok(())
    }

    fn unstretched(&self, v: i32) -> i32 {
        match self.stretch() {
            ONE => v,
            s => mul_div(v, ONE, s),
        }
    }

    /// 字体单位的数放大成 26.6
    fn scaled(&self, v: i32) -> i32 {
        grow(v, self.strike.size.ppem.0.max(self.strike.size.ppem.1), self.program.units)
    }

    /// 两个点在没调过的轮廓上隔多远（`(zp 第几个, 第几个点)`，前一个减后一个）。都是字形里的点用没放大的量，再放大，少舍一次
    fn span(&self, to: (usize, usize), from: (usize, usize)) -> Run<i32> {
        let (a, b) = (&self.zones[self.zp[to.0]], &self.zones[self.zp[from.0]]);
        let (x, y) = self.strike.size.ppem;
        if self.zp[to.0] == 0 || self.zp[from.0] == 0 || self.composite || x != y {
            let (p, q) = (*a.original.get(to.1).ok_or(Bad)?, *b.original.get(from.1).ok_or(Bad)?);
            return Ok(self.project_dual((p.0.wrapping_sub(q.0), p.1.wrapping_sub(q.1))));
        }
        let (p, q) = (*a.raw.get(to.1).ok_or(Bad)?, *b.raw.get(from.1).ok_or(Bad)?);
        Ok(self.scaled(self.project_dual((p.0.wrapping_sub(q.0), p.1.wrapping_sub(q.1)))))
    }

    /// MDRP
    fn move_direct(&mut self, op: u8) -> Run {
        let i = self.index()?;
        let mut d = self.span((1, i), (0, self.rp[0]))?;
        let single = self.kept.single;
        if d.saturating_abs().wrapping_sub(single).saturating_abs() < self.kept.single_cut_in {
            d = if d < 0 { single.wrapping_neg() } else { single };
        }
        let before = d;
        if op & 4 != 0 {
            d = self.kept.round.apply(d);
        }
        self.settle(op, i, d, before)
    }

    /// MIRP
    fn move_indirect(&mut self, op: u8) -> Run {
        let (which, i) = (self.index()?, self.index()?);
        let mut to = self.control(which)?;
        let single = self.kept.single;
        if to.saturating_abs().wrapping_sub(single).saturating_abs() < self.kept.single_cut_in {
            to = if to < 0 { single.wrapping_neg() } else { single };
        }
        if self.zp[1] == 0 {
            // 暮光区的点：从参考点沿自由向量走控制值那么远
            let start = *self.zones[self.zp[0]].original.get(self.rp[0]).ok_or(Bad)?;
            self.plant(i, start, to)?;
        }
        let before = {
            let p = *self.zones[self.zp[1]].original.get(i).ok_or(Bad)?;
            let q = *self.zones[self.zp[0]].original.get(self.rp[0]).ok_or(Bad)?;
            self.project_dual((p.0.wrapping_sub(q.0), p.1.wrapping_sub(q.1)))
        };
        if self.kept.auto_flip && (before ^ to) < 0 {
            to = to.wrapping_neg();
        }
        if op & 4 != 0 {
            if to.wrapping_sub(before).saturating_abs() > self.kept.cut_in {
                to = before;
            }
            to = self.kept.round.apply(to);
        }
        self.settle(op, i, to, before)
    }

    /// MDRP、MIRP 的后一半：最短多远、挪过去、换参考点
    fn settle(&mut self, op: u8, i: usize, mut d: i32, before: i32) -> Run {
        if op & 8 != 0 {
            let least = self.kept.min_distance;
            d = if before >= 0 { d.max(least) } else { d.min(least.wrapping_neg()) };
        }
        let (at, from) = (self.point(1, i)?, self.point(0, self.rp[0])?);
        let now = self.project((at.0.wrapping_sub(from.0), at.1.wrapping_sub(from.1)));
        self.shift_by(1, i, d.wrapping_sub(now))?;
        (self.rp[1], self.rp[2]) = (self.rp[0], i);
        if op & 0x10 != 0 {
            self.rp[0] = i;
        }
        Ok(())
    }

    /// IP
    fn interpolate(&mut self) -> Run {
        let (one, two) = (self.rp[1], self.rp[2]);
        // 三个点都在字形里的，直接用字体单位的比，不先放大
        let raw = self.zp == [1; 3] && !self.composite;
        let far = |m: &Self, to: (usize, usize)| {
            if !raw {
                return m.span(to, (0, one));
            }
            let z = &m.zones[1].raw;
            let (p, q) = (*z.get(to.1).ok_or(Bad)?, *z.get(one).ok_or(Bad)?);
            Ok(m.project_dual((p.0.wrapping_sub(q.0), p.1.wrapping_sub(q.1))))
        };
        let whole = far(self, (1, two))?;
        let from = self.point(0, one)?;
        let to = self.point(1, two)?;
        let now = self.project((to.0.wrapping_sub(from.0), to.1.wrapping_sub(from.1)));
        self.each(|m, i| {
            let before = far(m, (2, i))?;
            let at = m.point(2, i)?;
            let have = m.project((at.0.wrapping_sub(from.0), at.1.wrapping_sub(from.1)));
            let want = if whole == 0 {
                // 两头重在一起：字体单位的数直接当像素用（真 Windows）
                before
            } else {
                mul_div(before, now, whole)
            };
            m.shift_by(2, i, want.wrapping_sub(have))
        })
    }

    /// IUP：每一圈里没碰过的点，照前后两个碰过的点挪：夹在中间的按比例，外面的跟着近的那头。真 Windows 拿放大以后、
    /// 没调过的位置看在不在中间（和一头舍到一起的就跟着那头），比例却拿字体单位的数算。两头放大以后舍到一起了的，跟字体单位大的
    /// 那头（真 Windows：两头差 2 到 4 个单位，前大后小、前小后大各问了 8 到 16 像素）
    fn interpolate_untouched(&mut self, x: bool) -> Run {
        let Zone { raw, original, now, touched, ends, .. } = self.zone(1)?;
        let mask = if x { TOUCHED_X } else { TOUCHED_Y };
        let axis = |p: &(i32, i32)| if x { p.0 } else { p.1 };
        let mut first = 0;
        for &end in ends.iter() {
            let from = std::mem::replace(&mut first, end + 1);
            let next = |i: usize| if i == end { from } else { i + 1 };
            let Some(start) = (from..=end).find(|&i| touched[i] & mask != 0) else { continue };
            let mut a = start;
            loop {
                let mut b = next(a);
                while touched[b] & mask == 0 {
                    b = next(b);
                }
                let was = (axis(&original[a]), axis(&original[b]));
                let is = (axis(&now[a]), axis(&now[b]));
                // 从小的那头数；字体单位也一样大的都跟后一个走（真 Windows）
                let units = (axis(&raw[a]), axis(&raw[b]));
                let up = if was.0 == was.1 { units.0 < units.1 } else { was.0 < was.1 };
                let ((low, low_now), (high, high_now)) =
                    if up { ((was.0, is.0), (was.1, is.1)) } else { ((was.1, is.1), (was.0, is.0)) };
                let (from_units, to_units) = if up { units } else { (units.1, units.0) };
                let all_units = to_units.wrapping_sub(from_units);
                let mut i = next(a);
                while i != b {
                    let at = axis(&original[i]);
                    let p = if x { &mut now[i].0 } else { &mut now[i].1 };
                    *p = if at < low || low == high && units.0 == units.1 || at == low && low != high {
                        p.wrapping_add(low_now.wrapping_sub(low))
                    } else if at >= high {
                        p.wrapping_add(high_now.wrapping_sub(high))
                    } else {
                        low_now.wrapping_add(slide(
                            axis(&raw[i]).wrapping_sub(from_units),
                            high_now.wrapping_sub(low_now),
                            all_units,
                        ))
                    };
                    i = next(i);
                }
                if b == start {
                    break;
                }
                a = b;
            }
        }
        Ok(())
    }

    /// ISECT：点挪到两条线相交的地方；平行的取四个端点正中（规格「Moves point p to the InterSECTion of two lines」）
    fn intersect(&mut self) -> Run {
        let (b1, b0, a1, a0, i) = (self.index()?, self.index()?, self.index()?, self.index()?, self.index()?);
        let (a0, a1) = (self.point(1, a0)?, self.point(1, a1)?);
        let (b0, b1) = (self.point(0, b0)?, self.point(0, b1)?);
        let less = |p: (i32, i32), q: (i32, i32)| (i64::from(p.0) - i64::from(q.0), i64::from(p.1) - i64::from(q.1));
        let ((ax, ay), (bx, by), (dx, dy)) = (less(a1, a0), less(b1, b0), less(b0, a0));
        let cross =
            |(x, y): (i64, i64), (u, v): (i64, i64)| i128::from(x) * i128::from(v) - i128::from(y) * i128::from(u);
        let turn = cross((ax, ay), (bx, by));
        let zone = self.zone(self.zp[2])?;
        let p = zone.now.get_mut(i).ok_or(Bad)?;
        // 差一点点平行的照样算，再远也去（真 Windows）
        *p = if turn != 0 {
            let part = |v: i64| {
                let n = cross((dx, dy), (bx, by)) * i128::from(v);
                let (n, d) = if turn < 0 { (-n, -turn) } else { (n, turn) };
                (if n >= 0 { (n + d / 2) / d } else { -((-n + d / 2) / d) }) as i64
            };
            (narrow(i64::from(a0.0) + part(ax)), narrow(i64::from(a0.1) + part(ay)))
        } else {
            let mean =
                |f: fn((i32, i32)) -> i32| narrow([a0, a1, b0, b1].iter().map(|&p| i64::from(f(p))).sum::<i64>() / 4);
            (mean(|p| p.0), mean(|p| p.1))
        };
        zone.touched[i] |= TOUCHED_X | TOUCHED_Y;
        Ok(())
    }

    /// DELTAP、DELTAC：只在说的那个字号挪
    fn delta(&mut self, op: u8) -> Run {
        let count = self.pop()?;
        let further = match op {
            0x5d | 0x73 => 0,
            0x71 | 0x74 => 16,
            _ => 32,
        };
        let count = usize::try_from(count).unwrap_or(0);
        self.spend(count)?;
        let from = count.checked_mul(2).and_then(|n| self.stack.len().checked_sub(n)).ok_or(Bad)?;
        let pairs = self.stack.split_off(from);
        let pairs = pairs.as_chunks::<2>().0;
        let size = |what: i32| ((what >> 4 & 15) + further).wrapping_add(self.kept.delta_base);
        let now = self.size();
        // 规格要参数按字号从小到大排好（「Exceptions」）。真 Windows 就当排好了找：先一半一半地跳过比现在小的，再挨个看，碰到更大的就停。
        // 没排好的（DejaVu Sans 带重音的字母就是）因此漏掉一些，照着漏（问过 265 种次序，全一样）
        let (mut at, mut step) = (0, count / 2);
        while step >= 2 {
            if size(pairs[at + step][0]) < now {
                at += step;
            }
            step /= 2;
        }
        let due: Vec<_> = pairs[at..].iter().take_while(|p| size(p[0]) <= now).filter(|p| size(p[0]) == now).collect();
        for &&[what, i] in &due {
            let i = usize::try_from(i).map_err(|_| Bad)?;
            let steps = match what & 15 {
                n @ 0..=7 => n - 8,
                n => n - 7,
            };
            let d = steps * (1 << (6 - self.kept.delta_shift));
            if op >= 0x73 {
                let to = self.unstretched(self.control(i)?.wrapping_add(d));
                self.set_control(i, to)?;
            } else {
                self.shift_by(0, i, d)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 自己拼的字体：每 em 1024 单位，16 像素时一个字体单位正好是 1/64 像素
    #[derive(Default)]
    struct Parts {
        fpgm: Vec<u8>,
        prep: Vec<u8>,
        cvt: Vec<i16>,
        glyphs: Vec<Vec<u8>>,
        /// `maxp` 里写的暮光区、存储区多大
        most: u16,
    }

    fn words(v: &[i16]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    /// 一个方块：(0, 0)、(0, 300)、(300, 300)、(300, 0)，带着程序 `code`
    fn square(code: &[u8]) -> Vec<u8> {
        let mut g = words(&[1, 0, 0, 300, 300, 3, code.len() as i16]);
        g.extend(code);
        g.extend([1; 4]);
        g.extend(words(&[0, 0, 300, 0, 0, 300, 0, -300]));
        g
    }

    /// 几个部件照原样叠起来的复合字形
    fn composite(parts: &[u16]) -> Vec<u8> {
        let mut g = words(&[-1, 0, 0, 0, 0]);
        for (i, &part) in parts.iter().enumerate() {
            let more = if i + 1 < parts.len() { 0x20 } else { 0 };
            g.extend(words(&[2 | more, part as i16]));
            g.extend([0, 0]);
        }
        g
    }

    struct Made {
        program: Program,
        glyf: Vec<u8>,
    }

    impl Parts {
        fn made(&self) -> Option<Made> {
            let (mut glyf, mut loca) = (Vec::new(), vec![0u8; 4]);
            for g in &self.glyphs {
                glyf.extend(g);
                loca.extend((glyf.len() as u32).to_be_bytes());
            }
            let count = self.glyphs.len() as i16;
            let program = Program::parse(&mut |tag| {
                let mut t = vec![0u8; 54];
                let mut put = |at: usize, v: u16| t[at..at + 2].copy_from_slice(&v.to_be_bytes());
                Some(match tag {
                    b"head" => {
                        put(16, 0x1b);
                        put(18, 1024);
                        put(50, 1);
                        t
                    }
                    b"maxp" => {
                        for (at, v) in [(0, 1), (4, count as u16), (16, self.most), (18, self.most), (20, 8), (24, 64)]
                        {
                            put(at, v);
                        }
                        t
                    }
                    b"hhea" => {
                        put(34, 1);
                        t
                    }
                    b"hmtx" => words(&[512, 0]),
                    b"loca" => loca.clone(),
                    b"fpgm" => self.fpgm.clone(),
                    b"prep" => self.prep.clone(),
                    b"cvt " => words(&self.cvt),
                    _ => return None,
                })
            })?;
            Some(Made { program, glyf })
        }
    }

    impl Made {
        fn at(&self, size: Size, glyph: u16) -> Option<Glyph> {
            let strike = self.program.strike(size)?;
            self.on(&strike, glyph)
        }

        fn on(&self, strike: &Strike, glyph: u16) -> Option<Glyph> {
            let mut read = |at: u32, n: usize| self.glyf.get(at as usize..at as usize + n).map(<[u8]>::to_vec);
            self.program.glyph(strike, glyph, &mut read)
        }
    }

    const SIXTEEN: Size = Size { ppem: (16, 16), stretched: false, rotated: false, look: Look::Mono };

    /// 只有一个方块、带着 `code` 的字体，16 像素时第 1 个点（左上角）的 x
    fn told(code: &[u8]) -> i32 {
        Parts { glyphs: vec![square(code)], cvt: vec![100], most: 8, ..Parts::default() }
            .made()
            .unwrap()
            .at(SIXTEEN, 0)
            .unwrap()
            .points[1]
            .0
    }

    /// 把栈顶的数写进第 1 个点的 x：SVTCA[x]、PUSHB 1、SWAP、SCFS
    const TELL: [u8; 5] = [0x01, 0xb0, 1, 0x23, 0x48];

    #[test]
    fn a_program_moves_points_and_the_advance() {
        // 5 号是写完停的地方：挪到 640；字形里的第 1 个点挪到 77
        let code = [&[0x01, 0xb8, 0, 5, 0xb8, 2, 0x80, 0x48][..], &[0xb0, 77], &TELL].concat();
        let made = Parts { glyphs: vec![square(&code)], ..Parts::default() }.made().unwrap();
        let g = made.at(SIXTEEN, 0).unwrap();
        assert_eq!((g.points[1], g.advance, g.pixels()), ((77, 300, true), 640, 10));
        // 不跑程序的：照 hmtx，点只放大
        let plain = made.on(&made.program.plain((32, 32)), 0).unwrap();
        assert_eq!((plain.points[1], plain.advance), ((0, 600, true), 1024));
        assert_eq!(made.at(Size { ppem: (0, 16), ..SIXTEEN }, 0), None);
        assert_eq!(made.at(SIXTEEN, 1), None, "没有这个字形");
    }

    /// GETINFO（真 Windows 的 `one` 那套题之外的几种：横竖不一样、转了、灰度）
    #[test]
    fn programs_see_how_they_are_drawn() {
        let code = [&[0xb0, 0x3f, 0x88][..], &TELL].concat();
        let made = Parts { glyphs: vec![square(&code)], ..Parts::default() }.made().unwrap();
        let info = |size: Size| made.at(size, 0).unwrap().points[1].0;
        let always = 42 | 1 << 10 | 1 << 11;
        assert_eq!(info(SIXTEEN), always);
        assert_eq!(info(Size { rotated: true, ..SIXTEEN }), always | 1 << 8);
        assert_eq!(info(Size { stretched: true, ..SIXTEEN }), always | 1 << 9);
        assert_eq!(info(Size { look: Look::Gray, ..SIXTEEN }), always | 1 << 12);
    }

    /// 写坏了的那个字形当没有程序；`prep` 写坏了的这个字号不微调；`fpgm` 写坏了的整个字体不微调
    #[test]
    fn broken_programs_leave_the_outline_alone() {
        let moved = [&[0xb0, 77][..], &TELL].concat();
        assert_eq!(told(&moved), 77);
        for bad in [
            &[0x21][..],                        // 栈空了
            &[0xb0, 9, 0x45, 0x21],             // 没有这个控制值
            &[0xb0, 2, 0x16],                   // 没有这一片
            &[0xb7, 1],                         // 要压 8 个，只剩一个
            &[0xb0, 3, 0x2b],                   // 没有这个函数
            &[0xb1, 1, 0, 0x62],                // 除以 0
            &[0x91],                            // 认不得的指令
            &[0xb0, 0, 0x58],                   // IF 没有 EIF
            &[0xb0, 1, 0x2c, 0x2d],             // 字形里不许定义函数
            &[0xb8, 0xff, 0xfd, 0x1c],          // 一直往回跳
            &[0xb0, 1, 0xb8, 0xff, 0xfb, 0x1c], // 一直往回跳，栈越堆越高
        ] {
            assert_eq!(told(&[&moved[..], bad].concat()), 0, "{bad:x?}");
        }
        let glyphs = vec![square(&moved)];
        let made = Parts { prep: vec![0x21], glyphs: glyphs.clone(), ..Parts::default() }.made().unwrap();
        assert!(made.program.strike(SIXTEEN).is_none());
        assert!(Parts { fpgm: vec![0x21], glyphs, ..Parts::default() }.made().is_none());
    }

    /// 函数套自己、一次叫几十亿遍、暮光区说得很大再套几万个部件、部件套自己：都停得下来
    #[test]
    fn nothing_runs_forever() {
        // 0 号函数叫自己，1 号是空的
        let fpgm = vec![0xb0, 0, 0x2c, 0xb0, 0, 0x2b, 0x2d, 0xb0, 1, 0x2c, 0x2d];
        // 32767 × 32767 ÷ 64 遍
        let often = [&[0xb8, 0x7f, 0xff, 0xb8, 0x7f, 0xff, 0x63, 0xb0, 1, 0x2a][..], &[0xb0, 77], &TELL].concat();
        // 写一格存储区、一个暮光区的点
        let greedy =
            [&[0xb1, 0, 1, 0x42, 0xb0, 0, 0x16, 0xb1, 0, 5, 0x48, 0xb0, 1, 0x16, 0xb0, 77][..], &TELL].concat();
        let glyphs = vec![
            square(&[&[0xb0, 77][..], &TELL, &[0xb0, 0, 0x2b]].concat()),
            square(&often),
            square(&greedy),
            composite(&[2; 4000]),
            composite(&[4]),
            composite(&[3; 4000]),
        ];
        let made = Parts { fpgm, glyphs, most: u16::MAX, ..Parts::default() }.made().unwrap();
        let start = std::time::Instant::now();
        let strike = made.program.strike(SIXTEEN).unwrap();
        let x = |glyph: u16| made.on(&strike, glyph).map(|g| (g.points[1].0, g.points.len()));
        assert_eq!([x(0), x(1), x(2)], [Some((0, 4)), Some((0, 4)), Some((77, 4))]);
        // 头几个部件跑得动，条数用光以后的照没调过的摆
        let many = made.on(&strike, 3).unwrap();
        assert_eq!((many.points.len(), many.points[1].0, many.points[15997].0), (16000, 77, 0));
        assert_eq!([x(4), x(5)], [None, None]);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    /// `prep` 改的图形状态、控制值每个字形都看得到，字形自己改的不带到下一个；INSTCTRL 关得掉字形的程序
    #[test]
    fn each_glyph_starts_where_prep_left_off() {
        // 控制值第 0 个写成 90（WCVTP），RDTG
        let prep = vec![0xb1, 0, 90, 0x44, 0x7d];
        // 读出来写进第 1 个点，再改掉
        let read = [&[0xb0, 0, 0x45][..], &TELL, &[0xb1, 0, 7, 0x44]].concat();
        // 63 往下取整是 0，默认的往近的取是 64
        let round = [&[0xb0, 63, 0x68][..], &TELL].concat();
        let glyphs = vec![square(&read), square(&round)];
        let parts = Parts { prep, cvt: vec![100], glyphs, ..Parts::default() };
        let made = parts.made().unwrap();
        let strike = made.program.strike(SIXTEEN).unwrap();
        let x = |glyph: u16| made.on(&strike, glyph).unwrap().points[1].0;
        assert_eq!([x(0), x(0), x(1)], [90, 90, 0]);
        // PUSHB 值、选哪一个，INSTCTRL：2 是图形状态照默认的（控制值还算），1 是不跑字形的程序
        let with = |more: &[u8]| {
            let made = Parts {
                prep: [&parts.prep[..], more].concat(),
                ..Parts { cvt: vec![100], glyphs: parts.glyphs.clone(), ..Parts::default() }
            };
            let made = made.made().unwrap();
            [0, 1].map(|g| made.at(SIXTEEN, g).unwrap().points[1].0)
        };
        assert_eq!(with(&[0xb1, 2, 2, 0x8e]), [90, 64]);
        assert_eq!(with(&[0xb1, 1, 1, 0x8e]), [0, 0]);
    }

    /// `prep` 里的 SCANCTRL、SCANTYPE 定这个字号的细笔画补不补、怎么补；字形自己的改得动，只管自己
    #[test]
    fn programs_say_which_gaps_to_fill() {
        // PUSHW 控制、种类，SCANTYPE，SCANCTRL
        let set = |control: u16, kind: u8| {
            let [high, low] = control.to_be_bytes();
            vec![0xb9, high, low, 0, kind, 0x8d, 0x85]
        };
        let gaps = |control: u16, kind: u8, size: Size, rest: &Matrix| {
            let made =
                Parts { prep: set(control, kind), glyphs: vec![square(&[])], ..Parts::default() }.made().unwrap();
            made.at(size, 0).unwrap().gaps(&size, rest)
        };
        let same = &Matrix::SAME;
        for kind in 0..8 {
            assert_eq!(gaps(0x1ff, kind, SIXTEEN, same), Gaps::of(kind.into()), "SCANTYPE {kind}");
        }
        // 0x110 是到 16 像素为止；没说的不补
        let big = Size { ppem: (17, 17), ..SIXTEEN };
        assert_eq!([SIXTEEN, big].map(|s| gaps(0x110, 4, s, same).fill), [true, false]);
        assert!(!gaps(0, 4, SIXTEEN, same).fill);
        // 0x200 转了才补，转 90 度的不算；0x400 变了形才补，翻过来也算；0x800 比它大就不补
        let lean = &Matrix { c: 0.25, ..Matrix::SAME };
        let turn = &Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0 };
        assert_eq!([same, turn, lean].map(|m| gaps(0x200, 4, SIXTEEN, m).fill), [false, false, true]);
        assert_eq!([same, turn, lean].map(|m| gaps(0x400, 4, SIXTEEN, m).fill), [false, true, true]);
        assert_eq!([SIXTEEN, big].map(|s| gaps(0xc10, 4, s, lean).fill), [true, false]);
        // 字形自己关掉的，下一个字形照样补
        let glyphs = vec![square(&set(0, 0)), square(&[])];
        let made = Parts { prep: set(0x1ff, 5), glyphs, ..Parts::default() }.made().unwrap();
        let strike = made.program.strike(SIXTEEN).unwrap();
        assert_eq!([0, 1].map(|g| made.on(&strike, g).unwrap().gaps(&SIXTEEN, same)), [Gaps::NONE, Gaps::of(5)]);
    }

    /// 两个不在曲线上的点中间补一个；整圈都不在的从头两个正中起；只有一个点的圈不算
    #[test]
    fn outlines_get_the_points_between() {
        let points = vec![(0, 0, true), (0, 64, false), (64, 64, false), (64, 0, true), (9, 9, true)];
        let g = Glyph { points, ends: vec![3, 4], ..Glyph::default() };
        let p = |x: f64, y: f64| Dot { x, y };
        let middle = p(0.5, 1.0);
        assert_eq!(
            g.steps(),
            [
                Step::Move(p(0.0, 0.0)),
                Step::Bend(p(0.0, 1.0), middle),
                Step::Quad(p(1.0, 1.0), p(1.0, 0.0)),
                Step::Line(p(0.0, 0.0))
            ]
        );
        let points = vec![(0, 0, false), (0, 64, false), (64, 0, false)];
        let steps = Glyph { points, ends: vec![2], ..Glyph::default() }.steps();
        assert_eq!(
            (steps.len(), steps[0], steps[3]),
            (4, Step::Move(p(0.5, 0.0)), Step::Bend(p(1.0, 0.0), p(0.5, 0.0)))
        );
        // 从哪起：头一个点；它不在就末一个，走到它的那条直线留着；都不在的从它俩正中，中间有在曲线上的也不管
        let ring = |on: [bool; 3]| {
            let points = [(0, 0), (0, 64), (64, 0)].iter().zip(on).map(|(&(x, y), on)| (x, y, on)).collect();
            Glyph { points, ends: vec![2], ..Glyph::default() }.steps()
        };
        let (a, b, c, half) = (p(0.0, 0.0), p(0.0, 1.0), p(1.0, 0.0), p(0.5, 0.0));
        assert_eq!(ring([true, false, true]), [Step::Move(a), Step::Quad(b, c), Step::Line(a)]);
        assert_eq!(ring([false, true, true]), [Step::Move(c), Step::Quad(a, b), Step::Line(c), Step::Line(c)]);
        assert_eq!(ring([false, true, false]), [Step::Move(half), Step::Quad(a, b), Step::Bend(c, half)]);
    }

    /// 跳过函数的身子、一圈圈看点也要算条数：循环里一遍遍定义一个三万字节的函数、几万个空圈反复 IUP，都停得下来
    #[test]
    fn skipping_and_looking_cost_too() {
        // 0 号函数的身子是 32000 条 SVTCA，定义 `times` 遍；最后定义 1 号：答 77
        let tell = |times: i16| {
            let mut fpgm = vec![0xb8];
            fpgm.extend(times.to_be_bytes());
            let begin = fpgm.len();
            fpgm.extend([0xb0, 0, 0x2c]);
            fpgm.extend([0; 32000]);
            // 减 1、还不是 0 就跳回去（DUP、PUSHW、SWAP、JROT）
            fpgm.extend([0x2d, 0xb0, 1, 0x61, 0x20, 0xb8]);
            let back = begin as i16 - (fpgm.len() as i16 + 3);
            fpgm.extend(back.to_be_bytes());
            fpgm.extend([0x23, 0x78, 0xb0, 1, 0x2c, 0xb0, 77, 0x2d]);
            let glyphs = vec![square(&[&[0xb0, 1, 0x2b][..], &TELL].concat())];
            let made = Parts { fpgm, glyphs, most: 8, ..Parts::default() }.made()?;
            made.at(SIXTEEN, 0).map(|g| g.points[1].0)
        };
        assert_eq!(tell(3), Some(77));
        assert_ne!(tell(3000), Some(77), "跳过了九千六百万条，没算");
        // 一个方块后面跟着 30000 个空圈，IUP 循环 2000 遍，再写第 1 个点
        let many = |loops: i16| {
            let mut code = vec![0xb8];
            code.extend(loops.to_be_bytes());
            // IUP[x]，减 1，不是 0 就往回跳 9 个字节
            code.extend([0x31, 0xb0, 1, 0x61, 0x20, 0xb8, 0xff, 0xf7, 0x23, 0x78, 0xb0, 77]);
            code.extend(TELL);
            let one = square(&code);
            let mut g = 30001i16.to_be_bytes().to_vec();
            g.extend(&one[2..10]);
            g.extend(3i16.to_be_bytes().repeat(30001));
            g.extend(&one[12..]);
            let made = Parts { glyphs: vec![g], most: 8, ..Parts::default() }.made().unwrap();
            made.at(SIXTEEN, 0).map(|g| g.points[1].0)
        };
        assert_eq!(many(2), Some(77));
        assert_ne!(many(2000), Some(77), "看了六千万个圈，没算");
    }
}
