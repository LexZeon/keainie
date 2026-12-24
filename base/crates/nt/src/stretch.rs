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
//! - 来源出界：在摆正以后的坐标里裁来源，目标照比例从同一头裁掉，再在裁剩的里面重新对应（Window/stretch_rop 的 past、
//!   stretch_mirror 的 src：来源右边出界、来源是翻过的，裁掉的还是目标右边那一截）。

use crate::metrics::Rect;

/// 文档「SetStretchBltMode」的几种方式
pub const BLACKONWHITE: u16 = 1;
pub const WHITEONBLACK: u16 = 2;
pub const COLORONCOLOR: u16 = 3;
pub const HALFTONE: u16 = 4;

/// 一个方向上一段：起点和长度（长度大于 0）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: i32,
    pub len: i32,
}

impl Span {
    pub fn end(&self) -> i32 {
        self.start + self.len
    }
}

/// 一个方向上目标、来源摆正：答（目标那段、来源那段、翻不翻）。长度有一个是 0 答 None（什么都不画）
pub fn normalize(dst: i32, dst_len: i32, src: i32, src_len: i32) -> Option<(Span, Span, bool)> {
    if dst_len == 0 || src_len == 0 {
        return None;
    }
    let span = |start: i32, len: i32| Span { start, len };
    Some(match (dst_len < 0, src_len < 0) {
        (true, true) => (span(dst + dst_len, -dst_len), span(src + src_len, -src_len), false),
        (true, false) => (span(dst + dst_len + 1, -dst_len), span(src, src_len), true),
        (false, true) => (span(dst, dst_len), span(src + src_len + 1, -src_len), true),
        (false, false) => (span(dst, dst_len), span(src, src_len), false),
    })
}

/// 来源裁到 `low..high` 里，目标照比例从同一头裁掉；什么都不剩答 None
pub fn clip_source(dst: Span, src: Span, low: i32, high: i32) -> Option<(Span, Span)> {
    let cut_low = (low - src.start).max(0);
    let cut_high = (src.end() - high).max(0);
    let left = src.len - cut_low - cut_high;
    if left <= 0 {
        return None;
    }
    let scale = |cut: i32| (i64::from(cut) * i64::from(dst.len) / i64::from(src.len)) as i32;
    let (dst_low, dst_high) = (scale(cut_low), scale(cut_high));
    let dst_left = dst.len - dst_low - dst_high;
    if dst_left <= 0 {
        return None;
    }
    Some((Span { start: dst.start + dst_low, len: dst_left }, Span { start: src.start + cut_low, len: left }))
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

/// 把来源（`x.from × y.from` 个点，一行行从上往下）缩放到目标 `x.to × y.to` 里的 `part` 那一块（目标里的坐标），
/// 放进 `out`（先清空，一行行从上往下）。像素是 `0xAARRGGBB`，答案的不用的那个字节是 0xFF
pub fn stretch(source: &[u32], x: Axis, y: Axis, mode: u16, part: Rect, out: &mut Vec<u32>) {
    out.clear();
    let (w, h) = (part.right - part.left, part.bottom - part.top);
    if w <= 0 || h <= 0 || source.len() < (x.from as usize) * (y.from as usize) {
        return;
    }
    out.reserve(w as usize * h as usize);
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
        assert_eq!(normalize(8, -8, 0, 8), Some((s(1, 8), s(0, 8), true)));
        assert_eq!(normalize(7, -8, 0, 8), Some((s(0, 8), s(0, 8), true)));
        assert_eq!(normalize(0, 8, 8, -8), Some((s(0, 8), s(1, 8), true)));
        assert_eq!(normalize(8, -8, 8, -8), Some((s(0, 8), s(0, 8), false)));
        assert_eq!(normalize(0, 0, 0, 8), None);
        // 来源 1～8 出界一点（位图宽 8）：裁成 1～7，目标从右边裁掉一点，翻过来是 7、6……1
        let (d, src) = clip_source(s(0, 8), s(1, 8), 0, 8).unwrap();
        assert_eq!((d, src), (s(0, 7), s(1, 7)));
        let a = Axis { from: src.len, to: d.len, flip: true, middle: false };
        assert_eq!((0..7).map(|i| src.start + a.pick(i)).collect::<Vec<_>>(), [7, 6, 5, 4, 3, 2, 1]);
        // Window/stretch_rop 的 past：来源 6～9 放大两倍，只剩 6、7，目标前 4 点
        assert_eq!(clip_source(s(0, 8), s(6, 4), 0, 8), Some((s(0, 4), s(6, 2))));
        assert_eq!(clip_source(s(0, 8), s(9, 4), 0, 8), None);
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
