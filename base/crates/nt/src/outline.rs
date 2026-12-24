// SPDX-License-Identifier: MIT
//! 一个字的轮廓：框有多大、交给程序的样子、涂成点阵（文档「GetGlyphOutlineW」「GLYPHMETRICS」「MAT2」「TTPOLYGONHEADER」
//! 「TTPOLYCURVE」）。规矩照真 Windows 的 `Window/outline_*`；没有微调，小字号的点和 Windows 差不到一个像素。
//! 坐标是像素，y 往上，基线是 0。

/// 文档「GetGlyphOutlineW」的几种格式
pub const GGO_METRICS: u32 = 0;
pub const GGO_BITMAP: u32 = 1;
pub const GGO_NATIVE: u32 = 2;
pub const GGO_BEZIER: u32 = 3;
pub const GGO_GRAY2_BITMAP: u32 = 4;
pub const GGO_GRAY4_BITMAP: u32 = 5;
pub const GGO_GRAY8_BITMAP: u32 = 6;
/// 和格式或在一起的：给的是字形号；不要微调（我们本来就没有）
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

    fn apply(&self, p: Point) -> Point {
        Point { x: self.a * p.x + self.c * p.y, y: self.b * p.x + self.d * p.y }
    }
}

/// 整个轮廓的每个点过一遍 `f`
fn map(steps: &[Step], f: impl Fn(Point) -> Point) -> Vec<Step> {
    let each = |s: &Step| match *s {
        Step::Move(p) => Step::Move(f(p)),
        Step::Line(p) => Step::Line(f(p)),
        Step::Quad(c, p) => Step::Quad(f(c), f(p)),
        Step::Cubic(c, d, p) => Step::Cubic(f(c), f(d), f(p)),
    };
    steps.iter().map(each).collect()
}

/// 字体单位的轮廓放大到像素：横着、竖着每单位多少像素，要不要假的斜；点落在 1/64 像素上（TrueType 的 26.6 定点）
pub fn scale(steps: &[Step], (x, y): (f64, f64), slant: bool) -> Vec<Step> {
    let lean = if slant { SLANT } else { 0.0 };
    let grid = |v: f64| (v * 64.0).round() / 64.0;
    map(steps, |p| Point { x: grid(p.x * x + p.y * y * lean), y: grid(p.y * y) })
}

/// 每个点照程序给的 `matrix` 变
pub fn transform(steps: &[Step], matrix: &Matrix) -> Vec<Step> {
    map(steps, |p| matrix.apply(p))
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
    /// `steps`（变换过的）的框：四边四舍五入，至少 1 × 1；什么也没画的字是 (0, 0) 起的 1 × 1。
    /// `advance` 是没变换时往右走多少
    pub fn of(steps: &[Step], advance: i32, matrix: &Matrix) -> Metrics {
        let round = |v: f64| (v + 0.5).floor().clamp(-1e9, 1e9) as i32;
        let along = matrix.apply(Point { x: f64::from(advance), y: 0.0 });
        let short = |v: f64| round(v).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        let step = (short(along.x), short(-along.y));
        let lines = flatten(steps);
        let Some(&(first, _)) = lines.first() else {
            return Metrics { width: 1, height: 1, step, ..Default::default() };
        };
        let (mut low, mut high) = (first, first);
        for p in lines.iter().flat_map(|l| [l.0, l.1]) {
            low = Point { x: low.x.min(p.x), y: low.y.min(p.y) };
            high = Point { x: high.x.max(p.x), y: high.y.max(p.y) };
        }
        // 两边舍到同一条格线的（比一个像素还细）：取笔画正中在的那一格，不然墨全在框外
        let sides = |low: f64, high: f64| match (round(low), round(high)) {
            (a, b) if b > a => (a, b - a),
            _ => (round((low + high) / 2.0 - 0.5), 1),
        };
        let (left, width) = sides(low.x, high.x);
        // 画面的 y 往下：上下两边照往下的坐标舍
        let (top, height) = sides(-high.y, -low.y);
        Metrics { width, height, left, top: -top, step }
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

/// 曲线拆成短直线，每个圈都首尾接上
fn flatten(steps: &[Step]) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    let (mut start, mut at) = (Point::default(), Point::default());
    let line = |out: &mut Vec<(Point, Point)>, from: Point, to: Point| {
        if from != to {
            out.push((from, to));
        }
    };
    // 离直线最远不到 1/16 像素
    let pieces = |bend: f64| ((bend * 2.0).sqrt().ceil()).clamp(1.0, 64.0) as u32;
    let far = |a: Point, b: Point, c: Point| (a.x - 2.0 * b.x + c.x).abs().max((a.y - 2.0 * b.y + c.y).abs());
    for step in steps {
        match *step {
            Step::Move(p) => {
                line(&mut out, at, start);
                (start, at) = (p, p);
            }
            Step::Line(p) => {
                line(&mut out, at, p);
                at = p;
            }
            Step::Quad(c, p) => {
                let from = at;
                let n = pieces(far(from, c, p));
                for i in 1..=n {
                    let t = f64::from(i) / f64::from(n);
                    let u = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64| u * u * a + 2.0 * u * t * b + t * t * c;
                    let to = if i == n { p } else { Point { x: mix(from.x, c.x, p.x), y: mix(from.y, c.y, p.y) } };
                    line(&mut out, at, to);
                    at = to;
                }
            }
            Step::Cubic(c, d, p) => {
                let from = at;
                let n = pieces(3.0 * far(from, c, d).max(far(c, d, p)));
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
    out
}

/// 点阵一行多少字节、一共多少字节；`format` 不是点阵、太大答 None
fn bitmap_size(metrics: &Metrics, format: u32) -> Option<(usize, usize)> {
    let width = usize::try_from(metrics.width).ok()?;
    let pitch = match format {
        GGO_BITMAP => width.div_ceil(32) * 4,
        GGO_GRAY2_BITMAP | GGO_GRAY4_BITMAP | GGO_GRAY8_BITMAP => width.next_multiple_of(4),
        _ => return None,
    };
    let all = pitch.checked_mul(usize::try_from(metrics.height).ok()?)?;
    // 涂的时候每个点要一个 f32
    (all <= LARGEST && width.checked_mul(metrics.height as usize)? <= LARGEST).then_some((pitch, all))
}

/// 每个点被盖住多少（0 到 1），从上往下、每行 `width` 个：一条边一条边累加它右边的面积。`bold` 是假的粗体：往右挪一个像素再盖一遍
fn cover(steps: &[Step], metrics: &Metrics, bold: bool) -> Vec<f32> {
    let (width, height) = (metrics.width as usize, metrics.height as usize);
    let stride = width + 2;
    let mut sums = vec![0f32; stride * height];
    for (from, to) in flatten(steps) {
        let place = |p: Point| Point { x: p.x - f64::from(metrics.left), y: f64::from(metrics.top) - p.y };
        let (a, b) = (place(from), place(to));
        if a.y == b.y {
            continue;
        }
        let (sign, a, b) = if a.y < b.y { (1.0, a, b) } else { (-1.0, b, a) };
        let slope = (b.x - a.x) / (b.y - a.y);
        let first = a.y.max(0.0).floor() as usize;
        let last = (b.y.min(height as f64).ceil().max(0.0) as usize).min(height);
        for y in first..last {
            let (top, bottom) = (a.y.max(y as f64), b.y.min((y + 1) as f64));
            if bottom <= top {
                continue;
            }
            let row = &mut sums[y * stride..(y + 1) * stride];
            let (x0, x1) = (a.x + (top - a.y) * slope, a.x + (bottom - a.y) * slope);
            edge(row, sign * (bottom - top), x0.min(x1), x0.max(x1));
        }
    }
    let mut out = vec![0f32; width * height];
    for y in 0..height {
        let mut sum = 0f32;
        for x in 0..width {
            sum += sums[y * stride + x];
            out[y * width + x] = sum.abs().min(1.0);
        }
        if bold {
            for x in (1..width).rev() {
                out[y * width + x] = out[y * width + x].max(out[y * width + x - 1]);
            }
        }
    }
    out
}

/// 一行里一条边，占这一行高的 `tall`（往下是正的），从 `x0` 到 `x1`（`x0` 不大于 `x1`，出了框两边的照样给，不能先夹住：斜着穿过框边的
/// 面积就不对了）：它右边的点都多盖住 `tall`，它经过的点照
/// 右边那块的面积算
fn edge(row: &mut [f32], tall: f64, x0: f64, x1: f64) {
    let first = x0.floor() as usize;
    let run = x1 - x0;
    // 走到 `x` 为止，边左边的面积（每一列累加的差就是这一列该加的）
    let area = |x: f64| {
        if x <= x0 {
            0.0
        } else if x >= x1 || run <= 0.0 {
            x - (x0 + x1) / 2.0
        } else {
            (x - x0) * (x - x0) / (2.0 * run)
        }
    };
    let last = (x1.ceil() as usize).max(first + 1);
    let mut before = 0.0;
    for x in first..=last {
        let Some(slot) = row.get_mut(x) else { break };
        let covered = area((x + 1) as f64) - area(x as f64);
        *slot += (tall * (covered - before)) as f32;
        before = covered;
    }
}

/// 一条条扫描线上从哪到哪是墨：`lines` 的点是（沿着线的、第几条线的），第 n 条线在 n + 0.5。绕几圈不是 0 的算墨
fn spans(lines: &[(Point, Point)], count: usize) -> Vec<Vec<(f64, f64)>> {
    let mut crossings: Vec<Vec<(f64, i32)>> = vec![Vec::new(); count];
    for &(a, b) in lines {
        let (way, a, b) = if a.y < b.y { (1, a, b) } else { (-1, b, a) };
        // 上头那一端算、下头那一端不算：接着的两条边不重复
        let (first, last) = ((a.y - 0.5).ceil().max(0.0) as usize, ((b.y - 0.5).ceil().max(0.0) as usize).min(count));
        for (n, line) in crossings.iter_mut().enumerate().take(last).skip(first) {
            line.push((a.x + (n as f64 + 0.5 - a.y) * (b.x - a.x) / (b.y - a.y), way));
        }
    }
    let ink = |mut line: Vec<(f64, i32)>| {
        line.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut out, mut turns, mut from) = (Vec::new(), 0, 0.0);
        for (at, way) in line {
            if turns == 0 {
                from = at;
            }
            turns += way;
            if turns == 0 {
                out.push((from, at));
            }
        }
        out
    };
    crossings.into_iter().map(ink).collect()
}

/// 单色的点阵（每个点亮不亮）：正中在笔画里的亮；笔画细得一个正中也没盖到的，亮笔画正中在的那一格，横着竖着各看一遍，细笔画不断
/// （苹果和微软都公开的 TrueType 规格里的 dropout control）
fn mono(steps: &[Step], metrics: &Metrics, bold: bool) -> Vec<bool> {
    let (width, height) = (metrics.width as usize, metrics.height as usize);
    let mut out = vec![false; width * height];
    let place = |p: Point| Point { x: p.x - f64::from(metrics.left), y: f64::from(metrics.top) - p.y };
    let lines: Vec<_> = flatten(steps).into_iter().map(|(a, b)| (place(a), place(b))).collect();
    let middle = |from: f64, to: f64, most: usize| (((from + to) / 2.0).max(0.0) as usize).min(most - 1);
    // 正中落在 [from, to) 里的格
    let inside = |from: f64, to: f64, most: usize| {
        let at = |v: f64| ((v - 0.5).ceil().max(0.0) as usize).min(most);
        at(from)..at(to)
    };
    let empty = |from: f64, to: f64| (from - 0.5).ceil() >= (to - 0.5).ceil();
    for (y, line) in spans(&lines, height).into_iter().enumerate() {
        for (from, to) in line {
            if empty(from, to) {
                out[y * width + middle(from, to, width)] = true;
            }
            inside(from, to, width).for_each(|x| out[y * width + x] = true);
        }
    }
    let turned: Vec<_> = lines.iter().map(|&(a, b)| (Point { x: a.y, y: a.x }, Point { x: b.y, y: b.x })).collect();
    for (x, line) in spans(&turned, width).into_iter().enumerate() {
        for (from, to) in line.into_iter().filter(|&(from, to)| empty(from, to)) {
            out[middle(from, to, height) * width + x] = true;
        }
    }
    if bold {
        for row in out.chunks_exact_mut(width) {
            (1..width).rev().for_each(|x| row[x] |= row[x - 1]);
        }
    }
    out
}

/// 涂成点阵：GGO_BITMAP 一位一个点（高位在左），灰度一个字节一个点，满的是 4、16、64（Window/outline_bits）。行都从上往下、
/// 凑成 4 的倍数。太大、不是点阵的格式答 None
pub fn bitmap(steps: &[Step], metrics: &Metrics, format: u32, bold: bool) -> Option<Vec<u8>> {
    let (pitch, all) = bitmap_size(metrics, format)?;
    let mut out = vec![0u8; all];
    let width = metrics.width as usize;
    if format == GGO_BITMAP {
        for (row, dots) in out.chunks_exact_mut(pitch).zip(mono(steps, metrics, bold).chunks_exact(width)) {
            dots.iter().enumerate().filter(|(_, &on)| on).for_each(|(x, _)| row[x / 8] |= 0x80 >> (x % 8));
        }
        return Some(out);
    }
    let full = match format {
        GGO_GRAY2_BITMAP => 4.0,
        GGO_GRAY4_BITMAP => 16.0,
        _ => 64.0,
    };
    for (row, cover) in out.chunks_exact_mut(pitch).zip(cover(steps, metrics, bold).chunks_exact(width)) {
        for (x, &c) in cover.iter().enumerate() {
            row[x] = (c * full).round() as u8;
        }
    }
    Some(out)
}

/// 要多少字节才放得下，不真涂（程序先问一遍大小）：什么也没画的字是 0
pub fn bytes_needed(steps: &[Step], metrics: &Metrics, format: u32) -> Option<usize> {
    if steps.is_empty() {
        return matches!(format, GGO_BITMAP..=GGO_GRAY8_BITMAP).then_some(0);
    }
    match format {
        GGO_NATIVE | GGO_BEZIER => Some(polygons(steps, format == GGO_BEZIER).len()),
        _ => bitmap_size(metrics, format).map(|s| s.1),
    }
}

const TT_POLYGON_TYPE: u32 = 24;
const TT_PRIM_LINE: u16 = 1;
const TT_PRIM_QSPLINE: u16 = 2;
const TT_PRIM_CSPLINE: u16 = 3;

/// 16.16 定点的点
type Fixed = (i32, i32);

/// 轮廓交给程序的样子：每个圈一个 TTPOLYGONHEADER，后面跟着 TTPOLYCURVE。连着的直线放一段；连着的二次曲线，中间那个点正好在两个
/// 控制点正中的省掉、放一段；最后一条回起点的直线不写。`cubic` 是 GGO_BEZIER：二次的换成三次的（Window/outline_native_*、
/// outline_bezier_o）
pub fn polygons(steps: &[Step], cubic: bool) -> Vec<u8> {
    let fixed = |p: Point| -> Fixed { ((p.x * 65536.0).round() as i32, (p.y * 65536.0).round() as i32) };
    let mut out = Vec::new();
    let mut rest = steps;
    while let [Step::Move(start), after @ ..] = rest {
        let end = after.iter().position(|s| matches!(s, Step::Move(_))).unwrap_or(after.len());
        rest = &after[end..];
        let start = fixed(*start);
        let mut body = &after[..end];
        if let Some((Step::Line(p), before)) = body.split_last() {
            if fixed(*p) == start {
                body = before;
            }
        }
        let mut curves: Vec<(u16, Vec<Fixed>)> = Vec::new();
        let mut add = |kind: u16, points: &[Fixed]| match curves.last_mut() {
            // cpfx 是 WORD
            Some(last)
                if last.0 == kind
                    && last.1.len() + points.len() < usize::from(u16::MAX)
                    && (kind != TT_PRIM_QSPLINE || implied(&last.1, points[0])) =>
            {
                if kind == TT_PRIM_QSPLINE {
                    last.1.pop();
                }
                last.1.extend(points);
            }
            _ => curves.push((kind, points.to_vec())),
        };
        for step in body {
            match *step {
                Step::Move(_) => {}
                Step::Line(p) => add(TT_PRIM_LINE, &[fixed(p)]),
                Step::Quad(c, p) => add(TT_PRIM_QSPLINE, &[fixed(c), fixed(p)]),
                Step::Cubic(c, d, p) => add(TT_PRIM_CSPLINE, &[fixed(c), fixed(d), fixed(p)]),
            }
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

/// 一段二次曲线（控制点…、终点）后面接控制点 `next`：终点正好在正中，TrueType 里本来就没写它。字号不是整的时候点落在 1/64
/// 像素上，正中会差半格
fn implied(points: &[Fixed], next: Fixed) -> bool {
    let [.., control, end] = points else { return false };
    let mid = middle(*control, next);
    let near = |a: i32, b: i32| a.abs_diff(b) <= 512;
    near(mid.0, end.0) && near(mid.1, end.1)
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

    /// Arial 的 L（2048 像素），字宽 1139：Window/outline_metrics、outline_bits、outline_native_turn
    fn letter_l() -> Vec<Step> {
        let points = [(150., 0.), (150., 1466.), (344., 1466.), (344., 173.), (1066., 173.), (1066., 0.)];
        let line = |&(x, y): &(f64, f64)| Step::Line(p(x, y));
        std::iter::once(Step::Move(p(150., 0.))).chain(points[1..].iter().map(line)).collect()
    }

    #[test]
    fn boxes_follow_windows() {
        let l = letter_l();
        let m = Metrics::of(&l, 1139, &SAME);
        assert_eq!(m, Metrics { width: 916, height: 1466, left: 150, top: 1466, step: (1139, 0) });
        assert_eq!(m.answer(), 0x292a0);
        assert_eq!(m.to_bytes()[..4], 916u32.to_le_bytes());
        assert_eq!(m.to_bytes()[16..], [0x73, 4, 0, 0]);
        // 往右斜四分之一：右边 1109.25，四舍五入，不往外取整
        let lean = Matrix { c: 0.25, ..SAME };
        let m = Metrics::of(&transform(&l, &lean), 1139, &lean);
        assert_eq!((m.width, m.left, m.answer()), (959, 150, 0x2af40));
        // 转 90 度：g 的框（66..1002，-431..1086）
        let turn = Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0 };
        let g = block(66., -431., 1002., 1086.);
        let m = Metrics::of(&transform(&g, &turn), 1139, &turn);
        assert_eq!(m, Metrics { width: 1517, height: 936, left: -1086, top: 1002, step: (0, -1139) });
        let upside = Matrix { d: -1.0, ..SAME };
        let m = Metrics::of(&transform(&g, &upside), 1139, &upside);
        assert_eq!((m.top, m.height, m.step), (431, 1517, (1139, 0)));
        // 半个像素的下边往下取
        let half = Matrix { a: 0.5, d: 0.5, ..SAME };
        let m = Metrics::of(&transform(&g, &half), 1139, &half);
        assert_eq!((m.left, m.top, m.width, m.height, m.step), (33, 543, 468, 759, (570, 0)));
        // 空格
        let m = Metrics::of(&[], 569, &SAME);
        assert_eq!(m, Metrics { width: 1, height: 1, left: 0, top: 0, step: (569, 0) });
        assert_eq!(m.answer(), 0x14);
        assert_eq!([GGO_BITMAP, GGO_NATIVE, GGO_GRAY8_BITMAP].map(|f| bytes_needed(&[], &m, f)), [Some(0); 3]);
        assert_eq!(bytes_needed(&[], &m, 7), None);
        // 假的斜体：Webdings 的 g 是一整块
        let block = scale(&block(0., -410., 2048., 1638.), (1.0, 1.0), true);
        let m = Metrics::of(&block, 2048, &SAME);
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
        let m = Metrics::of(&l, 1139, &SAME);
        for (format, size, full) in [
            (GGO_BITMAP, 170056, 1),
            (GGO_GRAY2_BITMAP, 1342856, 4),
            (GGO_GRAY4_BITMAP, 1342856, 16),
            (GGO_GRAY8_BITMAP, 1342856, 64),
        ] {
            let b = bitmap(&l, &m, format, false).unwrap();
            assert_eq!((b.len(), bytes_needed(&l, &m, format)), (size, Some(size)));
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
        assert_eq!(bitmap(&s, &m, GGO_GRAY8_BITMAP, false).unwrap(), [32, 64, 16, 0]);
        assert_eq!(bitmap(&s, &m, GGO_GRAY8_BITMAP, true).unwrap(), [32, 64, 64, 16]);
        assert_eq!(bitmap(&s, &m, GGO_BITMAP, false).unwrap(), [0xc0, 0, 0, 0]);
        // 斜边：直角三角形盖住一半，圈的方向反过来一样
        for points in [[(0., 0.), (0., 4.), (4., 0.)], [(0., 0.), (4., 0.), (0., 4.)]] {
            let [a, b, c] = points.map(|(x, y)| p(x, y));
            let s = [Step::Move(a), Step::Line(b), Step::Line(c)];
            let m = Metrics::of(&s, 4, &SAME);
            let b = bitmap(&s, &m, GGO_GRAY8_BITMAP, false).unwrap();
            assert_eq!(b, [32, 0, 0, 0, 64, 32, 0, 0, 64, 64, 32, 0, 64, 64, 64, 32]);
        }
        // 出了框的不越界，中间挖空的是空的
        let mut s = block(-3., -3., 9., 9.);
        s.extend([Step::Move(p(1., 1.)), Step::Line(p(3., 1.)), Step::Line(p(3., 3.)), Step::Line(p(1., 3.))]);
        let m = Metrics { width: 4, height: 4, left: 0, top: 4, step: (0, 0) };
        let b = bitmap(&s, &m, GGO_GRAY8_BITMAP, false).unwrap();
        assert_eq!(b, [64, 64, 64, 64, 64, 0, 0, 64, 64, 0, 0, 64, 64, 64, 64, 64]);
        let far = Metrics { width: i32::MAX, height: i32::MAX, ..m };
        assert_eq!((bitmap(&s, &far, GGO_BITMAP, false), bytes_needed(&s, &far, GGO_GRAY8_BITMAP)), (None, None));
    }

    /// 拆开交出去的：每个圈（起点、每段的种类和点）
    type Shape = Vec<(Fixed, Vec<(u16, Vec<Fixed>)>)>;

    /// 比一个像素还细的笔画：框取它在的那一格，单色的点阵横竖都不断；斜着穿过框边的照真的面积算
    #[test]
    fn thin_strokes_stay() {
        // 句点：高不到半个像素，正好压在基线上
        let dot = block(1.2, 0.0, 1.6, 0.406);
        let m = Metrics::of(&dot, 3, &Matrix::SAME);
        assert_eq!((m.left, m.top, m.width, m.height), (1, 1, 1, 1));
        assert_eq!(bitmap(&dot, &m, GGO_GRAY8_BITMAP, false).unwrap(), [10, 0, 0, 0]);
        assert_eq!(bitmap(&dot, &m, GGO_BITMAP, false).unwrap(), [0x80, 0, 0, 0]);
        // 竖笔跨在两个像素上，两边都不到一半；中间一道细横也是
        let mut plus = block(1.594, 0.0, 2.391, 5.0);
        plus.extend(block(0.0, 2.6, 4.0, 3.3));
        let m = Metrics { width: 4, height: 5, left: 0, top: 5, step: (4, 0) };
        let rows: Vec<u8> = bitmap(&plus, &m, GGO_BITMAP, false).unwrap().iter().step_by(4).copied().collect();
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
        let rows: Vec<u8> = bitmap(&ring, &m, GGO_BITMAP, false).unwrap().iter().step_by(4).copied().collect();
        assert_eq!(rows, [0xf0, 0x90, 0x90, 0xf0]);
        let slope =
            [Step::Move(p(-0.5, 0.0)), Step::Line(p(0.5, 1.0)), Step::Line(p(4.0, 1.0)), Step::Line(p(4.0, 0.0))];
        let m = Metrics { width: 4, height: 1, left: 0, top: 1, step: (4, 0) };
        assert_eq!(bitmap(&slope, &m, GGO_GRAY8_BITMAP, false).unwrap(), [56, 64, 64, 64]);
    }

    fn read(b: &[u8]) -> Shape {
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
        let o = [
            Step::Move(p(68., 531.)),
            q((68., 826.), (232., 968.)),
            q((369., 1086.), (566., 1086.)),
            q((785., 1086.), (924., 942.5)),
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
        assert_eq!(bytes_needed(&l, &Metrics::default(), GGO_NATIVE), Some(60));
    }
}
