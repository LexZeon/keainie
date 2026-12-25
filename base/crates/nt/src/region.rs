// SPDX-License-Identifier: LGPL-2.1-or-later
//! 区域（ADR 0289；文档「Regions」「CombineRgn」「GetRegionData」）：一组不重叠的矩形，照真 Windows 的样子排——
//! 先按上下分成一条条带，同一条带里的矩形一样高、从左到右、不重叠也不挨着；上下挨着的两条带横向一模一样就并成一条
//! （`GetRegionData` 读回来的就是这些矩形，`Window/rgn_*` 的答案）。
//!
//! 合法都走同一条路：把两个区域所有的上下边排好，一段段看每段里两边各有哪几截横线，照合法算出这一段的横线，
//! 再和上一段比，一样就接上去。转过的裁剪一行就是一条带，几万个矩形的也有，所以只看两边碰得到的那几行，一段里从排好的地方
//! 二分找起，花的时间照条带数算。

use crate::metrics::Rect;
use crate::paint::{intersect, is_empty};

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

/// 左右、上下反了的换过来
fn upright(r: Rect) -> Rect {
    Rect {
        left: r.left.min(r.right),
        top: r.top.min(r.bottom),
        right: r.left.max(r.right),
        bottom: r.top.max(r.bottom),
    }
}

/// `a` 在 `rows` 那几行里的一段
fn both_rows(a: Rect, rows: Rect) -> Rect {
    Rect { top: rows.top, bottom: rows.bottom, ..a }
}

impl Region {
    /// 空的
    pub fn empty() -> Region {
        Region::default()
    }

    /// 一个矩形（左右、上下反了的先换过来，文档「CreateRectRgn」）；没有面积的是空的
    pub fn rect(r: Rect) -> Region {
        let r = upright(r);
        if is_empty(&r) {
            Region::empty()
        } else {
            Region { rects: vec![r] }
        }
    }

    /// 一堆随便摆的矩形合起来（ExtCreateRegion：重叠的、没排的都行，空的、反的不算）
    pub fn from_rects(list: &[Rect]) -> Region {
        Self::union_all(list.iter().filter(|r| !is_empty(r)).map(|r| Region { rects: vec![*r] }).collect())
    }

    /// 一堆区域合起来：挨着的两个两个先合，一轮少一半，几万个也快
    pub fn union_all(mut list: Vec<Region>) -> Region {
        while list.len() > 1 {
            list = list
                .chunks_mut(2)
                .map(|pair| match pair {
                    [a, b] => a.sweep(b, |a, b| a || b),
                    one => std::mem::take(&mut one[0]),
                })
                .collect();
        }
        list.pop().unwrap_or_default()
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
        self.below(y).iter().take_while(|r| r.top <= y).any(|r| x >= r.left && x < r.right)
    }

    /// 下边在 `y` 这一行以下的那些矩形：排好的，前面的带不用一个个看
    fn below(&self, y: i32) -> &[Rect] {
        &self.rects[self.rects.partition_point(|r| r.bottom <= y)..]
    }

    /// 第 `y` 行上有的那几截，从左到右
    pub fn row(&self, y: i32) -> &[Rect] {
        let from = self.below(y);
        &from[..from.partition_point(|r| r.top <= y)]
    }

    /// 碰得到 [`rows`.0, `rows`.1) 那些行的矩形
    fn in_rows(&self, rows: (i32, i32)) -> &[Rect] {
        let from = self.below(rows.0);
        &from[..from.partition_point(|r| r.top < rows.1)]
    }

    /// `r` 在区域里的那几块，照排好的次序一块块交给 `f`
    pub fn each_in(&self, r: Rect, mut f: impl FnMut(Rect)) {
        for q in self.below(r.top).iter().take_while(|q| q.top < r.bottom) {
            let piece = intersect(q, &r);
            if !is_empty(&piece) {
                f(piece);
            }
        }
    }

    /// 去掉一堆矩形（可以重叠，空的不算）：和一个个 `RGN_DIFF` 的答案一样，只从上到下扫一遍
    pub fn without(&self, list: &[Rect]) -> Region {
        let whole = self.bounds();
        let holes: Vec<Rect> = list.iter().map(|r| intersect(r, &whole)).filter(|r| !is_empty(r)).collect();
        if holes.is_empty() {
            return self.clone();
        }
        Self::merge(
            self.rects.iter().chain(&holes),
            (whole.top, whole.bottom),
            |top, bottom| self.spans_in(top, bottom),
            |top, bottom| {
                holes.iter().filter(|r| r.top <= top && r.bottom >= bottom).map(|r| (r.left, r.right)).collect()
            },
            |a, b| a && !b,
        )
    }

    /// 矩形（反了的先换过来）和区域有没有重叠
    pub fn touches(&self, r: Rect) -> bool {
        let r = upright(r);
        !is_empty(&r)
            && self.rects.iter().any(|q| q.left < r.right && r.left < q.right && q.top < r.bottom && r.top < q.bottom)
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
        if let Some(answer) = self.combine_plain(other, mode) {
            return Some(answer);
        }
        // 一边是一个矩形、把另一边整个盖住的：答案就是另一边（窗口裁到自己、父窗口的客户区里，多半是这样）
        if mode == RGN_AND {
            for (one, other) in [(self, other), (other, self)] {
                let (Some(first), Some(last)) = (other.rects.first(), other.rects.last()) else { continue };
                if let [r] = one.rects[..] {
                    // 先看上下，盖不住的不用把几万个矩形的外框算一遍
                    if r.top <= first.top && r.bottom >= last.bottom && intersect(&r, &other.bounds()) == other.bounds()
                    {
                        return Some(other.clone());
                    }
                }
            }
        }
        Some(self.sweep(other, keep))
    }

    /// 用不着扫的：有一边是空的，两边各是一个矩形的（窗口挪一下要合十来回，几乎都是这两样）。答 None 的照扫
    fn combine_plain(&self, other: &Region, mode: u32) -> Option<Region> {
        let (a, b) = match (&self.rects[..], &other.rects[..]) {
            ([], _) => return Some(if matches!(mode, RGN_OR | RGN_XOR) { other.clone() } else { Region::empty() }),
            (_, []) => return Some(if mode == RGN_AND { Region::empty() } else { self.clone() }),
            ([a], [b]) => (*a, *b),
            _ => return None,
        };
        let both = intersect(&a, &b);
        let apart = is_empty(&both);
        match mode {
            RGN_AND => Some(if apart { Region::empty() } else { Region { rects: vec![both] } }),
            RGN_DIFF if apart => Some(self.clone()),
            RGN_DIFF => {
                // 上边一条、两旁、下边一条：正好是排好的次序
                let left = [
                    Rect { bottom: both.top, ..a },
                    Rect { right: both.left, ..both_rows(a, both) },
                    Rect { left: both.right, ..both_rows(a, both) },
                    Rect { top: both.bottom, ..a },
                ];
                Some(Region { rects: left.into_iter().filter(|r| !is_empty(r)).collect() })
            }
            RGN_OR => {
                // 合起来还是一个矩形的：一个盖住另一个，或者一样高（一样宽）又挨着
                let same_rows = a.top == b.top && a.bottom == b.bottom && a.left <= b.right && b.left <= a.right;
                let same_columns = a.left == b.left && a.right == b.right && a.top <= b.bottom && b.top <= a.bottom;
                let joins = same_rows || same_columns || both == a || both == b;
                joins.then(|| Region { rects: vec![a.union(b)] })
            }
            _ => None,
        }
    }

    /// 合两个区域：一段段（上下边之间）算横线，和上一段一样就接上
    fn sweep(&self, other: &Region, keep: fn(bool, bool) -> bool) -> Region {
        // 只有一边的地方不要的合法，那一边碰不到的行不用看（几万条带的裁剪和一个窗口取交集，只看窗口那几行）
        let mut rows = (i32::MIN, i32::MAX);
        for (one, needed) in [(self, !keep(false, true)), (other, !keep(true, false))] {
            if needed {
                rows = (
                    rows.0.max(one.rects.first().map_or(0, |r| r.top)),
                    rows.1.min(one.rects.last().map_or(0, |r| r.bottom)),
                );
            }
        }
        if rows.0 >= rows.1 {
            return Region::empty();
        }
        Self::merge(
            self.in_rows(rows).iter().chain(other.in_rows(rows)),
            rows,
            |top, bottom| self.spans_in(top, bottom),
            |top, bottom| other.spans_in(top, bottom),
            keep,
        )
    }

    /// 扫一遍 `rows` 那些行：`all` 是两边碰得到这些行的矩形，`a`、`b` 答两边在一段（上边、下边）里有哪几截横线
    fn merge<'a>(
        all: impl Iterator<Item = &'a Rect>,
        rows: (i32, i32),
        a: impl Fn(i32, i32) -> Vec<Span>,
        b: impl Fn(i32, i32) -> Vec<Span>,
        keep: fn(bool, bool) -> bool,
    ) -> Region {
        let mut ys: Vec<i32> = all.flat_map(|r| [r.top.max(rows.0), r.bottom.min(rows.1)]).collect();
        ys.sort_unstable();
        ys.dedup();
        let mut out = Region::empty();
        // 上一条带：从 out.rects 的第几个起、下边在哪、横线
        let mut last: Option<(usize, i32, Vec<Span>)> = None;
        for pair in ys.windows(2) {
            let (top, bottom) = (pair[0], pair[1]);
            let spans = combine_spans(&a(top, bottom), &b(top, bottom), keep);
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
        let band = self.below(top).iter().take_while(|r| r.top <= top);
        band.filter(|r| r.bottom >= bottom).map(|r| (r.left, r.right)).collect()
    }

    /// 边框（FrameRgn，文档「FrameRgn」）：区域里的点，往外 `width` × `height` 那一圈方块（斜着的也算）里有不在区域里的。
    /// 真 Windows 的 `Window/rgn_draw_frame`：挨着洞的斜角那一点也是边。横着、竖着分开缩（一个方块缩等于先横后竖）
    pub fn frame(&self, width: i32, height: i32) -> Region {
        let mut across = self.clone();
        for dx in 1..=width.max(0) {
            if across.is_empty() {
                break;
            }
            across = across.sweep(&self.offset(dx, 0), |a, b| a && b).sweep(&self.offset(-dx, 0), |a, b| a && b);
        }
        let mut inner = across.clone();
        for dy in 1..=height.max(0) {
            if inner.is_empty() {
                break;
            }
            inner = inner.sweep(&across.offset(0, dy), |a, b| a && b).sweep(&across.offset(0, -dy), |a, b| a && b);
        }
        self.sweep(&inner, |a, b| a && !b)
    }

    /// 多边形（文档「CreatePolygonRgn」「CreatePolyPolygonRgn」，几个多边形的边一起算）：在整数点上取样，
    /// 每一行 y 看边和 y 的交点，`winding` 是 WINDING（绕的圈数不是 0 的在里面），不然是 ALTERNATE（隔一段算一段）；
    /// 一段 [左, 右) 里的整数点算进去，上边那一行算、下边那一行不算（真 Windows 的 `Window/rgn_polygon_*`）
    pub fn polygons(polys: &[&[(i32, i32)]], winding: bool) -> Region {
        Self::polygons_in(polys, winding, (i32::MIN, i32::MAX))
    }

    /// 同 [`Region::polygons`]，只算 [`rows`.0, `rows`.1) 那些行：顶点在画面外很远的（真 Windows 的 `Window/dibdraw_triangle_*`），
    /// 花的时间照画得到的行数算，不照多边形有多高
    pub fn polygons_in(polys: &[&[(i32, i32)]], winding: bool, rows: (i32, i32)) -> Region {
        Self::scan(polys.iter().map(|p| p.iter().map(|&(x, y)| (i64::from(x), i64::from(y)))), 1, winding, rows)
    }

    /// 程序给顶点建的多边形区域（文档「CreatePolygonRgn」「CreatePolyPolygonRgn」）。真 Windows 2025 拿 28.4 定点算，坐标只留低 28 位：
    /// 装不下的绕回来，2^31 - 1 就是 -1（`Window/hugepoly_*`）。绕回来以后还是高过 INT_MAX / 20 行的、斜边两头横着差得 28.4 装不下的答 None。
    /// 斜边很高的照样一行一块，真 Windows 也是：1000 万行 160 MB、三百来毫秒，1 亿行 1.6 GB、三秒
    pub fn of_polygons(polys: &[&[(i32, i32)]], winding: bool) -> Option<Region> {
        const FAR: i32 = 1 << 27;
        // 平常的：两头差不到这么远，绕不回来，也不会太高、太宽
        let near = FAR / 4;
        if polys.iter().all(|poly| poly.iter().all(|&(x, y)| x.max(y) < near && x.min(y) > -near)) {
            return Some(Self::polygons(polys, winding));
        }
        let wrap = |v: i32| v << 4 >> 4;
        let polys: Vec<Vec<(i32, i32)>> =
            polys.iter().map(|poly| poly.iter().map(|&(x, y)| (wrap(x), wrap(y))).collect()).collect();
        let rows = || polys.iter().flatten().map(|p| p.1);
        let high = rows().max().unwrap_or(0) - rows().min().unwrap_or(0);
        let too_wide = |(a, b): (&(i32, i32), &(i32, i32))| a.1 != b.1 && (a.0 - b.0).abs() >= FAR;
        if high > i32::MAX / 20 || polys.iter().any(|poly| poly.iter().zip(poly.iter().cycle().skip(1)).any(too_wide)) {
            return None;
        }
        let polys: Vec<&[(i32, i32)]> = polys.iter().map(Vec::as_slice).collect();
        Some(Self::polygons(&polys, winding))
    }

    /// 28.4 定点的多边形（[`crate::path`] 压平了的）：取样的规矩和 [`Region::polygons`] 一样，只算 [`rows`.0, `rows`.1) 那些行
    pub fn outline(polys: &[Vec<crate::path::Point>], winding: bool, rows: (i32, i32)) -> Region {
        // 点可能在半格上：乘 2 就都是整数
        const TWICE: f64 = 2.0;
        let whole = |v: f64| (v * TWICE).round().clamp(-1e12, 1e12) as i64;
        Self::scan(
            polys.iter().map(|p| p.iter().map(|&(x, y)| (whole(x), whole(y)))),
            (crate::path::PIXEL * TWICE) as i64,
            winding,
            rows,
        )
    }

    /// 几个多边形（一个像素是 `unit`）在整数点上取样
    fn scan<P: ExactSizeIterator<Item = (i64, i64)> + Clone>(
        polys: impl Iterator<Item = P>,
        unit: i64,
        winding: bool,
        rows: (i32, i32),
    ) -> Region {
        // 每条边：上面的点、下面的点、往下走是 1 往上走是 -1；横的不要
        let mut edges: Vec<Edge> = Vec::new();
        for poly in polys {
            for (a, b) in poly.clone().zip(poly.clone().cycle().skip(1)) {
                match a.1.cmp(&b.1) {
                    std::cmp::Ordering::Less => edges.push((a, b, 1)),
                    std::cmp::Ordering::Greater => edges.push((b, a, -1)),
                    std::cmp::Ordering::Equal => {}
                }
            }
        }
        // 从上往下排好，每一行只看碰得到的
        edges.sort_unstable_by_key(|e| e.0 .1);
        let up = |v: i64| -((-v).div_euclid(unit));
        let Some(top) = edges.first().map(|e| up(e.0 .1).max(i64::from(rows.0))) else { return Region::empty() };
        let bottom = edges.iter().map(|e| up(e.1 .1)).max().unwrap_or(top).min(i64::from(rows.1));
        let (mut next, mut live): (usize, Vec<Edge>) = (0, Vec::new());
        let mut rects: Vec<Rect> = Vec::new();
        // 上一条带到哪一行为止、横线
        let mut last: (i64, Vec<Span>) = (i64::MIN, Vec::new());
        let mut band_start = 0usize;
        let mut cross: Vec<(i128, i128, i32)> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        let mut row = top;
        while row < bottom {
            let y = row * unit;
            while let Some(edge) = edges.get(next).filter(|e| e.0 .1 <= y) {
                live.push(*edge);
                next += 1;
            }
            live.retain(|e| y < e.1 .1);
            // 碰得到的边全是竖的，到下一个顶点以前每行都一样，一次走完（很大的矩形当「不裁」用的，`Window/hugepath_rect_*`）
            let below = if live.iter().all(|e| e.0 .0 == e.1 .0) {
                let ends = live.iter().map(|e| up(e.1 .1));
                ends.chain(edges.get(next).map(|e| up(e.0 .1))).min().unwrap_or(bottom).clamp(row + 1, bottom)
            } else {
                row + 1
            };
            // 交点 x = (分子 / 分母)，分母是正的
            cross.clear();
            cross.extend(live.iter().map(|&((x0, y0), (x1, y1), dir)| {
                let [x0, y0, x1, y1, y] = [x0, y0, x1, y1, y].map(i128::from);
                (x0 * (y1 - y0) + (y - y0) * (x1 - x0), (y1 - y0) * i128::from(unit), dir)
            }));
            cross.sort_by(|a, b| (a.0 * b.1).cmp(&(b.0 * a.1)));
            let ceil = |(n, d, _): (i128, i128, i32)| -((-n).div_euclid(d));
            spans.clear();
            let mut push = |l: i128, r: i128| {
                let [l, r] = [l, r].map(|v| v.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32);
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
            let (top, bottom) = (clamp(row), clamp(below));
            // 和上一行一样的接上去，不一样的另起一条带
            if spans == last.1 && last.0 == row && !spans.is_empty() {
                for r in &mut rects[band_start..] {
                    r.bottom = bottom;
                }
            } else {
                band_start = rects.len();
                rects.extend(spans.iter().map(|&(left, right)| Rect { left, top, right, bottom }));
            }
            last.0 = below;
            std::mem::swap(&mut last.1, &mut spans);
            row = below;
        }
        Region { rects }
    }

    /// 圆角矩形区域（文档「CreateRoundRectRgn」）：和空笔画的圆角矩形一样（[`crate::path::Path::round_rectangle`]），角太小的就是
    /// 矩形，右、下各少 1（真 Windows 的 `Window/rgn_roundrect_*`）
    pub fn round_rect(r: Rect, ellipse_width: i32, ellipse_height: i32) -> Region {
        use crate::path::{Path, PIXEL};
        let mut path = Path::default();
        let b = Self::outside(r);
        path.round_rectangle(b, f64::from(ellipse_width) * PIXEL, f64::from(ellipse_height) * PIXEL);
        Self::outline(&path.polygons(), false, (i32::MIN, i32::MAX))
    }

    /// 椭圆区域（文档「CreateEllipticRgn」）：和空笔画的椭圆一样（真 Windows 的 `Window/rgn_ellipse_*`）
    pub fn ellipse(r: Rect) -> Region {
        let mut path = crate::path::Path::default();
        path.ellipse(Self::outside(r));
        Self::outline(&path.polygons(), false, (i32::MIN, i32::MAX))
    }

    /// 只填不描的外框（28.4）
    fn outside(r: Rect) -> crate::path::Bounds {
        let [left, top, right, bottom] = [r.left, r.top, r.right, r.bottom].map(|v| f64::from(v) * crate::path::PIXEL);
        crate::path::Bounds::of(left, top, right, bottom).filled()
    }
}

/// 多边形的一条边：上面的点、下面的点、往下走是 1 往上走是 -1
type Edge = ((i64, i64), (i64, i64), i32);

/// 坐标夹在 i32 里
fn clamp(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// 两组横线（`b` 可以重叠、不排）照合法合起来，挨着的并成一段
fn combine_spans(a: &[Span], b: &[Span], keep: fn(bool, bool) -> bool) -> Vec<Span> {
    // 每个端点：在哪、两边各进去（1）还是出来（-1）；从左往右走一遍，数着自己在两边里面没有
    let ends = |spans: &[Span], one: (i32, i32)| -> Vec<(i32, i32, i32)> {
        spans.iter().flat_map(|&(l, r)| [(l, one.0, one.1), (r, -one.0, -one.1)]).collect()
    };
    let mut ends = [ends(a, (1, 0)), ends(b, (0, 1))].concat();
    ends.sort_unstable_by_key(|e| e.0);
    let mut out: Vec<Span> = Vec::new();
    let mut inside = (0, 0);
    for (i, &(x, da, db)) in ends.iter().enumerate() {
        inside = (inside.0 + da, inside.1 + db);
        let Some(&(next, ..)) = ends.get(i + 1) else { break };
        if next == x || !keep(inside.0 > 0, inside.1 > 0) {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 == x => last.1 = next,
            _ => out.push((x, next)),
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

    /// 一次去掉一堆、切小块、问一个点，和一个个矩形比的答案一样
    #[test]
    fn sorted_bands_answer_the_same_as_one_by_one() {
        let mut seed = 7u32;
        let mut next = |most: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % most as u32) as i32
        };
        for round in 0..200 {
            let mut some = |count: i32, side: i32| -> Vec<Rect> {
                let one = |_| {
                    let (x, y) = (next(50) - 5, next(50) - 5);
                    r(x, y, x + next(side), y + next(side))
                };
                (0..count).map(one).collect()
            };
            let (whole, holes) = (Region::from_rects(&some(1 + round % 4, 40)), some(round % 12, 15));
            let slow = holes.iter().fold(whole.clone(), |a, h| a.combine(&Region::rect(*h), RGN_DIFF).unwrap());
            let fast = whole.without(&holes);
            assert_eq!(fast, slow, "{whole:?} 去掉 {holes:?}");
            let box_ = some(1, 40)[0];
            let mut pieces = Vec::new();
            fast.each_in(box_, |p| pieces.push(p));
            assert!(!pieces.iter().any(is_empty), "空的小块不交出来：{pieces:?}");
            for y in -6..90 {
                for x in -6..90 {
                    let on = |r: &Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                    let inside = fast.rects().iter().any(on);
                    assert_eq!(fast.contains(x, y), inside);
                    let times = pieces.iter().filter(|p| on(p)).count();
                    assert_eq!(times, usize::from(inside && on(&box_)), "({x}, {y}) 该正好在一块里");
                }
            }
            // 盖得住的直接答，盖不住的照扫：一样的点
            for cover in [r(-10, -10, 95, 95), r(0, 0, 30, 30)] {
                let and = fast.combine(&Region::rect(cover), RGN_AND).unwrap();
                assert_eq!(and, fast.sweep(&Region::rect(cover), |a, b| a && b));
                assert_eq!(and, Region::rect(cover).combine(&fast, RGN_AND).unwrap());
            }
        }
    }

    /// 直接答的（空的、各一个矩形）和扫一遍的一样，挨着的、只碰着一角的都有
    #[test]
    fn two_rectangles_answer_the_same_as_sweeping() {
        let ends = [(0, 0), (0, 2), (1, 2), (2, 4), (0, 4), (1, 3), (3, 5)];
        let all: Vec<Region> = ends
            .iter()
            .flat_map(|&(left, right)| ends.iter().map(move |&(top, bottom)| Region::rect(r(left, top, right, bottom))))
            .collect();
        for (a, b) in all.iter().flat_map(|a| all.iter().map(move |b| (a, b))) {
            assert_eq!(a.combine(b, RGN_AND).unwrap(), a.sweep(b, |a, b| a && b), "{a:?} AND {b:?}");
            assert_eq!(a.combine(b, RGN_OR).unwrap(), a.sweep(b, |a, b| a || b), "{a:?} OR {b:?}");
            assert_eq!(a.combine(b, RGN_XOR).unwrap(), a.sweep(b, |a, b| a != b), "{a:?} XOR {b:?}");
            assert_eq!(a.combine(b, RGN_DIFF).unwrap(), a.sweep(b, |a, b| a && !b), "{a:?} DIFF {b:?}");
        }
    }

    /// 又多又碎的也快：转过 45 度、边长几万的裁剪有九万多条带（真 Windows 的 `Window/tn_clip_32768`；这里拿两万条试），合起来、裁到画面里、
    /// 从一堆矩形排起，花的时间照条带数算。以前是平方、三次方的，这里要跑几个钟头
    #[test]
    fn a_hundred_thousand_bands_stay_quick() {
        let began = std::time::Instant::now();
        const N: i32 = 20_000;
        let steps: Vec<Rect> = (0..N).map(|i| r(i % 7, i, i % 7 + 9, i + 1)).collect();
        let tall = Region::from_rects(&steps);
        assert_eq!(tall.rects(), steps);
        // 右边再挨着、错开一行的一份
        let beside = tall.offset(9, 1);
        let both = tall.combine(&beside, RGN_OR).unwrap();
        assert_eq!(both.bounds(), r(0, 0, 24, N + 1));
        for y in [0, 1, 777, N - 1] {
            for x in 0..24 {
                assert_eq!(both.contains(x, y), tall.contains(x, y) || beside.contains(x, y), "({x}, {y})");
            }
        }
        // 每画一笔都要裁到画面里：只看碰得到的那几行
        for i in 0..900 {
            let screen = Region::rect(r(0, i * 20, 9, i * 20 + 10));
            let there = tall.combine(&screen, RGN_AND).unwrap();
            assert_eq!(there, screen.combine(&tall, RGN_AND).unwrap());
            assert_eq!(there.bounds().top, i * 20);
        }
        // 一条带里几万截
        let row: Vec<Rect> = (0..N).rev().map(|i| r(i * 3, 0, i * 3 + 2, 5)).collect();
        let row = Region::from_rects(&row);
        assert_eq!(row.rects().len(), N as usize);
        assert_eq!(row.combine(&row.offset(1, 0), RGN_AND).unwrap().rects().len(), N as usize);
        assert!(began.elapsed().as_secs() < 30, "{:?}", began.elapsed());
    }

    /// 边框比区域还宽的：整个都是边，缩光了就停，不数到二十亿
    #[test]
    fn a_frame_wider_than_the_region_is_the_region() {
        let a = Region::rect(r(0, 0, 40, 30));
        assert_eq!(a.frame(i32::MAX, i32::MAX), a);
        assert_eq!(a.frame(i32::MAX, 0), a);
        assert_eq!(rects(&a.frame(1, 1)), [(0, 0, 40, 1), (0, 1, 1, 29), (39, 1, 40, 29), (0, 29, 40, 30)]);
    }

    /// 随便摆的一堆和一个个加进去的答案一样，四种合法和一个个点比也一样
    #[test]
    fn a_heap_of_rectangles_answers_the_same_as_one_by_one() {
        let mut seed = 99u32;
        let mut next = |most: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % most as u32) as i32
        };
        for round in 0..300 {
            let mut some = |count: i32| -> Vec<Rect> {
                let one = |_| {
                    let (x, y) = (next(30), next(30));
                    r(x, y, x + next(12), y + next(12))
                };
                (0..count).map(one).collect()
            };
            let (list, others) = (some(round % 9), some(round % 5));
            let one_by_one = |list: &[Rect]| {
                list.iter().fold(Region::empty(), |all, r| all.combine(&Region::rect(*r), RGN_OR).unwrap())
            };
            let (a, b) = (Region::from_rects(&list), Region::from_rects(&others));
            assert_eq!(a, one_by_one(&list), "{list:?}");
            assert_eq!(b, one_by_one(&others), "{others:?}");
            type Keep = fn(bool, bool) -> bool;
            let modes: [(u32, Keep); 4] = [
                (RGN_AND, |a, b| a && b),
                (RGN_OR, |a, b| a || b),
                (RGN_XOR, |a, b| a != b),
                (RGN_DIFF, |a, b| a && !b),
            ];
            for (mode, keep) in modes {
                let both = a.combine(&b, mode).unwrap();
                for y in -1..43 {
                    for x in -1..43 {
                        assert_eq!(both.contains(x, y), keep(a.contains(x, y), b.contains(x, y)), "{mode} ({x}, {y})");
                    }
                }
                assert_eq!(Region::from_rects(both.rects()), both, "排的样子只有一种");
            }
        }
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
        let part = Region::polygons_in(&[star], true, (3, 7));
        assert_eq!(text(&part), "5,3,6,4;0,4,10,5;2,5,9,6;3,6,8,7", "只要中间几行的，那几行和整个的一样");
        // 顶点很远的（`Window/dibdraw_triangle_10000000`）：几行就几条带，不是两千万条
        const FAR: i32 = 10_000_000;
        // 很大的矩形不一行行走；中间隔着一个的，两头接不起来
        const HUGE: i32 = 1 << 26;
        let huge = Region::polygons(&[&[(-HUGE, -HUGE), (HUGE, -HUGE), (HUGE, HUGE), (-HUGE, HUGE)]], false);
        assert_eq!(huge, Region::rect(r(-HUGE, -HUGE, HUGE, HUGE)));
        let square = |y: i32| [(0, y), (5, y), (5, y + 10), (0, y + 10)];
        let two = Region::polygons(&[&square(0), &square(20), &square(30)], false);
        assert_eq!(two.rects(), [r(0, 0, 5, 10), r(0, 20, 5, 40)]);
        let far = Region::polygons_in(&[&[(-FAR, -FAR), (FAR, -FAR), (0, FAR)]], false, (0, 50));
        assert_eq!(far.bounds(), r(-FAR / 2, 0, FAR / 2, 50));
        assert_eq!(far.rects().len(), 50);
        assert!(Region::polygons(&[&[(0, 0), (5, 0)]], false).is_empty(), "只有横边");
        assert!(Region::polygons(&[], true).is_empty());
    }

    #[test]
    fn round_rects_follow_windows() {
        let text = |g: &Region| {
            g.rects()
                .iter()
                .map(|q| format!("{},{},{},{}", q.left, q.top, q.right, q.bottom))
                .collect::<Vec<_>>()
                .join(";")
        };
        let ellipse = |l, t, rr, b| text(&Region::ellipse(r(l, t, rr, b)));
        // 真 Windows 2022、2025 的 Window/rgn_ellipse_*、rgn_roundrect_*
        assert_eq!(ellipse(0, 0, 10, 8), "4,0,5,1;1,1,8,3;0,3,9,4;1,4,8,6;4,6,5,7");
        assert_eq!(ellipse(0, 0, 7, 7), "2,0,4,1;1,1,5,2;0,2,6,4;1,4,5,5;2,5,4,6");
        assert_eq!(ellipse(0, 0, 24, 18), "10,0,13,1;6,1,17,2;4,2,19,3;3,3,20,4;2,4,21,5;1,5,22,8;0,8,23,9;1,9,22,12;2,12,21,13;3,13,20,14;4,14,19,15;6,15,17,16;10,16,13,17");
        assert_eq!(ellipse(-3, -2, 5, 6), "0,-2,1,-1;-2,-1,3,1;-3,1,4,2;-2,2,3,4;0,4,1,5");
        assert_eq!(text(&Region::ellipse(r(10, 8, 0, 0))), ellipse(0, 0, 10, 8), "反着给的摆正");
        assert_eq!(ellipse(0, 0, 2, 2), "0,0,1,1");
        assert!(Region::ellipse(r(0, 0, 3, 3)).is_empty(), "2×2 的椭圆是空的");
        assert!(Region::ellipse(r(0, 0, 1, 1)).is_empty());
        let round = |l, t, rr, b, w, h| text(&Region::round_rect(r(l, t, rr, b), w, h));
        assert_eq!(round(0, 0, 20, 12, 6, 6), "2,0,17,1;1,1,18,2;0,2,19,9;1,9,18,10;2,10,17,11");
        assert_eq!(round(0, 0, 10, 10, 0, 0), "0,0,9,9", "角小于 2 是矩形");
        assert_eq!(round(0, 0, 10, 10, -4, -4), "1,0,8,1;0,1,9,8;1,8,8,9", "角取绝对值");
        assert_eq!(round(0, 0, 16, 10, 8, 2), "1,0,14,1;0,1,15,8;1,8,14,9");
        // 真 Windows 的整张 Window/rgn_roundrect_*，只差 10×10 里角 9×9 的那一道（角正好和框一样大，真的比整个椭圆平一点，还没弄明白）
        let all: [([i32; 6], &str); 16] = [
            ([0, 0, 20, 12, 6, 6], "2,0,17,1;1,1,18,2;0,2,19,9;1,9,18,10;2,10,17,11"),
            ([0, 0, 10, 10, 0, 0], "0,0,9,9"),
            ([0, 0, 10, 10, 20, 20], "4,0,5,1;1,1,7,2;1,2,8,4;0,4,9,5;1,5,8,7;1,7,7,8;4,8,5,9"),
            ([0, 0, 12, 8, 4, 2], "1,0,10,1;0,1,11,6;1,6,10,7"),
            ([0, 0, 9, 9, 3, 3], "1,0,7,1;0,1,8,7;1,7,7,8"),
            ([0, 0, 10, 10, 10, 10], "4,0,5,1;1,1,7,2;1,2,8,4;0,4,9,5;1,5,8,7;1,7,7,8;4,8,5,9"),
            ([0, 0, 10, 10, 4, 4], "1,0,8,1;0,1,9,8;1,8,8,9"),
            ([0, 0, 10, 10, 5, 5], "2,0,7,1;1,1,8,2;0,2,9,7;1,7,8,8;2,8,7,9"),
            ([0, 0, 12, 8, 3, 3], "1,0,10,1;0,1,11,6;1,6,10,7"),
            ([0, 0, 20, 12, 7, 5], "3,0,16,1;1,1,18,2;0,2,19,9;1,9,18,10;3,10,16,11"),
            ([0, 0, 16, 10, 8, 2], "1,0,14,1;0,1,15,8;1,8,14,9"),
            ([0, 0, 10, 10, 1, 1], "0,0,9,9"),
            ([0, 0, 10, 10, 2, 2], "1,0,8,1;0,1,9,8;1,8,8,9"),
            ([0, 0, 10, 10, -4, -4], "1,0,8,1;0,1,9,8;1,8,8,9"),
            ([12, 8, 0, 0, 4, 4], "1,0,10,1;0,1,11,6;1,6,10,7"),
            ([0, 0, 30, 20, 12, 8], "5,0,24,1;2,1,27,2;1,2,28,4;0,4,29,15;1,15,28,17;2,17,27,18;5,18,24,19"),
        ];
        for ([l, t, rr, b, w, h], want) in all {
            assert_eq!(round(l, t, rr, b, w, h), want, "{l},{t},{rr},{b} 角 {w}×{h}");
        }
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

    /// 真 Windows 2025 的 `Window/hugepoly_*`：坐标只留低 28 位，太高的、斜边太宽的建不出来
    #[test]
    fn far_away_polygons_wrap_like_28_4() {
        let made = |points: &[(i32, i32)]| Region::of_polygons(&[points], true).map(|r| r.bounds());
        let rect = |left, top, right, bottom| Some(Rect { left, top, right, bottom });
        let square = |n: i32| [(-n, -n), (n, -n), (n, n), (-n, n)];
        let half = |n: i32| [(0, 0), (n, 0), (n, 10), (0, 10)];
        let slope = |n: i32| [(-n, 0), (n, 0), (n, 20)];
        assert_eq!(made(&square(30000)), rect(-30000, -30000, 30000, 30000));
        assert_eq!(made(&square(0x333_3333)), rect(-0x333_3333, -0x333_3333, 0x333_3333, 0x333_3333));
        for n in [0x333_3334, 0x3ff_fffe, 0x7ff_ffff, 0x800_0005] {
            assert_eq!(made(&square(n)), None, "{n:#x}");
        }
        assert_eq!(made(&half(0x7ff_ffff)), rect(0, 0, 0x7ff_ffff, 10), "竖边再远也行");
        assert_eq!(made(&half(0x800_0005)), rect(-0x7ff_fffb, 0, 0, 10));
        assert_eq!(made(&slope(0x3ff_fffe)), rect(-0x3ff_fffe, 0, 0x3ff_fffe, 20));
        assert_eq!(made(&slope(0x7ff_fffe)), None);
        assert_eq!(made(&square(i32::MAX)), rect(-1, -1, 1, 1), "不会去扫四十亿行");
        assert_eq!(made(&slope(0x1000_0005)), rect(-5, 0, 5, 19));
        assert_eq!(made(&square(0x2000_0000)), rect(0, 0, 0, 0));
        assert_eq!(made(&[]), rect(0, 0, 0, 0));
    }
}
