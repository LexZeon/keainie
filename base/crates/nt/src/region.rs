// SPDX-License-Identifier: LGPL-2.1-or-later
//! 区域（ADR 0289；文档「Regions」「CombineRgn」「GetRegionData」）：一组不重叠的矩形，照真 Windows 的样子排——
//! 先按上下分成一条条带，同一条带里的矩形一样高、从左到右、不重叠也不挨着；上下挨着的两条带横向一模一样就并成一条
//! （`GetRegionData` 读回来的就是这些矩形，`Window/rgn_*` 的答案）。
//!
//! 合法都走同一条路：把两个区域所有的上下边排好，一段段看每段里两边各有哪几截横线，照合法算出这一段的横线，
//! 再和上一段比，一样就接上去。矩形数小（窗口、按钮、裁剪），平方的做法够用，换来的是简单、和真 Windows 的排法一样。

use crate::metrics::Rect;
use crate::paint::is_empty;

/// GetRgnBox、CombineRgn 这一类答的种类（文档「CombineRgn」）
pub const ERROR: i32 = 0;
pub const NULLREGION: i32 = 1;
pub const SIMPLEREGION: i32 = 2;
pub const COMPLEXREGION: i32 = 3;

/// CombineRgn 的合法（文档「CombineRgn」）
pub const RGN_AND: u32 = 1;
pub const RGN_OR: u32 = 2;
pub const RGN_XOR: u32 = 3;
pub const RGN_DIFF: u32 = 4;
pub const RGN_COPY: u32 = 5;

/// 一个区域：排好的矩形
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    rects: Vec<Rect>,
}

/// 一段横线：左含右不含
type Span = (i32, i32);

impl Region {
    /// 空的
    pub fn empty() -> Region {
        Region::default()
    }

    /// 一个矩形（左右、上下反了的先换过来，文档「CreateRectRgn」）；没有面积的是空的
    pub fn rect(r: Rect) -> Region {
        let r = Rect {
            left: r.left.min(r.right),
            top: r.top.min(r.bottom),
            right: r.left.max(r.right),
            bottom: r.top.max(r.bottom),
        };
        if is_empty(&r) {
            Region::empty()
        } else {
            Region { rects: vec![r] }
        }
    }

    /// 一堆随便摆的矩形合起来（ExtCreateRegion：重叠的、没排的都行，空的、反的不算）
    pub fn from_rects(list: &[Rect]) -> Region {
        let mut out = Region::empty();
        for r in list {
            if !is_empty(r) {
                out = out.sweep(&Region { rects: vec![*r] }, |a, b| a || b);
            }
        }
        out
    }

    /// 排好的矩形（GetRegionData 的顺序）
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// 种类：空的、一个矩形、几个
    pub fn kind(&self) -> i32 {
        match self.rects.len() {
            0 => NULLREGION,
            1 => SIMPLEREGION,
            _ => COMPLEXREGION,
        }
    }

    /// 外框；空的答全 0（真 Windows 的 Window/rgn_rect_empty）
    pub fn bounds(&self) -> Rect {
        let mut it = self.rects.iter();
        let Some(first) = it.next() else { return Rect::default() };
        it.fold(*first, |b, r| b.union(*r))
    }

    /// 挪 (`dx`, `dy`)
    pub fn offset(&self, dx: i32, dy: i32) -> Region {
        let rects = self
            .rects
            .iter()
            .map(|r| Rect {
                left: r.left.saturating_add(dx),
                top: r.top.saturating_add(dy),
                right: r.right.saturating_add(dx),
                bottom: r.bottom.saturating_add(dy),
            })
            .collect();
        Region { rects }
    }

    /// 点在不在里面（右、下不含）
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.rects.iter().any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    }

    /// 矩形（反了的先换过来）和区域有没有重叠
    pub fn touches(&self, r: Rect) -> bool {
        let r = Region::rect(r);
        let Some(r) = r.rects.first() else { return false };
        self.rects.iter().any(|q| q.left < r.right && r.left < q.right && q.top < r.bottom && r.top < q.bottom)
    }

    /// 两个区域照合法合起来（`RGN_AND`……`RGN_COPY`；COPY 答自己的拷贝）。别的合法答 None
    pub fn combine(&self, other: &Region, mode: u32) -> Option<Region> {
        let keep: fn(bool, bool) -> bool = match mode {
            RGN_AND => |a, b| a && b,
            RGN_OR => |a, b| a || b,
            RGN_XOR => |a, b| a != b,
            RGN_DIFF => |a, b| a && !b,
            RGN_COPY => return Some(self.clone()),
            _ => return None,
        };
        Some(self.sweep(other, keep))
    }

    /// 合两个区域：一段段（上下边之间）算横线，和上一段一样就接上
    fn sweep(&self, other: &Region, keep: fn(bool, bool) -> bool) -> Region {
        let mut ys: Vec<i32> = self.rects.iter().chain(&other.rects).flat_map(|r| [r.top, r.bottom]).collect();
        ys.sort_unstable();
        ys.dedup();
        let mut out = Region::empty();
        // 上一条带：从 out.rects 的第几个起、下边在哪、横线
        let mut last: Option<(usize, i32, Vec<Span>)> = None;
        for pair in ys.windows(2) {
            let (top, bottom) = (pair[0], pair[1]);
            let spans = combine_spans(&self.spans_in(top, bottom), &other.spans_in(top, bottom), keep);
            if spans.is_empty() {
                last = None;
                continue;
            }
            if let Some((start, end, previous)) = &mut last {
                if *end == top && *previous == spans {
                    for r in &mut out.rects[*start..] {
                        r.bottom = bottom;
                    }
                    *end = bottom;
                    continue;
                }
            }
            let start = out.rects.len();
            out.rects.extend(spans.iter().map(|&(left, right)| Rect { left, top, right, bottom }));
            last = Some((start, bottom, spans));
        }
        out
    }

    /// 在 `top`～`bottom` 这一段（整段都在同一条带里）有的横线，从左到右
    fn spans_in(&self, top: i32, bottom: i32) -> Vec<Span> {
        self.rects.iter().filter(|r| r.top <= top && r.bottom >= bottom).map(|r| (r.left, r.right)).collect()
    }

    /// 边框（FrameRgn，文档「FrameRgn」）：区域里的点，往外 `width` × `height` 那一圈方块（斜着的也算）里有不在区域里的。
    /// 真 Windows 的 `Window/rgn_draw_frame`：挨着洞的斜角那一点也是边。横着、竖着分开缩（一个方块缩等于先横后竖）
    pub fn frame(&self, width: i32, height: i32) -> Region {
        let mut across = self.clone();
        for dx in 1..=width.max(0) {
            across = across.sweep(&self.offset(dx, 0), |a, b| a && b).sweep(&self.offset(-dx, 0), |a, b| a && b);
        }
        let mut inner = across.clone();
        for dy in 1..=height.max(0) {
            inner = inner.sweep(&across.offset(0, dy), |a, b| a && b).sweep(&across.offset(0, -dy), |a, b| a && b);
        }
        self.sweep(&inner, |a, b| a && !b)
    }

    /// 多边形（文档「CreatePolygonRgn」「CreatePolyPolygonRgn」，几个多边形的边一起算）：在整数点上取样，
    /// 每一行 y 看边和 y 的交点，`winding` 是 WINDING（绕的圈数不是 0 的在里面），不然是 ALTERNATE（隔一段算一段）；
    /// 一段 [左, 右) 里的整数点算进去，上边那一行算、下边那一行不算（真 Windows 的 `Window/rgn_polygon_*`）
    pub fn polygons(polys: &[&[(i32, i32)]], winding: bool) -> Region {
        // 每条边：上面的点、下面的点、往下走是 1 往上走是 -1；横的不要
        let mut edges: Vec<Edge> = Vec::new();
        for poly in polys {
            for (i, &(x0, y0)) in poly.iter().enumerate() {
                let (x1, y1) = poly[(i + 1) % poly.len()];
                let (a, b) = ((i64::from(x0), i64::from(y0)), (i64::from(x1), i64::from(y1)));
                match y0.cmp(&y1) {
                    std::cmp::Ordering::Less => edges.push((a, b, 1)),
                    std::cmp::Ordering::Greater => edges.push((b, a, -1)),
                    std::cmp::Ordering::Equal => {}
                }
            }
        }
        let Some(top) = edges.iter().map(|e| e.0 .1).min() else { return Region::empty() };
        let bottom = edges.iter().map(|e| e.1 .1).max().unwrap_or(top);
        let mut rects: Vec<Rect> = Vec::new();
        let mut last: (i64, Vec<Span>) = (i64::MIN, Vec::new());
        let mut band_start = 0usize;
        for y in top..bottom {
            // 交点 x = (分子 / 分母)，分母是正的
            let mut cross: Vec<(i64, i64, i32)> = edges
                .iter()
                .filter(|((_, y0), (_, y1), _)| *y0 <= y && y < *y1)
                .map(|&((x0, y0), (x1, y1), dir)| (x0 * (y1 - y0) + (y - y0) * (x1 - x0), y1 - y0, dir))
                .collect();
            cross.sort_by(|a, b| (i128::from(a.0) * i128::from(b.1)).cmp(&(i128::from(b.0) * i128::from(a.1))));
            let ceil = |(n, d, _): (i64, i64, i32)| -((-n).div_euclid(d));
            let mut spans: Vec<Span> = Vec::new();
            let mut push = |l: i64, r: i64| {
                let (l, r) = (clamp(l), clamp(r));
                if r <= l {
                    return;
                }
                match spans.last_mut() {
                    Some(prev) if prev.1 >= l => prev.1 = prev.1.max(r),
                    _ => spans.push((l, r)),
                }
            };
            if winding {
                let mut turns = 0;
                let mut start = 0;
                for &c in &cross {
                    if turns == 0 {
                        start = ceil(c);
                    }
                    turns += c.2;
                    if turns == 0 {
                        push(start, ceil(c));
                    }
                }
            } else {
                for [from, to] in cross.as_chunks::<2>().0 {
                    push(ceil(*from), ceil(*to));
                }
            }
            let y = clamp(y) as i64;
            // 和上一行一样的接上去，不一样的另起一条带
            if spans == last.1 && last.0 == y - 1 && !spans.is_empty() {
                for r in &mut rects[band_start..] {
                    r.bottom = y as i32 + 1;
                }
            } else {
                band_start = rects.len();
                rects.extend(spans.iter().map(|&(l, r)| Rect {
                    left: l,
                    top: y as i32,
                    right: r,
                    bottom: y as i32 + 1,
                }));
            }
            last = (y, spans);
        }
        Region { rects }
    }

    /// 圆角矩形（文档「CreateRoundRectRgn」；「CreateEllipticRgn」就是角和整个一样大）：外框右、下各少 1，
    /// 角的宽高取绝对值、夹到外框那么大，小于 2 的就是矩形（真 Windows 的 `Window/rgn_roundrect_*`、`rgn_ellipse_*`）。
    /// 真 Windows 的角不是真的椭圆（比同样大的椭圆削得多、有的行左右差一格），还没拟合出来；这里用两个量调过的椭圆，
    /// 在像素中心取样：半轴是宽高的一半少 0.8、四个角的圆心往里挪 0.4，43 种对得上 31 种，别的差一格（困难地图）
    pub fn round_rect(r: Rect, ellipse_width: i32, ellipse_height: i32) -> Region {
        let (left, right) = (r.left.min(r.right), r.left.max(r.right));
        let (top, bottom) = (r.top.min(r.bottom), r.top.max(r.bottom));
        let (box_right, box_bottom) = (right.saturating_sub(1), bottom.saturating_sub(1));
        if box_right <= left || box_bottom <= top {
            return Region::empty();
        }
        let ew = i64::from(ellipse_width).abs().min(i64::from(right) - i64::from(left));
        let eh = i64::from(ellipse_height).abs().min(i64::from(bottom) - i64::from(top));
        if ew < 2 || eh < 2 {
            return Region::rect(Rect { left, top, right: box_right, bottom: box_bottom });
        }
        const SHRINK: f64 = 0.8;
        const INWARD: f64 = 0.4;
        let (ew, eh) = (ew as f64, eh as f64);
        let (a, b) = (ew / 2.0 - SHRINK, eh / 2.0 - SHRINK);
        let left_center = f64::from(left) + ew / 2.0 - INWARD;
        let right_center = f64::from(box_right) - ew / 2.0 + INWARD;
        let top_center = f64::from(top) + eh / 2.0 - INWARD;
        let bottom_center = f64::from(box_bottom) - eh / 2.0 + INWARD;
        let mut rects: Vec<Rect> = Vec::new();
        let mut band_start = 0;
        let mut last: Option<(i32, i32, i32)> = None;
        for y in top..box_bottom {
            let middle = f64::from(y) + 0.5;
            let dy = if middle < top_center {
                top_center - middle
            } else if middle > bottom_center {
                middle - bottom_center
            } else {
                0.0
            };
            if b <= 0.0 || dy >= b {
                continue;
            }
            let half = a * (1.0 - (dy / b) * (dy / b)).max(0.0).sqrt();
            // 像素中心落在 [左, 右) 里的算进去
            let l = ((left_center - half - 0.5 - 1e-9).ceil() as i64).max(i64::from(left)) as i32;
            let rr = ((right_center + half - 0.5 - 1e-9).ceil() as i64).min(i64::from(box_right)) as i32;
            if rr <= l {
                continue;
            }
            match last {
                Some((ll, lr, ly)) if ll == l && lr == rr && ly == y - 1 => rects[band_start].bottom = y + 1,
                _ => {
                    band_start = rects.len();
                    rects.push(Rect { left: l, top: y, right: rr, bottom: y + 1 });
                }
            }
            last = Some((l, rr, y));
        }
        Region { rects }
    }
}

/// 多边形的一条边：上面的点、下面的点、往下走是 1 往上走是 -1
type Edge = ((i64, i64), (i64, i64), i32);

/// 坐标夹在 i32 里
fn clamp(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// 两组横线（各自从左到右、不重叠）照合法合起来，挨着的并成一段
fn combine_spans(a: &[Span], b: &[Span], keep: fn(bool, bool) -> bool) -> Vec<Span> {
    let mut xs: Vec<i32> = a.iter().chain(b).flat_map(|&(l, r)| [l, r]).collect();
    xs.sort_unstable();
    xs.dedup();
    let inside = |spans: &[Span], x: i32| spans.iter().any(|&(l, r)| x >= l && x < r);
    let mut out: Vec<Span> = Vec::new();
    for pair in xs.windows(2) {
        let (l, r) = (pair[0], pair[1]);
        if !keep(inside(a, l), inside(b, l)) {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 == l => last.1 = r,
            _ => out.push((l, r)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    fn rects(region: &Region) -> Vec<(i32, i32, i32, i32)> {
        region.rects().iter().map(|r| (r.left, r.top, r.right, r.bottom)).collect()
    }

    #[test]
    fn a_rectangle_is_normalised_and_an_empty_one_is_null() {
        let a = Region::rect(r(5, 7, 1, 2));
        assert_eq!(rects(&a), [(1, 2, 5, 7)]);
        assert_eq!(a.kind(), SIMPLEREGION);
        let e = Region::rect(r(3, 3, 3, 9));
        assert_eq!(e.kind(), NULLREGION);
        assert_eq!(e.bounds(), Rect::default());
    }

    #[test]
    fn the_five_modes_band_like_windows() {
        let a = Region::rect(r(0, 0, 6, 6));
        let b = Region::rect(r(3, 3, 9, 9));
        assert_eq!(rects(&a.combine(&b, RGN_AND).unwrap()), [(3, 3, 6, 6)]);
        assert_eq!(rects(&a.combine(&b, RGN_OR).unwrap()), [(0, 0, 6, 3), (0, 3, 9, 6), (3, 6, 9, 9)]);
        assert_eq!(rects(&a.combine(&b, RGN_XOR).unwrap()), [(0, 0, 6, 3), (0, 3, 3, 6), (6, 3, 9, 6), (3, 6, 9, 9)]);
        assert_eq!(rects(&a.combine(&b, RGN_DIFF).unwrap()), [(0, 0, 6, 3), (0, 3, 3, 6)]);
        assert_eq!(a.combine(&b, RGN_COPY).unwrap(), a);
        assert_eq!(a.combine(&b, 0), None);
        assert_eq!(a.combine(&b, 6), None);
    }

    #[test]
    fn bands_with_the_same_spans_merge_and_touching_rects_join() {
        let stacked = Region::rect(r(0, 0, 4, 2)).combine(&Region::rect(r(0, 2, 4, 4)), RGN_OR).unwrap();
        assert_eq!(rects(&stacked), [(0, 0, 4, 4)]);
        let side = Region::rect(r(0, 0, 3, 3)).combine(&Region::rect(r(3, 0, 6, 3)), RGN_OR).unwrap();
        assert_eq!(rects(&side), [(0, 0, 6, 3)]);
        let hole = Region::rect(r(0, 0, 9, 6)).combine(&Region::rect(r(3, 2, 6, 4)), RGN_DIFF).unwrap();
        assert_eq!(rects(&hole), [(0, 0, 9, 2), (0, 2, 3, 4), (6, 2, 9, 4), (0, 4, 9, 6)]);
        assert_eq!(hole.kind(), COMPLEXREGION);
        assert_eq!(hole.bounds(), r(0, 0, 9, 6));
        let h = Region::from_rects(&[r(0, 0, 2, 6), r(4, 0, 6, 6), r(2, 2, 4, 4)]);
        assert_eq!(rects(&h), [(0, 0, 2, 2), (4, 0, 6, 2), (0, 2, 6, 4), (0, 4, 2, 6), (4, 4, 6, 6)]);
    }

    #[test]
    fn points_and_rectangles_hit_like_windows() {
        let hole = Region::rect(r(0, 0, 9, 6)).combine(&Region::rect(r(3, 2, 6, 4)), RGN_DIFF).unwrap();
        let hits: Vec<bool> = [(0, 0), (8, 5), (9, 0), (0, 6), (-1, 0), (3, 2), (2, 2), (5, 3), (6, 3), (4, 4)]
            .iter()
            .map(|&(x, y)| hole.contains(x, y))
            .collect();
        assert_eq!(hits, [true, true, false, false, false, false, true, false, true, true]);
        assert!(!hole.touches(r(3, 2, 6, 4)), "整个在洞里");
        assert!(hole.touches(r(2, 2, 4, 3)));
        assert!(!hole.touches(r(9, 0, 12, 3)), "只挨着右边");
        assert!(hole.touches(r(4, 3, 3, 2)) == hole.touches(r(3, 2, 4, 3)), "反的先换过来");
        let moved = hole.offset(2, -1);
        assert_eq!(moved.bounds(), r(2, -1, 11, 5));
    }

    #[test]
    fn polygons_sample_whole_points_like_windows() {
        let text = |g: &Region| {
            g.rects()
                .iter()
                .map(|q| format!("{},{},{},{}", q.left, q.top, q.right, q.bottom))
                .collect::<Vec<_>>()
                .join(";")
        };
        // 真 Windows 2022、2025 的 Window/rgn_polygon_*
        let triangle = Region::polygons(&[&[(0, 0), (8, 0), (0, 6)]], false);
        assert_eq!(text(&triangle), "0,0,8,1;0,1,7,2;0,2,6,3;0,3,4,4;0,4,3,5;0,5,2,6");
        let star: &[(i32, i32)] = &[(5, 0), (8, 10), (0, 4), (10, 4), (2, 10)];
        assert_eq!(
            text(&Region::polygons(&[star], false)),
            "5,1,6,4;0,4,4,5;7,4,10,5;2,5,4,6;7,5,9,6;3,6,4,7;7,6,8,7;3,7,4,8;6,7,8,8;3,8,5,9;6,8,8,9;3,9,4,10;7,9,8,10"
        );
        assert_eq!(
            text(&Region::polygons(&[star], true)),
            "5,1,6,4;0,4,10,5;2,5,9,6;3,6,8,8;3,8,5,9;6,8,8,9;3,9,4,10;7,9,8,10"
        );
        assert!(Region::polygons(&[&[(0, 0), (5, 0)]], false).is_empty(), "只有横边");
        assert!(Region::polygons(&[], true).is_empty());
    }

    #[test]
    fn round_rects_follow_windows_where_fitted() {
        let text = |g: &Region| {
            g.rects()
                .iter()
                .map(|q| format!("{},{},{},{}", q.left, q.top, q.right, q.bottom))
                .collect::<Vec<_>>()
                .join(";")
        };
        let ellipse = |l, t, rr, b| text(&Region::round_rect(r(l, t, rr, b), rr - l, b - t));
        // 真 Windows 2022、2025 的 Window/rgn_ellipse_*、rgn_roundrect_*（对得上的那些）
        assert_eq!(ellipse(0, 0, 10, 8), "4,0,5,1;1,1,8,3;0,3,9,4;1,4,8,6;4,6,5,7");
        assert_eq!(ellipse(0, 0, 7, 7), "2,0,4,1;1,1,5,2;0,2,6,4;1,4,5,5;2,5,4,6");
        assert_eq!(ellipse(0, 0, 24, 18), "10,0,13,1;6,1,17,2;4,2,19,3;3,3,20,4;2,4,21,5;1,5,22,8;0,8,23,9;1,9,22,12;2,12,21,13;3,13,20,14;4,14,19,15;6,15,17,16;10,16,13,17");
        assert_eq!(ellipse(-3, -2, 5, 6), "0,-2,1,-1;-2,-1,3,1;-3,1,4,2;-2,2,3,4;0,4,1,5");
        assert_eq!(text(&Region::round_rect(r(10, 8, 0, 0), 10, 8)), ellipse(0, 0, 10, 8), "反着给的摆正");
        assert_eq!(ellipse(0, 0, 2, 2), "0,0,1,1");
        assert!(Region::round_rect(r(0, 0, 3, 3), 3, 3).is_empty(), "2×2 的椭圆是空的");
        assert!(Region::round_rect(r(0, 0, 1, 1), 1, 1).is_empty());
        let round = |l, t, rr, b, w, h| text(&Region::round_rect(r(l, t, rr, b), w, h));
        assert_eq!(round(0, 0, 20, 12, 6, 6), "2,0,17,1;1,1,18,2;0,2,19,9;1,9,18,10;2,10,17,11");
        assert_eq!(round(0, 0, 10, 10, 0, 0), "0,0,9,9", "角小于 2 是矩形");
        assert_eq!(round(0, 0, 10, 10, -4, -4), "1,0,8,1;0,1,9,8;1,8,8,9", "角取绝对值");
        assert_eq!(round(0, 0, 16, 10, 8, 2), "1,0,14,1;0,1,15,8;1,8,14,9");
    }

    #[test]
    fn a_frame_is_the_ring_inside_the_edge() {
        let box_ = Region::rect(r(0, 0, 9, 6));
        assert_eq!(rects(&box_.frame(1, 1)), [(0, 0, 9, 1), (0, 1, 1, 5), (8, 1, 9, 5), (0, 5, 9, 6)]);
        assert_eq!(rects(&box_.frame(2, 1)), [(0, 0, 9, 1), (0, 1, 2, 5), (7, 1, 9, 5), (0, 5, 9, 6)]);
        // 真 Windows 的 Window/rgn_draw_frame：挖了洞的，斜着挨着洞的点也是边
        let hole = box_.combine(&Region::rect(Rect { left: 3, top: 2, right: 6, bottom: 4 }), RGN_DIFF).unwrap();
        let picture: Vec<String> =
            (0..6).map(|y| (0..9).map(|x| if hole.frame(1, 1).contains(x, y) { '#' } else { '.' }).collect()).collect();
        assert_eq!(picture, ["#########", "#.#####.#", "#.#...#.#", "#.#...#.#", "#.#####.#", "#########"]);
    }
}
