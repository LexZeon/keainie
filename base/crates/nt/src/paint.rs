// SPDX-License-Identifier: MIT
//! 要画的地方和窗口的画面（ADR 0277）。
//!
//! - [`Update`]：一扇窗口还要画的地方（文档「InvalidateRect」「ValidateRect」「GetUpdateRect」），客户区坐标。
//!   真 Windows 记的是区域（一堆矩形），这里先记包住它们的最小矩形，GetUpdateRect 答的就是这个；
//!   去掉一块时只有整条边被盖住才缩（真 Windows 的 `Window/paint_validate_*`）。
//! - [`Surface`]：顶层窗口客户区的画面（一个像素 4 个字节，B、G、R、不用的一个，和 CoreGraphics 的
//!   32 位小端、alpha 不用的摆法一样），画过的地方记在 [`Surface::dirty`]，上屏时只传它。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::metrics::Rect;

/// 空矩形（宽或高不是正的）
pub fn is_empty(r: &Rect) -> bool {
    r.right <= r.left || r.bottom <= r.top
}

/// 两个矩形重叠的部分；不重叠的答空的（全是 0）
pub fn intersect(a: &Rect, b: &Rect) -> Rect {
    let r = Rect {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    if is_empty(&r) {
        Rect { left: 0, top: 0, right: 0, bottom: 0 }
    } else {
        r
    }
}

/// 挪 (`dx`, `dy`)
pub fn offset(r: &Rect, dx: i32, dy: i32) -> Rect {
    Rect { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
}

/// 两个都包进去；有一个空的就答另一个
fn bound(a: &Rect, b: &Rect) -> Rect {
    match (is_empty(a), is_empty(b)) {
        (true, _) => *b,
        (_, true) => *a,
        _ => a.union(*b),
    }
}

const EMPTY: Rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };

/// 一扇窗口还要画的地方
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    /// 包住要画的地方的最小矩形，客户区坐标；空的是不用画
    pub rect: Rect,
    /// 画以前要不要擦背景（InvalidateRect 的 bErase，有一次要就要；BeginPaint 发了 WM_ERASEBKGND 以后清掉）
    pub erase: bool,
    /// 上次擦背景程序答了 0（没擦）：下一次 BeginPaint 不再发 WM_ERASEBKGND 也报 fErase，报过就清；
    /// ValidateRect 不清它（真 Windows 的 `Window/paint_queue`：前一道题擦背景答 0，这一道只要画不要擦，fErase 还是 1）
    pub unerased: bool,
}

impl Default for Update {
    fn default() -> Update {
        Update { rect: EMPTY, erase: false, unerased: false }
    }
}

impl Update {
    /// 要不要画
    pub fn pending(&self) -> bool {
        !is_empty(&self.rect)
    }

    /// 加上要画的 `r`（已经裁到客户区里）；空的什么也不加，连擦不擦也不记
    pub fn invalidate(&mut self, r: Rect, erase: bool) {
        if is_empty(&r) {
            return;
        }
        self.rect = bound(&self.rect, &r);
        self.erase |= erase;
    }

    /// 去掉 `r`：盖住整个的清空；盖住整条边的那一段缩掉；只盖中间一块的，包住的矩形不变
    pub fn validate(&mut self, r: Rect) {
        let u = self.rect;
        if is_empty(&u) || is_empty(&intersect(&u, &r)) {
            return;
        }
        let rows = r.top <= u.top && r.bottom >= u.bottom;
        let columns = r.left <= u.left && r.right >= u.right;
        if rows && columns {
            self.clear();
            return;
        }
        let mut left = u;
        if rows {
            // 盖住了上下整条：左边那段或者右边那段去掉
            if r.left <= u.left {
                left.left = r.right;
            } else if r.right >= u.right {
                left.right = r.left;
            }
        } else if columns {
            if r.top <= u.top {
                left.top = r.bottom;
            } else if r.bottom >= u.bottom {
                left.bottom = r.top;
            }
        }
        self.rect = left;
    }

    /// 都画了：不用画、不用擦（没擦的记号留着，[`Update::unerased`]）
    pub fn clear(&mut self) {
        self.rect = EMPTY;
        self.erase = false;
    }
}

/// 一种画法（文档「PatBlt」的光栅操作，只做了不用来源的这几种）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// 涂成这个颜色（COLORREF：0x00BBGGRR）
    Color(u32),
    /// 每个像素反过来（DSTINVERT）
    Invert,
    /// 和这个颜色异或（PATINVERT）
    Xor(u32),
}

/// COLORREF（0x00BBGGRR）换成画面里的一个像素（内存里 B、G、R、不用，小端读成 0xFFRRGGBB）
pub fn pixel(color: u32) -> u32 {
    let (r, g, b) = (color & 0xff, (color >> 8) & 0xff, (color >> 16) & 0xff);
    0xff00_0000 | r << 16 | g << 8 | b
}

/// 顶层窗口客户区的画面
#[derive(Clone, Debug)]
pub struct Surface {
    pub width: i32,
    pub height: i32,
    /// 一行行从上往下，一个像素一个 u32（[`pixel`]）
    pub pixels: Vec<u32>,
    /// 上次上屏以后画过的地方；空的是没画过
    pub dirty: Rect,
}

impl Surface {
    /// 新的画面，全是白的（程序还没画以前 Mac 那边显示的）
    pub fn new(width: i32, height: i32) -> Surface {
        let (w, h) = (width.max(0), height.max(0));
        Surface { width: w, height: h, pixels: vec![pixel(0xff_ffff); (w as usize) * (h as usize)], dirty: EMPTY }
    }

    /// 改大小：重叠的那块留着，新出来的是白的，整个算画过
    pub fn resize(&mut self, width: i32, height: i32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        let mut next = Surface::new(width, height);
        let (w, h) = (self.width.min(next.width) as usize, self.height.min(next.height) as usize);
        for row in 0..h {
            let from = row * self.width as usize;
            let to = row * next.width as usize;
            next.pixels[to..to + w].copy_from_slice(&self.pixels[from..from + w]);
        }
        next.dirty = Rect { left: 0, top: 0, right: next.width, bottom: next.height };
        *self = next;
    }

    /// 整个画面的矩形
    pub fn bounds(&self) -> Rect {
        Rect { left: 0, top: 0, right: self.width, bottom: self.height }
    }

    /// 在 `r`（画面坐标，裁到画面里）照 `fill` 画，记下画过的地方
    pub fn fill(&mut self, r: Rect, fill: Fill) {
        let r = intersect(&r, &self.bounds());
        if is_empty(&r) {
            return;
        }
        let width = self.width as usize;
        for row in r.top as usize..r.bottom as usize {
            let line = &mut self.pixels[row * width + r.left as usize..row * width + r.right as usize];
            match fill {
                Fill::Color(color) => line.fill(pixel(color)),
                Fill::Invert => line.iter_mut().for_each(|p| *p = 0xff00_0000 | !*p & 0x00ff_ffff),
                Fill::Xor(color) => {
                    let x = pixel(color) & 0x00ff_ffff;
                    line.iter_mut().for_each(|p| *p ^= x);
                }
            }
        }
        self.dirty = bound(&self.dirty, &r);
    }

    /// 拿走画过的地方（上屏时），之后又是没画过
    pub fn take_dirty(&mut self) -> Option<Rect> {
        let dirty = std::mem::replace(&mut self.dirty, EMPTY);
        (!is_empty(&dirty)).then_some(dirty)
    }

    /// (`x`, `y`) 那个像素的 COLORREF；画面外的答 None
    pub fn color_at(&self, x: i32, y: i32) -> Option<u32> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        let p = self.pixels[(y * self.width + x) as usize];
        Some((p >> 16) & 0xff | (p & 0xff00) | (p & 0xff) << 16)
    }
}

/// 放回来的缓冲：是第几次的样子、像素
type Returned = Arc<Mutex<Vec<(u64, Vec<u32>)>>>;

/// 上屏用的几块缓冲（ADR 0277）。摆上去的那块要等 Mac 放掉才回来（[`Frames::giver`]）；回来的缓冲只补它以后变过的地方，
/// 太旧的（比记着的几次还早）、大小不对的整块重拷
#[derive(Default)]
pub struct Frames {
    width: i32,
    height: i32,
    /// 第几次上屏
    generation: u64,
    /// 最近几次上屏各变了哪里
    history: VecDeque<(u64, Rect)>,
    returned: Returned,
}

/// 记几次变过的地方
const HISTORY: usize = 8;

/// 一块要摆上去的缓冲
#[derive(Debug)]
pub struct Frame {
    /// 第几次上屏的样子（交还时带回来）
    pub generation: u64,
    pub pixels: Vec<u32>,
    /// 这次拷了几个像素（量用）
    pub copied: usize,
}

impl Frames {
    /// 画面画过 `dirty`（[`Surface::take_dirty`]）：答一块和画面一样的缓冲
    pub fn next(&mut self, surface: &Surface, dirty: Rect) -> Frame {
        let size = (surface.width as usize) * (surface.height as usize);
        let mut returned = std::mem::take(&mut *self.returned.lock().unwrap_or_else(PoisonError::into_inner));
        if (surface.width, surface.height) != (self.width, self.height) {
            (self.width, self.height) = (surface.width, surface.height);
            self.history.clear();
            returned.clear();
        }
        self.generation += 1;
        self.history.push_back((self.generation, intersect(&dirty, &surface.bounds())));
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
        // 最新的那块要补的最少
        returned.retain(|(_, pixels)| pixels.len() == size);
        returned.sort_by_key(|(generation, _)| *generation);
        let oldest = self.history.front().map_or(u64::MAX, |(g, _)| *g);
        let reuse = returned.pop().filter(|(generation, _)| generation + 1 >= oldest);
        self.returned.lock().unwrap_or_else(PoisonError::into_inner).extend(returned);
        let Some((since, mut pixels)) = reuse else {
            return Frame { generation: self.generation, pixels: surface.pixels.clone(), copied: size };
        };
        let width = surface.width as usize;
        let mut copied = 0;
        for (_, r) in self.history.iter().filter(|(g, _)| *g > since) {
            for row in r.top as usize..r.bottom as usize {
                let range = row * width + r.left as usize..row * width + r.right as usize;
                copied += range.len();
                pixels[range.clone()].copy_from_slice(&surface.pixels[range]);
            }
        }
        Frame { generation: self.generation, pixels, copied }
    }

    /// 交还缓冲用的（Mac 放掉画面时在别的线程上叫）
    pub fn giver(&self) -> impl Fn(u64, Vec<u32>) + Send + Sync + Clone + 'static {
        let returned = Arc::clone(&self.returned);
        move |generation, pixels| {
            let mut returned = returned.lock().unwrap_or_else(PoisonError::into_inner);
            // 留两块就够（一块在屏幕上、一块在拷）；多的扔掉
            if returned.len() < 2 {
                returned.push((generation, pixels));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    #[test]
    fn invalidating_two_pieces_bounds_them() {
        let mut u = Update::default();
        assert!(!u.pending());
        u.invalidate(rect(10, 10, 30, 20), false);
        u.invalidate(rect(100, 50, 120, 80), true);
        assert_eq!(u.rect, rect(10, 10, 120, 80));
        assert!(u.erase);
        u.invalidate(rect(5, 5, 5, 50), false);
        assert_eq!(u.rect, rect(10, 10, 120, 80), "空的不算");
    }

    #[test]
    fn validating_shrinks_only_whole_edges() {
        let whole = rect(0, 0, 200, 100);
        let after = |r: Rect| {
            let mut u = Update::default();
            u.invalidate(whole, true);
            u.validate(r);
            u
        };
        assert_eq!(after(rect(0, 0, 100, 100)).rect, rect(100, 0, 200, 100), "左半");
        assert_eq!(after(rect(100, 0, 200, 100)).rect, rect(0, 0, 100, 100), "右半");
        assert_eq!(after(rect(0, 0, 200, 50)).rect, rect(0, 50, 200, 100), "上半");
        assert_eq!(after(rect(50, 25, 150, 75)).rect, whole, "中间一块：包住的不变");
        let all = after(rect(-10, -10, 300, 300));
        assert!(!all.pending());
        assert!(!all.erase, "都去掉了也不用擦");
        let mut kept = Update { unerased: true, ..Update::default() };
        kept.invalidate(whole, true);
        kept.validate(whole);
        assert!(kept.unerased, "没擦的记号 ValidateRect 不清");
        assert_eq!(after(rect(300, 300, 400, 400)).rect, whole, "不挨着的不动");
    }

    #[test]
    fn filling_marks_dirty_and_clips() {
        let mut s = Surface::new(4, 3);
        assert_eq!(s.color_at(0, 0), Some(0xff_ffff));
        assert_eq!(s.take_dirty(), None);
        s.fill(rect(1, 1, 10, 2), Fill::Color(0x00_00ff));
        assert_eq!(s.color_at(1, 1), Some(0x00_00ff), "红");
        assert_eq!(s.color_at(3, 1), Some(0x00_00ff));
        assert_eq!(s.color_at(0, 1), Some(0xff_ffff));
        assert_eq!(s.pixels[5], 0xffff_0000, "内存里 B G R：红在第三个字节");
        assert_eq!(s.take_dirty(), Some(rect(1, 1, 4, 2)), "裁到画面里");
        assert_eq!(s.take_dirty(), None);
        s.fill(rect(0, 0, 1, 1), Fill::Invert);
        assert_eq!(s.color_at(0, 0), Some(0));
        s.fill(rect(0, 0, 1, 1), Fill::Xor(0x12_3456));
        assert_eq!(s.color_at(0, 0), Some(0x12_3456));
    }

    #[test]
    fn frames_copy_only_what_changed_since_they_left() {
        let mut s = Surface::new(10, 10);
        let mut frames = Frames::default();
        let give = frames.giver();
        s.fill(rect(0, 0, 10, 10), Fill::Color(0x11));
        let dirty = s.take_dirty().unwrap();
        let first = frames.next(&s, dirty);
        assert_eq!(first.copied, 100, "头一次整块拷");
        s.fill(rect(2, 2, 4, 4), Fill::Color(0x22));
        let dirty = s.dirty;
        let second = frames.next(&s, dirty);
        assert_eq!(second.copied, 100, "第一块还在屏幕上，没回来");
        give(first.generation, first.pixels);
        s.take_dirty();
        s.fill(rect(5, 5, 6, 6), Fill::Color(0x33));
        let dirty = s.take_dirty().unwrap();
        let third = frames.next(&s, dirty);
        assert_eq!(third.copied, 4 + 1, "第一块回来了：补上第二次、第三次变的");
        assert_eq!(third.pixels, s.pixels);
        give(second.generation, second.pixels);
        give(third.generation, third.pixels);
        s.fill(rect(0, 0, 1, 1), Fill::Invert);
        let dirty = s.take_dirty().unwrap();
        let fourth = frames.next(&s, dirty);
        assert_eq!(fourth.copied, 1, "挑最新的那块");
        assert_eq!(fourth.pixels, s.pixels);
        s.resize(5, 5);
        let dirty = s.take_dirty().unwrap();
        let fifth = frames.next(&s, dirty);
        assert_eq!((fifth.copied, fifth.pixels.len()), (25, 25), "改了大小整块拷");
    }

    #[test]
    fn resizing_keeps_the_overlap() {
        let mut s = Surface::new(2, 2);
        s.fill(rect(0, 0, 1, 1), Fill::Color(0));
        s.take_dirty();
        s.resize(3, 1);
        assert_eq!((s.width, s.height, s.pixels.len()), (3, 1, 3));
        assert_eq!(s.color_at(0, 0), Some(0));
        assert_eq!(s.color_at(2, 0), Some(0xff_ffff));
        assert_eq!(s.take_dirty(), Some(rect(0, 0, 3, 1)));
    }
}
