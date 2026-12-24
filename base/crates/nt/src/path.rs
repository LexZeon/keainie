// SPDX-License-Identifier: LGPL-2.1-or-later
//! 形状和路径：椭圆、圆角矩形、弧、弦、饼、贝塞尔，和 DC 里记下的路径（文档「Paths」「Filled Shapes」「Lines and Curves」）。
//! 纯算法，不碰程序内存和窗口；怎么画在 host 那一半。
//!
//! 坐标是设备坐标的 28.4 定点（1 个像素是 16，文档「FIX」），用 f64 装：控制点可能落在半格上。规矩都是照真 Windows 2025 的答案凑出来的
//! （`tools/nt-answers/w_blend.h` 的多边形、贝塞尔，`w_dcs.h` 的 `dc_path_*`，和一批只为凑规矩问的：1×1 到 60×60 的椭圆
//! 324 种，圆角矩形 21 种，弧、弦、饼 45 种，`FlattenPath` 的点 21 条）：
//!
//! - 压平一段贝塞尔（[`flatten`]）：一步一步走，步长是 2 的几次方分之一，按两头的二次导数估误差，超过半个像素就减半，
//!   下一步加倍也不超过就加倍；走到的点取整到 1/16 像素。21 条里 21 条一样。
//! - 椭圆（[`Path::ellipse`]）从最右边那点起逆时针四段，控制点离中点 (√2 - 1)·4/3 个半轴，横的往上取整、竖的往下取整。
//! - 描边的外框是矩形的右、下各少 1 个像素；只填不描的（空笔）左上往外 1/4 像素、右下是右、下减 1 又 3/4 像素；
//!   椭圆区域、圆角矩形区域也是只填的这种（324 / 324、20 / 21）。
//! - 圆角矩形的角比给的宽高各少半个像素，半个像素以内的是直角；最多和外框一样大。
//! - 弧（[`Path::arc`]）：两头的角度照整个矩形（右、下不减 1）算，四分之一整圈的照椭圆的控制点，零头的控制点用 4/3·tan(角/4)。
//!   顺时针的也算上，54 种对上 41 种，别的差一两个点。
//! - 填：整数点上取样，左边、上边算进去，右边、下边不算（[`crate::region::Region::outline`]）。
//! - 细线：[`crate::line::thin_fix`]。

/// 一个像素是多少
pub const PIXEL: f64 = 16.0;

/// 28.4 定点的一点（f64 装着，控制点可以是半格）
pub type Point = (f64, f64);

/// 文档「GetPath」的点的种类
pub const PT_CLOSEFIGURE: u8 = 1;
pub const PT_LINETO: u8 = 2;
pub const PT_BEZIERTO: u8 = 4;
pub const PT_MOVETO: u8 = 6;

/// 图形里的一段：到哪
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Line(Point),
    Curve(Point, Point, Point),
}

impl Segment {
    pub fn end(&self) -> Point {
        match *self {
            Segment::Line(p) | Segment::Curve(_, _, p) => p,
        }
    }
}

/// 一笔画下来的一个图形
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    pub start: Point,
    pub segments: Vec<Segment>,
    /// 最后一点连回起点（文档「CloseFigure」）
    pub closed: bool,
}

impl Figure {
    pub fn end(&self) -> Point {
        self.segments.last().map_or(self.start, Segment::end)
    }
}

/// 描边走的一段（见 [`Figure::edges`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub from: Point,
    pub to: Point,
    pub start: Point,
    pub end: Point,
}

/// 四个边在哪（28.4）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Bounds {
    /// 设备坐标的矩形（像素），反着给的摆正
    pub fn of(left: f64, top: f64, right: f64, bottom: f64) -> Bounds {
        Bounds { left: left.min(right), top: top.min(bottom), right: left.max(right), bottom: top.max(bottom) }
    }

    /// 描边时的外框：右、下少 1 个像素
    pub fn stroked(self) -> Bounds {
        Bounds { right: self.right - PIXEL, bottom: self.bottom - PIXEL, ..self }
    }

    /// 只填不描时的外框
    pub fn filled(self) -> Bounds {
        const OUT: f64 = 4.0;
        const IN: f64 = 28.0;
        Bounds { left: self.left - OUT, top: self.top - OUT, right: self.right - IN, bottom: self.bottom - IN }
    }

    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    fn center(&self) -> Point {
        ((self.left + self.right) / 2.0, (self.top + self.bottom) / 2.0)
    }

    fn radii(&self) -> Point {
        ((self.right - self.left) / 2.0, (self.bottom - self.top) / 2.0)
    }
}

/// 弧画成哪种（NtGdiArcInternal 的头一个参数）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arc {
    Arc,
    /// 从当前位置连一条直线到弧的起点（文档「ArcTo」）
    To,
    Chord,
    Pie,
}

/// 圆的四分之一用贝塞尔画时控制点离端点多远：(√2 - 1)·4/3 个半径
const QUARTER: f64 = 0.552_284_749_830_793_4;

/// 控制点的横、竖距离取整到 1/16 像素：横的往上、竖的往下
fn handles((rx, ry): Point) -> Point {
    ((QUARTER * rx - 1e-9).ceil(), (QUARTER * ry + 1e-9).floor())
}

fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// 28.4 定点变成像素，四舍五入
pub fn to_pixel(v: f64) -> i32 {
    round(v / PIXEL) as i32
}

/// 一条路：一个个图形
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    pub figures: Vec<Figure>,
    /// 最后一个图形还能接着画（当前位置没挪开、没合上）
    open: bool,
}

impl Path {
    pub fn is_empty(&self) -> bool {
        self.figures.is_empty()
    }

    /// 每一点（控制点也是）照 `f` 换过去：世界变换转过的形状，在逻辑坐标里算好再整条换到设备坐标
    pub fn mapped(&self, f: impl Fn(Point) -> Point) -> Path {
        let figures = self.figures.iter().map(|figure| Figure {
            start: f(figure.start),
            segments: figure
                .segments
                .iter()
                .map(|segment| match *segment {
                    Segment::Line(p) => Segment::Line(f(p)),
                    Segment::Curve(a, b, p) => Segment::Curve(f(a), f(b), f(p)),
                })
                .collect(),
            closed: figure.closed,
        });
        Path { figures: figures.collect(), open: self.open }
    }

    /// 挪了当前位置：下一段另起一个图形
    pub fn lift(&mut self) {
        self.open = false;
    }

    /// 接着画的图形；没有的从 `from`（当前位置）另起一个
    fn current(&mut self, from: Point) -> &mut Figure {
        if !self.open || self.figures.is_empty() {
            self.figures.push(Figure { start: from, segments: Vec::new(), closed: false });
            self.open = true;
        }
        let last = self.figures.len() - 1;
        &mut self.figures[last]
    }

    pub fn line(&mut self, from: Point, to: Point) {
        self.current(from).segments.push(Segment::Line(to));
    }

    pub fn curve(&mut self, from: Point, a: Point, b: Point, to: Point) {
        self.current(from).segments.push(Segment::Curve(a, b, to));
    }

    /// 合上最后一个图形（文档「CloseFigure」）：下一段另起一个
    pub fn close(&mut self) {
        if let Some(figure) = self.figures.last_mut().filter(|_| self.open) {
            figure.closed = true;
        }
        self.open = false;
    }

    /// 单独一个图形，不和前后接着
    fn add(&mut self, start: Point, segments: Vec<Segment>, closed: bool) {
        self.figures.push(Figure { start, segments, closed });
        self.open = false;
    }

    /// 折线、多边形
    pub fn lines(&mut self, points: &[Point], closed: bool) {
        let Some((&start, rest)) = points.split_first() else { return };
        self.add(start, rest.iter().map(|&p| Segment::Line(p)).collect(), closed);
    }

    /// 矩形：从右上角起逆时针（真 Windows 的 `dc_path_record`：40,2 30,2 30,9 40,9）
    pub fn rectangle(&mut self, b: Bounds) {
        self.lines(&[(b.right, b.top), (b.left, b.top), (b.left, b.bottom), (b.right, b.bottom)], true);
    }

    /// 椭圆：从最右边起逆时针四段
    pub fn ellipse(&mut self, b: Bounds) {
        let quarters = ellipse(b);
        self.add(quarters[0][0], quarters.iter().map(|q| Segment::Curve(q[1], q[2], q[3])).collect(), true);
    }

    /// 圆角矩形（`width`、`height` 是角上那个椭圆多大，28.4）：从右边的直线上头起逆时针。角小得没有的是直角矩形
    pub fn round_rectangle(&mut self, b: Bounds, width: f64, height: f64) {
        const LESS: f64 = 8.0;
        let (width, height) = (width.abs() - LESS, height.abs() - LESS);
        if width <= 0.0 || height <= 0.0 {
            self.rectangle(b);
            return;
        }
        let (rx, ry) = (width.min(b.right - b.left) / 2.0, height.min(b.bottom - b.top) / 2.0);
        let (hx, hy) = handles((rx, ry));
        let (l, t, r, d) = (b.left, b.top, b.right, b.bottom);
        let (x0, x1, y0, y1) = (l + rx, r - rx, t + ry, d - ry);
        let segments = vec![
            Segment::Curve((r, y0 - hy), (x1 + hx, t), (x1, t)),
            Segment::Line((x0, t)),
            Segment::Curve((x0 - hx, t), (l, y0 - hy), (l, y0)),
            Segment::Line((l, y1)),
            Segment::Curve((l, y1 + hy), (x0 - hx, d), (x0, d)),
            Segment::Line((x1, d)),
            Segment::Curve((x1 + hx, d), (r, y1 + hy), (r, y1)),
        ];
        self.add((r, y0), segments, true);
    }

    /// 弧、弦、饼（文档「Arc」「ArcTo」「Chord」「Pie」）：`b` 是画出来的椭圆的外框，`whole` 是算角度用的整个矩形，
    /// 从 `from` 那个方向逆时针画到 `to` 那个方向（`clockwise` 是顺时针，文档「SetArcDirection」）；两个方向一样是一整圈。
    /// `current` 是当前位置（ArcTo 从那里连过来）。答弧的终点
    pub fn arc(
        &mut self,
        kind: Arc,
        b: Bounds,
        whole: Bounds,
        (from, to): (Point, Point),
        clockwise: bool,
        current: Point,
    ) -> Point {
        let (center, radii) = (whole.center(), whole.radii());
        let angle = |p: Point| (-(p.1 - center.1) / radii.1).atan2((p.0 - center.0) / radii.0);
        let (from, to) = if clockwise { (to, from) } else { (from, to) };
        let mut segments = arc_segments(b, angle(from), angle(to));
        if clockwise {
            segments = segments.into_iter().rev().map(|[p, q, r, s]| [s, r, q, p]).collect();
        }
        let Some(start) = segments.first().map(|s| s[0]) else { return current };
        let end = segments.last().map_or(start, |s| s[3]);
        let curves = segments.iter().map(|s| Segment::Curve(s[1], s[2], s[3]));
        match kind {
            Arc::Arc => self.add(start, curves.collect(), false),
            Arc::Chord => self.add(start, curves.collect(), true),
            Arc::Pie => {
                let (x, y) = b.center();
                self.add(start, curves.chain([Segment::Line((x, y))]).collect(), true);
            }
            Arc::To => {
                let figure = self.current(current);
                figure.segments.push(Segment::Line(start));
                figure.segments.extend(curves);
            }
        }
        end
    }

    /// 以 `center` 为圆心的一段弧（文档「AngleArc」）：从 `start` 弧度起转 `sweep` 弧度（正的逆时针），从当前位置先连一条直线。
    /// 一段最多四分之一圈，转满几个四分之一圈的后面还有一段零长的（真 Windows 的 `anglepath`：270 度是 4 段）。答终点
    pub fn angle_arc(&mut self, center: Point, radius: f64, start: f64, sweep: f64, current: Point) -> Point {
        use std::f64::consts::FRAC_PI_2;
        /// 转多少圈以上当成这么多圈：再多也看不出差别，免得一次要几个 GB
        const MOST: f64 = 64.0;
        let sweep = if sweep.is_finite() { sweep.clamp(-MOST * FRAC_PI_2, MOST * FRAC_PI_2) } else { 0.0 };
        let start = if start.is_finite() { start } else { 0.0 };
        let at = |a: f64| (round(center.0 + radius * a.cos()), round(center.1 - radius * a.sin()));
        let first = at(start);
        let figure = self.current(current);
        figure.segments.push(Segment::Line(first));
        let whole = (sweep.abs() / FRAC_PI_2 + 1e-9).floor();
        let mut from = start;
        for i in 0..=whole as u32 {
            let to = if f64::from(i) < whole { from + FRAC_PI_2.copysign(sweep) } else { start + sweep };
            let f = 4.0 / 3.0 * ((to - from) / 4.0).tan() * radius;
            let (p, q) = (at(from), at(to));
            let a = (round(p.0 - f * from.sin()), round(p.1 - f * from.cos()));
            let b = (round(q.0 + f * to.sin()), round(q.1 + f * to.cos()));
            figure.segments.push(Segment::Curve(a, b, q));
            from = to;
        }
        figure.end()
    }

    /// GetPath 给程序的点（像素，四舍五入）和种类（文档「GetPath」）
    pub fn points(&self) -> Vec<(Point, u8)> {
        let mut out = Vec::new();
        for figure in &self.figures {
            out.push((figure.start, PT_MOVETO));
            for segment in &figure.segments {
                match *segment {
                    Segment::Line(p) => out.push((p, PT_LINETO)),
                    Segment::Curve(a, b, p) => out.extend([(a, PT_BEZIERTO), (b, PT_BEZIERTO), (p, PT_BEZIERTO)]),
                }
            }
            if let Some(last) = out.last_mut().filter(|_| figure.closed && !figure.segments.is_empty()) {
                last.1 |= PT_CLOSEFIGURE;
            }
        }
        out
    }

    /// 曲线都换成折线（文档「FlattenPath」）
    pub fn flat(&self) -> Path {
        let figures = self
            .figures
            .iter()
            .map(|figure| {
                let points = figure.flat();
                Figure {
                    start: figure.start,
                    segments: points[1..].iter().map(|&p| Segment::Line(p)).collect(),
                    closed: figure.closed,
                }
            })
            .collect();
        Path { figures, open: false }
    }

    /// 每个图形压平了的点（填的时候用，没合上的也当合上）
    pub fn polygons(&self) -> Vec<Vec<Point>> {
        self.figures.iter().map(Figure::flat).collect()
    }

    /// 描边要走的一条条折线：合上的末尾回到起点
    pub fn strokes(&self) -> Vec<Vec<Point>> {
        self.figures
            .iter()
            .map(|figure| {
                let mut points = figure.flat();
                if figure.closed {
                    points.push(figure.start);
                }
                points
            })
            .collect()
    }
}

impl Figure {
    /// 描边走的一段段：（从哪, 到哪, 起头往哪走, 末尾往哪走）。曲线压平以后头一段起、末尾照曲线的切线
    /// （真 Windows 加宽椭圆时就这样，`widen/answers.txt` 的 well），别的照这一段自己；长度是零的不要；合上的末尾回到起点
    pub fn edges(&self) -> Vec<Edge> {
        let way = |a: Point, b: Point| (b.0 - a.0, b.1 - a.1);
        let mut out: Vec<Edge> = Vec::new();
        let mut from = self.start;
        for segment in &self.segments {
            let first = out.len();
            match *segment {
                Segment::Line(to) => out.push(Edge { from, to, start: way(from, to), end: way(from, to) }),
                Segment::Curve(a, b, to) => {
                    let mut points = vec![from];
                    flatten([from, a, b, to], &mut points);
                    out.extend(points.windows(2).map(|p| {
                        let d = way(p[0], p[1]);
                        Edge { from: p[0], to: p[1], start: d, end: d }
                    }));
                    let tangent = |tries: [(Point, Point); 3]| {
                        tries.iter().map(|(p, q)| way(*p, *q)).find(|d| *d != (0.0, 0.0)).unwrap_or_default()
                    };
                    let (start, end) =
                        (tangent([(from, a), (from, b), (from, to)]), tangent([(b, to), (a, to), (from, to)]));
                    let last = out.len();
                    if let [only] = &mut out[first..last] {
                        (only.start, only.end) = (start, end);
                    } else if let [head, .., tail] = &mut out[first..last] {
                        (head.start, head.end, tail.start, tail.end) = (start, start, end, end);
                    }
                }
            }
            from = segment.end();
        }
        if self.closed {
            let d = way(from, self.start);
            out.push(Edge { from, to: self.start, start: d, end: d });
        }
        out.retain(|e| e.from != e.to);
        out
    }

    /// 压平了的点，从起点起；合上的不重复起点
    pub fn flat(&self) -> Vec<Point> {
        let mut out = vec![self.start];
        for segment in &self.segments {
            match *segment {
                Segment::Line(p) => out.push(p),
                Segment::Curve(a, b, p) => {
                    let from = out[out.len() - 1];
                    flatten([from, a, b, p], &mut out);
                }
            }
        }
        if self.closed && out.len() > 2 && out[out.len() - 1] == out[0] {
            out.pop();
        }
        out
    }
}

/// 椭圆的四段：右到上、上到左、左到下、下到右
fn ellipse(b: Bounds) -> [[Point; 4]; 4] {
    let ((cx, cy), (l, t, r, d)) = (b.center(), (b.left, b.top, b.right, b.bottom));
    let (hx, hy) = handles(b.radii());
    [
        [(r, cy), (r, cy - hy), (cx + hx, t), (cx, t)],
        [(cx, t), (cx - hx, t), (l, cy - hy), (l, cy)],
        [(l, cy), (l, cy + hy), (cx - hx, d), (cx, d)],
        [(cx, d), (cx + hx, d), (r, cy + hy), (r, cy)],
    ]
}

/// 从角度 `from` 逆时针到 `to` 的几段：在四分之一圈的地方切开
fn arc_segments(b: Bounds, from: f64, to: f64) -> Vec<[Point; 4]> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    const E: f64 = 1e-9;
    let ((cx, cy), (rx, ry)) = (b.center(), b.radii());
    let to = if to <= from + 1e-12 { to + TAU } else { to };
    let mut cuts = vec![from];
    let mut k = (from / FRAC_PI_2 + E).floor() + 1.0;
    while k * FRAC_PI_2 < to - E {
        cuts.push(k * FRAC_PI_2);
        k += 1.0;
    }
    cuts.push(to);
    let quarters = ellipse(b);
    cuts.windows(2)
        .map(|pair| {
            let (u, v) = (pair[0], pair[1]);
            let turn = (u / FRAC_PI_2).round();
            if (v - u - FRAC_PI_2).abs() < E && (u / FRAC_PI_2 - turn).abs() < E {
                return quarters[turn.rem_euclid(4.0) as usize % 4];
            }
            let at = |a: f64| (cx + rx * a.cos(), cy - ry * a.sin());
            let f = 4.0 / 3.0 * ((v - u) / 4.0).tan();
            let (p, q) = (at(u), at(v));
            let a = (p.0 - f * rx * u.sin(), p.1 - f * ry * u.cos());
            let c = (q.0 + f * rx * v.sin(), q.1 + f * ry * v.cos());
            [p, a, c, q].map(|(x, y)| (round(x), round(y)))
        })
        .collect()
}

/// 压平一段贝塞尔（起点已经在 `out` 里了）：见模块说明
pub fn flatten(p: [Point; 4], out: &mut Vec<Point>) {
    /// 离真的曲线最多多少个像素
    const LIMIT: f64 = 0.5;
    const LEAST: f64 = 1.0 / 1024.0;
    let at = |t: f64, c: [f64; 4]| {
        let s = 1.0 - t;
        s * s * s * c[0] + 3.0 * s * s * t * c[1] + 3.0 * s * t * t * c[2] + t * t * t * c[3]
    };
    let bend = |t: f64, c: [f64; 4]| 6.0 * ((1.0 - t) * (c[0] - 2.0 * c[1] + c[2]) + t * (c[1] - 2.0 * c[2] + c[3]));
    let (x, y) = (p.map(|p| p.0), p.map(|p| p.1));
    let error = |t: f64, h: f64| {
        let most = [bend(t, x), bend(t + h, x), bend(t, y), bend(t + h, y)].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        most * h * h / 8.0 / PIXEL
    };
    if [x, y].iter().flatten().any(|v| !v.is_finite()) {
        return;
    }
    let (mut t, mut h) = (0.0f64, 1.0f64);
    while error(t, h) > LIMIT && h > LEAST {
        h /= 2.0;
    }
    loop {
        t += h;
        out.push((round(at(t, x)), round(at(t, y))));
        if t >= 1.0 {
            return;
        }
        while error(t, h) > LIMIT && h > LEAST {
            h /= 2.0;
        }
        let double = 2.0 * h;
        if t % double == 0.0 && t + double <= 1.0 && error(t, double) <= LIMIT {
            h = double;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::{thin_fixed, Pen, Plot};
    use crate::metrics::Rect;
    use crate::region::Region;

    /// 真 Windows 2025 的答案（文件头上写着怎么读）
    const ANSWERS: &str = include_str!("path/answers.txt");

    fn hex(row: &str) -> Vec<u64> {
        let mut rows: Vec<u64> = row.split(',').map(|v| u64::from_str_radix(v, 16).unwrap()).collect();
        while rows.last() == Some(&0) {
            rows.pop();
        }
        rows
    }

    fn picture(points: impl Iterator<Item = (i32, i32, i32)>) -> Vec<u64> {
        let mut rows = vec![0u64; 64];
        for (y, left, right) in points {
            for x in left..right {
                rows[y as usize] |= 1 << x;
            }
        }
        while rows.last() == Some(&0) {
            rows.pop();
        }
        rows
    }

    fn filled(path: &Path) -> Vec<u64> {
        let region = Region::outline(&path.polygons(), false, (0, 64));
        picture(region.rects().iter().flat_map(|r| (r.top..r.bottom).map(|y| (y, r.left, r.right))))
    }

    fn drawn(path: &Path) -> Vec<u64> {
        let mut plot = Plot::new(Rect { left: 0, top: 0, right: 64, bottom: 64 }, (0, 0), 0xf0);
        for line in path.strokes() {
            thin_fixed(&mut plot, &line, &Pen::new(0, 1, 0), None, &mut 0);
        }
        picture(plot.spans().iter().map(|s| (s.y, s.left, s.right)))
    }

    fn at(v: i32) -> f64 {
        f64::from(v) * PIXEL
    }

    fn whole(b: [i32; 4]) -> Bounds {
        Bounds::of(at(b[0]), at(b[1]), at(b[2]), at(b[3]))
    }

    /// 答案里 `tag` 开头的：几个数和剩下的
    fn answers(tag: &str, numbers: usize) -> Vec<(Vec<i32>, &'static str)> {
        ANSWERS
            .lines()
            .filter_map(|l| l.strip_prefix(tag)?.strip_prefix(' '))
            .map(|l| {
                let mut parts = l.splitn(numbers + 1, ' ');
                let n = parts.by_ref().take(numbers).map(|v| v.trim_end_matches("=1").parse().unwrap()).collect();
                (n, parts.next().unwrap())
            })
            .collect()
    }

    #[test]
    fn ellipses_are_the_ones_windows_draws() {
        let mut wrong = Vec::new();
        let mut all = 0;
        for tag in ["eo", "ef", "er"] {
            for (n, rows) in answers(tag, 2) {
                let b = whole([1, 1, 1 + n[0], 1 + n[1]]);
                let mut path = Path::default();
                let ours = if tag == "eo" {
                    if b.stroked().is_empty() {
                        continue;
                    }
                    path.ellipse(b.stroked());
                    drawn(&path)
                } else {
                    path.ellipse(b.filled());
                    filled(&path)
                };
                all += 1;
                if ours != hex(rows) {
                    wrong.push(format!("{tag} {} {}", n[0], n[1]));
                }
            }
        }
        assert!(all > 200, "{all}");
        // 只有四个点的那一个，真的少画右下那点
        assert_eq!(wrong, ["eo 2 2"]);
    }

    #[test]
    fn round_rectangles_are_the_ones_windows_draws() {
        let mut wrong = Vec::new();
        for tag in ["ro", "rf", "rr"] {
            for (n, rows) in answers(tag, 4) {
                let b = whole([1, 1, 1 + n[0], 1 + n[1]]);
                let mut path = Path::default();
                path.round_rectangle(if tag == "ro" { b.stroked() } else { b.filled() }, at(n[2]), at(n[3]));
                if (if tag == "ro" { drawn(&path) } else { filled(&path) }) != hex(rows) {
                    wrong.push(format!("{tag} {n:?}"));
                }
            }
        }
        // 第 3 行差一个点的那一种
        assert_eq!(wrong, ["rf [40, 30, 16, 16]", "rr [40, 30, 16, 16]"]);
    }

    /// 弧的题：外框、两个方向
    const ARCS: [[i32; 8]; 9] = [
        [1, 1, 30, 30, 40, 10, 10, 40],
        [1, 1, 30, 30, 10, 40, 40, 10],
        [1, 1, 30, 30, 0, 15, 30, 15],
        [1, 1, 30, 30, 15, 0, 15, 30],
        [1, 1, 31, 21, 31, 0, 0, 0],
        [2, 3, 22, 33, 22, 3, 22, 3],
        [1, 1, 41, 31, 50, 16, 21, -5],
        [1, 1, 41, 31, 21, -5, 50, 16],
        [5, 5, 25, 25, 0, 0, 30, 30],
    ];

    #[test]
    fn arcs_are_the_ones_windows_draws_give_or_take_a_dot() {
        let (mut same, mut all) = (0, 0);
        let kinds = [
            ("arc0o", Arc::Arc, false),
            ("arc1o", Arc::Chord, false),
            ("arc1f", Arc::Chord, false),
            ("arc2o", Arc::Pie, false),
            ("arc2f", Arc::Pie, false),
            ("arccw", Arc::Arc, true),
        ];
        for (tag, kind, clockwise) in kinds {
            for (n, rows) in answers(tag, 1) {
                let a = ARCS[n[0] as usize];
                let b = whole([a[0], a[1], a[2], a[3]]);
                let fill = tag.ends_with('f');
                let mut path = Path::default();
                let ends = ((at(a[4]), at(a[5])), (at(a[6]), at(a[7])));
                path.arc(kind, if fill { b.filled() } else { b.stroked() }, b, ends, clockwise, (0.0, 0.0));
                let (ours, theirs) = (if fill { filled(&path) } else { drawn(&path) }, hex(rows));
                let rows = ours.len().max(theirs.len());
                let row = |v: &[u64], y: usize| v.get(y).copied().unwrap_or(0);
                let off: u32 = (0..rows).map(|y| (row(&ours, y) ^ row(&theirs, y)).count_ones()).sum();
                assert!(off <= 4, "{tag} {} 差 {off} 点", n[0]);
                all += 1;
                same += usize::from(off == 0);
            }
        }
        assert_eq!((same, all), (41, 54));
    }

    #[test]
    fn curves_flatten_into_the_points_windows_gives() {
        const CURVES: [[(i32, i32); 4]; 6] = [
            [(1, 1), (30, 1), (1, 30), (30, 30)],
            [(5, 40), (15, -20), (25, 60), (38, 5)],
            [(1, 20), (10, 1), (30, 1), (40, 20)],
            [(1, 1), (2, 2), (3, 3), (4, 4)],
            [(0, 0), (40, 0), (40, 40), (0, 40)],
            [(10, 10), (12, 20), (9, 14), (20, 11)],
        ];
        let curve = |i: usize| {
            let [p, a, b, q] = CURVES[i].map(|(x, y)| (at(x), at(y)));
            let mut path = Path::default();
            path.curve(p, a, b, q);
            path
        };
        for (n, rest) in answers("bzflat", 1) {
            let theirs: Vec<String> = rest.split(' ').skip(1).map(String::from).collect();
            let ours: Vec<String> = curve(n[0] as usize)
                .flat()
                .points()
                .iter()
                .map(|&((x, y), kind)| format!("{},{}/{kind}", to_pixel(x), to_pixel(y)))
                .collect();
            assert_eq!(ours, theirs, "bzflat {}", n[0]);
        }
        for (n, rows) in answers("bz", 1) {
            assert_eq!(drawn(&curve(n[0] as usize)), hex(rows), "bz {}", n[0]);
        }
        // 椭圆放大 16 倍问的：一个单位正好 1/16 像素
        const SIZES: [(i32, i32); 6] = [(9, 9), (10, 8), (20, 12), (30, 30), (100, 60), (160, 160)];
        for (n, rest) in answers("elflat1", 1) {
            let (w, h) = SIZES[n[0] as usize];
            let mut path = Path::default();
            path.ellipse(whole([0, 0, w, h]));
            let ours: Vec<String> = path.flat().points().iter().map(|&((x, y), _)| format!("{x},{y}")).collect();
            let theirs: Vec<&str> = rest.split(' ').skip(1).collect();
            assert_eq!(ours[..], theirs[..ours.len()], "elflat1 {}", n[0]);
        }
    }
}
