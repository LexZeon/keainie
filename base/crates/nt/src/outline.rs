// SPDX-License-Identifier: MIT
//! 一个字的轮廓：框有多大、交给程序的样子、涂成点阵（文档「GetGlyphOutlineW」「GLYPHMETRICS」「MAT2」「TTPOLYGONHEADER」
//! 「TTPOLYCURVE」）。规矩照真 Windows 的 `Window/outline_*`；点是字体自己的微调程序挪过的
//! （[`crate::hint`]）。坐标是像素，y 往上，基线是 0。

use std::borrow::Cow;
use std::cell::Cell;

use crate::hint::Size;

/// 文档「GetGlyphOutlineW」的几种格式
pub const GGO_METRICS: u32 = 0;
pub const GGO_BITMAP: u32 = 1;
pub const GGO_NATIVE: u32 = 2;
pub const GGO_BEZIER: u32 = 3;
pub const GGO_GRAY2_BITMAP: u32 = 4;
pub const GGO_GRAY4_BITMAP: u32 = 5;
pub const GGO_GRAY8_BITMAP: u32 = 6;
/// 和格式或在一起的：给的是字形号；不要微调（只管要轮廓的，见 [`crate::font::Face::fit`]）
pub const GGO_GLYPH_INDEX: u32 = 0x80;
pub const GGO_UNHINTED: u32 = 0x100;
/// 出错答的
pub const GDI_ERROR: u32 = u32::MAX;
/// 点阵最大多少个字节：再大当失败
const LARGEST: usize = 1 << 28;
/// 假的斜体往右斜多少（Window/outline_made、outline_native_italic：Webdings 高 1638 的地方挪了 556.67，低 410 的地方挪了 -139.34）
pub const SLANT: f64 = 0.33985;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// 起一个新的圈
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    /// 同上，终点是补出来的：字体文件里两个不在曲线上的点挨着，正中算有一个（交给程序的轮廓里不写它）。一圈的最后一段是它的，
    /// 整圈没有一个点在曲线上，起点也是补出来的
    Bend(Point, Point),
    Cubic(Point, Point, Point),
}

/// 点的变换：x' = a·x + c·y，y' = b·x + d·y
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
}

impl Matrix {
    pub const SAME: Matrix = Matrix { a: 1.0, b: 0.0, c: 0.0, d: 1.0 };

    /// 程序给的 MAT2：eM11、eM12、eM21、eM22，每个是 FIXED（小数的 WORD 在前，整数的 short 在后）。
    /// 压扁了的（行列式是 0）答 None：真 Windows 答失败、错误码 1003（Window/outline_wrong）
    pub fn from_bytes(b: &[u8; 16]) -> Option<Matrix> {
        let long = |at: usize| f64::from(i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])) / 65536.0;
        let m = Matrix { a: long(0), b: long(4), c: long(8), d: long(12) };
        (m.a * m.d != m.b * m.c).then_some(m)
    }

    /// 先照自己变，再照 `outer` 变
    pub fn then(&self, outer: &Matrix) -> Matrix {
        let (x, y) = (outer.apply(Point { x: self.a, y: self.b }), outer.apply(Point { x: self.c, y: self.d }));
        Matrix { a: x.x, b: x.y, c: y.x, d: y.y }
    }

    /// 横着的还是横着、竖着的还是竖着，或者正好对换：转 90 度、翻过来都算，斜的、转别的角度的不算
    pub fn is_square(&self) -> bool {
        self.b == 0.0 && self.c == 0.0 || self.a == 0.0 && self.d == 0.0
    }

    /// 拆成微调用的字号和调好以后再乘的那个：真 Windows 把每个轴放大了多少并进字号（照两个数里绝对值大的），取整，剩下的转、斜、翻
    /// 在微调以后乘。转 30 度的 16 像素照 14 像素（0.866 倍）调
    /// `size` 是变换以前每 em 横着、竖着多少像素；答的字号没取整
    pub fn split(&self, size: (f64, f64)) -> ((f64, f64), Matrix) {
        let most = |a: f64, b: f64| Some(a.abs().max(b.abs())).filter(|v| *v > 0.0).unwrap_or(f64::MIN_POSITIVE);
        let (x, y) = (most(self.a, self.b), most(self.c, self.d));
        let rest = Matrix { a: self.a / x, b: self.b / x, c: self.c / y, d: self.d / y };
        ((size.0 * x, size.1 * y), rest)
    }

    fn apply(&self, p: Point) -> Point {
        Point { x: self.a * p.x + self.c * p.y, y: self.b * p.x + self.d * p.y }
    }
}

/// 整个轮廓的每个点过一遍 `f`；补出来的终点（[`Step::Bend`]）照挪过的两个控制点重新取正中
fn map(steps: &[Step], f: impl Fn(Point) -> Point) -> Vec<Step> {
    let each = |s: &Step| match *s {
        Step::Move(p) => Step::Move(f(p)),
        Step::Line(p) => Step::Line(f(p)),
        Step::Quad(c, p) => Step::Quad(f(c), f(p)),
        Step::Bend(c, p) => Step::Bend(f(c), f(p)),
        Step::Cubic(c, d, p) => Step::Cubic(f(c), f(d), f(p)),
    };
    let mut out: Vec<Step> = steps.iter().map(each).collect();
    let middle = |a: Point, b: Point| Point { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 };
    let mut start = 0;
    for i in 0..out.len() {
        if matches!(out[i], Step::Move(_)) {
            start = i;
        }
        let Step::Bend(a, _) = out[i] else { continue };
        match out.get(i + 1) {
            Some(&(Step::Quad(b, _) | Step::Bend(b, _))) => out[i] = Step::Bend(a, middle(a, b)),
            // 最后一段：起点也是补出来的
            None | Some(Step::Move(_)) => {
                if let Some(&(Step::Quad(b, _) | Step::Bend(b, _))) = out.get(start + 1) {
                    out[i] = Step::Bend(a, middle(a, b));
                    out[start] = Step::Move(middle(a, b));
                }
            }
            _ => {}
        }
    }
    out
}

/// 假的粗体的轮廓：朝右的边往右、朝上的边往上挪 `by` 像素，左边下边不动。字越大加得越粗（[`crate::font::Face::fit`]）。
///
/// 直角的、一段接一段都朝一边的，和真 Windows 一个点不差；左右两边碰头的尖角、斜的边它另有一套挪法，没弄清，差不到一个像素。
/// 画出来的点阵不从这里来（[`bitmap`]），所以不受影响
fn thicken(steps: &[Step], by: (i32, i32)) -> Vec<Step> {
    let (right, up) = (f64::from(by.0), f64::from(by.1));
    let mut to: Vec<Point> = Vec::with_capacity(steps.len() * 2);
    let mut rings: Vec<Vec<(usize, Point)>> = Vec::new();
    let mut slots = 0;
    for (i, step) in steps.iter().enumerate() {
        // 补出来的点（[`Step::Bend`] 的终点）由 [`map`] 重新算，不当顶点
        let (points, n) = match *step {
            Step::Move(p) => {
                rings.push(Vec::new());
                ([p; 3], 1)
            }
            Step::Line(p) => ([p; 3], 1),
            Step::Quad(c, p) => ([c, p, p], 2),
            Step::Bend(c, p) => {
                to.resize(slots + 2, p);
                ([c; 3], 1)
            }
            Step::Cubic(c, d, p) => ([c, d, p], 3),
        };
        if let Some(ring) = rings.last_mut() {
            ring.extend((0..n).map(|k| (slots + k, points[k])));
        }
        slots += if matches!(step, Step::Bend(..)) { 2 } else { n };
        // 最后一段是补出来的：起点也是，不当顶点
        let last = matches!(steps.get(i + 1), None | Some(Step::Move(_)));
        if let (true, Step::Bend(..), Some(ring)) = (last, step, rings.last_mut()) {
            ring.remove(0);
        }
    }
    to.resize(slots, Point::default());
    // 两倍的面积：TrueType 的外圈顺时针，是负的；反着的字体（CFF）左右对调
    let area: f64 = rings
        .iter()
        .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)))
        .map(|((_, a), (_, b))| a.x * b.y - b.x * a.y)
        .sum();
    let turn = if area > 0.0 { -1.0 } else { 1.0 };
    for ring in &rings {
        for (i, &(slot, p)) in ring.iter().enumerate() {
            // 前后头一个不和它重合的点
            let before = ring.iter().rev().cycle().skip(ring.len() - i).take(ring.len()).find(|q| q.1 != p);
            let after = ring.iter().cycle().skip(i + 1).take(ring.len()).find(|q| q.1 != p);
            let (a, b) = (before.map_or(p, |q| q.1), after.map_or(p, |q| q.1));
            // `along` 是两条边在这个方向上走多少（往外的是正的），`side` 是另一个方向：正好横平竖直的边说了算，都不是的照出去的那条
            let share = |along: [f64; 2], side: [f64; 2], flat: f64| match along.map(|v| v * turn) {
                [0.0, 0.0] => flat,
                [v, 0.0] | [0.0, v] => f64::from(u8::from(v > 0.0)),
                [v, _] if side[0] == 0.0 && side[1] != 0.0 => f64::from(u8::from(v > 0.0)),
                [_, v] => f64::from(u8::from(v > 0.0)),
            };
            // 往下走的边朝右，往右走的边朝上
            let (across, down) = ([p.x - a.x, b.x - p.x], [a.y - p.y, p.y - b.y]);
            let x = share(down, across, if up > 0.0 { 0.5 } else { 0.0 });
            let y = share(across, down, 1.0);
            to[slot] = Point { x: p.x + right * x, y: p.y + up * y };
        }
    }
    let at = Cell::new(0);
    map(steps, |p| to.get(at.replace(at.get() + 1)).copied().unwrap_or(p))
}

/// 字体单位的轮廓放大到像素：横着、竖着每单位多少像素；点落在 1/64 像素上（TrueType 的 26.6 定点）
pub fn scale(steps: &[Step], (x, y): (f64, f64)) -> Vec<Step> {
    let grid = |v: f64| (v * 64.0).round() / 64.0;
    map(steps, |p| Point { x: grid(p.x * x), y: grid(p.y * y) })
}

/// 每个点照程序给的 `matrix` 变，再落到 1/64 像素上：正好一半的往下（真 Windows：341.5 答 341）
fn transform(steps: &[Step], matrix: &Matrix) -> Vec<Step> {
    let grid = |v: f64| (v * 64.0 - 0.5).ceil() / 64.0;
    map(steps, |p| {
        let p = matrix.apply(p);
        Point { x: grid(p.x), y: grid(p.y) }
    })
}

/// GLYPHMETRICS：黑框多大、左上角在哪（y 往上）、写完走多少
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Metrics {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub top: i32,
    pub step: (i16, i16),
}

/// GLYPHMETRICS 多少字节
pub const METRICS_SIZE: usize = 20;

impl Metrics {
    /// `steps`（变换过的）照 `format` 画的框：格心盖得到的那些格，至少 1 × 1；灰度的照细的那种格子算，再往外凑整到像素
    /// （真 Windows 的灰度框常比黑白的大一圈）。什么也没画的字是 (0, 0) 起的 1 × 1。`advance` 是没变换时往右走多少
    pub fn of(steps: &[Step], advance: f64, matrix: &Matrix, format: u32) -> Metrics {
        let along = matrix.apply(Point { x: advance, y: 0.0 });
        let short = |v: f64| (v + 0.5).floor().clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        let step = (short(along.x), short(along.y).saturating_neg());
        let grid = fineness(format);
        let Some((left, right, low, high)) = reach(&pieces(steps, grid)) else {
            return Metrics { width: 1, height: 1, step, ..Default::default() };
        };
        let whole = |low: f64, high: f64| {
            let (a, b) = centers(low, high);
            let a = a.div_euclid(grid);
            (a, (b + grid - 1).div_euclid(grid) - a)
        };
        let ((left, width), (bottom, height)) = (whole(left, right), whole(low, high));
        Metrics { width, height, left, top: bottom + height, step }
    }

    pub fn to_bytes(&self) -> [u8; METRICS_SIZE] {
        let mut b = [0u8; METRICS_SIZE];
        for (at, v) in [self.width, self.height, self.left, self.top].into_iter().enumerate() {
            b[at * 4..at * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[16..18].copy_from_slice(&self.step.0.to_le_bytes());
        b[18..20].copy_from_slice(&self.step.1.to_le_bytes());
        b
    }

    /// 只要框的（GGO_METRICS）真 Windows 答的数：一行凑整到字节的点阵加 16，凑成 4 的倍数（Window/outline_metrics 的 7 个字都是）
    pub fn answer(&self) -> u32 {
        let bytes = (self.width as u64).div_ceil(8) * self.height as u64 + 16;
        u32::try_from(bytes.next_multiple_of(4)).unwrap_or(GDI_ERROR)
    }
}

/// 点阵一行多少字节、一共多少字节；`format` 不是点阵、太大答 None
fn bitmap_size(metrics: &Metrics, format: u32) -> Option<(usize, usize)> {
    let width = usize::try_from(metrics.width).ok()?;
    let pitch = match format {
        GGO_BITMAP => width.div_ceil(32) * 4,
        GGO_GRAY2_BITMAP | GGO_GRAY4_BITMAP | GGO_GRAY8_BITMAP => width.next_multiple_of(4),
        _ => return None,
    };
    let height = usize::try_from(metrics.height).ok()?;
    let all = pitch.checked_mul(height)?;
    (all <= LARGEST && width.checked_mul(height)? <= LARGEST).then_some((pitch, all))
}

/// 一个点横竖各分成几格来涂：灰度是数每个点里头亮了几格
fn fineness(format: u32) -> i32 {
    match format {
        GGO_GRAY2_BITMAP => 2,
        GGO_GRAY4_BITMAP => 4,
        GGO_GRAY8_BITMAP => 8,
        _ => 1,
    }
}

/// 细得一个格心也没盖到的笔画补不补、怎么补（规格「SCANTYPE」）。真 Windows 上只有 0、1、4、5 补，2、3、6、7 都不补
/// （自己造的字体里每种各画一遍：竖的、横的、斜的、弯的）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gaps {
    pub fill: bool,
    /// 笔画头上的短茬也补
    pub stubs: bool,
    /// 补离笔画正中近的那一格；不然补左边、下边的那一格
    pub near: bool,
}

impl Gaps {
    pub const NONE: Gaps = Gaps { fill: false, stubs: false, near: false };

    pub fn of(scan_type: i32) -> Gaps {
        match scan_type {
            0 | 1 | 4 | 5 => Gaps { fill: true, stubs: scan_type & 1 == 0, near: scan_type >= 4 },
            _ => Gaps::NONE,
        }
    }
}

/// 轮廓的一段，坐标是 1/64 格：直线，或者一段二次曲线；一圈完了
#[derive(Debug, Clone, Copy)]
enum Piece {
    Line(Point, Point),
    Curve(Point, Point, Point),
    End,
}

/// 拆成一段段，每圈都首尾接上；坐标换成 1/64 格，一个像素是 `grid` 格。三次曲线拆成短直线
fn pieces(steps: &[Step], grid: i32) -> Vec<Piece> {
    let unit = 64.0 * f64::from(grid);
    // 等于 (v + 0.5).floor()；x86-64 上 floor 是一次函数调用，一个字形几十个点
    let near = |v: f64| {
        let whole = (v + 0.5) as i64 as f64;
        if whole > v + 0.5 {
            whole - 1.0
        } else {
            whole
        }
    };
    let place = |p: Point| Point { x: near(p.x * unit), y: near(p.y * unit) };
    let mut out = Vec::with_capacity(steps.len() + 4);
    let (mut start, mut at) = (Point::default(), Point::default());
    let line = |out: &mut Vec<Piece>, from: Point, to: Point| {
        if from != to {
            out.push(Piece::Line(from, to));
        }
    };
    for step in steps {
        match *step {
            Step::Move(p) => {
                line(&mut out, at, start);
                out.push(Piece::End);
                (start, at) = (place(p), place(p));
            }
            Step::Line(p) => {
                line(&mut out, at, place(p));
                at = place(p);
            }
            Step::Quad(c, p) | Step::Bend(c, p) => {
                out.push(Piece::Curve(at, place(c), place(p)));
                at = place(p);
            }
            Step::Cubic(c, d, p) => {
                let (from, c, d, p) = (at, place(c), place(d), place(p));
                let far = |a: Point, b: Point, c: Point| (a.x - 2.0 * b.x + c.x).hypot(a.y - 2.0 * b.y + c.y);
                // 离曲线最远不到四分之一个 1/64 格
                let n = (3.0 * far(from, c, d).max(far(c, d, p))).sqrt().ceil().clamp(1.0, 256.0) as u32;
                for i in 1..=n {
                    let t = f64::from(i) / f64::from(n);
                    let u = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    let to =
                        if i == n { p } else { Point { x: mix(from.x, c.x, d.x, p.x), y: mix(from.y, c.y, d.y, p.y) } };
                    line(&mut out, at, to);
                    at = to;
                }
            }
        }
    }
    line(&mut out, at, start);
    out.push(Piece::End);
    out
}

/// 最左、最右、最下、最上（[`pieces`] 的坐标）。二次曲线的控制点也算在里头（真 Windows：弯的地方没有放极点的字形，框比画出来的大）
fn reach(pieces: &[Piece]) -> Option<(f64, f64, f64, f64)> {
    let mut out: Option<(f64, f64, f64, f64)> = None;
    for piece in pieces {
        let (points, n) = match *piece {
            Piece::Line(a, b) => ([a, b, b], 2),
            Piece::Curve(a, b, c) => ([a, b, c], 3),
            Piece::End => continue,
        };
        for p in &points[..n] {
            let (l, r, b, t) = out.get_or_insert((p.x, p.x, p.y, p.y));
            (*l, *r, *b, *t) = (l.min(p.x), r.max(p.x), b.min(p.y), t.max(p.y));
        }
    }
    out
}

/// 从 `low` 到 `high` 盖得到的格心：头一格、末一格。格心正好在边上的算盖到；夹在两格中间的，头一格比末一格大 1
fn inside(low: f64, high: f64) -> (i32, i32) {
    let whole = |v: f64| v.clamp(-1e9, 1e9) as i32;
    (whole(((low - 32.0) / 64.0).ceil()), whole(((high - 32.0) / 64.0).floor()))
}

/// 框的一边：头一格、末一格的下一格，至少一格
fn centers(low: f64, high: f64) -> (i32, i32) {
    let (first, last) = inside(low, high);
    (first, (last + 1).max(first + 1))
}

/// 扫描线上的位置照整数记：1/64 格的 1/4096。算出来的位置先舍到 1/1024，零头抹掉，正好在格心上的才认得出
type Place = i64;
const FINE: Place = 4096;
const CELL: Place = 64 * FINE;

/// 同 [`inside`]，位置是 [`Place`]
fn covered(low: Place, high: Place) -> (i32, i32) {
    ((low + CELL / 2 - 1).div_euclid(CELL) as i32, (high - CELL / 2).div_euclid(CELL) as i32)
}

/// 扫描线跨过轮廓的一处：在哪；笔画从这里起（1）还是到这里完（-1），照圈绕的方向说：顺时针的往上走是起，往下走是完
#[derive(Debug, Clone, Copy)]
struct Hit {
    line: i32,
    at: Place,
    way: i8,
}

/// 每条扫描线碰到轮廓的地方，从小往大排。第 n 条线在 n × 64 + 32
struct Hits {
    first: i32,
    list: Vec<Hit>,
    /// 每条线从第几个起（多一个）
    from: Vec<usize>,
}

/// 收 [`Hits`] 的：一圈里一段段接着给
struct Trace {
    lines: (i32, i32),
    turned: bool,
    list: Vec<Hit>,
    /// 这一圈头一段从哪条线上起的
    begun: Option<Hit>,
    /// 上一段停在哪条线上
    waiting: Option<Hit>,
}

impl Trace {
    fn push(&mut self, line: i32, at: Place, way: i8) {
        if (self.lines.0..self.lines.1).contains(&line) {
            self.list.push(Hit { line, at, way });
        }
    }

    /// 一直往一个方向走的一段，`at` 答高 y 的地方在哪。横着走的不用给
    #[inline(always)]
    fn add(&mut self, from: f64, to: f64, at: impl Fn(f64) -> f64) {
        if from == to {
            return;
        }
        let at = |y: f64| {
            let v = at(y) * 1024.0;
            (v + if v < 0.0 { -0.5 } else { 0.5 }) as Place * (FINE / 1024)
        };
        let way = if (to > from) != self.turned { 1 } else { -1 };
        // 头尾正好停在扫描线上的（弯到头的地方 y 不一定是整的）
        let touch = |y: f64| {
            let whole = y as i64;
            (whole as f64 == y && whole & 63 == 32).then(|| Hit { line: (whole >> 6) as i32, at: at(y), way })
        };
        match (touch(from), self.waiting.take()) {
            (Some(leaving), Some(arrived)) => self.join(arrived, leaving),
            (leaving, _) => self.begun = self.begun.or(leaving),
        }
        // 夹在两头中间、不碰两头的那些线
        let (low, high) = (from.min(to), from.max(to));
        let (up, down) =
            (low as i64 + i64::from(low as i64 as f64 <= low), high as i64 - i64::from(high as i64 as f64 >= high));
        let (a, b) = ((up + 31).div_euclid(64), (down - 32).div_euclid(64));
        for line in a.max(self.lines.0.into())..=b.min(i64::from(self.lines.1) - 1) {
            self.list.push(Hit { line: line as i32, at: at((line * 64 + 32) as f64), way });
        }
        self.waiting = touch(to);
    }

    /// 两段在一条扫描线上接头，中间可以横着走一截。接着往一个方向走的跨一次，横着走的那截算墨；掉头的，顺时针的角（朝外的）
    /// 那一截是墨，逆时针的（朝里的）线上什么也没有：反着绕的圈因此正好压着扫描线的边都不亮。尖的角（没有横着的那截）不分
    fn join(&mut self, a: Hit, b: Hit) {
        if a.way == b.way {
            let at = if a.way > 0 { a.at.min(b.at) } else { a.at.max(b.at) };
            return self.push(a.line, at, a.way);
        }
        if if a.way > 0 { a.at <= b.at } else { b.at <= a.at } {
            self.push(a.line, a.at, a.way);
            self.push(b.line, b.at, b.way);
        }
    }

    fn end(&mut self) {
        if let (Some(a), Some(b)) = (self.waiting.take(), self.begun.take()) {
            self.join(a, b);
        }
    }
}

impl Hits {
    /// 从第 `first` 条起的 `count` 条；`turned` 是竖着的扫描线
    fn of(pieces: &[Piece], first: i32, count: usize, turned: bool) -> Hits {
        let turn = |p: Point| if turned { Point { x: p.y, y: p.x } } else { p };
        let lines = (first, first + count as i32);
        let mut trace = Trace { lines, turned, list: Vec::with_capacity(count * 4), begun: None, waiting: None };
        for piece in pieces {
            match *piece {
                Piece::Line(a, b) => {
                    let (a, b) = (turn(a), turn(b));
                    let slope = (b.x - a.x) / (b.y - a.y);
                    trace.add(a.y, b.y, |y| a.x + (y - a.y) * slope);
                }
                Piece::Curve(a, b, c) => {
                    let (a, b, c) = (turn(a), turn(b), turn(c));
                    // y(t) = a.y + 2·slope·t + bend·t²
                    let (bend, slope) = (a.y - 2.0 * b.y + c.y, b.y - a.y);
                    let along = |t: f64, a: f64, b: f64, c: f64| {
                        let u = 1.0 - t;
                        u * u * a + 2.0 * u * t * b + t * t * c
                    };
                    // 单调的一段上开方取哪个根是定的：往上走的取正的
                    let (over, squared) = (if bend == 0.0 { 0.0 } else { 1.0 / bend }, slope * slope);
                    let part = |t0: f64, t1: f64, up: bool| {
                        move |y: f64| {
                            let t = if bend == 0.0 {
                                (y - a.y) / (2.0 * slope)
                            } else {
                                let root = (squared - bend * (a.y - y)).max(0.0).sqrt();
                                (if up { root } else { -root } - slope) * over
                            };
                            along(t.max(t0).min(t1), a.x, b.x, c.x)
                        }
                    };
                    if slope * (c.y - b.y) < 0.0 {
                        let t = -slope * over;
                        let peak = along(t, a.y, b.y, c.y);
                        trace.add(a.y, peak, part(0.0, t, slope > 0.0));
                        trace.add(peak, c.y, part(t, 1.0, slope < 0.0));
                    } else {
                        trace.add(a.y, c.y, part(0.0, 1.0, c.y > a.y));
                    }
                }
                Piece::End => trace.end(),
            }
        }
        // 先照哪条线分好，每条线上的几个再排：几百条线、每条三四个，比整张排快
        let mut from = vec![0; count + 1];
        for h in &trace.list {
            from[(h.line - first) as usize + 1] += 1;
        }
        for n in 0..count {
            from[n + 1] += from[n];
        }
        let mut next = from.clone();
        let mut list = trace.list.clone();
        for h in trace.list {
            let at = &mut next[(h.line - first) as usize];
            list[*at] = h;
            *at += 1;
        }
        for ends in from.windows(2) {
            list[ends[0]..ends[1]].sort_unstable_by_key(|h| (h.at, -h.way));
        }
        Hits { first, list, from }
    }

    fn line(&self, line: i32) -> &[Hit] {
        let Ok(n) = usize::try_from(i64::from(line) - i64::from(self.first)) else { return &[] };
        match (self.from.get(n), self.from.get(n + 1)) {
            (Some(&a), Some(&b)) => &self.list[a..b],
            _ => &[],
        }
    }

    /// 第 `line` 条线上从哪到哪是墨：绕几圈不是 0 的算。反着绕的，正好在边上的不算（真 Windows：翻过来的字，边正好压着格心的比
    /// 原来细一格）：缩进去 1，比算出来的位置最小的零头还小
    fn spans(&self, line: i32) -> impl Iterator<Item = (Place, Place)> + '_ {
        let (mut turns, mut from) = (0i32, 0);
        self.line(line).iter().filter_map(move |h| {
            if turns == 0 {
                from = h.at + Place::from(h.way < 0);
            }
            turns += i32::from(h.way);
            let to = h.at - Place::from(h.way > 0);
            (turns == 0 && from <= to).then_some((from, to))
        })
    }

    /// 第 `line` 条线上从 `low` 到 `high` 碰到几处
    fn count(&self, line: i32, low: Place, high: Place) -> usize {
        self.line(line).iter().filter(|h| low <= h.at && h.at <= high).count()
    }
}

/// 一格一位的画面，高位在左
struct Dots {
    width: usize,
    height: usize,
    stride: usize,
    bits: Vec<u8>,
}

impl Dots {
    fn lit(&self, x: i32, y: i32) -> bool {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return false };
        x < self.width && y < self.height && self.bits[y * self.stride + x / 8] & 0x80 >> (x % 8) != 0
    }

    fn light(&mut self, x: usize, y: usize) {
        self.bits[y * self.stride + x / 8] |= 0x80 >> (x % 8);
    }

    /// 第 `y` 行从 `from` 到 `to`（不含）
    fn run(&mut self, y: usize, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let row = &mut self.bits[y * self.stride..][..self.stride];
        let (first, last) = (from / 8, (to - 1) / 8);
        let (head, tail) = (0xffu8 >> (from % 8), 0xffu8 << (7 - (to - 1) % 8));
        if first == last {
            row[first] |= head & tail;
        } else {
            row[first] |= head;
            row[first + 1..last].fill(0xff);
            row[last] |= tail;
        }
    }
}

/// 涂成一格一位的，一个像素横竖各 `grid` 格；画面是 `metrics` 那个框。
///
/// 规矩（规格「Rasterizer」的 1、2、3、4 条，边上怎么算是拿自己造的字体问的真 Windows）：
/// - 格心在笔画里、正好在边上的都亮；圈反着绕的（翻过来的字），正好在边上的都不亮；
/// - 一段墨夹在两个格心之间、一个也没盖到的（两边两格也都还黑着），补一格，先横着扫、再竖着扫；
/// - 不补短茬的（[`Gaps::stubs`]）：扫描线两侧各看一个小方块，笔画得从两侧的另外三条边都穿出去（各碰到两处以上）。整个字形细得
///   一列（一行）格心也没盖到的不分，碰到就补；
/// - 补的那一格出了笔画的框，挪回框里。
fn paint(steps: &[Step], metrics: &Metrics, grid: i32, gaps: Gaps) -> Dots {
    let (width, height) = (metrics.width as usize * grid as usize, metrics.height as usize * grid as usize);
    let stride = width.div_ceil(8);
    let mut out = Dots { width, height, stride, bits: vec![0; stride * height] };
    let pieces = pieces(steps, grid);
    let Some((left, right, low, high)) = reach(&pieces) else { return out };
    let (x0, y0) = (metrics.left * grid, metrics.top * grid);
    let thin = |low: f64, high: f64| {
        let (a, b) = inside(low, high);
        a > b
    };
    let thin = [thin(left, right), thin(low, high)];
    let ((left, right), (bottom, top)) = (centers(left, right), centers(low, high));
    // 画面里的列、行；出了画面的夹进来
    let column = |x: i32| (x.saturating_sub(x0).max(0) as usize).min(width - 1);
    let row = |y: i32| (y0.saturating_sub(1).saturating_sub(y).max(0) as usize).min(height - 1);
    let rows = Hits::of(&pieces, bottom, (top - bottom) as usize, false);
    for y in (bottom..top).rev().filter(|y| (0..height as i64).contains(&(i64::from(y0) - 1 - i64::from(*y)))) {
        for (from, to) in rows.spans(y) {
            let (a, b) = covered(from, to);
            let (a, b) = (a.max(x0) - x0, b.min(x0 + width as i32 - 1) - x0);
            if a <= b {
                out.run(row(y), a as usize, b as usize + 1);
            }
        }
    }
    if !gaps.fill {
        return out;
    }
    let columns = Hits::of(&pieces, left, (right - left) as usize, true);
    for turned in [false, true] {
        let (hits, across) = if turned { (&columns, &rows) } else { (&rows, &columns) };
        let lines = if turned { left..right } else { bottom..top };
        for n in 0..lines.len() as i32 {
            // 横的从上往下，竖的从左往右
            let line = if turned { lines.start + n } else { lines.end - 1 - n };
            for (from, to) in hits.spans(line) {
                let (a, b) = covered(from, to);
                if a <= b {
                    continue;
                }
                // 夹在第 b 格和第 a 格（b + 1）中间
                let place = |n: i32| if turned { (line, n) } else { (n, line) };
                let lit = |(x, y): (i32, i32)| out.lit(x - x0, y0 - 1 - y);
                if lit(place(b)) || lit(place(a)) {
                    continue;
                }
                let center = |n: i32| Place::from(n) * CELL + CELL / 2;
                let (low, high) = (center(b), center(a));
                let through = |side: i32| {
                    let (c, d) = (center(line.min(line + side)), center(line.max(line + side)));
                    hits.count(line + side, low, high) + across.count(b, c, d) + across.count(a, c, d) >= 2
                };
                if !(gaps.stubs || thin[usize::from(turned)] || through(1) && through(-1)) {
                    continue;
                }
                // 正中偏过一点点（半格再加 0.4/64 格）才算离后一格近（真 Windows，四百多处量出来的）
                let which = if gaps.near && (from + to) / 2 > low + CELL / 2 + FINE * 2 / 5 { a } else { b };
                let (x, y) = place(which);
                out.light(column(x.clamp(left, right - 1)), row(y.clamp(bottom, top - 1)));
            }
        }
    }
    out
}

/// 涂成点阵：GGO_BITMAP 一位一个点（高位在左），灰度一个字节一个点：每个点里头 2 × 2、4 × 4、8 × 8 格亮了几格（真 Windows 的
/// `Window/outline_bits`、自己造的字体）。行都从上往下、凑成 4 的倍数。太大、不是点阵的格式答 None。
/// `bold` 是假的粗体加了多粗（[`Shape::bold`]，`metrics` 是已经加上的）：和往右、往上挪一个个像素的自己叠起来，灰度的加起来、不过满
pub fn bitmap(steps: &[Step], metrics: &Metrics, format: u32, gaps: Gaps, bold: (i32, i32)) -> Option<Vec<u8>> {
    let (pitch, all) = bitmap_size(metrics, format)?;
    let mut out = vec![0u8; all];
    let width = metrics.width as usize;
    let mut grid = fineness(format);
    let full = (grid * grid) as u8;
    // 字大得一格一位都放不下的，分得粗一点：边上的灰差一点点，看不出
    while grid > 1 && width * metrics.height as usize > LARGEST / (grid * grid) as usize * 8 {
        grid /= 2;
    }
    let dots = paint(steps, metrics, grid, gaps);
    if format == GGO_BITMAP {
        for (row, dots) in out.chunks_exact_mut(pitch).zip(dots.bits.chunks_exact(dots.stride)) {
            row[..dots.len()].copy_from_slice(dots);
            for _ in 0..bold.0 {
                let mut carry = 0;
                for b in &mut row[..dots.len()] {
                    (*b, carry) = (*b | *b >> 1 | carry, *b << 7);
                }
            }
            // 框右边那几位不许带墨
            if bold.0 > 0 && !width.is_multiple_of(8) {
                row[width / 8] &= !(0xff >> (width % 8));
            }
        }
        raise(&mut out, pitch, bold.1, |to, from| *to |= from);
        return Some(out);
    }
    let grid = grid as usize;
    let each = full / (grid * grid) as u8;
    for (row, lines) in out.chunks_exact_mut(pitch).zip(dots.bits.chunks_exact(dots.stride * grid)) {
        for line in lines.chunks_exact(dots.stride) {
            if grid == 8 {
                add_lit(&mut row[..width], line);
                continue;
            }
            for (x, v) in row[..width].iter_mut().enumerate() {
                let at = x * grid;
                let bits = line[at / 8] << (at % 8) >> (8 - grid);
                *v += bits.count_ones() as u8 * each;
            }
        }
        if bold.0 > 0 {
            for x in (0..width).rev() {
                let from = &row[x.saturating_sub(bold.0 as usize)..=x];
                row[x] = from.iter().fold(0u8, |sum, v| sum.saturating_add(*v));
            }
        }
    }
    raise(&mut out, pitch, bold.1, |to, from| *to = to.saturating_add(from));
    if bold != (0, 0) {
        out.iter_mut().for_each(|v| *v = (*v).min(full));
    }
    Some(out)
}

/// 每个字节亮了几位，加到 `sums` 上；八个字节一起数
fn add_lit(sums: &mut [u8], bits: &[u8]) {
    let ones = |v: u64| {
        let v = v - (v >> 1 & 0x5555_5555_5555_5555);
        let v = (v & 0x3333_3333_3333_3333) + (v >> 2 & 0x3333_3333_3333_3333);
        (v + (v >> 4)) & 0x0f0f_0f0f_0f0f_0f0f
    };
    let ((sums, last_sums), (bits, last_bits)) = (sums.as_chunks_mut::<8>(), bits.as_chunks::<8>());
    for (sum, &bits) in sums.iter_mut().zip(bits) {
        *sum = (u64::from_le_bytes(*sum) + ones(u64::from_le_bytes(bits))).to_le_bytes();
    }
    for (sum, bits) in last_sums.iter_mut().zip(last_bits) {
        *sum += bits.count_ones() as u8;
    }
}

/// 每一行叠上下面 `by` 行（假的粗体往上加的那几个像素）
fn raise(out: &mut [u8], pitch: usize, by: i32, mix: impl Fn(&mut u8, u8)) {
    let by = by.max(0) as usize * pitch;
    for at in 0..if by == 0 { 0 } else { out.len() } {
        let (head, below) = out.split_at_mut(at + 1);
        for from in below.iter().skip(pitch - 1).step_by(pitch).take(by / pitch) {
            mix(&mut head[at], *from);
        }
    }
}

/// GetGlyphOutlineW 要的一个字形照什么微调、调完再怎么变（[`crate::font::Face::fit`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub size: Size,
    /// 一个程序也不跑
    pub plain: bool,
    /// 微调以后再乘的
    pub rest: Matrix,
    /// 步进照调过的；不然照 `hmtx` 放大（转了、斜了、翻了、横竖不一样大的，不微调的：真 Windows）
    pub tuned_advance: bool,
    /// `hmtx` 的一个单位横着多少像素
    pub across: f64,
    /// 假的粗体往右、往上加多少像素
    pub bold: (i32, i32),
    /// 见 [`Shape::lines`]
    pub lines: (f64, f64),
}

impl Fit {
    /// `steps` 是照 [`Self::size`] 调好的，`tuned` 是调过的步进，`units` 是 `hmtx` 的宽
    pub fn shape(&self, steps: Vec<Step>, gaps: Gaps, tuned: i32, units: u16) -> Shape {
        let advance = if self.tuned_advance { f64::from(tuned) } else { f64::from(units) * self.across };
        Shape {
            steps: if self.rest == Matrix::SAME { steps } else { transform(&steps, &self.rest) },
            advance: advance + if self.bold.0 > 0 { 1.0 } else { 0.0 },
            rest: self.rest,
            gaps,
            bold: self.bold,
            lines: self.lines,
        }
    }
}

/// 一个字形在一个字号下的样子：GetGlyphOutlineW 要的都从这里出
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// 变换过的轮廓
    pub steps: Vec<Step>,
    /// 没转没斜时写完往右走多少像素；照表放大的没取整，转过以后才取
    pub advance: f64,
    /// 微调以后又乘的变换（[`Matrix::split`]）
    pub rest: Matrix,
    pub gaps: Gaps,
    /// 假的粗体往右、往上加了多少像素；不是的 (0, 0)
    pub bold: (i32, i32),
    /// 字体在这个字号下基线往上、往下多高，没取整的
    pub lines: (f64, f64),
}

impl Shape {
    /// 照 `format` 画的框；假的粗体大出加的那几个像素（Window/outline_made）
    pub fn metrics(&self, format: u32) -> Metrics {
        let mut m = Metrics::of(&self.steps, self.advance, &self.rest, format);
        if !self.steps.is_empty() {
            (m.width, m.height, m.top) = (m.width + self.bold.0, m.height + self.bold.1, m.top + self.bold.1);
        }
        m
    }

    /// 交给程序的 GLYPHMETRICS：真 Windows 除了 GGO_NATIVE、GGO_BEZIER 都把高出字体上下的那截切掉，数据照样是整个的
    /// （自己造的比字体高的字，拿 8 种变换问的：转 90 度的切左右，斜的、转别的角度的不切）。`full` 是 [`Self::metrics`]
    pub fn shown(&self, format: u32, full: Metrics) -> Metrics {
        let mut m = full;
        if matches!(format, GGO_NATIVE | GGO_BEZIER) || !self.rest.is_square() || self.steps.is_empty() {
            return m;
        }
        // 转了 90 度的往外取，别的四舍五入（真 Windows）
        let whole = |v: f64| if self.rest.d == 0.0 { v.ceil() } else { (v + 0.5).floor() }.clamp(0.0, 1e9) as i32;
        let (up, down) = (whole(self.lines.0), whole(self.lines.1));
        // 从 `from` 起 `size` 个，切到 `low`..`high` 里头；整个在外头的不动
        let cut = |from: i32, size: i32, low: i32, high: i32| {
            let (a, b) = (from.max(low), (from + size).min(high));
            if a < b {
                (a, b - a)
            } else {
                (from, size)
            }
        };
        if self.rest.d != 0.0 {
            let (low, high) = if self.rest.d > 0.0 { (-down, up) } else { (-up, down) };
            let (bottom, height) = cut(m.top - m.height, m.height, low, high);
            (m.top, m.height) = (bottom + height, height);
        } else {
            let (low, high) = if self.rest.c > 0.0 { (-down, up) } else { (-up, down) };
            (m.left, m.width) = cut(m.left, m.width, low, high);
        }
        m
    }

    /// 交给程序的轮廓：假的粗体加粗过
    fn drawn(&self) -> Cow<'_, [Step]> {
        if self.bold == (0, 0) {
            Cow::Borrowed(&self.steps)
        } else {
            Cow::Owned(thicken(&self.steps, self.bold))
        }
    }

    /// 要多少字节才放得下，不真涂（程序先问一遍大小）；只要框的答 [`Metrics::answer`]；认不得的格式、太大答 None
    pub fn needed(&self, format: u32, full: &Metrics) -> Option<u32> {
        let n = match format {
            GGO_METRICS => return Some(full.answer()),
            // 什么也没画的字是 0
            GGO_BITMAP..=GGO_GRAY8_BITMAP if self.steps.is_empty() => 0,
            GGO_NATIVE | GGO_BEZIER => polygons(&self.drawn(), format == GGO_BEZIER).len(),
            _ => bitmap_size(full, format)?.1,
        };
        u32::try_from(n).ok()
    }

    /// 交给程序的数据。什么也没画的字要点阵的答 None（真 Windows 答 GDI_ERROR，只问大小的时候答 0）
    pub fn data(&self, format: u32, full: &Metrics) -> Option<Vec<u8>> {
        match format {
            GGO_NATIVE | GGO_BEZIER => Some(polygons(&self.drawn(), format == GGO_BEZIER)),
            _ if self.steps.is_empty() => None,
            _ => bitmap(&self.steps, full, format, self.gaps, self.bold),
        }
    }
}

const TT_POLYGON_TYPE: u32 = 24;
const TT_PRIM_LINE: u16 = 1;
const TT_PRIM_QSPLINE: u16 = 2;
const TT_PRIM_CSPLINE: u16 = 3;

/// 16.16 定点的点
type Fixed = (i32, i32);

/// 轮廓交给程序的样子：每个圈一个 TTPOLYGONHEADER，后面跟着 TTPOLYCURVE。连着的直线放一段；连着的二次曲线，中间那个点是补出来的
/// （[`Step::Bend`]）省掉、放一段；最后一条回起点的直线不写。`cubic` 是 GGO_BEZIER：二次的换成三次的（Window/outline_native_*、
/// outline_bezier_o）
pub fn polygons(steps: &[Step], cubic: bool) -> Vec<u8> {
    let fixed = |p: Point| -> Fixed { ((p.x * 65536.0).round() as i32, (p.y * 65536.0).round() as i32) };
    let mut out = Vec::new();
    let mut rest = steps;
    while let [Step::Move(start), after @ ..] = rest {
        let end = after.iter().position(|s| matches!(s, Step::Move(_))).unwrap_or(after.len());
        rest = &after[end..];
        // 补出来的起点可能压在两个 1/64 的正中：真 Windows 往下取
        let grid = |v: f64| (v * 64.0).floor() / 64.0;
        let start = fixed(Point { x: grid(start.x), y: grid(start.y) });
        let mut body = &after[..end];
        if let Some((Step::Line(p), before)) = body.split_last() {
            if fixed(*p) == start {
                body = before;
            }
        }
        let mut curves: Vec<(u16, Vec<Fixed>)> = Vec::new();
        // `bent`：上一段的终点是补出来的，接着写
        let mut add = |kind: u16, points: &[Fixed], bent: bool| match curves.last_mut() {
            // cpfx 是 WORD
            Some(last)
                if last.0 == kind
                    && last.1.len() + points.len() < usize::from(u16::MAX)
                    && (kind != TT_PRIM_QSPLINE || bent) =>
            {
                if kind == TT_PRIM_QSPLINE {
                    last.1.pop();
                }
                last.1.extend(points);
            }
            _ => curves.push((kind, points.to_vec())),
        };
        let mut bent = false;
        for (i, step) in body.iter().enumerate() {
            match *step {
                // 起点是补出来的那种圈：回到取整过的起点
                Step::Bend(c, _) if i + 1 == body.len() => add(TT_PRIM_QSPLINE, &[fixed(c), start], bent),
                Step::Move(_) => {}
                Step::Line(p) => add(TT_PRIM_LINE, &[fixed(p)], false),
                Step::Quad(c, p) | Step::Bend(c, p) => add(TT_PRIM_QSPLINE, &[fixed(c), fixed(p)], bent),
                Step::Cubic(c, d, p) => add(TT_PRIM_CSPLINE, &[fixed(c), fixed(d), fixed(p)], false),
            }
            bent = matches!(step, Step::Bend(..));
        }
        if cubic {
            let mut at = start;
            for (kind, points) in &mut curves {
                let end = points.last().copied().unwrap_or(at);
                if *kind == TT_PRIM_QSPLINE {
                    (*kind, *points) = (TT_PRIM_CSPLINE, raised(at, points));
                }
                at = end;
            }
        }
        let size = 16 + curves.iter().map(|c| 4 + c.1.len() * 8).sum::<usize>();
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&TT_POLYGON_TYPE.to_le_bytes());
        put(&mut out, start);
        for (kind, points) in curves {
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&(points.len() as u16).to_le_bytes());
            points.into_iter().for_each(|p| put(&mut out, p));
        }
    }
    out
}

fn put(out: &mut Vec<u8>, p: Fixed) {
    // FIXED：小数的 WORD 在前、整数的 short 在后，正好是一个小端的 16.16
    out.extend_from_slice(&p.0.to_le_bytes());
    out.extend_from_slice(&p.1.to_le_bytes());
}

fn middle(a: Fixed, b: Fixed) -> Fixed {
    let half = |a: i32, b: i32| ((i64::from(a) + i64::from(b)) / 2) as i32;
    (half(a.0, b.0), half(a.1, b.1))
}

/// 从 `at` 起的一段二次曲线（控制点…、终点）换成三次的。除以 3 的取法照真 Windows：加 2 再往 0 取整
/// （Window/outline_bezier_o：-24 正好的也答成 -24 又 1/65536）
fn raised(at: Fixed, points: &[Fixed]) -> Vec<Fixed> {
    let third = |end: i32, control: i32| ((i64::from(end) + 2 * i64::from(control) + 2) / 3) as i32;
    let two_thirds = |end: Fixed, control: Fixed| (third(end.0, control.0), third(end.1, control.1));
    let Some((&end, controls)) = points.split_last() else { return Vec::new() };
    let mut out = Vec::with_capacity(controls.len() * 3);
    let mut from = at;
    for (i, &c) in controls.iter().enumerate() {
        let to = controls.get(i + 1).map_or(end, |&next| middle(c, next));
        out.extend([two_thirds(from, c), two_thirds(to, c), to]);
        from = to;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAME: Matrix = Matrix::SAME;

    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn block(left: f64, bottom: f64, right: f64, top: f64) -> Vec<Step> {
        vec![
            Step::Move(p(left, bottom)),
            Step::Line(p(left, top)),
            Step::Line(p(right, top)),
            Step::Line(p(right, bottom)),
            Step::Line(p(left, bottom)),
        ]
    }

    fn of(steps: &[Step], advance: f64, matrix: &Matrix) -> Metrics {
        Metrics::of(steps, advance, matrix, GGO_METRICS)
    }

    /// 照常补点、没加粗的
    fn drawn(steps: &[Step], metrics: &Metrics, format: u32) -> Vec<u8> {
        bitmap(steps, metrics, format, Gaps::of(4), (0, 0)).unwrap()
    }

    fn shaped(steps: Vec<Step>) -> Shape {
        Shape { steps, advance: 0.0, rest: SAME, gaps: Gaps::of(4), bold: (0, 0), lines: (1e6, 1e6) }
    }

    /// Arial 的 L（2048 像素），字宽 1139：Window/outline_metrics、outline_bits、outline_native_turn
    fn letter_l() -> Vec<Step> {
        let points = [(150., 0.), (150., 1466.), (344., 1466.), (344., 173.), (1066., 173.), (1066., 0.)];
        let line = |&(x, y): &(f64, f64)| Step::Line(p(x, y));
        std::iter::once(Step::Move(p(150., 0.))).chain(points[1..].iter().map(line)).collect()
    }

    #[test]
    fn boxes_follow_windows() {
        let l = letter_l();
        let m = of(&l, 1139.0, &SAME);
        assert_eq!(m, Metrics { width: 916, height: 1466, left: 150, top: 1466, step: (1139, 0) });
        assert_eq!(m.answer(), 0x292a0);
        assert_eq!(m.to_bytes()[..4], 916u32.to_le_bytes());
        assert_eq!(m.to_bytes()[16..], [0x73, 4, 0, 0]);
        // 往右斜四分之一：右边 1109.25，四舍五入，不往外取整
        let lean = Matrix { c: 0.25, ..SAME };
        let m = of(&transform(&l, &lean), 1139.0, &lean);
        assert_eq!((m.width, m.left, m.answer()), (959, 150, 0x2af40));
        // 转 90 度：g 的框（66..1002，-431..1086）
        let turn = Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0 };
        let g = block(66., -431., 1002., 1086.);
        let m = of(&transform(&g, &turn), 1139.0, &turn);
        assert_eq!(m, Metrics { width: 1517, height: 936, left: -1086, top: 1002, step: (0, -1139) });
        let upside = Matrix { d: -1.0, ..SAME };
        let m = of(&transform(&g, &upside), 1139.0, &upside);
        assert_eq!((m.top, m.height, m.step), (431, 1517, (1139, 0)));
        // 半个像素的下边往下取
        let half = Matrix { a: 0.5, d: 0.5, ..SAME };
        let m = of(&transform(&g, &half), 1139.0, &half);
        assert_eq!((m.left, m.top, m.width, m.height, m.step), (33, 543, 468, 759, (570, 0)));
        // 空格
        let m = of(&[], 569.0, &SAME);
        assert_eq!(m, Metrics { width: 1, height: 1, left: 0, top: 0, step: (569, 0) });
        assert_eq!(m.answer(), 0x14);
        let empty = shaped(Vec::new());
        assert_eq!([GGO_BITMAP, GGO_NATIVE, GGO_GRAY8_BITMAP].map(|f| empty.needed(f, &m)), [Some(0); 3]);
        assert_eq!(
            (empty.needed(7, &m), empty.data(GGO_BITMAP, &m), empty.data(GGO_NATIVE, &m)),
            (None, None, Some(vec![]))
        );
        // 假的斜体：Webdings 的 g 是一整块
        let block = transform(&block(0., -410., 2048., 1638.), &Matrix { c: SLANT, ..SAME });
        let m = of(&block, 2048.0, &SAME);
        assert_eq!((m.left, m.top, m.width, m.height), (-139, 1638, 2744, 2048));
        assert_eq!(block[1], Step::Line(p(2604.671875 - 2048.0, 1638.0)));
    }

    #[test]
    fn matrices_are_fixed_point() {
        let mut b = [0u8; 16];
        assert_eq!(Matrix::from_bytes(&b), None);
        // 1.5，-0.25（整数 -1、小数 0xc000），2
        b.copy_from_slice(&[0, 0x80, 1, 0, 0, 0xc0, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 2, 0]);
        assert_eq!(Matrix::from_bytes(&b), Some(Matrix { a: 1.5, b: -0.25, c: 0.0, d: 2.0 }));
    }

    /// Window/outline_bits：四种点阵多大、一共多少墨、头一行（那一竖 194 宽）和末一行（整个 916 宽）
    #[test]
    fn bitmaps_follow_windows() {
        let l = letter_l();
        let m = of(&l, 1139.0, &SAME);
        for (format, size, full) in [
            (GGO_BITMAP, 170056, 1),
            (GGO_GRAY2_BITMAP, 1342856, 4),
            (GGO_GRAY4_BITMAP, 1342856, 16),
            (GGO_GRAY8_BITMAP, 1342856, 64),
        ] {
            let b = drawn(&l, &m, format);
            assert_eq!((b.len(), shaped(l.clone()).needed(format, &m)), (size, Some(size as u32)));
            let ink = |b: &[u8]| -> u32 {
                b.iter().map(|&v| if format == GGO_BITMAP { v.count_ones() } else { u32::from(v) }).sum()
            };
            let pitch = size / 1466;
            assert_eq!(ink(&b), 409310 * full);
            assert_eq!((ink(&b[..pitch]), ink(&b[size - pitch..])), (194 * full, 916 * full));
        }
    }

    #[test]
    fn partly_covered_pixels_are_gray() {
        // 从 0.5 到 2.25，高 1：半个、整个、四分之一（框四舍五入是 0..2 宽，第三个点不在里头）
        let s = block(0.5, 0., 2.25, 1.);
        let m = Metrics { width: 4, height: 1, left: 0, top: 1, step: (0, 0) };
        assert_eq!(drawn(&s, &m, GGO_GRAY8_BITMAP), [32, 64, 16, 0]);
        assert_eq!(bitmap(&s, &m, GGO_GRAY8_BITMAP, Gaps::NONE, (1, 0)).unwrap(), [32, 64, 64, 16]);
        assert_eq!(drawn(&s, &m, GGO_BITMAP), [0xc0, 0, 0, 0]);
        // 斜边：直角三角形，边正好穿过 8 个小格的格心：顺时针的算亮（36），反过来绕的不算（28）
        for (points, half) in [([(0., 0.), (0., 4.), (4., 0.)], 36), ([(0., 0.), (4., 0.), (0., 4.)], 28)] {
            let [a, b, c] = points.map(|(x, y)| p(x, y));
            let s = [Step::Move(a), Step::Line(b), Step::Line(c)];
            let m = Metrics::of(&s, 4.0, &SAME, GGO_GRAY8_BITMAP);
            let b = bitmap(&s, &m, GGO_GRAY8_BITMAP, Gaps::NONE, (0, 0)).unwrap();
            assert_eq!(b, [half, 0, 0, 0, 64, half, 0, 0, 64, 64, half, 0, 64, 64, 64, half]);
        }
        // 出了框的不越界，中间挖空的是空的
        let mut s = block(-3., -3., 9., 9.);
        s.extend([Step::Move(p(1., 1.)), Step::Line(p(3., 1.)), Step::Line(p(3., 3.)), Step::Line(p(1., 3.))]);
        let m = Metrics { width: 4, height: 4, left: 0, top: 4, step: (0, 0) };
        let b = drawn(&s, &m, GGO_GRAY8_BITMAP);
        assert_eq!(b, [64, 64, 64, 64, 64, 0, 0, 64, 64, 0, 0, 64, 64, 64, 64, 64]);
        let far = Metrics { width: i32::MAX, height: i32::MAX, ..m };
        assert_eq!(bitmap(&s, &far, GGO_BITMAP, Gaps::NONE, (0, 0)), None);
        assert_eq!(shaped(s).needed(GGO_GRAY8_BITMAP, &far), None);
    }

    /// 比一个像素还细的笔画：框取它在的那一格，单色的点阵横竖都不断；灰度的数小格
    #[test]
    fn thin_strokes_stay() {
        // 句点：高不到半个像素，正好压在基线上
        let dot = block(1.2, 0.0, 1.6, 0.406);
        let m = of(&dot, 3.0, &SAME);
        assert_eq!((m.left, m.top, m.width, m.height), (1, 1, 1, 1));
        assert_eq!(drawn(&dot, &m, GGO_GRAY8_BITMAP), [9, 0, 0, 0]);
        assert_eq!(drawn(&dot, &m, GGO_BITMAP), [0x80, 0, 0, 0]);
        // 竖笔跨在两个像素上，两边都不到一半；中间一道细横也是
        let mut plus = block(1.594, 0.0, 2.391, 5.0);
        plus.extend(block(0.0, 2.6, 4.0, 3.3));
        let m = Metrics { width: 4, height: 5, left: 0, top: 5, step: (4, 0) };
        let rows: Vec<u8> = drawn(&plus, &m, GGO_BITMAP).iter().step_by(4).copied().collect();
        assert_eq!(rows, [0x40, 0x40, 0xf0, 0x40, 0x40]);
        // 一圈套一圈反着的是洞
        let mut ring = block(0.0, 0.0, 4.0, 4.0);
        ring.extend([
            Step::Move(p(1.0, 1.0)),
            Step::Line(p(3.0, 1.0)),
            Step::Line(p(3.0, 3.0)),
            Step::Line(p(1.0, 3.0)),
        ]);
        let m = Metrics { width: 4, height: 4, left: 0, top: 4, step: (4, 0) };
        let rows: Vec<u8> = drawn(&ring, &m, GGO_BITMAP).iter().step_by(4).copied().collect();
        assert_eq!(rows, [0xf0, 0x90, 0x90, 0xf0]);
        let slope =
            [Step::Move(p(-0.5, 0.0)), Step::Line(p(0.5, 1.0)), Step::Line(p(4.0, 1.0)), Step::Line(p(4.0, 0.0))];
        let m = Metrics { width: 4, height: 1, left: 0, top: 1, step: (4, 0) };
        assert_eq!(drawn(&slope, &m, GGO_GRAY8_BITMAP), [58, 64, 64, 64]);
    }

    /// 细笔画补哪一格（规格「SCANTYPE」）：0 补左边、下边的，4 补离正中近的，1、5 不补短茬，2、3、6、7 不补；
    /// 反着绕的，正好压着格心的边不算（真 Windows 的答案整套在 tests/hint.rs）
    #[test]
    fn gaps_follow_the_scan_type() {
        let m = Metrics { width: 4, height: 3, left: 0, top: 3, step: (0, 0) };
        let rows = |steps: &[Step], kind: i32| -> Vec<u8> {
            bitmap(steps, &m, GGO_BITMAP, Gaps::of(kind), (0, 0)).unwrap().iter().step_by(4).copied().collect()
        };
        // 1.7 到 2.4：夹在第 1、2 格的格心中间，正中 2.05。画面外头垫一块宽的：补的那一格不会被挪回笔画自己的框里
        let mut bar = block(1.7, -3.0, 2.4, 9.0);
        bar.extend(block(0.0, -9.0, 4.0, -8.0));
        assert_eq!([0, 1, 4, 5].map(|t| rows(&bar, t)[1]), [0x40, 0x40, 0x20, 0x20]);
        assert_eq!([2, 3, 6, 7].map(|t| rows(&bar, t)), [const { Vec::new() }; 4].map(|_: Vec<u8>| vec![0; 3]));
        // 一头搭在宽的一块上、只伸出去半格的短茬：1、5 不补
        let mut stub = block(0.0, 0.0, 4.0, 1.0);
        stub.extend(block(1.7, 1.0, 2.4, 1.6));
        assert_eq!([0, 1, 4, 5].map(|t| rows(&stub, t)[1]), [0x40, 0, 0x20, 0]);
        let edges = block(0.5, 0.5, 2.5, 1.5);
        let back: Vec<Step> = [(0.5, 0.5), (2.5, 0.5), (2.5, 1.5), (0.5, 1.5)]
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| if i == 0 { Step::Move(p(x, y)) } else { Step::Line(p(x, y)) })
            .collect();
        assert_eq!((rows(&edges, 2), rows(&back, 2)), (vec![0, 0xe0, 0xe0], vec![0, 0, 0]));
    }

    /// 假的粗体：点阵往右、往上叠，框跟着大；轮廓朝右、朝上的边挪出去（真 Windows 的整套在 tests/hint.rs）
    #[test]
    fn made_up_bold_smears_right_and_up() {
        let bold = Shape { bold: (2, 1), ..shaped(block(0.0, 0.0, 1.0, 1.0)) };
        let m = bold.metrics(GGO_BITMAP);
        assert_eq!((m.width, m.height, m.left, m.top), (3, 2, 0, 2));
        assert_eq!(bold.data(GGO_BITMAP, &m).unwrap(), [0xe0, 0, 0, 0, 0xe0, 0, 0, 0]);
        assert_eq!(bold.data(GGO_GRAY4_BITMAP, &m).unwrap(), [16, 16, 16, 0, 16, 16, 16, 0]);
        assert_eq!(thicken(&block(1.0, 1.0, 3.0, 4.0), (2, 1)), block(1.0, 1.0, 5.0, 5.0));
        // 9 个像素宽的，进位过了字节；框右边不带墨
        let wide = Shape { bold: (1, 0), ..shaped(block(7.0, 0.0, 8.0, 1.0)) };
        let m = Metrics { width: 9, height: 1, left: 0, top: 1, step: (0, 0) };
        assert_eq!(wide.data(GGO_BITMAP, &m).unwrap(), [0x01, 0x80, 0, 0]);
        let m = Metrics { width: 8, ..m };
        assert_eq!(wide.data(GGO_BITMAP, &m).unwrap(), [0x01, 0, 0, 0]);
    }

    /// 高出字体上下的那截不算进 GLYPHMETRICS，数据照样是整个的；要轮廓的、转了别的角度的不切
    #[test]
    fn boxes_stop_at_the_lines_of_the_font() {
        let tall = Shape { lines: (12.4, 3.6), ..shaped(block(0.0, -6.0, 4.0, 17.0)) };
        let m = tall.metrics(GGO_BITMAP);
        let cut = tall.shown(GGO_BITMAP, m);
        assert_eq!((m.top, m.height, cut.top, cut.height), (17, 23, 12, 16));
        assert_eq!(tall.shown(GGO_NATIVE, m), m);
        // 转 90 度的切左右，往外取整
        let turn = Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0 };
        let turned = Shape { steps: transform(&tall.steps, &turn), rest: turn, ..tall.clone() };
        let m = turned.shown(GGO_BITMAP, turned.metrics(GGO_BITMAP));
        assert_eq!((m.left, m.width), (-13, 17));
        let lean = Shape { rest: Matrix { c: 0.25, ..SAME }, ..tall };
        assert_eq!(lean.shown(GGO_BITMAP, m), m);
    }

    /// 缩放并进微调的字号，剩下的转、斜、翻调完再乘
    #[test]
    fn a_matrix_splits_into_a_size_and_the_rest() {
        let ((x, y), rest) = Matrix { a: 0.0, b: 2.0, c: -0.5, d: 0.0 }.split((16.0, 16.0));
        assert_eq!((x, y, rest), (32.0, 8.0, Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0 }));
        assert!(rest.is_square());
        let ((x, _), rest) = Matrix { a: 0.5, b: 0.0, c: 0.25, d: 1.0 }.split((16.0, 16.0));
        assert_eq!((x, rest.is_square()), (8.0, false));
    }

    /// 拆开交出去的：每个圈（起点、每段的种类和点）
    type Rings = Vec<(Fixed, Vec<(u16, Vec<Fixed>)>)>;

    fn read(b: &[u8]) -> Rings {
        let long = |at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let word = |at: usize| u16::from_le_bytes(b[at..at + 2].try_into().unwrap());
        let (mut out, mut at) = (Vec::new(), 0);
        while at < b.len() {
            let end = at + long(at) as usize;
            assert_eq!(long(at + 4), 24);
            let start = (long(at + 8), long(at + 12));
            let (mut curves, mut c) = (Vec::new(), at + 16);
            while c < end {
                let n = usize::from(word(c + 2));
                curves.push((word(c), (0..n).map(|i| (long(c + 4 + i * 8), long(c + 8 + i * 8))).collect()));
                c += 4 + n * 8;
            }
            assert_eq!(c, end);
            out.push((start, curves));
            at = end;
        }
        out
    }

    #[test]
    fn polygons_follow_windows() {
        let one = |v: f64| (v * 65536.0) as i32;
        let l = letter_l();
        let shape = read(&polygons(&l, false));
        assert_eq!(polygons(&l, false).len(), 60);
        assert_eq!((shape[0].0, shape[0].1.len(), shape[0].1[0].0, shape[0].1[0].1.len()), ((one(150.), 0), 1, 1, 5));
        // 回起点的那条直线不写
        assert_eq!(polygons(&block(0., 0., 1., 1.), false).len(), 16 + 4 + 3 * 8);
        // Arial 的 o 外面那圈的头几段（Window/outline_native_o、outline_bezier_o）：785 和下一个控制点中间的点省掉
        let q = |a: (f64, f64), b: (f64, f64)| Step::Quad(p(a.0, a.1), p(b.0, b.1));
        let bend = |a: (f64, f64), b: (f64, f64)| Step::Bend(p(a.0, a.1), p(b.0, b.1));
        let o = [
            Step::Move(p(68., 531.)),
            q((68., 826.), (232., 968.)),
            q((369., 1086.), (566., 1086.)),
            bend((785., 1086.), (924., 942.5)),
            q((1063., 799.), (1063., 546.)),
            q((343., -24.), (68., 531.)),
        ];
        let shape = read(&polygons(&o, false));
        assert_eq!(shape[0].1.iter().map(|c| (c.0, c.1.len())).collect::<Vec<_>>(), [(2, 2), (2, 2), (2, 3), (2, 2)]);
        let shape = read(&polygons(&o, true));
        assert_eq!(shape[0].1.iter().map(|c| (c.0, c.1.len())).collect::<Vec<_>>(), [(3, 3), (3, 3), (3, 6), (3, 3)]);
        assert_eq!(shape[0].1[0].1[0], (68 << 16, (727 << 16) + 0xaaab));
        assert_eq!(shape[0].1[1].1[0], ((323 << 16) + 0x5556, (1046 << 16) + 0xaaab));
        assert_eq!(shape[0].1[2].1[5], (one(1063.), one(546.)));
        assert_eq!(
            raised((566 << 16, -24 << 16), &[(343 << 16, -24 << 16), (0, 0)])[0],
            ((417 << 16) + 0x5556, (-24 << 16) + 1)
        );
        // 两圈、三次曲线
        let mut two = o.to_vec();
        two.extend([Step::Move(p(1., 1.)), Step::Cubic(p(2., 1.), p(2., 2.), p(1., 1.))]);
        let shape = read(&polygons(&two, false));
        assert_eq!((shape.len(), shape[1].1[0].0, shape[1].1[0].1.len()), (2, 3, 3));
        assert!(polygons(&[], false).is_empty());
        assert_eq!(shaped(l).needed(GGO_NATIVE, &Metrics::default()), Some(60));
    }
}
