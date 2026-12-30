// SPDX-License-Identifier: LGPL-2.1-or-later
//! 缩放拷贝的算法（ADR 0282；文档「StretchBlt」「SetStretchBltMode」）：一个方向上目标、来源怎么摆正、来源出界怎么裁、
//! 目标每一点取来源哪一点、缩小时几个来源点怎么合成一点。每一条都照真 Windows 的答案（`w_stretch.h`，2022、2025 一字不差）。
//!
//! - 挑哪一点：目标第 i 点取来源第 ⌊(i + ½) × 来源 ÷ 目标⌋ 点，就是它盖住的那一段中间那一点；放大时几种缩放方式都这样
//!   （Window/stretch_wide、stretch_up_modes）。缩小时只少一个点的（8→7、3→2、2→1，横竖都是）不一样：取 ⌊i × 来源 ÷ 目标⌋，
//!   就是去掉最后一点（Window/stretch_pick 十四种比例、tall）。
//! - 缩小时几个点怎么合：COLORONCOLOR 只要挑的那一点；BLACKONWHITE 把上一个挑的点后面到这一个挑的点按位「与」、WHITEONBLACK
//!   按位「或」（挑的点后面、下一段前面的那几点不要；Window/stretch_combine_1、_2、stretch_shrink）。HALFTONE 取盖住那一块的平均、
//!   往下取整：整数倍缩小和真 Windows 一样（4→1、2→1、竖着 2→1），别的比例真 Windows 用的是带负瓣的滤波（4→3 的值超出来源的范围），
//!   还没照着做。
//! - 负的宽高：两边都负的当都不翻（起点挪到起点 + 长度）；只有一边负的，那一边从 起点 + 长度 + 1 到 起点、翻过来（Window/stretch_mirror）。
//!   StretchDIBits 两边都负的也各从 起点 + 长度 + 1 起（StretchRow/both、both_over）。
//! - 来源出界：在摆正以后的坐标里裁来源，目标照比例从同一头裁掉，再在裁剩的里面重新对应（Window/stretch_rop 的 past、
//!   stretch_mirror 的 src：来源右边出界、来源是翻过的，裁掉的还是目标右边那一截）。

use crate::metrics::Rect;
use crate::paint::{intersect, is_empty, Surface};

/// 文档「SetStretchBltMode」的几种方式
pub const BLACKONWHITE: u16 = 1;
pub const WHITEONBLACK: u16 = 2;
pub const COLORONCOLOR: u16 = 3;
pub const HALFTONE: u16 = 4;

/// Window/stretch_mirror：一边为负时连起点一起翻，两边为负时都挪到左端。
/// 起点、长度和末端都可能越过 i32，先用 i64 算完偏移和裁剪。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: i64,
    len: i64,
}

impl Span {
    fn end(self) -> i64 {
        self.start + self.len
    }
}

fn normalize(dst: i32, dst_len: i32, src: i64, src_len: i32, dib: bool) -> Option<(Span, Span, bool)> {
    if dst_len == 0 || src_len == 0 {
        return None;
    }
    let flip = (dst_len < 0) != (src_len < 0);
    let span = |start: i64, len: i32| {
        let len = i64::from(len);
        Span { start: start + if len < 0 { len + i64::from(flip || dib) } else { 0 }, len: len.abs() }
    };
    Some((span(dst.into(), dst_len), span(src, src_len), flip))
}

/// Window/stretch_rop 的 past：先求交集，两头各按原比例裁。相交时裁掉的长度
/// 不超过来源长度，乘目标长度最多 2 的 62 次方。
fn clip_source(dst: Span, src: Span, low: i32, high: i32) -> Option<(Span, Span)> {
    let start = src.start.max(i64::from(low));
    let end = src.end().min(i64::from(high));
    if end <= start {
        return None;
    }
    let scale = |cut: i64| cut * dst.len / src.len;
    let left = scale(start - src.start);
    let right = scale(src.end() - end);
    let dst = Span { start: dst.start + left, len: dst.len - left - right };
    Some((dst, Span { start, len: end - start }))
}

/// Window/stretch_mirror、stretch_dibits：先摆正，按来源边界裁完再定两轴的取样比例。
pub struct Mapping {
    dst: [Span; 2],
    src: [Span; 2],
    flip: [bool; 2],
}

pub struct Clipped {
    pub read: Rect,
    pub place: Rect,
    pub axes: (Axis, Axis),
}

fn rect([x, y]: [Span; 2]) -> Rect {
    let edge = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Rect { left: edge(x.start), top: edge(y.start), right: edge(x.end()), bottom: edge(y.end()) }
}

impl Mapping {
    /// 两块都是左、上、宽、高。目标先加上 DC 原点，来源的原点等 [`Self::clip_dc`] 再加。
    pub fn new(to: [i32; 4], from: [i32; 4], origin: (i32, i32)) -> Option<Self> {
        Self::between(to, from, from[1].into(), origin, false)
    }

    /// StretchDIBits：来源的纵坐标从图的下边数，带着高的正负先换成从上边数，再摆正（StretchRow/over_from）
    pub fn new_dib(to: [i32; 4], from: [i32; 4], origin: (i32, i32), height: i32) -> Option<Self> {
        Self::between(to, from, i64::from(height) - i64::from(from[1]) - i64::from(from[3]), origin, true)
    }

    fn between(to: [i32; 4], from: [i32; 4], top: i64, origin: (i32, i32), dib: bool) -> Option<Self> {
        let (mut dx, sx, horizontal) = normalize(to[0], to[2], from[0].into(), from[2], dib)?;
        let (mut dy, sy, vertical) = normalize(to[1], to[3], top, from[3], dib)?;
        dx.start += i64::from(origin.0);
        dy.start += i64::from(origin.1);
        Some(Self { dst: [dx, dy], src: [sx, sy], flip: [horizontal, vertical] })
    }

    /// 不用来源的光栅操作、同尺寸不翻转的 BitBlt 用原目标。
    pub fn place(&self) -> Rect {
        rect(self.dst)
    }

    pub fn copy_origin(&self) -> Option<(i64, i64)> {
        let same = self.flip == [false; 2] && self.src[0].len == self.dst[0].len && self.src[1].len == self.dst[1].len;
        same.then_some((self.src[0].start, self.src[1].start))
    }

    pub fn clip_dc(mut self, origin: (i32, i32), bounds: Rect) -> Option<Clipped> {
        self.src[0].start += i64::from(origin.0);
        self.src[1].start += i64::from(origin.1);
        self.clip(bounds, false)
    }

    /// Window/sc_draw_half：缩一格也取中点。
    pub fn clip_dib(self, width: i32, height: i32) -> Option<Clipped> {
        self.clip(Rect { left: 0, top: 0, right: width, bottom: height }, true)
    }

    fn clip(self, bounds: Rect, middle: bool) -> Option<Clipped> {
        let one = |i: usize, low, high| {
            let (dst, src) = clip_source(self.dst[i], self.src[i], low, high)?;
            let axis = Axis {
                from: i32::try_from(src.len).ok()?,
                to: i32::try_from(dst.len).ok()?,
                flip: self.flip[i],
                middle,
            };
            Some((dst, src, axis))
        };
        let (dx, sx, x) = one(0, bounds.left, bounds.right)?;
        let (dy, sy, y) = one(1, bounds.top, bounds.bottom)?;
        Some(Clipped { read: rect([sx, sy]), place: rect([dx, dy]), axes: (x, y) })
    }
}

/// Window/memdc_blt、dib_to_device：同尺寸时，先把来源边界移到目标坐标求交，
/// 再移回去取图。距离可能比 i32 还大，不能对 i32::MIN 取负。
pub fn copy_rects(place: Rect, bounds: Rect, source: Rect, dx: i64, dy: i64) -> Option<(Rect, Rect)> {
    // 两个 i32 坐标最远也只差 u32::MAX。
    if dx.unsigned_abs().max(dy.unsigned_abs()) > u64::from(u32::MAX) {
        return None;
    }
    let shift = |r: Rect, x: i64, y: i64| {
        let span = |a, b, by| Span { start: i64::from(a) + by, len: i64::from(b) - i64::from(a) };
        rect([span(r.left, r.right, x), span(r.top, r.bottom, y)])
    };
    let visible = intersect(&intersect(&place, &bounds), &shift(source, -dx, -dy));
    (!is_empty(&visible)).then(|| (visible, shift(visible, dx, dy)))
}

/// 一个方向的对应：来源 `from` 个点画成目标 `to` 个点，`flip` 是翻过来
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub from: i32,
    pub to: i32,
    pub flip: bool,
    /// 总是取中间那点：StretchDIBits、AlphaBlend、TransparentBlt 这些。StretchBlt 少一个点的时候丢的是最后一个
    /// （`Window/stretch_tall` 的 4to3；`Window/sc_draw_half` 的 dibits、alpha 是 3 变 2，取第 0、2 点）
    pub middle: bool,
}

impl Axis {
    /// 目标第 `i` 点取来源第几点（0 起）
    pub fn pick(&self, i: i32) -> i32 {
        self.turn(self.straight(i))
    }

    /// 不管翻不翻，目标第 `i` 点挑的是来源第几点
    fn straight(&self, i: i32) -> i32 {
        let (i, from, to) = (i64::from(i), i64::from(self.from), i64::from(self.to));
        let s = if from - to == 1 && !self.middle { i * from / to } else { (2 * i + 1) * from / (2 * to) };
        (s as i32).min(self.from - 1)
    }

    /// BLACKONWHITE、WHITEONBLACK 缩小时目标第 `i` 点合的来源那一段 [头, 尾)：上一个挑的点后面到这一个挑的点
    /// （放大时只有挑的那一点）
    pub fn group(&self, i: i32) -> (i32, i32) {
        let hi = self.straight(i) + 1;
        let lo = match (self.shrinks(), i) {
            (false, _) => hi - 1,
            (true, 0) => 0,
            (true, _) => self.straight(i - 1) + 1,
        };
        self.span(lo.min(hi - 1), hi)
    }

    /// HALFTONE 缩小时目标第 `i` 点盖住的来源那一块 [头, 尾)（放大时只有挑的那一点）
    pub fn area(&self, i: i32) -> (i32, i32) {
        if !self.shrinks() {
            let s = self.straight(i);
            return self.span(s, s + 1);
        }
        let (from, to) = (i64::from(self.from), i64::from(self.to));
        let lo = (i64::from(i) * from / to) as i32;
        let hi = ((i64::from(i + 1) * from + to - 1) / to) as i32;
        self.span(lo, hi.max(lo + 1).min(self.from))
    }

    /// 不翻时的 [头, 尾) 换成翻过来的
    fn span(&self, lo: i32, hi: i32) -> (i32, i32) {
        if self.flip {
            (self.from - hi, self.from - lo)
        } else {
            (lo, hi)
        }
    }

    fn turn(&self, s: i32) -> i32 {
        if self.flip {
            self.from - 1 - s
        } else {
            s
        }
    }

    fn shrinks(&self) -> bool {
        self.to < self.from
    }
}

/// Window/stretch_wide、stretch_up_modes、stretch_dibits：两个方向都不缩小时，
/// 每个目标点都只看来源的一点。横向原宽或两倍宽的 SRCCOPY 可直接写画面，省掉整张放大图。
pub struct Enlargement<'a> {
    source: &'a [u32],
    stride: usize,
    double: bool,
    y: Axis,
    part: Rect,
}

impl<'a> Enlargement<'a> {
    /// 来源已经是快照。横向镜像、其他宽度、要合并几行的仍走 stretch。
    pub fn new(source: &'a [u32], x: Axis, y: Axis, part: Rect) -> Option<Self> {
        if x.flip
            || x.from <= 0
            || y.from <= 0
            || y.shrinks()
            || (x.to != x.from && x.from.checked_mul(2) != Some(x.to))
            || is_empty(&part)
            || part.left < 0
            || part.top < 0
            || part.right > x.to
            || part.bottom > y.to
            || source.len() < x.from as usize * y.from as usize
        {
            return None;
        }
        Some(Self { source, stride: x.from as usize, double: x.to != x.from, y, part })
    }

    /// 同 Surface::blt，放不下时不画。纵向仍按原图的中点规则取行，横向从裁剪前的坐标算起。
    pub fn draw(&self, surface: &mut Surface, at: Rect) {
        if intersect(&at, &surface.bounds()) != at
            || at.width() != self.part.width()
            || at.height() != self.part.height()
        {
            return;
        }
        let (left, right) = (self.part.left as usize, self.part.right as usize);
        let stride = surface.width as usize;
        for (row, dst) in (self.part.top..self.part.bottom).zip(at.top..at.bottom) {
            let start = self.y.pick(row) as usize * self.stride;
            let line = &self.source[start..start + self.stride];
            let offset = dst as usize * stride + at.left as usize;
            let out = &mut surface.pixels[offset..offset + (right - left)];
            if self.double {
                // 奇数列开头只剩上一对的后半，结尾也可能只剩半对。
                let (first, rest) = out.split_at_mut(left % 2);
                first.fill(line[left / 2]);
                let (pairs, last) = rest.as_chunks_mut::<2>();
                for (pair, &p) in pairs.iter_mut().zip(&line[left.div_ceil(2)..]) {
                    *pair = [p, p];
                }
                last.fill(line[(right - 1) / 2]);
            } else {
                out.copy_from_slice(&line[left..right]);
            }
        }
        surface.touch(at);
    }
}

/// 把来源（`x.from × y.from` 个点，一行行从上往下）缩放到目标 `x.to × y.to` 里的 `part` 那一块（目标里的坐标），
/// 放进 `out`（先清空，一行行从上往下）。像素是 `0xAARRGGBB`，答案的不用的那个字节是 0xFF
pub fn stretch(source: &[u32], x: Axis, y: Axis, mode: u16, part: Rect, out: &mut Vec<u32>) {
    out.clear();
    let (w, h) = (part.right - part.left, part.bottom - part.top);
    if w <= 0 || h <= 0 || source.len() < (x.from as usize) * (y.from as usize) {
        return;
    }
    out.reserve(w as usize * h as usize);
    // Window/stretch_pick、stretch_combine_1、_2、stretch_shrink：宽度减半时，
    // 第 i 点取 2i+1，合点时恰好用 2i、2i+1。StretchBlt 的 2→1 只取第 0 点，仍走通用算法。
    if !x.flip
        && x.to.checked_mul(2) == Some(x.from)
        && (x.to > 1 || x.middle)
        && matches!(mode, BLACKONWHITE | WHITEONBLACK | COLORONCOLOR)
    {
        let stride = x.from as usize;
        let left = part.left as usize * 2;
        let right = part.right as usize * 2;
        let pairs = |row: i32| {
            let start = row as usize * stride;
            source[start + left..start + right].as_chunks::<2>().0
        };
        for row in part.top..part.bottom {
            if mode == COLORONCOLOR {
                out.extend(pairs(y.pick(row)).iter().map(|p| p[1]));
                continue;
            }
            // 纵向仍按原来的组取行。与、或可交换次序，先在首行合并相邻两点，
            // 后面的行接着合到刚写的这一行，不用每个目标点都从首行找起。
            let (top, bottom) = y.group(row);
            let start = out.len();
            let combine = |a, b| if mode == BLACKONWHITE { a & b } else { a | b };
            out.extend(pairs(top).iter().map(|&[a, b]| combine(a, b)));
            for r in top + 1..bottom {
                for (dst, &[a, b]) in out[start..].iter_mut().zip(pairs(r)) {
                    *dst = combine(*dst, combine(a, b));
                }
            }
        }
        return;
    }
    stretch_columns(source, x, y, mode, part, out);
}

/// 任意比例的逐列取样。调用者已检查来源、清空并预留了目标缓冲。
fn stretch_columns(source: &[u32], x: Axis, y: Axis, mode: u16, part: Rect, out: &mut Vec<u32>) {
    let combine = matches!(mode, BLACKONWHITE | WHITEONBLACK | HALFTONE) && (x.shrinks() || y.shrinks());
    let stride = x.from as usize;
    if !combine {
        let columns: Vec<usize> = (part.left..part.right).map(|i| x.pick(i) as usize).collect();
        for row in part.top..part.bottom {
            let line = &source[y.pick(row) as usize * stride..][..stride];
            out.extend(columns.iter().map(|&c| line[c]));
        }
        return;
    }
    let range = |a: &Axis, i: i32| if mode == HALFTONE { a.area(i) } else { a.group(i) };
    let columns: Vec<(usize, usize)> = (part.left..part.right)
        .map(|i| {
            let (lo, hi) = range(&x, i);
            (lo as usize, hi as usize)
        })
        .collect();
    for row in part.top..part.bottom {
        let (top, bottom) = range(&y, row);
        let lines = (top as usize..bottom as usize).map(|r| &source[r * stride..][..stride]);
        for &(left, right) in &columns {
            let mut pixels = lines.clone().flat_map(|line| line[left..right].iter().copied());
            let p = match mode {
                BLACKONWHITE => pixels.fold(0xffff_ffff, |a, p| a & p),
                WHITEONBLACK => pixels.fold(0, |a, p| a | p),
                _ => {
                    let (mut sum, mut n) = ([0u64; 3], 0u64);
                    for p in pixels.by_ref() {
                        sum[0] += u64::from(p & 0xff);
                        sum[1] += u64::from(p >> 8 & 0xff);
                        sum[2] += u64::from(p >> 16 & 0xff);
                        n += 1;
                    }
                    let n = n.max(1);
                    (sum[0] / n) as u32 | ((sum[1] / n) as u32) << 8 | ((sum[2] / n) as u32) << 16
                }
            };
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Window/stretch_wide、stretch_tall、stretch_up_modes：放大都取中点。用原先逐点挑选再拷的
    // 路做对照，穷举横向裁剪（含只剩半对像素）、上下翻和非整数倍纵向放大。
    #[test]
    fn direct_rows_match_stretch_then_copy() -> Result<(), &'static str> {
        let source: Vec<u32> = (0..21u32).map(|n| n.wrapping_mul(0x8123_4567)).collect();
        let mut pixels = Vec::new();
        for width in [7, 14] {
            let x = Axis { from: 7, to: width, flip: false, middle: true };
            for (height, flip) in [(3, false), (5, true), (6, false)] {
                let y = Axis { from: 3, to: height, flip, middle: true };
                for left in 0..width {
                    for right in left + 1..=width {
                        let part = Rect { left, top: 1, right, bottom: height };
                        let at = Rect { left: 2, top: 1, right: 2 + part.width(), bottom: height };
                        let mut expected = Surface::blank(17, 7, 0x9988_7766);
                        let mut actual = Surface::blank(17, 7, 0x9988_7766);
                        stretch(&source, x, y, BLACKONWHITE, part, &mut pixels);
                        assert!(expected.blt(at, &pixels, 0, 0xcc));
                        Enlargement::new(&source, x, y, part).ok_or("应能按行画")?.draw(&mut actual, at);
                        assert_eq!(actual.pixels, expected.pixels, "{x:?} {y:?} {part:?}");
                        assert_eq!(actual.take_dirty(), Some(at));
                    }
                }
            }
        }
        Ok(())
    }

    // 同 Surface::blt：写入时才发现目标已缩小，整块放不下就不动。来源不足也不能读。
    #[test]
    fn direct_rows_require_matching_bounds() -> Result<(), &'static str> {
        let x = Axis { from: 3, to: 6, flip: false, middle: false };
        let y = Axis { from: 2, to: 4, flip: false, middle: false };
        let part = Rect { left: 0, top: 0, right: 6, bottom: 4 };
        let source = [1; 6];
        assert!(Enlargement::new(&source[..5], x, y, part).is_none());
        assert!(Enlargement::new(&source, Axis { flip: true, ..x }, y, part).is_none());
        assert!(Enlargement::new(&source, x, Axis { to: 1, ..y }, Rect { bottom: 1, ..part }).is_none());
        let copy = Enlargement::new(&source, x, y, part).ok_or("应能按行画")?;
        for (w, h) in [(5, 4), (6, 3)] {
            let mut s = Surface::blank(w, h, 7);
            let before = s.pixels.clone();
            copy.draw(&mut s, part);
            assert_eq!(s.pixels, before);
            assert_eq!(s.take_dirty(), None);
        }
        Ok(())
    }

    // Window/stretch_pick、stretch_combine_1、_2、stretch_shrink：按行合点和逐列查表要完全相同，
    // 包括裁到中段、上下翻转、只剩一对点和最高字节不为零的情况。
    #[test]
    fn half_width_matches_columns_after_clipping() {
        let source: Vec<u32> = (0..100u32).map(|i| i.wrapping_mul(0x9e37_79b9) ^ i.rotate_left(11)).collect();
        let (mut out, mut expected) = (Vec::new(), Vec::new());
        let spans = |n: i32| (0..n).flat_map(move |a| (a + 1..=n).map(move |b| (a, b)));
        let mut check = |x: Axis, y: Axis| {
            for (left, right) in spans(x.to) {
                for (top, bottom) in spans(y.to) {
                    let part = Rect { left, top, right, bottom };
                    for mode in [BLACKONWHITE, WHITEONBLACK, COLORONCOLOR] {
                        expected.clear();
                        stretch_columns(&source, x, y, mode, part, &mut expected);
                        stretch(&source, x, y, mode, part, &mut out);
                        assert_eq!(out, expected, "{x:?} {y:?} {part:?} {mode}");
                    }
                }
            }
        };
        for middle in [false, true] {
            for width in [1, 2, 5] {
                let x = Axis { from: width * 2, to: width, flip: false, middle };
                for (from, to) in [(2, 1), (4, 2), (5, 3), (5, 5), (3, 5), (10, 2)] {
                    for flip in [false, true] {
                        check(x, Axis { from, to, flip, middle });
                    }
                }
            }
        }
    }

    fn picks(from: i32, to: i32) -> Vec<i32> {
        let a = Axis { from, to, flip: false, middle: false };
        (0..to).map(|i| a.pick(i)).collect()
    }

    #[test]
    fn enlarging_takes_the_middle_of_what_each_point_covers() {
        // 真 Windows 的 Window/stretch_wide、stretch_tall
        assert_eq!(picks(8, 16), [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7]);
        assert_eq!(picks(8, 12), [0, 1, 1, 2, 3, 3, 4, 5, 5, 6, 7, 7]);
        assert_eq!(picks(3, 8), [0, 0, 0, 1, 1, 2, 2, 2]);
        assert_eq!(picks(5, 7), [0, 1, 1, 2, 3, 3, 4]);
        assert_eq!(picks(4, 7), [0, 0, 1, 2, 2, 3, 3]);
        assert_eq!(picks(2, 4), [0, 0, 1, 1]);
        // 缩小（Window/stretch_pick）
        let shrinks: [(i32, i32, &[i32]); 16] = [
            (2, 1, &[0]),
            (3, 1, &[1]),
            (4, 1, &[2]),
            (8, 1, &[4]),
            (3, 2, &[0, 1]),
            (4, 2, &[1, 3]),
            (5, 2, &[1, 3]),
            (5, 3, &[0, 2, 4]),
            (6, 4, &[0, 2, 3, 5]),
            (7, 3, &[1, 3, 5]),
            (8, 3, &[1, 4, 6]),
            (8, 5, &[0, 2, 4, 5, 7]),
            (8, 7, &[0, 1, 2, 3, 4, 5, 6]),
            (7, 2, &[1, 5]),
            (4, 3, &[0, 1, 2]),
            (8, 6, &[0, 2, 3, 4, 6, 7]),
        ];
        for (from, to, want) in shrinks {
            assert_eq!(picks(from, to), want, "{from}→{to}");
        }
        let flipped = Axis { from: 8, to: 8, flip: true, middle: false };
        assert_eq!((0..8).map(|i| flipped.pick(i)).collect::<Vec<_>>(), [7, 6, 5, 4, 3, 2, 1, 0]);
    }

    #[test]
    fn negative_sizes_and_clipping_follow_windows() {
        let s = |start, len| Span { start, len };
        // Window/stretch_mirror：目标从 8 往左 8 个是 1～8；来源从 8 往左是 1～8；两边都负的是 0～7、不翻
        assert_eq!(normalize(8, -8, 0, 8, false), Some((s(1, 8), s(0, 8), true)));
        assert_eq!(normalize(7, -8, 0, 8, false), Some((s(0, 8), s(0, 8), true)));
        assert_eq!(normalize(0, 8, 8, -8, false), Some((s(0, 8), s(1, 8), true)));
        assert_eq!(normalize(8, -8, 8, -8, false), Some((s(0, 8), s(0, 8), false)));
        assert_eq!(normalize(8, -8, 8, -8, true), Some((s(1, 8), s(1, 8), false)), "StretchRow/both");
        assert_eq!(normalize(0, 0, 0, 8, false), None);
        // 来源 1～8 出界一点（位图宽 8）：裁成 1～7，目标从右边裁掉一点，翻过来是 7、6……1
        let (d, src) = clip_source(s(0, 8), s(1, 8), 0, 8).unwrap();
        assert_eq!((d, src), (s(0, 7), s(1, 7)));
        let a = Axis { from: src.len as i32, to: d.len as i32, flip: true, middle: false };
        assert_eq!((0..7).map(|i| src.start + i64::from(a.pick(i))).collect::<Vec<_>>(), [7, 6, 5, 4, 3, 2, 1]);
        // Window/stretch_rop 的 past：来源 6～9 放大两倍，只剩 6、7，目标前 4 点
        assert_eq!(clip_source(s(0, 8), s(6, 4), 0, 8), Some((s(0, 4), s(6, 2))));
        assert_eq!(clip_source(s(0, 8), s(9, 4), 0, 8), None);
    }

    // Window/stretch_mirror、stretch_rop：从已知左边和宽度反推四种带符号的参数。
    // 逐点数有多少来源越过左、右边界，纵轴另核 DIB 从下边数的坐标。
    #[test]
    fn clipped_mirrors() -> Result<(), &'static str> {
        let bounds = Rect { left: 0, top: 0, right: 4, bottom: 4 };
        let square = |start, len| Rect { left: start, top: start, right: start + len, bottom: start + len };
        let mut cases = 0;
        for start in -7..=7 {
            for n in 1..=7 {
                let before = (start..start + n).filter(|&x| x < 0).count() as i32;
                let after = (start..start + n).filter(|&x| x >= 4).count() as i32;
                let count = n - before - after;
                for width in 1..=6 {
                    for (sign, other) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                        let flip = sign != other;
                        for dib in [false, true] {
                            cases += 1;
                            let origin = |x, len, direction| {
                                if direction == 1 {
                                    x
                                } else {
                                    x + len - i32::from(flip || dib)
                                }
                            };
                            let to = [origin(3, width, sign), origin(-2, width, sign), width * sign, width * sign];
                            let map = if dib {
                                let (x, high) = (origin(start, n, other), n * other);
                                Mapping::new_dib(to, [x, 4 - x - high, high, high], (-1, 4), 4)
                            } else {
                                let (x, y) = (origin(start - 2, n, other), origin(start + 3, n, other));
                                Mapping::new(to, [x, y, n * other, n * other], (-1, 4))
                            };
                            let map = map.ok_or("摆正")?;
                            assert_eq!(map.place(), square(2, width));
                            let block = if dib { map.clip_dib(4, 4) } else { map.clip_dc((2, -3), bounds) };
                            if count == 0 {
                                assert!(block.is_none());
                                continue;
                            }
                            let block = block.ok_or("交集丢失")?;
                            let left = before * width / n;
                            let kept = width - left - after * width / n;
                            assert_eq!(block.read, square(start + before, count));
                            assert_eq!(block.place, square(2 + left, kept));
                            for a in [block.axes.0, block.axes.1] {
                                assert_eq!((a.from, a.to, a.flip, a.middle), (count, kept, flip, dib));
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 5040);
        Ok(())
    }

    // Window/memdc_blt、dib_to_device：反向挪回原图，两个交集必须等宽。
    #[test]
    fn wide_copy_offsets() {
        let line = |left, right| Rect { left, top: 0, right, bottom: 1 };
        let a = line(0, 4);
        let b = line(i32::MIN, i32::MIN + 4);
        let dx = i64::from(i32::MIN);
        assert_eq!(copy_rects(a, a, b, dx, 0), Some((a, b)));
        assert_eq!(copy_rects(b, b, a, -dx, 0), Some((b, a)));
        assert_eq!(copy_rects(a, a, a, dx, 0), None);
        assert_eq!(copy_rects(a, a, a, 0, i64::MIN), None);
        assert_eq!(copy_rects(a, a, a, -1, 0), Some((line(1, 4), line(0, 3))));
    }

    #[test]
    fn combining_takes_what_follows_the_last_pick() {
        let groups = |from, to| {
            let a = Axis { from, to, flip: false, middle: false };
            (0..to).map(|i| a.group(i)).collect::<Vec<_>>()
        };
        // Window/stretch_combine_1、_2：8→3 合 {0,1}、{2,3,4}、{5,6}，2→1 只有 {0}，3→1 是 {0,1}
        assert_eq!(groups(8, 3), [(0, 2), (2, 5), (5, 7)]);
        assert_eq!(groups(2, 1), [(0, 1)]);
        assert_eq!(groups(3, 1), [(0, 2)]);
        assert_eq!(groups(3, 2), [(0, 1), (1, 2)]);
        assert_eq!(groups(4, 8)[..3], [(0, 1), (0, 1), (1, 2)], "放大只有挑的那一点");
        let flipped = Axis { from: 8, to: 3, flip: true, middle: false };
        assert_eq!((0..3).map(|i| flipped.group(i)).collect::<Vec<_>>(), [(6, 8), (3, 6), (1, 3)]);
        let a = Axis { from: 4, to: 3, flip: false, middle: false };
        assert_eq!((0..3).map(|i| a.area(i)).collect::<Vec<_>>(), [(0, 2), (1, 3), (2, 4)]);
    }

    #[test]
    fn shrinking_combines_by_mode() {
        // Window/stretch_shrink：A、B、C、D 四点缩成两点
        let (a, b, c, d) = (0xfff0_0f55u32, 0xff3c_c3aa, 0xff80_8080, 0xff01_0203);
        let source = [a, b, c, d];
        let x = Axis { from: 4, to: 2, flip: false, middle: false };
        let y = Axis { from: 1, to: 1, flip: false, middle: false };
        let whole = Rect { left: 0, top: 0, right: 2, bottom: 1 };
        let mut out = Vec::new();
        stretch(&source, x, y, BLACKONWHITE, whole, &mut out);
        assert_eq!(out, [0xff30_0300, 0xff00_0000]);
        stretch(&source, x, y, WHITEONBLACK, whole, &mut out);
        assert_eq!(out, [0xfffc_cfff, 0xff81_8283]);
        stretch(&source, x, y, COLORONCOLOR, whole, &mut out);
        assert_eq!(out, [b, d]);
        // 2→1 三种都只要第一点（Window/stretch_shrink 的 1、2、3）
        let one = Axis { from: 2, to: 1, flip: false, middle: false };
        for mode in [BLACKONWHITE, WHITEONBLACK, COLORONCOLOR] {
            stretch(&source[..2], one, y, mode, Rect { left: 0, top: 0, right: 1, bottom: 1 }, &mut out);
            assert_eq!(out, [a], "方式 {mode}");
        }
        // HALFTONE 4→1 是四点的平均（Window/stretch_halftone：60556B）
        let four = Axis { from: 4, to: 1, flip: false, middle: false };
        stretch(&source, four, y, HALFTONE, Rect { left: 0, top: 0, right: 1, bottom: 1 }, &mut out);
        assert_eq!(out, [0x006b_5560], "平均出来的最高字节是 0");
        // HALFTONE 两点合一点是平均、往下取整（Window/stretch_shrink 的 4）
        let two = Axis { from: 2, to: 1, flip: false, middle: false };
        stretch(&source[..2], two, y, HALFTONE, Rect { left: 0, top: 0, right: 1, bottom: 1 }, &mut out);
        assert_eq!(out, [0x0096_697f]);
        // 只要一部分：放大两倍以后的第 1～2 点
        let up = Axis { from: 4, to: 8, flip: false, middle: false };
        stretch(&source, up, y, COLORONCOLOR, Rect { left: 1, top: 0, right: 3, bottom: 1 }, &mut out);
        assert_eq!(out, [a, b]);
    }
}
