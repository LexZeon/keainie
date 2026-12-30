// SPDX-License-Identifier: LGPL-2.1-or-later
//! 区域（ADR 0289；文档「Regions」「CombineRgn」「GetRegionData」）：一组不重叠的矩形，照真 Windows 的样子排——
//! 先按上下分成一条条带，同一条带里的矩形一样高、从左到右、不重叠也不挨着；上下挨着的两条带横向一模一样就并成一条
//! （`GetRegionData` 读回来的就是这些矩形，`Window/rgn_*` 的答案）。
//!
//! 取交集时用矩形直接裁每一块，或两边按带一起往下走，再接相同的带。其他合并把两个区域所有的上下边排好，一段段看两边各有哪几截横线，
//! 算出这一段的横线，再和上一段比，一样就接上去。转过的裁剪一行就是一条带，几万个矩形的也有，所以只看两边碰得到的那几行，
//! 一段里从排好的地方二分找起，花的时间照条带数算。

use crate::metrics::Rect;
use crate::paint::{intersect, is_empty};
use crate::xform::{round, Xform};
use std::borrow::Cow;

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

/// 一段横线，和左右两条竖边各从哪一行起
type Open = (Span, [i32; 2]);

/// 上面的带到 `y` 为止、`below` 从 `y` 起（没有的那边是空的）：横边和到头的竖边写进 `out`，左右对得上的竖边接着走。
/// 只有一边的横边分开算：上下错开、只碰着一个角的，那个角还是顶点。
fn close(out: &mut Vec<[(i32, i32); 2]>, y: i32, above: &[Open], below: &[Span]) -> Vec<Open> {
    let spans: Vec<Span> = above.iter().map(|open| open.0).collect();
    for keep in [|a: bool, b: bool| a && !b, |a: bool, b: bool| !a && b] {
        out.extend(combine_spans(&spans, below, keep).into_iter().map(|(l, r)| [(l, y), (r, y)]));
    }
    let mut going: Vec<Open> = below.iter().map(|&span| (span, [y, y])).collect();
    for &((l, r), [left, right]) in above {
        match below.binary_search_by_key(&l, |span| span.0) {
            Ok(i) => going[i].1[0] = left,
            Err(_) => out.push([(l, left), (l, y)]),
        }
        match below.binary_search_by_key(&r, |span| span.1) {
            Ok(i) => going[i].1[1] = right,
            Err(_) => out.push([(r, right), (r, y)]),
        }
    }
    going
}

/// `a` 在 `rows` 那几行里的一段
fn both_rows(a: Rect, rows: Rect) -> Rect {
    Rect { top: rows.top, bottom: rows.bottom, ..a }
}

impl Region {
    /// 文档「DPI virtualization」：换完再合并，缩小时窄条可能消失。
    pub fn in_scale(&self, from: i32, to: i32) -> Self {
        if from == to {
            return self.clone();
        }
        Self::from_vec(self.rects.iter().map(|r| r.in_scale(from, to)).collect())
    }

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
        Self::from_list(Cow::Borrowed(list))
    }

    /// 和 [`Self::from_rects`] 一样，解码、缩放或镜像刚写出来的数组可以就地用。
    pub fn from_vec(rects: Vec<Rect>) -> Region {
        Self::from_list(Cow::Owned(rects))
    }

    /// 真 Windows 的 Window/rgn_ext_create、rgn_touching：跨带的按所有上下边切开再合，同一带里相接的并成一段。
    /// 读回来的通常已经分带，镜像只把每条带的左右次序倒过来。先核对上下边，能按带合的就不用给每个矩形建一个区域。
    fn from_list(list: Cow<'_, [Rect]>) -> Region {
        let same_rows = |a: &Rect, b: &Rect| a.top == b.top && a.bottom == b.bottom;
        let mut last: Option<&Rect> = None;
        for r in list.iter().filter(|r| !is_empty(r)) {
            if last.is_some_and(|q| q.bottom > r.top && !same_rows(q, r)) {
                return Self::union_all(
                    list.iter().filter(|r| !is_empty(r)).map(|r| Region { rects: vec![*r] }).collect(),
                );
            }
            last = Some(r);
        }
        if last.is_none() {
            return Self::empty();
        }
        let mut rects = list.into_owned();
        rects.retain(|r| !is_empty(r));
        for band in rects.chunk_by_mut(same_rows) {
            if !band.is_sorted_by_key(|r| r.left) {
                band.sort_unstable_by_key(|r| r.left);
            }
        }
        rects.dedup_by(|next, last| {
            if last.top != next.top || last.right < next.left {
                return false;
            }
            last.right = last.right.max(next.right);
            true
        });
        Self::from_bands(rects)
    }

    /// 已经分带，带内排好且不相接。缩放、裁剪之后相邻两带可能变得一样。
    fn from_bands(mut rects: Vec<Rect>) -> Region {
        Self::join_bands(&mut rects);
        // 几万块缩到只剩几块的，不让窗口一直占着原来那一大块。
        if rects.len() < rects.capacity() / 2 {
            rects.shrink_to_fit();
        }
        Region { rects }
    }

    /// Window/rgn_stack_same、rgn_stack_wider：上下挨着且整条带一模一样才接。
    fn extend_band(last: &mut [Rect], band: &[Rect]) -> bool {
        let (Some(prev), Some(first)) = (last.first(), band.first()) else { return false };
        if prev.bottom != first.top
            || last.len() != band.len()
            || last.iter().zip(band).any(|(a, b)| a.left != b.left || a.right != b.right)
        {
            return false;
        }
        for r in last {
            r.bottom = first.bottom;
        }
        true
    }

    /// 上一条在 previous..written，还没看的从 start 起；写到的地方不会超过刚读完的那条。
    fn join_bands(rects: &mut Vec<Rect>) {
        let (mut previous, mut written, mut start) = (0, 0, 0);
        while start < rects.len() {
            let first = rects[start];
            let mut end = start + 1;
            while end < rects.len() && rects[end].top == first.top {
                end += 1;
            }
            let (done, rest) = rects.split_at_mut(start);
            if !Self::extend_band(&mut done[previous..written], &rest[..end - start]) {
                if written != start {
                    rects.copy_within(start..end, written);
                }
                previous = written;
                written += end - start;
            }
            start = end;
        }
        rects.truncate(written);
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
        Region { rects: self.rects.iter().map(|r| r.moved(dx, dy)).collect() }
    }

    /// 换成从 (`x`, `y`) 量起的（[`Rect::seen_from`]）
    pub fn seen_from(&self, x: i32, y: i32) -> Region {
        Region { rects: self.rects.iter().map(|r| r.seen_from(x, y)).collect() }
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
        if mode == RGN_AND {
            return Some(match (&self.rects[..], &other.rects[..]) {
                ([r], _) => other.clipped(*r),
                (_, [r]) => self.clipped(*r),
                _ => self.intersect_bands(other),
            });
        }
        Some(self.sweep(other, keep))
    }

    /// 文档「CombineRgn」的 RGN_AND，真 Windows 的 Window/clip_intersect_simple_after_hole、
    /// clip_intersect_keeps_hole：裁短不会改变带内的左右次序，也不会填上空隙，只需重接上下带。
    fn clipped(&self, window: Rect) -> Region {
        let mut rows = self.in_rows((window.top, window.bottom));
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return Self::empty() };
        if rows.len() == self.rects.len() && window.top <= first.top && window.bottom >= last.bottom {
            // 窗口可能盖住整个区域时才查外框。只有一条带的看两头就够。
            let bounds = if first.top == last.top { first.union(*last) } else { self.bounds() };
            let visible = intersect(&bounds, &window);
            if is_empty(&visible) {
                return Self::empty();
            }
            if visible == bounds {
                return self.clone();
            }
        }
        if first.top == last.top {
            // 只碰到一条带，左右边也排好了，跳过窗口两旁的整段。
            rows = &rows[rows.partition_point(|r| r.right <= window.left)..];
            rows = &rows[..rows.partition_point(|r| r.left < window.right)];
        }
        let rects = rows.iter().map(|r| intersect(r, &window)).filter(|r| !is_empty(r)).collect();
        Self::from_bands(rects)
    }

    /// 文档「CombineRgn」的 RGN_AND、Window/rgn_combine_and：只留下两边都有的部分。
    /// 上下和左右都已排好。谁先到下边就换谁的带，一条高带可以和另一边的多条矮带相交。
    fn intersect_bands(&self, other: &Region) -> Region {
        let ([a0, .., a1], [b0, .., b1]) = (&self.rects[..], &other.rects[..]) else {
            return Self::empty();
        };
        // 先排掉碰不到的行，否则光是取下一条带就可能白看几万块。
        let rows = (a0.top.max(b0.top), a1.bottom.min(b1.bottom));
        if rows.0 >= rows.1 {
            return Self::empty();
        }
        let same_band = |a: &Rect, b: &Rect| a.top == b.top;
        let mut left = self.in_rows(rows).chunk_by(same_band);
        let mut right = other.in_rows(rows).chunk_by(same_band);
        let (mut a, mut b) = (left.next(), right.next());
        let mut out = Vec::new();
        let mut previous = 0;
        while let (Some(x @ [p, ..]), Some(y @ [q, ..])) = (a, b) {
            if p.top < q.bottom && q.top < p.bottom {
                let start = out.len();
                Self::intersect_row(x, y, &mut out);
                if start != out.len() {
                    // Window/rgn_stack_same：立刻接高，免得长带反复裁出一样的几千块都留在数组里。
                    let (done, band) = out.split_at_mut(start);
                    if Self::extend_band(&mut done[previous..], band) {
                        out.truncate(start);
                    } else {
                        previous = start;
                    }
                }
            }
            if p.bottom <= q.bottom {
                a = left.next();
            }
            if q.bottom <= p.bottom {
                b = right.next();
            }
        }
        Region { rects: out }
    }

    /// 同一条带里的横段两两有空隙，取交集后仍有空隙。先跳到可能相交的第一段，再按右端从左到右走。
    fn intersect_row(mut a: &[Rect], mut b: &[Rect], out: &mut Vec<Rect>) {
        let (Some(first), Some(second)) = (a.first(), b.first()) else { return };
        if first.right <= second.left {
            a = &a[a.partition_point(|r| r.right <= second.left)..];
        } else if second.right <= first.left {
            b = &b[b.partition_point(|r| r.right <= first.left)..];
        }
        while let (Some(x), Some(y)) = (a.first(), b.first()) {
            let piece = intersect(x, y);
            if !is_empty(&piece) {
                out.push(piece);
            }
            if x.right <= y.right {
                a = &a[1..];
            }
            if y.right <= x.right {
                b = &b[1..];
            }
        }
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
        let inner = self.pared(width, |by| (by, 0)).pared(height, |by| (0, by));
        self.sweep(&inner, |a, b| a && !b)
    }

    /// 一个方向上两头各缩 `by`：缩过 n 的再往两边各挪 n 以内取共有的，就是缩了 2n（宽给到 20 亿也只要三十来步，farfuzz.c）
    fn pared(&self, by: i32, way: fn(i32) -> (i32, i32)) -> Region {
        let (mut out, mut done) = (self.clone(), 0);
        while done < by && !out.is_empty() {
            let step = done.max(1).min(by - done);
            let (x, y) = way(step);
            out = out.sweep(&out.offset(x, y), |a, b| a && b).sweep(&out.seen_from(x, y), |a, b| a && b);
            done += step;
        }
        out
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
        let wrap = crate::xform::low28;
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

    /// 轮廓的每一条边（两头的点）：上下带对得上的竖边接成一条，中间没有顶点
    fn sides(&self) -> Vec<[(i32, i32); 2]> {
        let (mut out, mut open, mut end) = (Vec::new(), Vec::new(), i32::MIN);
        for band in self.rects.chunk_by(|a, b| a.top == b.top) {
            if band[0].top != end {
                open = close(&mut out, end, &open, &[]);
            }
            let spans: Vec<Span> = band.iter().map(|r| (r.left, r.right)).collect();
            open = close(&mut out, band[0].top, &open, &spans);
            end = band[0].bottom;
        }
        close(&mut out, end, &open, &[]);
        out
    }

    /// 照变换摆（文档「ExtCreateRegion」「XFORM」）；放不下的答 None。真 Windows 2025（RegionTurn、ExtRegion）：
    /// - 变的是整个区域的轮廓，不是一块一块：挨着的几块中间没有顶点，照 ALTERNATE 填。
    /// - 顶点只乘缩放和转的四个数，取到 1/16 再取整（[`crate::xform::round`]），连起来以后在整数点上取样。
    /// - 平移另外取整，正好一半的往远离 0 的那边；挪出 28 位的绕回来。
    pub fn transformed(&self, map: &Xform) -> Option<Region> {
        const FAR: f64 = (1 << 27) as f64;
        let point = |(x, y): (i32, i32)| {
            let (x, y) = Xform { dx: 0.0, dy: 0.0, ..*map }.apply((x.into(), y.into()));
            (x.abs() <= FAR && y.abs() <= FAR).then(|| (round(x), round(y)))
        };
        let out = if map.upright() || (map.m11 == 0.0 && map.m22 == 0.0) {
            // 横平竖直的一块还是一块，先后次序不变，换两个角就行，不用描轮廓
            let mut rects = Vec::with_capacity(self.rects.len());
            for r in &self.rects {
                let ((x, y), (u, v)) = (point((r.left, r.top))?, point((r.right, r.bottom))?);
                rects.push(upright(Rect { left: x, top: y, right: u, bottom: v }));
            }
            Self::from_vec(rects)
        } else {
            let mut edges = Vec::new();
            for [a, b] in self.sides() {
                let [a, b] = [point(a)?, point(b)?].map(|(x, y)| (i64::from(x), i64::from(y)));
                edges.extend(edge(a, b));
            }
            // 斜边一行一块，和 of_polygons 一样太高的不做
            if edges.iter().any(|(a, b, _)| b.1 - a.1 > i64::from(i32::MAX / 20)) {
                return None;
            }
            Self::scan_edges(edges, 1, false, (i32::MIN, i32::MAX))
        };
        let shift = |v: f64| (v.abs() < f64::from(i32::MAX)).then(|| (v.round() as i32) << 4 >> 4);
        let (dx, dy) = (shift(map.dx)?, shift(map.dy)?);
        let r = out.bounds();
        let fits = |v: i32, d: i32| (-(1 << 27)..1 << 27).contains(&(i64::from(v) + i64::from(d)));
        (fits(r.left, dx) && fits(r.right, dx) && fits(r.top, dy) && fits(r.bottom, dy)).then(|| out.offset(dx, dy))
    }

    /// 几个多边形（一个像素是 `unit`）在整数点上取样
    fn scan<P: ExactSizeIterator<Item = (i64, i64)> + Clone>(
        polys: impl Iterator<Item = P>,
        unit: i64,
        winding: bool,
        rows: (i32, i32),
    ) -> Region {
        let edges = polys.flat_map(|poly| poly.clone().zip(poly.cycle().skip(1))).filter_map(|(a, b)| edge(a, b));
        Self::scan_edges(edges.collect(), unit, winding, rows)
    }

    /// 同 [`Region::scan`]，给的是边
    fn scan_edges(mut edges: Vec<Edge>, unit: i64, winding: bool, rows: (i32, i32)) -> Region {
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

/// 从 `a` 走到 `b` 的边；横的不要
fn edge(a: (i64, i64), b: (i64, i64)) -> Option<Edge> {
    match a.1.cmp(&b.1) {
        std::cmp::Ordering::Less => Some((a, b, 1)),
        std::cmp::Ordering::Greater => Some((b, a, -1)),
        std::cmp::Ordering::Equal => None,
    }
}

/// 坐标夹在 i32 里
fn clamp(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// 两组横线（`b` 可以重叠、不排）照合法合起来，挨着的并成一段
fn combine_spans(a: &[Span], b: &[Span], keep: fn(bool, bool) -> bool) -> Vec<Span> {
    // 每个端点：在哪、两边各进去（1）还是出来（-1）；从左往右走一遍，数着自己在两边里面没有
    // Window/rgn_ext_create 这样的交错矩形仍要逐带扫。两边的端点一起排，只用一份数组。
    let mut ends = Vec::with_capacity((a.len() + b.len()) * 2);
    for (spans, da, db) in [(a, 1, 0), (b, 0, 1)] {
        for &(left, right) in spans {
            ends.push((left, da, db));
            ends.push((right, -da, -db));
        }
    }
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

    /// 边框宽给到头：缩没了就停，不照宽度一步步走（farfuzz.c）；洞边、斜角照旧
    #[test]
    fn a_frame_of_any_width_is_quick() {
        let hole = Region::rect(r(0, 0, 40, 30)).combine(&Region::rect(r(10, 10, 20, 20)), RGN_DIFF).unwrap();
        for (w, h) in [(1, 1), (3, 2), (4, 7), (5, 1)] {
            let near = |x: i32, y: i32| (x - w..=x + w).any(|a| (y - h..=y + h).any(|b| !hole.contains(a, b)));
            let frame = hole.frame(w, h);
            for (x, y) in (0..40).flat_map(|x| (0..30).map(move |y| (x, y))) {
                assert_eq!(frame.contains(x, y), hole.contains(x, y) && near(x, y), "{w}x{h} {x},{y}");
            }
        }
        assert_eq!(rects(&hole.frame(i32::MAX, 1)), rects(&hole));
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

    /// 真 Windows 2022、2025 的 Window/rgn_ext_create：上边一样但下边不齐，必须拆成几条带。
    #[test]
    fn crossing_rows_still_split_at_every_edge() {
        let cross = [r(8, 0, 9, 1), r(0, 0, 4, 4), r(2, 2, 6, 6)];
        let expected = [r(0, 0, 4, 1), r(8, 0, 9, 1), r(0, 1, 4, 2), r(0, 2, 6, 4), r(2, 4, 6, 6)];
        assert_eq!(Region::from_rects(&cross).rects(), expected);
        // 最后一块才跨带，前面已经合过的也要一起重算。
        let mut late = expected.to_vec();
        late.push(r(2, 2, 6, 6));
        assert_eq!(Region::from_rects(&late).rects(), expected);
        // 空的、反的不能隔开两块本来要一起算的矩形。
        let [a, b, c] = cross;
        assert_eq!(Region::from_vec(vec![a, b, r(0, 4, 1, 2), c]).rects(), expected);
    }

    /// Window/rgn_touching、rgn_stack_same、rgn_stack_wider：左右先并，上下要整条一样才并，隔空行不能接。
    #[test]
    fn only_identical_neighbouring_bands_join() {
        let mut list = vec![
            r(5, -2, 9, -1),
            r(1, -2, 3, -1),
            r(0, -2, 2, -1),
            r(0, -1, 3, 0),
            r(5, -1, 6, 0),
            r(6, -1, 9, 0),
            r(0, 0, 3, 1),
            r(5, 0, 9, 1),
            r(5, 0, 9, 1),
            r(0, 1, 3, 2),
            r(5, 1, 8, 2),
            r(4, 2, 4, 3),
            r(4, 2, 1, 3),
            r(1, 3, 4, 2),
            r(0, 3, 3, 4),
            r(5, 3, 8, 4),
        ];
        let want = [r(0, -2, 3, 1), r(5, -2, 9, 1), r(0, 1, 3, 2), r(5, 1, 8, 2), r(0, 3, 3, 4), r(5, 3, 8, 4)];
        for _ in 0..list.len() {
            assert_eq!(Region::from_rects(&list).rects(), want);
            list.rotate_left(1);
        }
    }

    /// Window/rgn_stack_same 和 rgn_touching 的边界只比较大小，不能拿两端相减。
    #[test]
    fn bands_do_not_need_to_subtract_far_edges() {
        let (low, high) = (i32::MIN, i32::MAX);
        let parts = [r(0, low, high, 0), r(low, low, 0, 0), r(low, 0, high, high)];
        assert_eq!(Region::from_rects(&parts).rects(), [r(low, low, high, high)]);
        assert!(Region::from_vec(vec![r(high, low, low, high), r(low, 1, high, 1)]).is_empty());
    }

    /// GetRegionData 的顺序原样送回时沿用已解码的数组。相同窄条并成一整块后不保留整份数组。
    #[test]
    fn decoded_bands_reuse_their_storage() {
        let parts: Vec<_> = (0..16384).map(|x| r(2 * x, 0, 2 * x + 1, 1)).collect();
        let buffer = parts.as_ptr();
        let region = Region::from_vec(parts);
        assert_eq!(region.rects().len(), 16384);
        assert_eq!(region.rects().as_ptr(), buffer);
        let stacked = Region::from_vec((0..16384).map(|y| r(0, y, 1, y + 1)).collect());
        assert_eq!(stacked.rects(), [r(0, 0, 1, 16384)]);
        assert!(stacked.rects.capacity() < 16384);
    }

    /// 和原来的两两取并集逐项比，包括 Shape/mirror 的逆序、缩小时消失的窄缝和整行。
    #[test]
    fn transformed_bands_match_pairwise_union() {
        let reference =
            |list: &[Rect]| Region::union_all(list.iter().filter(|r| !is_empty(r)).map(|&r| Region::rect(r)).collect());
        for width in 1..=12 {
            let mut list = Vec::new();
            for y in -6..6 {
                for x in (0..width).rev() {
                    let left = x * 4 + y % 2;
                    list.push(r(left, y, left + 3, y + 1));
                }
            }
            let region = Region::from_rects(&list);
            assert_eq!(region, reference(&list));
            let flipped: Vec<_> = list.iter().map(|q| r(48 - q.right, q.top, 48 - q.left, q.bottom)).collect();
            assert_eq!(crate::shape::mirrored(&region, 48), reference(&flipped));
            let scaled: Vec<_> = list.iter().map(|q| q.in_scale(2, 1)).collect();
            assert_eq!(region.in_scale(2, 1), reference(&scaled));
        }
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

    /// 真 Windows 的 Window/clip_intersect_simple_after_hole、clip_intersect_keeps_hole：
    /// 同一块挖过洞的底，裁窄后上下连成一块，裁宽时洞和两边都在。
    #[test]
    fn a_window_can_hide_or_keep_the_hole() -> Result<(), &'static str> {
        let hole = Region::rect(r(0, 0, 16, 8)).combine(&Region::rect(r(2, 2, 4, 4)), RGN_DIFF).ok_or("挖洞失败")?;
        let clip = |width| hole.combine(&Region::rect(r(0, 0, width, 8)), RGN_AND).ok_or("裁剪失败");
        assert_eq!(rects(&clip(2)?), [(0, 0, 2, 8)]);
        assert_eq!(rects(&clip(8)?), [(0, 0, 8, 2), (0, 2, 2, 4), (4, 2, 8, 4), (0, 4, 8, 8)]);
        Ok(())
    }

    /// Window/rgn_stack_same、rgn_stack_wider：核对整条带的接法和次序。三行三列任意取舍，
    /// 裁剪框可以伸出任何一边，两种参数次序都和逐带扫端点比。
    #[test]
    fn clipping_every_small_shape_matches_sweeping() {
        let mut windows = Vec::new();
        for left in -1..4 {
            for right in left + 1..=4 {
                for top in -1..4 {
                    for bottom in top + 1..=4 {
                        windows.push(Region::rect(r(left, top, right, bottom)));
                    }
                }
            }
        }
        for bits in 0..512 {
            let cells: Vec<_> =
                (0..9).filter(|i| bits & (1 << i) != 0).map(|i| r(i % 3, i / 3, i % 3 + 1, i / 3 + 1)).collect();
            let shape = Region::from_vec(cells);
            for window in &windows {
                let want = Some(shape.sweep(window, |a, b| a && b));
                assert_eq!(shape.combine(window, RGN_AND), want, "{shape:?} ∩ {window:?}");
                assert_eq!(window.combine(&shape, RGN_AND), want, "{window:?} ∩ {shape:?}");
            }
        }
    }

    /// Window/rgn_stack_same、rgn_touching：裁到同宽就要接高，横向刚碰到裁剪边的不算。
    #[test]
    fn clipping_long_bands_keeps_only_the_visible_pieces() -> Result<(), &'static str> {
        let steps = Region::from_vec((0..16384).map(|y| r(y % 2, y, y % 2 + 2, y + 1)).collect());
        let strip = steps.combine(&Region::rect(r(1, 0, 2, 16384)), RGN_AND).ok_or("裁竖条失败")?;
        assert_eq!(strip.rects(), [r(1, 0, 2, 16384)]);
        assert!(strip.rects.capacity() < 16);

        let row = Region::from_vec((0..16384).map(|x| r(4 * x, -2, 4 * x + 2, 5)).collect());
        let clip = |left, right| row.combine(&Region::rect(r(left, -1, right, 3)), RGN_AND).ok_or("裁横带失败");
        assert!(clip(32766, 32768)?.is_empty());
        assert_eq!(clip(32765, 32769)?.rects(), [r(32765, -1, 32766, 3), r(32768, -1, 32769, 3)]);
        Ok(())
    }

    /// Window/rgn_combine_and、rgn_stack_same、rgn_stack_wider：不只比每点，还要比读回的整条带。
    /// 三行三列的两份图任取，交集应当就是同时选中的格子。
    #[test]
    fn intersecting_every_pair_of_small_shapes() {
        let shapes: Vec<_> = (0..512)
            .map(|bits| {
                let cells =
                    (0..9).filter(|i| bits & (1 << i) != 0).map(|i| r(i % 3, i / 3, i % 3 + 1, i / 3 + 1)).collect();
                Region::from_vec(cells)
            })
            .collect();
        for (i, a) in shapes.iter().enumerate() {
            for (j, b) in shapes.iter().enumerate() {
                assert_eq!(a.combine(b, RGN_AND).as_ref(), shapes.get(i & j), "{a:?} ∩ {b:?}");
            }
        }
    }

    /// Window/rgn_touching、rgn_stack_same：窄条两侧刚好碰到的块都不算，跨过空行不能接。
    /// 一条长带先后遇到很多条短带，若每次裁出的横段都一样，不该一直攒在数组里。
    #[test]
    fn a_long_band_intersects_many_short_bands() -> Result<(), &'static str> {
        let wide = Region::from_vec((0..1024).map(|x| r(4 * x, -100, 4 * x + 2, 200)).collect());
        let short = Region::from_vec(
            (-120i32..220).filter(|&y| y != 0).map(|y| r(1022 + y.rem_euclid(2), y, 3072, y + 1)).collect(),
        );
        let want = wide.sweep(&short, |a, b| a && b);
        assert_eq!(want.rects().len(), 1024);
        for (a, b) in [(&wide, &short), (&short, &wide)] {
            let got = a.combine(b, RGN_AND).ok_or("裁长带失败")?;
            assert_eq!(got, want);
            assert!(got.rects.capacity() <= 4 * got.rects.len());
        }
        Ok(())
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

    /// 种子一样的真 Windows 答案（tools/nt-answers/regionturn），一种变换挑一题
    #[test]
    fn transforms_follow_windows() {
        let map = |[m11, m12, m21, m22, dx, dy]: [f64; 6]| Xform { m11, m12, m21, m22, dx, dy };
        let turned = |rects: &[Rect], m| Region::from_rects(rects).transformed(&map(m)).map(|region| region.rects);
        let one = [r(2, 3, 9, 8)];
        // move_12：平移 1.5 当 2，0.25 当 0
        assert_eq!(turned(&one, [1.0, 0.0, 0.0, 1.0, 1.5, 0.25]), Some(vec![r(4, 3, 11, 8)]));
        // turn_76：很扁，顶点取整以后中间断开几行
        let flat = [r(10, 4, 11, 5), r(9, 6, 10, 8), r(8, 8, 9, 10), r(7, 10, 9, 11), r(7, 11, 8, 13), r(6, 14, 7, 15)];
        assert_eq!(turned(&one, [0.38, -1.01, -0.75, 1.92, 72.0 / 7.0, 25.0 / 7.0]), Some(flat.to_vec()));
        // ExtRegion/slant、flat：带孔的描两圈，压扁的是空的
        let ring = [r(0, 0, 8, 2), r(0, 2, 2, 4), r(6, 2, 8, 4), r(0, 4, 8, 6)];
        let slant = [
            r(0, 0, 8, 1),
            r(1, 1, 9, 2),
            r(1, 2, 3, 3),
            r(7, 2, 9, 3),
            r(2, 3, 4, 4),
            r(8, 3, 10, 4),
            r(2, 4, 10, 5),
            r(3, 5, 11, 6),
        ];
        assert_eq!(turned(&ring, [1.0, 0.0, 0.5, 1.0, 0.0, 0.0]), Some(slant.to_vec()));
        assert_eq!(turned(&ring, [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]), Some(vec![]));
        // ExtRegion/past：挪出 28 位的绕回来
        assert_eq!(
            turned(&[r(0, 0, 7, 1)], [1.0, 0.0, 0.0, 1.0, 134_217_728.0, 0.0]),
            Some(vec![r(-134_217_728, 0, -134_217_721, 1)])
        );
    }
}
