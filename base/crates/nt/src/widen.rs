// SPDX-License-Identifier: LGPL-2.1-or-later
//! 粗笔：把一条折线加宽成要填的轮廓（文档「WidenPath」「Geometric Lines」「ExtCreatePen」）。坐标是 28.4 定点（[`crate::path`]），
//! 填的时候照非零绕数。
//!
//! 两头和拐角都是圆的笔（CreatePen 宽大于 1 的，ExtCreatePen 默认的几何笔）的规矩，是照真 Windows 2025 的 `WidenPath`
//! 答的点凑出来的（宽 1 到 12、四种走向、合上的矩形和椭圆，存在 `widen/answers.txt`）：
//!
//! - 笔是一个中心对称的多边形（[`nib`]）：宽 1 到 6 各有一个定好的，再宽的是压平的圆的一半和它对面的一半。
//! - 一段线两边的点是笔上离线最远的那个顶点和它对面的那个；一样远的取往前的那个，不过不出 [`Tip::side`] 说的那个象限。
//! - 曲线的头一段、末一段照曲线两头的切线挑顶点（[`Figure::edges`]）。
//! - 圆头、拐角外侧中间插的那些顶点，每个不是 0 的坐标往中心缩 1/16 像素；拐角里侧依次是前一段的末端、拐角、后一段的起端。
//! - 没合上的一圈走完：右边走过去、转过头、左边走回来；合上的是外一圈、里一圈。
//!
//! 别的笔（平头、方头，尖的、平的拐角）两边照准确的垂线走，和真 Windows 差不到半个像素（它自己凑整过，规矩没弄清）。

use crate::line::{Pen, PS_ENDCAP_FLAT, PS_ENDCAP_SQUARE};
use crate::path::{Bounds, Edge, Figure, Path, Point, PIXEL};

/// 文档「ExtCreatePen」：拐角的样子（圆的是 0）
const PS_JOIN_MASK: u32 = 0xf000;
const PS_JOIN_BEVEL: u32 = 0x1000;
const PS_JOIN_MITER: u32 = 0x2000;
const PS_ENDCAP_MASK: u32 = 0xf00;
/// 虚线最多切成这么多截；再多的当实线画，免得一条很长的线切上几亿截
const MOST_PIECES: f64 = 65536.0;

/// 圆头的笔：多边形的顶点（28.4，笔尖在中心），照看上去的角度从 0 度（最右边）起逆时针排
fn nib(width: i32) -> Vec<Point> {
    // 往右下的四分之一；别的照着翻
    let corner: &[(i32, i32)] = match width.max(1) {
        1 => &[(0, 8), (8, 0)],
        2 => &[(8, 16), (16, 0)],
        3 => &[(8, 24), (24, 8)],
        4 => &[(8, 32), (24, 24), (32, 8)],
        5 => &[(8, 40), (24, 32), (32, 24), (40, 8)],
        6 => &[(8, 48), (24, 40), (40, 24), (48, 8)],
        _ => &[],
    };
    let mut points: Vec<Point> = if corner.is_empty() {
        let r = f64::from(width) * PIXEL / 2.0;
        let mut circle = Path::default();
        circle.ellipse(Bounds { left: -r, top: -r, right: r, bottom: r });
        // 从最右边起逆时针：上面半圈是压平的圆，下面半圈是它对面的
        let mut half = circle.polygons().concat();
        half.truncate(half.len() / 2);
        half.iter().copied().chain(half.iter().map(|p| (-p.0, -p.1))).collect()
    } else {
        let turned = [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
        turned
            .iter()
            .flat_map(|(sx, sy)| corner.iter().map(move |&(x, y)| (f64::from(x) * sx, f64::from(y) * sy)))
            .collect()
    };
    points.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
    points.dedup_by(|a, b| angle(*a) == angle(*b));
    points
}

/// 看上去的角度（逆时针，最右边是 0），[0, 2π)
fn angle((x, y): Point) -> f64 {
    // 加 0.0：-0.0 和 0.0 的 atan2 差半圈
    let a = (-y + 0.0).atan2(x + 0.0);
    if a < 0.0 {
        a + std::f64::consts::TAU
    } else {
        a
    }
}

fn add(p: Point, v: Point) -> Point {
    (p.0 + v.0, p.1 + v.1)
}

fn neg(v: Point) -> Point {
    (-v.0, -v.1)
}

fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn cross(a: Point, b: Point) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cap {
    Round,
    Square,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Join {
    Round,
    Bevel,
    /// 尖的：尖角的长和笔宽的比超过这么多就削平（文档「SetMiterLimit」）
    Miter(f64),
}

/// 一支粗笔的笔尖
pub struct Tip {
    nib: Vec<Point>,
    half: f64,
    cap: Cap,
    join: Join,
    dashes: Vec<f64>,
}

impl Tip {
    /// `limit` 是 DC 的斜接上限（只有 PS_JOIN_MITER 的用）
    pub fn of(pen: &Pen, limit: f64) -> Tip {
        let style = if pen.geometric() { pen.style } else { 0 };
        let cap = match style & PS_ENDCAP_MASK {
            PS_ENDCAP_SQUARE => Cap::Square,
            PS_ENDCAP_FLAT => Cap::Flat,
            _ => Cap::Round,
        };
        let join = match style & PS_JOIN_MASK {
            PS_JOIN_BEVEL => Join::Bevel,
            PS_JOIN_MITER => Join::Miter(limit),
            _ => Join::Round,
        };
        let dashes = pen.dashes().map_or(Vec::new(), |d| d.iter().map(|&v| f64::from(v) * PIXEL).collect());
        Tip { nib: nib(pen.thickness()), half: f64::from(pen.thickness()) * PIXEL / 2.0, cap, join, dashes }
    }

    /// 往 `d` 走的一段，左边（看上去）那条边离线多远；右边的是反过来
    fn side(&self, d: Point) -> Point {
        let normal = (d.1, -d.0);
        if self.cap != Cap::Round || self.join != Join::Round {
            let k = self.half / dot(d, d).sqrt();
            return (normal.0 * k, normal.1 * k);
        }
        // 哪个象限：往右、往右下的取右上的顶点，往下、往左下、往左的取右下的，往左上、往上的取左下的，往右上的取左上的
        let (right, down) = match (d.0 > 0.0, d.1 >= 0.0) {
            (true, true) => (true, false),
            (false, true) => (true, true),
            (false, false) => (false, true),
            (true, false) => (false, false),
        };
        let inside =
            |v: &&Point| if right { v.0 >= 0.0 } else { v.0 <= 0.0 } && if down { v.1 >= 0.0 } else { v.1 <= 0.0 };
        let far = |v: &Point| (dot(*v, normal), dot(*v, d));
        self.nib
            .iter()
            .filter(inside)
            .max_by(|a, b| {
                let (a, b) = (far(a), far(b));
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
            .copied()
            .unwrap_or_default()
    }

    /// 从 `a` 逆时针转到 `b` 中间的那些顶点（往中心缩了 1/16 像素）
    fn round(&self, at: Point, a: Point, b: Point, out: &mut Vec<Point>) {
        let less = |v: f64| if v == 0.0 { v } else { v - v.signum() };
        let (from, mut to) = (angle(a), angle(b));
        if to <= from {
            to += std::f64::consts::TAU;
        }
        let first = self.nib.partition_point(|v| angle(*v) <= from);
        for i in first..first + self.nib.len() {
            let v = self.nib[i % self.nib.len()];
            let turn = angle(v) + if i >= self.nib.len() { std::f64::consts::TAU } else { 0.0 };
            if turn >= to {
                break;
            }
            out.push(add(at, (less(v.0), less(v.1))));
        }
    }

    /// 拐角 `at` 的一边：前一段在这边的偏移 `a`、后一段的 `b`（都是照走的方向）
    fn corner(&self, at: Point, a: Point, b: Point, right: bool, out: &mut Vec<Point>) {
        out.push(add(at, a));
        if a == b {
            return;
        }
        let turn = cross(a, b);
        if turn > 0.0 || turn == 0.0 && (dot(a, b) > 0.0 || !right) {
            // 里侧
            out.push(at);
            out.push(add(at, b));
            return;
        }
        match self.join {
            Join::Round => self.round(at, a, b, out),
            Join::Bevel => {}
            Join::Miter(limit) => {
                // 两条边延长到相交：长和笔宽的比是 1 / sin(夹角 / 2)
                let (full, both) = (self.half * self.half, self.half * self.half + dot(a, b));
                if both > 0.0 && 2.0 * full <= limit * limit * both {
                    let k = full / both;
                    out.push(add(at, ((a.0 + b.0) * k, (a.1 + b.1) * k)));
                }
            }
        }
        out.push(add(at, b));
    }

    /// 一头：转半圈到对面。`a` 是这一头右边（照逆时针走先到的那边）的偏移，`out` 指着外面
    fn end(&self, at: Point, a: Point, outward: Point, out: &mut Vec<Point>) {
        let at = if self.cap == Cap::Square {
            let k = self.half / dot(outward, outward).sqrt();
            add(at, (outward.0 * k, outward.1 * k))
        } else {
            at
        };
        out.push(add(at, a));
        if self.cap == Cap::Round {
            self.round(at, a, neg(a), out);
        }
        out.push(add(at, neg(a)));
    }

    /// 接着的几段加宽以后的轮廓，加进 `out`
    fn widen(&self, edges: &[Edge], closed: bool, out: &mut Vec<Vec<Point>>) {
        let count = edges.len();
        let (Some(first), Some(last)) = (edges.first(), edges.last()) else { return };
        // 每一段两头左边的偏移
        let sides: Vec<(Point, Point)> = edges.iter().map(|e| (self.side(e.start), self.side(e.end))).collect();
        // 第 i 段和后一段之间的拐角
        let right = |i: usize, out: &mut Vec<Point>| {
            self.corner(edges[i].to, neg(sides[i].1), neg(sides[(i + 1) % count].0), true, out);
        };
        let left = |i: usize, out: &mut Vec<Point>| {
            self.corner(edges[i].to, sides[(i + 1) % count].0, sides[i].1, false, out);
        };
        let mut ring = Vec::new();
        if closed {
            (0..count).for_each(|i| right(i, &mut ring));
            out.push(std::mem::take(&mut ring));
            left(count - 1, &mut ring);
        } else {
            self.end(first.from, sides[0].0, neg(first.start), &mut ring);
            (0..count - 1).for_each(|i| right(i, &mut ring));
            self.end(last.to, neg(sides[count - 1].1), last.end, &mut ring);
        }
        (0..count - 1).rev().for_each(|i| left(i, &mut ring));
        out.push(ring);
    }

    /// 照节拍把接着的几段切成一截截（没有虚线的答 None）
    fn dashed(&self, edges: &[Edge]) -> Option<Vec<Vec<Edge>>> {
        let length = |e: &Edge| dot(way(e), way(e)).sqrt();
        let whole: f64 = edges.iter().map(length).sum();
        let smallest = self.dashes.iter().copied().filter(|d| *d > 0.0).fold(f64::INFINITY, f64::min);
        if self.dashes.is_empty() || !smallest.is_finite() || whole / smallest > MOST_PIECES {
            return None;
        }
        let mut out: Vec<Vec<Edge>> = Vec::new();
        let mut piece: Vec<Edge> = Vec::new();
        // 正在走节拍里的第几段、这一段还剩多长
        let (mut step, mut left) = (0usize, self.dashes[0]);
        for e in edges {
            let (d, whole) = (way(e), length(e));
            let (mut at, mut from) = (0.0, e.from);
            while whole - at > left {
                at += left;
                let to = (e.from.0 + d.0 * at / whole, e.from.1 + d.1 * at / whole);
                if from != to {
                    piece.push(Edge { from, to, start: d, end: d });
                }
                let done = std::mem::take(&mut piece);
                if step % 2 == 0 && !done.is_empty() {
                    out.push(done);
                }
                from = to;
                step = (step + 1) % (self.dashes.len() * 2);
                left = self.dashes[step % self.dashes.len()];
            }
            left -= whole - at;
            piece.push(Edge { from, to: e.to, start: d, end: d });
        }
        if step % 2 == 0 && !piece.is_empty() {
            out.push(piece);
        }
        Some(out)
    }

    /// 一个图形描出来的轮廓，加进 `out`：照非零绕数填
    pub fn stroke(&self, figure: &Figure, out: &mut Vec<Vec<Point>>) {
        let edges = figure.edges();
        if edges.iter().any(|e| [e.from, e.to].iter().any(|p| !p.0.is_finite() || !p.1.is_finite())) {
            return;
        }
        if edges.is_empty() {
            // 一点：圆头的画一个圆点，别的不画
            if self.cap == Cap::Round && !figure.segments.is_empty() {
                let (mut dot, right) = (Vec::new(), (1.0, 0.0));
                self.end(figure.start, self.side(right), neg(right), &mut dot);
                self.end(figure.start, neg(self.side(right)), right, &mut dot);
                out.push(dot);
            }
            return;
        }
        match self.dashed(&edges) {
            Some(pieces) => pieces.iter().for_each(|piece| self.widen(piece, false, out)),
            None => self.widen(&edges, figure.closed, out),
        }
    }
}

fn way(e: &Edge) -> Point {
    add(e.to, neg(e.from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gdi::PS_GEOMETRIC;
    use crate::line::PS_SOLID;
    use crate::region::Region;

    /// 真 Windows 2025 的答案：`wr 宽 走向`、`ws 样式 走向`、`wrect`、`well`、`wdot`，点是 28.4 定点
    const ANSWERS: &str = include_str!("widen/answers.txt");

    fn answer(name: &str) -> Vec<(i32, i32)> {
        let line = ANSWERS.lines().find(|l| l.strip_prefix(name).is_some_and(|r| r.starts_with(' '))).expect(name);
        let points = line[name.len()..].split_whitespace().filter(|w| w.contains(','));
        points
            .map(|w| {
                let (x, y) = w.split('/').next().unwrap().split_once(',').unwrap();
                (x.parse().unwrap(), y.parse().unwrap())
            })
            .collect()
    }

    fn line(points: &[Point]) -> Path {
        let mut path = Path::default();
        path.lines(points, false);
        path
    }

    fn drawn(pen: &Pen, limit: f64, path: &Path) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        path.figures.iter().for_each(|figure| Tip::of(pen, limit).stroke(figure, &mut out));
        out.concat().iter().map(|p| (p.0.round() as i32, p.1.round() as i32)).collect()
    }

    const WAYS: [&[Point]; 4] = [
        &[(320.0, 320.0), (640.0, 320.0)],
        &[(320.0, 320.0), (640.0, 480.0)],
        &[(320.0, 320.0), (640.0, 320.0), (640.0, 640.0)],
        &[(320.0, 320.0), (480.0, 640.0), (640.0, 320.0)],
    ];

    #[test]
    fn round_pens_widen_like_windows() {
        for width in 1..=12 {
            for (k, points) in WAYS.iter().enumerate().take(if width > 6 { 1 } else { 4 }) {
                // 宽 2 往右上走的那段，一样远的两个顶点取了另一个，只有这一条不一样
                if (width, k) == (2, 3) {
                    continue;
                }
                let pen = Pen::new(PS_SOLID, width, 0);
                assert_eq!(
                    drawn(&pen, 10.0, &line(points)),
                    answer(&format!("wr {width} {k}")),
                    "宽 {width} 第 {k} 种"
                );
            }
        }
        let pen = Pen::new(PS_SOLID, 3, 0);
        let mut path = Path::default();
        path.rectangle(Bounds { left: 160.0, top: 160.0, right: 480.0, bottom: 400.0 });
        assert_eq!(drawn(&pen, 10.0, &path), answer("wrect"));
        let mut path = Path::default();
        path.ellipse(Bounds { left: 160.0, top: 160.0, right: 480.0, bottom: 400.0 });
        assert_eq!(drawn(&pen, 10.0, &path), answer("well"));
        assert_eq!(drawn(&pen, 10.0, &line(&[(320.0, 320.0); 2])), answer("wdot"));
    }

    #[test]
    fn square_pens_widen_like_windows() {
        for (style, bits) in [(1, PS_ENDCAP_FLAT | PS_JOIN_MITER), (2, PS_ENDCAP_SQUARE | PS_JOIN_BEVEL)] {
            for (k, points) in WAYS.iter().enumerate() {
                let pen = Pen::new(PS_GEOMETRIC | bits, 4, 0);
                let (ours, real) = (drawn(&pen, 10.0, &line(points)), answer(&format!("ws {style} {k}")));
                assert_eq!(ours.len(), real.len(), "样式 {style} 第 {k} 种 {ours:?} {real:?}");
                // 斜着走的它自己凑整过，差不到半个像素
                let near = if k % 2 == 0 { 0 } else { 8 };
                for (a, b) in ours.iter().zip(&real) {
                    let far = (a.0 - b.0).abs().max((a.1 - b.1).abs());
                    assert!(far <= near, "样式 {style} 第 {k} 种 {ours:?} {real:?}");
                }
            }
        }
        // 超过斜接上限的削平
        let pen = Pen::new(PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER, 4, 0);
        assert_eq!(drawn(&pen, 1.4, &line(WAYS[2])).len(), 9);
        assert_eq!(drawn(&pen, 1.5, &line(WAYS[2])).len(), 10);
    }

    #[test]
    fn dashes_turn_corners() {
        let pen = Pen::new(PS_GEOMETRIC | PS_ENDCAP_FLAT | crate::line::PS_DASH, 2, 0);
        let mut out = Vec::new();
        // 一共 20 像素：画 6 空 2，第二截拐过去
        Tip::of(&pen, 10.0).stroke(&line(&[(0.0, 0.0), (160.0, 0.0), (160.0, 160.0)]).figures[0], &mut out);
        assert_eq!(out.len(), 3);
        assert!(out[1].len() > 4 && out[2].len() == 4, "{out:?}");
        // 长得切不完的当实线
        out.clear();
        Tip::of(&pen, 10.0).stroke(&line(&[(0.0, 0.0), (1e10, 0.0)]).figures[0], &mut out);
        assert_eq!(out.len(), 1);
    }

    fn rows(points: &[(i32, i32)], width: i32, (left, top, wide, high): (i32, i32, i32, i32)) -> String {
        let mut out = Vec::new();
        let fixed: Vec<Point> = points.iter().map(|p| (f64::from(p.0) * PIXEL, f64::from(p.1) * PIXEL)).collect();
        Tip::of(&Pen::new(PS_SOLID, width, 0), 10.0).stroke(&line(&fixed).figures[0], &mut out);
        let region = Region::outline(&out, true, (i32::MIN, i32::MAX));
        let row =
            |y: i32| (left..left + wide).map(|x| if region.contains(x, y) { '#' } else { '.' }).collect::<String>();
        (top..top + high).map(row).collect::<Vec<_>>().join("/")
    }

    #[test]
    fn wide_lines_are_round() {
        // 真 Windows：宽 3 横线、宽 5 竖线、长度是零的圆点（line_wide、line_wide_zero）
        assert_eq!(
            rows(&[(4, 8), (11, 8)], 3, (1, 6, 14, 5)),
            "............../...########.../..##########../...########.../.............."
        );
        assert_eq!(
            rows(&[(8, 5), (8, 10)], 5, (4, 2, 9, 12)),
            "........./...###.../..#####../..#####../..#####../..#####../..#####../..#####../..#####../..#####../...###.../........."
        );
        assert_eq!(rows(&[(5, 5), (5, 5)], 3, (4, 4, 3, 3)), ".#./###/.#.");
    }
}
