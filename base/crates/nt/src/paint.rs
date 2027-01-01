// SPDX-License-Identifier: MIT
//! 要画的地方和窗口的画面（ADR 0277）。
//!
//! - [`Update`]：一扇窗口还要画的地方（文档「InvalidateRect」「ValidateRect」「GetUpdateRect」），客户区坐标。
//!   记的是区域（[`crate::region::Region`]，ADR 0289，真 Windows 的 `Window/update_rgn_*`）：GetUpdateRgn 答它，
//!   GetUpdateRect、BeginPaint 的 rcPaint 答包住它的最小矩形，BeginPaint 给的 DC 只画在它里面。
//! - [`Surface`]：顶层窗口客户区的画面（一个像素 4 个字节，B、G、R、不用的一个，和 CoreGraphics 的
//!   32 位小端、alpha 不用的摆法一样），画过的地方记在 [`Surface::dirty`]，上屏时只传它。底座自己存像素的位图也用它（ADR 0281）。
//! - [`ternary`]：文档「Ternary Raster Operations」的 256 种光栅操作（BitBlt、PatBlt 的第几种是 rop 的第 16～23 位，
//!   每一位是图案 P、来源 S、目标 D 那一位的一种组合答几），一次做全，不一种种写。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::metrics::Rect;
use crate::region::{Region, RGN_AND, RGN_DIFF, RGN_OR};
use crate::window::Near;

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

/// 挪 (`dx`, `dy`)（[`Rect::moved`]）
pub fn offset(r: &Rect, dx: i32, dy: i32) -> Rect {
    r.moved(dx, dy)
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    /// 要画的地方，客户区坐标；空的是不用画
    pub region: crate::region::Region,
    /// 画以前要不要擦背景（InvalidateRect 的 bErase，有一次要就要；BeginPaint 发了 WM_ERASEBKGND 以后清掉）
    pub erase: bool,
    /// 上次擦背景程序答了 0（没擦）：下一次 BeginPaint 不再发 WM_ERASEBKGND 也报 fErase，报过就清；
    /// ValidateRect 不清它（真 Windows 的 `Window/paint_queue`：前一道题擦背景答 0，这一道只要画不要擦，fErase 还是 1）
    pub unerased: bool,
    /// 边框也要画（父窗口显示时跟着看得见的子窗口，ADR 0290）：BeginPaint 先发 WM_NCPAINT 再擦背景，发了清掉
    /// （真 Windows 的 `Window/enable_show_pump`：子窗口的 WM_NCPAINT、WM_ERASEBKGND 都在它自己的 WM_PAINT 里）
    pub frame: bool,
    /// 边框要画的是哪块（窗口坐标，连客户区一起记，不裁）：None 是整个窗口，WM_NCPAINT 的 wParam 给 1；给区域的是挪了、改了大小、
    /// 换了边框的（真 Windows 2025 的 `Window/out_eat_size`、`out_eat_show`：前一个是区域，刚显示的是 1），标的时候没盖住整个窗口、
    /// 或者去掉过一块的（`Window/redraw_free_part`、`redraw_free_validate_part`）。`frame` 是 false 时也是 None
    pub border: Option<crate::region::Region>,
    /// 没有要画的地方也要一条 WM_PAINT（文档「RedrawWindow」的 RDW_INTERNALPAINT）
    pub internal: bool,
}

/// 一个子窗口显示、隐藏、挪了、改了大小、没了，都是屏幕坐标
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Change {
    /// 以前占的、现在占的（有形状的是形状那块，[`crate::window::Window::extent`]）；那时、这时看不见的是空的
    pub was: Region,
    pub now: Region,
    /// 现在占的里头，画面是从以前那里照搬过来的（文档「SetWindowPos」的 SWP_NOCOPYBITS：平时客户区的内容留着）
    pub kept: Region,
    /// 它带 WS_CLIPSIBLINGS
    pub clips: bool,
}

impl Change {
    /// 父窗口里哪一块要重画（真 Windows 2025 的 `Window/thr_uncover_*`）：以前占的、现在占的，去掉照搬过来的。
    /// 它带 WS_CLIPSIBLINGS 的，上面的兄弟占着的本来就没它的份，也去掉——`above` 头一个是以前在它上面的（只管旧地方），第二个是
    /// 现在在它上面的（只管新地方）：一次既换次序又挪的，两边不一样（`Order/*`，tools/nt-answers/repaint.c）。
    /// 父窗口又带 WS_CLIPCHILDREN（`parent_clips`）的，现在看得见的归它自己画
    pub fn bare(&self, parent_clips: bool, above: (Vec<Region>, Vec<Region>)) -> Region {
        let seen = |place: &Region, above: Vec<Region>| {
            let above = if self.clips { Region::union_all(above) } else { Region::empty() };
            place.combine(&above, RGN_DIFF).unwrap_or_default()
        };
        let (was, now) = (seen(&self.was, above.0), seen(&self.now, above.1));
        let own = if self.clips && parent_clips { now.clone() } else { Region::empty() };
        let away = own.combine(&self.kept, RGN_OR).unwrap_or_default();
        was.combine(&now, RGN_OR).and_then(|both| both.combine(&away, RGN_DIFF)).unwrap_or_default()
    }
}

/// 摆过的窗口（挪了、改了大小、换了边框），都是屏幕坐标：哪些画面照搬过来，哪些露出来要重画
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Landing {
    /// 照搬过来的，在落点上
    pub kept: Region,
    /// 以前占的、现在占的，去掉照搬过来的；本来就欠着要画的也在里头。落在窗口里的它要画、要擦，边框也画——WM_NCPAINT 的区域是整个这块，
    /// 连窗口外面的（`MovePaint/part_plain_far` 的 -300,-250 是它以前在的地方）
    pub bare: Region,
}

/// 照搬哪一块：落点上的矩形、从以前那里挪了多少
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Carried {
    pub to: Rect,
    pub by: (i32, i32),
}

/// 窗口摆过以后（文档「SetWindowPos」：平时客户区里还有用的内容搬到新的位置，不重画；真 Windows 2025 的 `MovePaint/*`、`MoveKid/*`、`MoveCut/*`）。
/// `seen`：以前看得见的那块——伸在父窗口外面的、上面的兄弟盖着的没有对的画面，搬过来也要重画（`MoveCut/bottom_up`、`over_clips`）；
/// `now`：现在看得见的；`carried`：照搬哪一块，不照搬的是 None；`pending`：本来就欠着的，跟着窗口挪过了，也不照搬（`MoveKid/part_plain_near`
/// 里父窗口也要画那一块）
pub fn landing(seen: &Region, now: &Region, carried: Option<Carried>, pending: &Region) -> Landing {
    let kept = carried.and_then(|Carried { to, by }| {
        let there = seen.offset(by.0, by.1).combine(now, RGN_AND)?.combine(&Region::rect(to), RGN_AND)?;
        there.combine(pending, RGN_DIFF)
    });
    let kept = kept.unwrap_or_default();
    let both = seen.combine(now, RGN_OR).unwrap_or_default();
    let bare = both.combine(&kept, RGN_DIFF).unwrap_or(both);
    Landing { kept, bare }
}

/// 真 Windows 2025 的 `Order/bottom_only`、`top_only` 和 `Window/zo_repaint_*_1`：
/// 互相裁剪的兄弟只换次序，以前和现在只有一边看得见的地方要重画，连换次序的窗口一起交给 [`share`] 分。
/// 一直被盖着的部分不算。混用裁剪或透明的还没有这组答案，答 None，留给原来的逐窗处理。
pub fn restacked(hwnd: u32, before: &[Near], after: &[Near]) -> Option<Region> {
    let visible = |order: &[Near]| {
        let at = order.iter().position(|w| w.hwnd == hwnd)?;
        let own = order.get(at)?.extent();
        if order.iter().any(|w| (!w.clips || w.see_through) && own.touches(w.window)) {
            return None;
        }
        let over = order.iter().take(at).filter(|w| own.touches(w.window)).map(Near::extent).collect();
        own.combine(&Region::union_all(over), RGN_DIFF)
    };
    visible(before)?.combine(&visible(after)?, crate::region::RGN_XOR)
}

/// 窗口里要重画的 `bare` 分给它自己和看得见的子窗口 `children`（从上往下，[`crate::window::Windows::children_near`]），答它自己的、每个子窗口的。
/// 它带 WS_CLIPCHILDREN（`clips`）的，带 WS_CLIPSIBLINGS 的子窗口把自己的拿走，下面的、它自己都不再画；别的重着画
/// （真 Windows 2025 的 `Window/thr_uncover_two*`、`thr_uncover_deep*`）。
///
/// 子窗口有形状的（文档「SetWindowRgn」）只拿形状里的；它不带 WS_CLIPCHILDREN、子窗口带 WS_CLIPSIBLINGS 的拿整个矩形里的
/// （`Shape/kid` 的 kid 是形状外面那块，`Window/wr_child` 的 kid 不带 WS_CLIPSIBLINGS，是空的）——画不到，只是多一条 WM_PAINT
pub fn share(mut bare: Region, clips: bool, children: &[Near]) -> (Region, Vec<Region>) {
    let mut parts = Vec::with_capacity(children.len());
    for child in children {
        if !bare.touches(child.window) {
            parts.push(Region::empty());
            continue;
        }
        let window = if clips || !child.clips { child.extent() } else { Region::rect(child.window) };
        parts.push(bare.combine(&window, RGN_AND).unwrap_or_default());
        if clips && child.clips {
            bare = bare.combine(&window, RGN_DIFF).unwrap_or_default();
        }
    }
    (bare, parts)
}

impl Update {
    /// 该不该来 WM_PAINT：有要画的地方，要一条空的，或者还欠着边框（客户区都 ValidateRect 掉了也照样来，真 Windows 2025 的
    /// `Window/out_valid_keeps_frame`、`redraw_free_valid`；没有边框的窗口去掉以后什么也不剩，不来）
    pub fn pending(&self) -> bool {
        !self.region.is_empty() || self.internal || self.owes_border()
    }

    /// 还欠着边框，也有要画的那块
    pub fn owes_border(&self) -> bool {
        self.frame && self.border.as_ref().is_none_or(|border| !border.is_empty())
    }

    /// 要擦、也有要擦的地方
    pub fn erases(&self) -> bool {
        self.erase && !self.region.is_empty()
    }

    /// GetUpdateRect 不要擦时答的（客户区坐标）：欠着的边框也算，裁到客户区里，所以欠着一整圈的答整个客户区（`Window/out_valid_keeps_frame`、
    /// `out_far_frame_deferred`、`redraw_free_valid`；GetUpdateRgn 不算边框，后一题答 NULLREGION）。`window`、`client` 是屏幕坐标
    pub fn asked(&self, window: Rect, client: Rect) -> Rect {
        if !self.frame {
            return self.rect();
        }
        let all = Rect { left: 0, top: 0, right: client.width(), bottom: client.height() };
        let (x, y) = client.local((window.left, window.top));
        let border = self.border.as_ref().map_or(all, |border| intersect(&border.bounds().moved(x, y), &all));
        bound(&border, &self.rect())
    }

    /// 包住要画的地方的最小矩形（GetUpdateRect、rcPaint）；不用画是全 0
    pub fn rect(&self) -> Rect {
        self.region.bounds()
    }

    /// 加上要画的 `r`（已经裁到客户区里）；空的什么也不加，连擦不擦也不记
    pub fn invalidate(&mut self, r: Rect, erase: bool) {
        self.invalidate_region(&crate::region::Region::rect(r), erase);
    }

    /// 加上要画的一块区域（已经裁到客户区里，InvalidateRgn）；空的什么也不加
    pub fn invalidate_region(&mut self, region: &crate::region::Region, erase: bool) {
        if region.is_empty() {
            return;
        }
        if let Some(sum) = self.region.combine(region, crate::region::RGN_OR) {
            self.region = sum;
        }
        self.erase |= erase;
    }

    /// 边框也要画 `region` 那块（窗口坐标），窗口 `size` 那么大（宽、高）
    pub fn add_border(&mut self, region: &crate::region::Region, size: (i32, i32)) {
        let covers = whole(size).combine(region, crate::region::RGN_DIFF).is_some_and(|left| left.is_empty());
        self.border = match (self.frame, self.border.take()) {
            (true, None) => None,
            _ if covers => None,
            (true, Some(old)) => Some(old.combine(region, crate::region::RGN_OR).unwrap_or(old)),
            (false, _) => Some(region.clone()),
        };
        self.frame = true;
    }

    /// 去掉 `region`（ValidateRect、ValidateRgn；客户区坐标，裁到客户区里的）。欠着的边框只去掉客户区里的那块，剩下的照样要画，
    /// 擦不擦也留着（真 Windows 2025 的 `Window/out_valid_keeps_frame`：以后的 BeginPaint 照样发 WM_NCPAINT，再标的那块没说要擦也擦）；
    /// 去掉过，WM_NCPAINT 的 wParam 就不是整个的 1 了（`Window/out_redraw_corner`），不挨着的也算（`redraw_free_validate_part` 的 D）。
    /// 窗口 `size` 那么大，客户区在窗口里的 `inset`
    pub fn drop_region(&mut self, region: &crate::region::Region, size: (i32, i32), inset: (i32, i32)) {
        use crate::region::RGN_DIFF;
        if let Some(left) = self.region.combine(region, RGN_DIFF) {
            self.region = left;
        }
        if self.region.is_empty() {
            self.erase &= self.frame;
        }
        if self.frame {
            let old = self.border.take().unwrap_or_else(|| whole(size));
            self.border = Some(old.combine(&region.offset(inset.0, inset.1), RGN_DIFF).unwrap_or(old));
        }
    }

    /// 里头的子窗口当场画了自己，它占的 `own`（客户区坐标）不用再画；欠着的边框不动
    pub fn spare(&mut self, own: &crate::region::Region) {
        if let Some(left) = self.region.combine(own, crate::region::RGN_DIFF) {
            self.region = left;
        }
        if self.region.is_empty() {
            self.erase &= self.frame;
        }
    }

    /// 整个客户区都要画
    pub fn covers(&self, client: Rect) -> bool {
        let all = Rect { left: 0, top: 0, right: client.width(), bottom: client.height() };
        let left = crate::region::Region::rect(all).combine(&self.region, crate::region::RGN_DIFF);
        !self.region.is_empty() && left.is_some_and(|left| left.is_empty())
    }

    /// 客户区从 `old` 变成 `new`：整个都欠着的还是整个（`MovePaint/fresh_plain_grow_noredraw`），变小了伸到外面的不用画了
    /// （`fresh_plain_shrink`）
    pub fn fit(&mut self, old: Rect, new: Rect) {
        let all = |r: Rect| crate::region::Region::rect(Rect { left: 0, top: 0, right: r.width(), bottom: r.height() });
        if (old.width(), old.height()) == (new.width(), new.height()) || self.region.is_empty() {
            return;
        }
        if self.covers(old) {
            self.region = all(new);
        } else if let Some(left) = self.region.combine(&all(new), crate::region::RGN_AND) {
            self.region = left;
        }
    }

    /// 欠着的边框不画了（RedrawWindow 的 RDW_VALIDATE 带 RDW_NOFRAME）
    pub fn forgive_frame(&mut self) {
        self.frame = false;
        self.border = None;
        self.erase &= !self.region.is_empty();
    }

    /// 欠一次整个边框的 WM_NCPAINT，窗口 `size` 那么大：`shown` 是刚显示的（wParam 给 1），不然给区域；已经欠着整个的还是整个
    pub fn owe_frame(&mut self, shown: bool, size: (i32, i32)) {
        self.border = (!shown && (self.border.is_some() || !self.frame)).then(|| whole(size));
        self.frame = true;
    }

    /// 整个边框都欠着（WM_NCPAINT 的 wParam 给 1），以前只欠一块的也是
    pub fn owe_whole_frame(&mut self) {
        self.border = None;
        self.frame = true;
    }

    /// 欠着的边框现在画：答画哪块（同 [`Update::border`]），不欠答 None
    pub fn take_frame(&mut self) -> Option<Option<crate::region::Region>> {
        let border = self.border.take();
        std::mem::take(&mut self.frame).then_some(border)
    }

    /// 都画了：不用画、不用擦（没擦的记号留着，[`Update::unerased`]）
    pub fn clear(&mut self) {
        self.region = crate::region::Region::empty();
        self.erase = false;
        self.frame = false;
        self.border = None;
        self.internal = false;
    }
}

/// 整个窗口（窗口坐标），`size` 是宽、高
fn whole((width, height): (i32, i32)) -> crate::region::Region {
    crate::region::Region::rect(Rect { left: 0, top: 0, right: width, bottom: height })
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

/// 文档「Ternary Raster Operations」：光栅操作 `rop`（rop 的第 16～23 位）用图案 `p`、来源 `s`、目标 `d` 算出来的像素。
/// `rop` 的第 i 位是 P、S、D 那一位分别是 i 的第 2、1、0 位时答的（PATCOPY 0xF0、SRCCOPY 0xCC、DSTINVERT 0x55 就是这么来的）；
/// 每一位单独算，所以对整个像素一起算就行。
///
/// 最高那个字节（32 位位图里 Windows 叫它保留的、带 alpha 的图标拿它放 alpha）也跟着一位位算，不清掉（`Window/ro_*`：
/// 反色把 40 变成 BF、WHITENESS 写成 FF）；画刷的颜色那个字节是 0，所以 PATCOPY 写的是 0
pub fn ternary(rop: u8, p: u32, s: u32, d: u32) -> u32 {
    match rop {
        0xcc => return s,
        0xaa => return d,
        _ => {}
    }
    let mut out = 0u32;
    for i in 0..8u8 {
        if rop >> i & 1 == 1 {
            let pick = |bit: u8, v: u32| if i & bit != 0 { v } else { !v };
            out |= pick(4, p) & pick(2, s) & pick(1, d);
        }
    }
    out
}

/// 光栅操作要不要来源：S 那一位换一下答的有没有变（BitBlt 不给来源 DC 时，要来源的做不了）
pub fn uses_source(rop: u8) -> bool {
    (rop ^ rop >> 2) & 0x33 != 0
}

/// 光栅操作要不要图案（DC 选着的画刷）
pub fn uses_pattern(rop: u8) -> bool {
    (rop ^ rop >> 4) & 0x0f != 0
}

/// COLORREF（0x00BBGGRR）换成画面里的一个像素（内存里 B、G、R、最高字节，小端读成 0x00RRGGBB）。
/// 最高字节和 32 位 DIB 里的那个字节一样：GDI 画的是 0，程序给的数据原样留着（ADR 0287）；Mac 那边显示时不看它
pub fn pixel(color: u32) -> u32 {
    let (r, g, b) = (color & 0xff, (color >> 8) & 0xff, (color >> 16) & 0xff);
    r << 16 | g << 8 | b
}

/// 图案画刷铺的那一块（文档「CreatePatternBrush」）：一行行从上往下的像素
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
    /// 值是 [`Tile::HOLE`] 的像素不画（背景透明时的阴影线画刷，`Window/sh_hatch`）
    pub holes: bool,
}

impl Tile {
    /// 不画的那几点
    pub const HOLE: u32 = u32::MAX;

    /// 从图案坐标 (`x`, `y`) 起往右 `count` 个像素放进 `out`（先清空）：横竖都一直重复。起点是负的照真 Windows 当没有符号的 32 位数
    /// 取余（Window/pattern_moved：3 宽的图案，原点挪到 1 以后第 0 列还是图案的第 0 列）
    fn row(&self, x: i32, y: usize, count: usize, out: &mut Vec<u32>) {
        out.clear();
        if self.width <= 0 || self.height <= 0 {
            out.resize(count, 0);
            return;
        }
        let width = self.width as usize;
        let from = y % self.height as usize * width;
        let line = &self.pixels[from..from + width];
        out.extend(line.iter().cycle().skip((x as u32 % self.width as u32) as usize).take(count));
    }
}

/// 画刷涂的是什么：一个颜色的像素，或者平铺的图案（图案的左上角落在设备坐标的哪一点）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Brush {
    Color(u32),
    Tiled(Arc<Tile>, i32, i32),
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

/// 画面里的像素换成 COLORREF
pub fn color(p: u32) -> u32 {
    (p >> 16) & 0xff | (p & 0xff00) | (p & 0xff) << 16
}

impl Surface {
    /// 新的画面，全是白的（程序还没画以前 Mac 那边显示的）
    pub fn new(width: i32, height: i32) -> Surface {
        Surface::blank(width, height, 0xff_ffff)
    }

    /// 新的画面，全是 `color`（COLORREF）
    pub fn blank(width: i32, height: i32, color: u32) -> Surface {
        let (w, h) = (width.max(0), height.max(0));
        Surface { width: w, height: h, pixels: vec![pixel(color); (w as usize) * (h as usize)], dirty: EMPTY }
    }

    /// `r`（裁到画面里）那块的像素，一行行从上往下
    pub fn read(&self, r: Rect) -> Vec<u32> {
        let mut out = Vec::new();
        self.read_into(r, &mut out);
        out
    }

    /// 同 [`Surface::read`]，放进 `out`（先清空；BitBlt 每次几 MB，缓冲接着用，不每次新要）
    pub fn read_into(&self, r: Rect, out: &mut Vec<u32>) {
        let r = intersect(&r, &self.bounds());
        let width = self.width as usize;
        out.clear();
        out.reserve(r.width().max(0) as usize * r.height().max(0) as usize);
        for row in r.top.max(0) as usize..r.bottom.max(0) as usize {
            out.extend_from_slice(&self.pixels[row * width + r.left as usize..row * width + r.right as usize]);
        }
    }

    /// `r` 整块的像素，一行行从上往下，答的总是 `r` 那么多：画面外的（窗口刚变大、还没画第一笔，画面还是旧大小）是 `missing`
    pub fn read_whole(&self, r: Rect, missing: u32, out: &mut Vec<u32>) {
        if intersect(&r, &self.bounds()) == r {
            return self.read_into(r, out);
        }
        out.clear();
        out.resize(r.width().max(0) as usize * r.height().max(0) as usize, missing);
        let have = intersect(&r, &self.bounds());
        let (width, wide, w) = (self.width as usize, r.width().max(0) as usize, have.width().max(0) as usize);
        for row in have.top..have.bottom {
            let from = row as usize * width + have.left as usize;
            let to = (row - r.top) as usize * wide + (have.left - r.left) as usize;
            out[to..to + w].copy_from_slice(&self.pixels[from..from + w]);
        }
    }

    /// 文档 SetWindowPos、真 Windows 的 MoveCut：从挪以前的快照直接贴留下的那块。
    /// source 从这一块的左上角起，行距仍是原图的宽度。和 blt 的 SRCCOPY 一样，放不下就整块不画。
    pub fn paste(&mut self, r: Rect, source: &[u32], stride: usize) -> bool {
        if is_empty(&r) {
            return true;
        }
        if intersect(&r, &self.bounds()) != r {
            return false;
        }
        let (w, h) = (r.width() as usize, r.height() as usize);
        if stride < w || source.len() < w || (source.len() - w) / stride < h - 1 {
            return false;
        }
        let width = self.width as usize;
        let start = r.top as usize * width + r.left as usize;
        for (to, from) in self.pixels[start..].chunks_mut(width).zip(source.chunks(stride)).take(h) {
            to[..w].copy_from_slice(&from[..w]);
        }
        self.dirty = bound(&self.dirty, &r);
        true
    }

    /// 在 `r`（画面坐标，要整个在画面里）照光栅操作 `rop` 画：来源是 `source`（`r` 那么大，一行行；不要来源的给空的），
    /// 图案是一个颜色的像素 `pattern`。记下画过的地方。`r` 出了画面、来源不够大的什么也不画、答 false
    pub fn blt(&mut self, r: Rect, source: &[u32], pattern: u32, rop: u8) -> bool {
        if is_empty(&r) {
            return true;
        }
        if intersect(&r, &self.bounds()) != r {
            return false;
        }
        let (w, width) = (r.width() as usize, self.width as usize);
        let need = uses_source(rop);
        if need && source.len() < w * r.height() as usize {
            return false;
        }
        for (n, row) in (r.top as usize..r.bottom as usize).enumerate() {
            let line = &mut self.pixels[row * width + r.left as usize..row * width + r.right as usize];
            let from = if need { &source[n * w..n * w + w] } else { &[][..] };
            match rop {
                // 最常见的两种直接拷、直接涂
                0xcc => line.copy_from_slice(from),
                0xf0 => line.fill(pattern & 0x00ff_ffff),
                _ => {
                    for (i, d) in line.iter_mut().enumerate() {
                        *d = ternary(rop, pattern, if need { from[i] } else { 0 }, *d);
                    }
                }
            }
        }
        self.dirty = bound(&self.dirty, &r);
        true
    }

    /// 同 [`Surface::blt`]，图案是画刷 `brush`：`from` 是 `r` 左上角的设备坐标，图案照它对齐。裁剪切成几块的，一块块分开画：
    /// 真 Windows 每一块都从自己的左边起取余，原点左边的几块图案不一定接得上（`Window/dibdraw_tile_*`）
    pub fn brush(&mut self, r: Rect, source: &[u32], brush: &Brush, from: (i32, i32), rop: u8) -> bool {
        let (tile, left, top) = match brush {
            Brush::Color(p) => return self.blt(r, source, *p, rop),
            Brush::Tiled(tile, x, y) => (tile, from.0.wrapping_sub(*x), from.1.wrapping_sub(*y)),
        };
        if is_empty(&r) {
            return true;
        }
        if intersect(&r, &self.bounds()) != r {
            return false;
        }
        let (w, width) = (r.width() as usize, self.width as usize);
        let need = uses_source(rop);
        if need && source.len() < w * r.height() as usize {
            return false;
        }
        // 竖着的原点上面也照样接得上（真 Windows 的 `Window/dibdraw_tile_*`：3 高的图案，原点上面一行是最后一行），横着的见 row
        let top = if tile.height > 0 { top.rem_euclid(tile.height) as usize } else { 0 };
        let mut pattern = Vec::with_capacity(w);
        for (n, row) in (r.top as usize..r.bottom as usize).enumerate() {
            tile.row(left, top + n, w, &mut pattern);
            let line = &mut self.pixels[row * width + r.left as usize..row * width + r.right as usize];
            for (i, d) in line.iter_mut().enumerate() {
                if tile.holes && pattern[i] == Tile::HOLE {
                    continue;
                }
                *d = ternary(rop, pattern[i], if need { source[n * w + i] } else { 0 }, *d);
            }
        }
        self.dirty = bound(&self.dirty, &r);
        true
    }

    /// 改大小：重叠的那块留着，新出来的是白的，整个算画过
    pub fn resize(&mut self, width: i32, height: i32) {
        self.resize_with(width, height, 0x00ff_ffff);
    }

    /// 同 [`Surface::resize`]，新出来的是 `blank` 这个颜色（COLORREF）
    pub fn resize_with(&mut self, width: i32, height: i32, blank: u32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        let mut next = Surface::blank(width, height, blank);
        let (w, h) = (self.width.min(next.width) as usize, self.height.min(next.height) as usize);
        for row in 0..h {
            let from = row * self.width as usize;
            let to = row * next.width as usize;
            next.pixels[to..to + w].copy_from_slice(&self.pixels[from..from + w]);
        }
        next.dirty = Rect { left: 0, top: 0, right: next.width, bottom: next.height };
        *self = next;
    }

    /// 从左上角起 `width` × `height` 那么大的一张，自己盖不满的地方是 `blank`（COLORREF）；整张都算画过：上过屏的也是新的一张，
    /// 大小一样也要再交一遍
    pub fn part(&self, width: i32, height: i32, blank: u32) -> Surface {
        let mut out = self.clone();
        out.resize_with(width, height, blank);
        out.touch(out.bounds());
        out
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
                Fill::Invert => line.iter_mut().for_each(|p| *p = !*p),
                Fill::Xor(color) => {
                    let x = pixel(color);
                    line.iter_mut().for_each(|p| *p ^= x);
                }
            }
        }
        self.dirty = bound(&self.dirty, &r);
    }

    /// 记下 `r`（裁到画面里）画过了：一点点画的（画线）画完一起记
    pub fn touch(&mut self, r: Rect) {
        self.dirty = bound(&self.dirty, &intersect(&r, &self.bounds()));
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
        Some(color(self.pixels[(y * self.width + x) as usize]))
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
        self.fill(surface, dirty, |to, from, _| to.copy_from_slice(from))
    }

    /// 同 [`Frames::next`]，像素搬过去时都照 `change` 换（有一种颜色当透明的窗口）。换法变了的那次 `dirty` 要是整张：以前的缓冲里是
    /// 照老办法换的
    /// `change` 拿到的是像素和它在画面里的位置。给了 `shape`（画面坐标）的，形状外面的是 0
    pub fn next_changed(
        &mut self,
        surface: &Surface,
        dirty: Rect,
        shape: Option<&Region>,
        change: impl Fn(u32, (i32, i32)) -> u32,
    ) -> Frame {
        let width = surface.width.max(1) as usize;
        self.fill(surface, dirty, |to, from, first| {
            // 一段可能是好几行（头一回整张搬）；一行一行来，形状一行只查一次
            let mut at = first;
            let (mut to, mut from) = (to, from);
            while !to.is_empty() {
                let (x, y) = (at % width, (at / width) as i32);
                let count = (width - x).min(to.len());
                let (line, rest) = to.split_at_mut(count);
                for (i, (to, &from)) in line.iter_mut().zip(from).enumerate() {
                    *to = change(from, ((x + i) as i32, y));
                }
                if let Some(shape) = shape {
                    let (left, right) = (x as i32, (x + count) as i32);
                    let mut clear = |from: i32, until: i32| {
                        if from < until {
                            line[(from - left) as usize..(until - left) as usize].fill(0);
                        }
                    };
                    let mut done = left;
                    for span in shape.row(y) {
                        clear(done, span.left.clamp(left, right));
                        done = done.max(span.right.min(right));
                    }
                    clear(done, right);
                }
                (to, from, at) = (rest, &from[count..], at + count);
            }
        })
    }

    /// `put` 的第三个：这一段的头一个像素是画面里第几个
    fn fill(&mut self, surface: &Surface, dirty: Rect, put: impl Fn(&mut [u32], &[u32], usize)) -> Frame {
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
            let mut pixels = vec![0; size];
            put(&mut pixels, &surface.pixels, 0);
            return Frame { generation: self.generation, pixels, copied: size };
        };
        let width = surface.width as usize;
        let mut copied = 0;
        for (_, r) in self.history.iter().filter(|(g, _)| *g > since) {
            for row in r.top as usize..r.bottom as usize {
                let range = row * width + r.left as usize..row * width + r.right as usize;
                copied += range.len();
                put(&mut pixels[range.clone()], &surface.pixels[range.clone()], range.start);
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
    use crate::region::Region;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    #[test]
    fn carrying_a_slice_of_the_old_picture_keeps_the_stride() {
        // MoveCut/over_clips：兄弟盖住的部分不动。来源每行五个点，落下的只有中间两个。
        let mut s = Surface::blank(4, 4, 0);
        let src: Vec<u32> = (1..=15).collect();
        let to = rect(1, 1, 3, 4);
        assert!(!s.paste(to, &src[4..], 5));
        assert!(!s.paste(to, &src, 1));
        assert!(!s.paste(rect(-1, 0, 1, 1), &src, 5));
        assert_eq!(s.dirty, EMPTY);
        assert!(s.paste(to, &src[2..], 5));
        assert_eq!(s.pixels, [0, 0, 0, 0, 0, 3, 4, 0, 0, 8, 9, 0, 0, 13, 14, 0]);
        assert_eq!(s.dirty, to);
    }

    /// 窗口变大了、还没画第一笔：画面还是旧大小，要多少给多少，画面外的是补的
    #[test]
    fn reading_past_the_picture_fills_in() {
        let mut s = Surface::new(3, 2);
        s.pixels.copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        let mut out = vec![7; 99];
        s.read_whole(rect(1, 0, 3, 2), 9, &mut out);
        assert_eq!(out, [2, 3, 5, 6], "都在里面的照旧");
        s.read_whole(rect(-1, 1, 4, 4), 9, &mut out);
        assert_eq!(out, [9, 4, 5, 6, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9]);
        s.read_whole(rect(5, 5, 7, 6), 9, &mut out);
        assert_eq!(out, [9, 9]);
        s.read_whole(rect(2, 2, 2, 5), 9, &mut out);
        assert!(out.is_empty());
    }

    /// 摆过的窗口：照搬的是以前看得见、现在也看得见、本来不欠着的，别的都露出来了（真 Windows 2025 的 `MovePaint/part_plain_far`、
    /// `MoveKid/clean_plain_wider`、`MoveCut/over_clips`）
    #[test]
    fn a_placed_window_keeps_what_it_can() {
        let at = |l, t, r, b| Region::rect(rect(l, t, r, b));
        let (seen, now) = (at(0, 0, 40, 30), at(10, 0, 50, 30));
        let moved = Some(Carried { to: rect(10, 0, 50, 30), by: (10, 0) });
        let none = Region::empty();
        let done = landing(&seen, &now, moved, &none);
        assert_eq!((done.kept, done.bare), (now.clone(), at(0, 0, 10, 30)), "全搬过来，只露出原来那条");
        // 以前右半边给盖着、伸在外面：搬过来的只有左半边
        let done = landing(&at(0, 0, 20, 30), &now, moved, &none);
        assert_eq!(done.kept, at(10, 0, 30, 30));
        assert_eq!(done.bare.bounds(), rect(0, 0, 50, 30));
        assert!(done.bare.combine(&done.kept, RGN_AND).unwrap().is_empty());
        // 本来欠着的，不照搬
        assert_eq!(landing(&seen, &now, moved, &at(10, 0, 20, 30)).kept, at(20, 0, 50, 30));
        // 变宽了，客户区还在的那块不动
        let wider = Some(Carried { to: rect(0, 0, 40, 30), by: (0, 0) });
        let done = landing(&seen, &at(0, 0, 60, 30), wider, &none);
        assert_eq!((done.kept, done.bare), (seen.clone(), at(40, 0, 60, 30)));
        // 不照搬的：以前的、现在的都要画
        let done = landing(&seen, &now, None, &none);
        assert_eq!((done.kept, done.bare), (none, at(0, 0, 50, 30)));
    }

    /// 欠着的跟着客户区改大小：整个都欠着的还是整个，变小了外面的不要（`MovePaint/fresh_plain_grow_noredraw`、`fresh_plain_shrink`）
    #[test]
    fn what_is_owed_fits_the_new_size() {
        let owes = |r: Rect| Update { region: Region::rect(r), ..Update::default() };
        let after = |mut u: Update, new: Rect| {
            u.fit(rect(5, 5, 45, 35), new);
            u.region.bounds()
        };
        assert!(owes(rect(0, 0, 40, 30)).covers(rect(5, 5, 45, 35)));
        assert!(!owes(rect(0, 0, 39, 30)).covers(rect(5, 5, 45, 35)));
        assert_eq!(after(owes(rect(0, 0, 40, 30)), rect(0, 0, 80, 50)), rect(0, 0, 80, 50));
        assert_eq!(after(owes(rect(0, 0, 40, 30)), rect(0, 0, 20, 50)), rect(0, 0, 20, 50));
        assert_eq!(after(owes(rect(10, 0, 40, 30)), rect(0, 0, 80, 50)), rect(10, 0, 40, 30));
        assert_eq!(after(owes(rect(10, 0, 40, 30)), rect(0, 0, 20, 10)), rect(10, 0, 20, 10));
        assert!(!Update::default().covers(rect(0, 0, 0, 0)), "什么也不欠的不算");
        assert_eq!(after(Update::default(), rect(0, 0, 80, 50)), Rect::default());
    }

    /// 程序拿 INT_MAX 当「到底」的，挪了还是到底
    #[test]
    fn far_edges_stay_far() {
        let far = rect(0, 0, i32::MAX, i32::MAX);
        assert_eq!(offset(&far, 100, 100), rect(100, 100, i32::MAX, i32::MAX));
        assert_eq!(offset(&rect(i32::MIN, 5, 9, 9), -3, -5), rect(i32::MIN, 0, 6, 4));
    }

    /// 真 Windows 2025 的 `Window/thr_uncover_*`：盖着的在 (10, 20) 起 100×80，兄弟在 (60, 50) 起 100×90
    #[test]
    fn a_changed_child_leaves_bare_what_it_no_longer_paints() {
        let (cover, sibling) = (rect(10, 20, 110, 100), rect(60, 50, 160, 140));
        let bare = |was, now, kept, clips, parent_clips, above: &[Rect]| {
            let [was, now, kept] = [was, now, kept].map(|r: Option<Rect>| r.map(Region::rect).unwrap_or_default());
            let above = above.iter().map(|r| Region::rect(*r)).collect();
            let change = Change { was, now, kept, clips };
            change.bare(parent_clips, (above, vec![])).rects().to_vec()
        };
        let beside = [rect(10, 20, 110, 50), rect(10, 50, 60, 100)];
        assert_eq!(bare(Some(cover), None, None, true, true, &[]), [cover], "thr_uncover_hide");
        assert_eq!(bare(Some(cover), None, None, true, true, &[sibling]), beside, "thr_uncover_hide_below");
        assert_eq!(bare(Some(cover), None, None, false, true, &[sibling]), [cover], "thr_uncover_hide_loose");
        assert_eq!(bare(None, Some(cover), None, true, true, &[]), [], "thr_uncover_shown");
        assert_eq!(bare(None, Some(cover), None, false, true, &[]), [cover], "thr_uncover_shown_loose");
        assert_eq!(bare(None, Some(cover), None, true, false, &[]), [cover], "thr_uncover_shown_open");
        let moved = rect(30, 60, 130, 140);
        let left = [rect(10, 20, 110, 60), rect(10, 60, 30, 100)];
        assert_eq!(bare(Some(cover), Some(moved), Some(moved), true, false, &[]), left, "thr_uncover_move_open");
        assert_eq!(bare(Some(cover), Some(moved), None, true, true, &[]), left, "不照搬，它自己画新的那块");
        let (wide, narrow) = (rect(10, 20, 130, 100), rect(10, 20, 80, 100));
        assert_eq!(bare(Some(cover), Some(wide), Some(cover), true, false, &[]), [rect(110, 20, 130, 100)], "变大");
        assert_eq!(bare(Some(cover), Some(narrow), Some(narrow), true, true, &[]), [rect(80, 20, 110, 100)], "变小");

        // 换到底下又挪：旧地方上面没有兄弟，盖住的兄弟要画；提到最上面又挪：旧地方被兄弟盖着的不画（`Order/bottom_move`、`top_away`）
        let far = Region::rect(rect(200, 200, 300, 280));
        let change = Change { was: Region::rect(cover), now: far.clone(), kept: far, clips: true };
        let over = || vec![Region::rect(sibling)];
        assert_eq!(change.bare(false, (vec![], over())).rects(), [cover]);
        assert_eq!(change.bare(false, (over(), vec![])).rects(), beside);
        // 新地方被兄弟盖着的，父窗口带 WS_CLIPCHILDREN 也归不了它自己（`Order/bottom_near_clip`）
        let near = Region::rect(rect(20, 20, 120, 100));
        let kept = near.combine(&Region::rect(sibling), RGN_DIFF).unwrap();
        let change = Change { was: Region::rect(cover), now: near, kept, clips: true };
        assert_eq!(
            change.bare(true, (vec![], over())).rects(),
            [rect(10, 20, 20, 50), rect(10, 50, 20, 100), rect(60, 50, 110, 100)]
        );
    }

    /// Window/zo_repaint_top_1、bottom_1：第三个提到最前，再放回最后。父窗口不裁，
    /// 三个孩子的更新区都要交，第三个的坐标是 (0,0) 到 (70,60)。
    #[test]
    fn restacking_in_either_direction_changes_the_same_overlap() -> Result<(), &'static str> {
        let child = |hwnd, window| Near { hwnd, window, shape: None, clips: true, see_through: false };
        let a = child(1, rect(10, 10, 110, 90));
        let b = child(2, rect(40, 30, 140, 110));
        let c = child(3, rect(70, 50, 170, 130));
        let back = [a.clone(), b.clone(), c.clone()];
        let front = [c, a, b];
        let overlap = rect(70, 50, 140, 110);
        for (old, new) in [(&back, &front), (&front, &back)] {
            let bare = restacked(3, old, new).ok_or("换序前后都能找到第三扇")?;
            let (own, parts) = share(bare, false, new);
            assert_eq!(own.rects(), [overlap]);
            for (w, part) in new.iter().zip(parts) {
                assert_eq!(part.rects(), [intersect(&w.window, &overlap)]);
            }
        }
        assert_eq!(restacked(3, &back, &back), Some(Region::empty()));
        assert_eq!(restacked(3, &back, &[]), None);
        Ok(())
    }

    /// 文档 Window Styles 的 WS_CLIPSIBLINGS、SetWindowRgn：只换下面两扇，
    /// 两次都被上面那扇挡住的地方不动，形状空出来的地方仍要画。
    #[test]
    fn restacking_under_a_shaped_sibling_leaves_its_pixels_alone() {
        let window = rect(20, 30, 100, 90);
        let child = |hwnd| Near { hwnd, window, shape: None, clips: true, see_through: false };
        let mut cover = child(1);
        cover.shape = Some(Arc::new(Region::rect(rect(30, 0, 50, 60))));
        let before = [cover.clone(), child(2), child(3)];
        let mut after = [cover, child(3), child(2)];
        let sides = Region::from_rects(&[rect(20, 30, 50, 90), rect(70, 30, 100, 90)]);
        assert_eq!(restacked(3, &before, &after), Some(sides));
        after[0].shape = None;
        assert_eq!(restacked(3, &[child(1), child(2), child(3)], &after), Some(Region::empty()));
        after[0].clips = false;
        assert_eq!(restacked(3, &before, &after), None);
    }

    /// `thr_uncover_two`、`thr_uncover_two_open`、`thr_uncover_plain`：带 WS_CLIPCHILDREN 的，上面带 WS_CLIPSIBLINGS 的子窗口先拿走
    #[test]
    fn bare_ground_is_shared_from_the_top_down() {
        let bare = Region::rect(rect(10, 20, 110, 100));
        let (two, sibling) = (rect(40, 40, 100, 80), rect(60, 50, 160, 140));
        let near = |window, clips| Near { hwnd: 1, window, shape: None, clips, see_through: false };
        let (own, parts) = share(bare.clone(), true, &[near(two, true), near(sibling, true)]);
        assert_eq!(parts[0].rects(), [two]);
        assert_eq!(parts[1].rects(), [rect(100, 50, 110, 80), rect(60, 80, 110, 100)]);
        assert!(!own.touches(two) && !own.touches(sibling) && own.touches(rect(10, 20, 11, 21)));
        let (own, parts) = share(bare.clone(), true, &[near(sibling, false)]);
        assert_eq!((own.rects(), parts[0].rects()), (bare.rects(), &[rect(60, 50, 110, 100)][..]));
        let (own, parts) = share(bare.clone(), false, &[near(two, true), near(sibling, true)]);
        assert_eq!((own.rects(), parts[1].rects()), (bare.rects(), &[rect(60, 50, 110, 100)][..]));
        // 有形状的只拿形状里的，剩下的归它自己（`Shape/kid_change`）；它不带 WS_CLIPCHILDREN 的，见 share 的说明
        let shaped =
            |clips| Near { shape: Some(std::sync::Arc::new(Region::rect(rect(0, 0, 10, 10)))), ..near(two, clips) };
        let (own, parts) = share(bare.clone(), true, &[shaped(true)]);
        assert_eq!(parts[0].rects(), [rect(40, 40, 50, 50)]);
        assert!(own.contains(60, 60) && !own.contains(45, 45));
        assert_eq!(share(bare.clone(), false, &[shaped(false)]).1[0].rects(), [rect(40, 40, 50, 50)], "`wr_child`");
        assert_eq!(share(bare.clone(), false, &[shaped(true)]).1[0].rects(), [two], "`Shape/kid`");
    }

    /// `Shape/kid`、`kid_change`：子窗口换了形状，父窗口要重画的是没了的那块；不带 WS_CLIPCHILDREN 的，子窗口的边框也算
    #[test]
    fn a_reshaped_child_leaves_bare_what_it_gave_up() {
        let (was, now) = (Region::rect(rect(0, 0, 80, 60)), Region::rect(rect(0, 0, 40, 60)));
        let client = Region::rect(rect(1, 1, 79, 59));
        let kept = client.combine(&now, RGN_AND).unwrap();
        let change = Change { was, now, kept, clips: true };
        assert_eq!(change.bare(true, Default::default()).rects(), [rect(40, 0, 80, 60)]);
        let open = change.bare(false, Default::default());
        assert!(open.contains(10, 0) && open.contains(0, 30) && open.contains(60, 30) && !open.contains(10, 30));
    }

    #[test]
    fn raster_operations_follow_their_truth_table() {
        let (p, s, d) = (0xff12_3456, 0xff0f_f0aa, 0xff55_00cc);
        assert_eq!(ternary(0xcc, p, s, d), s, "SRCCOPY");
        assert_eq!(ternary(0xf0, p, s, d), p, "PATCOPY");
        assert_eq!(ternary(0x55, p, s, d), !d, "DSTINVERT");
        assert_eq!(ternary(0x66, p, s, d), s ^ d, "SRCINVERT");
        assert_eq!(ternary(0x88, p, s, d), s & d, "SRCAND");
        assert_eq!(ternary(0xee, p, s, d), s | d, "SRCPAINT");
        assert_eq!(ternary(0x33, p, s, d), !s, "NOTSRCCOPY");
        assert_eq!(ternary(0x5a, p, s, d), p ^ d, "PATINVERT");
        assert_eq!(ternary(0xc0, p, s, d), p & s, "MERGECOPY");
        assert_eq!(ternary(0xbb, p, s, d), !s | d, "MERGEPAINT");
        assert_eq!(ternary(0x00, p, s, d), 0, "BLACKNESS");
        assert_eq!(ternary(0xff, p, s, d), 0xffff_ffff, "WHITENESS");
        // 最高字节也算（真 Windows 的 Window/ro_66、ro_fb、ro_e2 的头几点；图案那个字节是 0）
        assert_eq!(ternary(0x66, 0, 0xff00_00ff, 0x4033_6699), 0xbf33_6666);
        assert_eq!(ternary(0xfb, 0x0012_3456, 0x0010_2030, 0xff33_6699), 0xffff_ffdf);
        assert_eq!(ternary(0xe2, 0x0012_3456, 0x8000_ff80, 0x0f0f_0f0f), 0x0f0f_340f);
        // 别的操作那个字节也一样算（真 Windows 的 `Window/al_dib_and`、`al_mono_notsrcand`、`al_dstinvert`）
        assert_eq!(ternary(0x88, 0, 0xc011_2233, 0x8010_2030), 0x8010_2030);
        assert_eq!(ternary(0x22, 0, 0x00ff_ffff, 0x01a0_b0c0), 0x0100_0000);
        assert_eq!(ternary(0x55, 0, 0, 0x8010_2030), 0x7fef_dfcf);
        assert!(uses_source(0xcc) && uses_source(0x66) && !uses_source(0xf0) && !uses_source(0x55) && !uses_source(0));
        assert!(uses_pattern(0xf0) && uses_pattern(0x5a) && !uses_pattern(0xcc) && !uses_pattern(0x55));
    }

    #[test]
    fn blitting_copies_and_combines() {
        let mut s = Surface::blank(4, 3, 0);
        assert_eq!(s.color_at(0, 0), Some(0));
        let red = pixel(0x0000ff);
        assert!(s.blt(rect(1, 1, 3, 2), &[red, pixel(0x00ff00)], 0, 0xcc));
        assert_eq!((s.color_at(1, 1), s.color_at(2, 1), s.color_at(0, 1)), (Some(0xff), Some(0xff00), Some(0)));
        assert_eq!(s.take_dirty(), Some(rect(1, 1, 3, 2)));
        assert!(s.blt(rect(1, 1, 2, 2), &[pixel(0x0000ff)], 0, 0x66), "异或两次回到黑");
        assert_eq!(s.color_at(1, 1), Some(0));
        assert!(s.blt(rect(0, 0, 4, 1), &[], pixel(0x112233), 0xf0));
        assert_eq!(s.color_at(3, 0), Some(0x112233));
        assert!(!s.blt(rect(3, 2, 5, 3), &[0; 2], 0, 0xcc), "出了画面");
        assert!(!s.blt(rect(0, 2, 2, 3), &[0], 0, 0xcc), "来源不够");
        assert_eq!(s.read(rect(2, 0, 9, 2)), vec![pixel(0x112233), pixel(0x112233), pixel(0x00ff00), 0]);
    }

    #[test]
    fn invalidating_two_pieces_bounds_them() {
        let mut u = Update::default();
        assert!(!u.pending());
        u.invalidate(rect(10, 10, 30, 20), false);
        u.invalidate(rect(100, 50, 120, 80), true);
        assert_eq!(u.rect(), rect(10, 10, 120, 80));
        assert!(u.erase);
        u.invalidate(rect(5, 5, 5, 50), false);
        assert_eq!(u.rect(), rect(10, 10, 120, 80), "空的不算");
    }

    #[test]
    fn a_frame_is_owed_until_it_is_paid() {
        const SIZE: (i32, i32) = (11, 11);
        let (all, client) = (rect(0, 0, 11, 11), rect(1, 1, 10, 10));
        let part = Some(Some(whole(SIZE)));
        let mut u = Update::default();
        assert_eq!(u.take_frame(), None);
        u.owe_frame(false, SIZE);
        assert_eq!((u.frame, u.take_frame(), u.take_frame()), (true, part.clone(), None));
        // 欠着整个的，再挪一下还是整个；挪了又显示的也是整个
        u.owe_frame(true, SIZE);
        u.owe_frame(false, SIZE);
        assert_eq!(u.take_frame(), Some(None));
        u.owe_frame(false, SIZE);
        u.owe_frame(true, SIZE);
        assert_eq!(u.take_frame(), Some(None));
        // 先欠一块，父窗口再整个重画的（真 Windows 2025 的 `Seed/*`，tools/nt-answers/mixpaint.c）
        u.add_border(&Region::rect(rect(0, 0, 3, 3)), SIZE);
        u.owe_whole_frame();
        assert_eq!(u.take_frame(), Some(None));
        // 改了大小又挪的，照新的大小
        u.owe_frame(false, (5, 5));
        u.owe_frame(false, SIZE);
        assert_eq!(u.take_frame(), part);
        u.invalidate(rect(0, 0, 9, 9), true);
        u.owe_frame(false, SIZE);
        u.drop_region(&Region::rect(rect(0, 0, 9, 9)), SIZE, (1, 1));
        assert_eq!((u.pending(), u.erases(), u.region.is_empty()), (true, false, true), "没有要画的了，边框还欠着");
        assert_eq!(u.asked(all, client), rect(0, 0, 9, 9), "欠着的时候问，答整个客户区");
        u.invalidate(rect(1, 2, 3, 4), false);
        assert!(u.erases(), "再标的那块没说要擦也擦");
        assert_eq!(u.take_frame().unwrap().unwrap().rects().len(), 4, "一圈");
        assert_eq!(u.asked(all, client), rect(1, 2, 3, 4));
        u.clear();
        assert_eq!(u, Update::default());
        // 欠着整个的，去掉一角、都去掉，WM_NCPAINT 都给区域，不是 1；去掉的不挨着也是（真 Windows 的 `Window/redraw_free_validate_part`）
        for r in [rect(0, 0, 9, 9), rect(1, 1, 3, 3), rect(20, 20, 30, 30)] {
            let mut u = Update::default();
            u.invalidate(rect(0, 0, 9, 9), true);
            u.owe_frame(true, SIZE);
            u.drop_region(&Region::rect(r), SIZE, (1, 1));
            assert!(u.take_frame().unwrap().is_some(), "{r:?}");
        }
        // 只换了边框：没有要画的地方；说了边框也不画的，什么也不欠
        let mut u = Update::default();
        u.owe_frame(false, SIZE);
        u.erase = true;
        assert_eq!((u.pending(), u.erase, u.erases()), (true, true, false));
        u.forgive_frame();
        assert_eq!(u, Update::default());
    }

    #[test]
    fn validating_shrinks_only_whole_edges() {
        let whole = rect(0, 0, 200, 100);
        let after = |r: Rect| {
            let mut u = Update::default();
            u.invalidate(whole, true);
            u.drop_region(&Region::rect(r), (200, 100), (0, 0));
            u
        };
        assert_eq!(after(rect(0, 0, 100, 100)).rect(), rect(100, 0, 200, 100), "左半");
        assert_eq!(after(rect(100, 0, 200, 100)).rect(), rect(0, 0, 100, 100), "右半");
        assert_eq!(after(rect(0, 0, 200, 50)).rect(), rect(0, 50, 200, 100), "上半");
        assert_eq!(after(rect(50, 25, 150, 75)).rect(), whole, "中间一块：包住的不变");
        assert_eq!(after(rect(50, 25, 150, 75)).region.rects().len(), 4, "挖了一个洞");
        let all = after(rect(-10, -10, 300, 300));
        assert!(!all.pending());
        assert!(!all.erase, "都去掉了也不用擦");
        let mut kept = Update { unerased: true, ..Update::default() };
        kept.invalidate(whole, true);
        kept.drop_region(&Region::rect(whole), (200, 100), (0, 0));
        assert!(kept.unerased, "没擦的记号 ValidateRect 不清");
        assert_eq!(after(rect(300, 300, 400, 400)).rect(), whole, "不挨着的不动");
    }

    /// 真 Windows 的 `Window/redraw_free_valid`、`redraw_free_validate_part`、`redraw_free_part`：边框那圈不跟着客户区去掉
    #[test]
    fn borders_outlive_the_client_area() {
        let (size, inset) = ((80, 60), (1, 1));
        let client = rect(0, 0, 78, 58);
        let mut u = Update::default();
        u.invalidate(client, true);
        u.add_border(&Region::rect(rect(0, 0, 80, 60)), size);
        assert_eq!((u.frame, &u.border), (true, &None), "整个窗口");
        u.drop_region(&Region::rect(client), size, inset);
        assert!(u.region.is_empty() && u.pending(), "只剩边框那圈");
        assert_eq!(u.border.as_ref().unwrap().rects().len(), 4);
        u.forgive_frame();
        assert!(!u.pending(), "RDW_NOFRAME 去掉边框");
        // 没有边框的窗口：去掉以后什么也不剩，记号还在
        let mut u = Update::default();
        u.add_border(&Region::rect(rect(0, 0, 30, 20)), (30, 20));
        u.drop_region(&Region::rect(rect(0, 0, 30, 20)), (30, 20), (0, 0));
        assert!(u.frame && !u.pending());
        assert_eq!(u.asked(rect(5, 5, 35, 25), rect(5, 5, 35, 25)), EMPTY);
        // 只盖住一块的给区域，两块拼满了也不变回整个
        let mut u = Update::default();
        u.add_border(&Region::rect(rect(5, 5, 35, 25)), size);
        assert_eq!(u.border.as_ref().unwrap().bounds(), rect(5, 5, 35, 25));
        u.add_border(&Region::rect(rect(-10, -10, 100, 100)), size);
        assert_eq!(u.border, None);
        let mut u = Update { internal: true, ..Update::default() };
        assert!(u.pending() && u.region.is_empty());
        u.clear();
        assert!(!u.pending());
    }

    /// 子窗口当场画了自己：它占的那块不再欠，别的照欠；都不欠了就也不擦，欠着的边框不动
    #[test]
    fn a_drawn_child_is_spared() {
        let mut u = Update::default();
        u.invalidate(rect(0, 0, 300, 200), true);
        u.spare(&Region::rect(rect(20, 20, 120, 80)));
        assert_eq!(u.region.bounds(), rect(0, 0, 300, 200));
        assert!(!u.region.contains(50, 50) && u.region.contains(10, 50) && u.erase);
        u.owe_frame(true, (300, 200));
        u.spare(&Region::rect(rect(0, 0, 300, 200)));
        assert!(u.region.is_empty() && u.erase && u.border.is_none() && u.frame);
        u.forgive_frame();
        u.invalidate(rect(0, 0, 9, 9), true);
        u.spare(&Region::rect(rect(0, 0, 9, 9)));
        assert!(!u.erase && !u.pending());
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
        assert_eq!(s.pixels[5], 0x00ff_0000, "内存里 B G R：红在第三个字节");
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

    /// 有一种颜色当透明的：只补变过的地方，和整张换的一样；换了当透明的颜色，整张算画过，老缓冲里一点不剩
    #[test]
    fn changed_frames_match_a_whole_change() {
        // 位置也掺进去：给错了地方就对不上
        let cut = |key: u32| {
            move |p: u32, (x, y): (i32, i32)| {
                if p == key {
                    0
                } else {
                    p | 0xff00_0000 | (x as u32) << 8 | (y as u32) << 16
                }
            }
        };
        let whole = |s: &Surface, key: u32| {
            let at = |i: usize| (i as i32 % s.width, i as i32 / s.width);
            s.pixels.iter().enumerate().map(|(i, &p)| cut(key)(p, at(i))).collect::<Vec<u32>>()
        };
        let mut s = Surface { width: 20, height: 10, pixels: (0..200).map(|i| i % 7).collect(), dirty: EMPTY };
        let mut frames = Frames::default();
        let give = frames.giver();
        let first = frames.next_changed(&s, s.bounds(), None, cut(3));
        assert_eq!((first.copied, &first.pixels), (200, &whole(&s, 3)));
        give(first.generation, first.pixels);
        for (round, color) in [(1, 3), (2, 5), (3, 3)] {
            let r = rect(round, round, round + 4, round + 2);
            s.fill(r, Fill::Color(crate::dib::swap(color)));
            let dirty = s.take_dirty().unwrap();
            let next = frames.next_changed(&s, dirty, None, cut(3));
            assert_eq!((next.copied, &next.pixels), (8, &whole(&s, 3)), "第 {round} 回只补这一小块");
            give(next.generation, next.pixels);
        }
        s.touch(s.bounds());
        let dirty = s.take_dirty().unwrap();
        let other = frames.next_changed(&s, dirty, None, cut(5));
        assert_eq!((other.copied, &other.pixels), (200, &whole(&s, 5)));
        give(other.generation, other.pixels);
        s.touch(s.bounds());
        let dirty = s.take_dirty().unwrap();
        assert_eq!(frames.next(&s, dirty).pixels, s.pixels, "不当透明了");
        // 有形状的，外面是 0：整张换、只补一小块（从一行中间起）都一样
        let shape = Region::from_rects(&[rect(-5, 2, 6, 7), rect(9, 2, 15, 7), rect(3, 8, 90, 90)]);
        let shaped = |s: &Surface| {
            let mut pixels = whole(s, 3);
            for (i, p) in pixels.iter_mut().enumerate() {
                if !shape.contains(i as i32 % s.width, i as i32 / s.width) {
                    *p = 0;
                }
            }
            pixels
        };
        s.touch(s.bounds());
        let dirty = s.take_dirty().unwrap();
        let cutout = frames.next_changed(&s, dirty, Some(&shape), cut(3));
        assert_eq!(cutout.pixels, shaped(&s));
        give(cutout.generation, cutout.pixels);
        s.fill(rect(4, 1, 12, 9), Fill::Color(crate::dib::swap(6)));
        let dirty = s.take_dirty().unwrap();
        let next = frames.next_changed(&s, dirty, Some(&shape), cut(3));
        assert_eq!((next.copied, &next.pixels), (64, &shaped(&s)));
    }

    /// 改小再改回来：原来那块还在，露出来的是空的，每回都整张算画过（真 Windows 的 Window/layered_shrunk、layered_back_again）
    #[test]
    fn a_part_is_all_fresh() {
        let mut whole = Surface { width: 3, height: 2, pixels: (1..=6).collect(), dirty: rect(0, 0, 3, 2) };
        whole.take_dirty();
        let mut small = whole.part(2, 1, 0);
        assert_eq!((small.take_dirty(), small.pixels), (Some(rect(0, 0, 2, 1)), vec![1, 2]));
        let mut same = whole.part(3, 2, 0);
        assert_eq!(same.take_dirty(), Some(rect(0, 0, 3, 2)), "改回原来大小也要再交");
        assert_eq!(same.pixels, whole.pixels);
        let mut wide = whole.part(4, 2, 0);
        assert_eq!(wide.pixels, [1, 2, 3, 0, 4, 5, 6, 0]);
        assert_eq!(wide.take_dirty(), Some(rect(0, 0, 4, 2)));
    }

    /// 图案画刷：真 Windows 的 Window/pattern_whole、pattern_part、pattern_moved、pattern_invert
    #[test]
    fn tiles_repeat_like_windows() {
        let (r, g, b, w) = (0xff_0000, 0xff00, 0xff, 0xff_ffff);
        let tile = Arc::new(Tile { width: 3, height: 2, pixels: vec![r, g, b, w, 0, w], holes: false });
        let whole = Rect { left: 0, top: 0, right: 7, bottom: 3 };
        let mut s = Surface::blank(7, 3, 0);
        assert!(s.brush(whole, &[], &Brush::Tiled(tile.clone(), 0, 0), (0, 0), 0xf0));
        assert_eq!(s.pixels, [r, g, b, r, g, b, r, w, 0, w, w, 0, w, w, r, g, b, r, g, b, r]);
        // 只涂中间一块：图案不从那一块的左上角起
        let mut s = Surface::blank(7, 3, 0);
        let part = Rect { left: 2, top: 1, right: 4, bottom: 3 };
        s.brush(part, &[], &Brush::Tiled(tile.clone(), 0, 0), (2, 1), 0xf0);
        assert_eq!(s.pixels, [0, 0, 0, 0, 0, 0, 0, 0, 0, w, w, 0, 0, 0, 0, 0, b, r, 0, 0, 0]);
        // 原点挪了
        let mut s = Surface::blank(7, 3, 0);
        s.brush(whole, &[], &Brush::Tiled(tile.clone(), 1, 1), (0, 0), 0xf0);
        assert_eq!(s.pixels[..7], [w, 0, w, w, 0, w, w]);
        // 三行高的，原点在第二行：原点上面那一行是图案的最后一行（真 Windows 的 Window/dibdraw_tile_*）
        let tall = Arc::new(Tile { width: 1, height: 3, pixels: vec![r, g, b], holes: false });
        let mut s = Surface::blank(1, 6, 0);
        s.brush(Rect { left: 0, top: 0, right: 1, bottom: 6 }, &[], &Brush::Tiled(tall, 0, 1), (0, 0), 0xf0);
        assert_eq!(s.pixels, [b, r, g, b, r, g]);
        // 和底下的异或
        let mut s = Surface::blank(7, 3, 0xff_ffff);
        s.brush(whole, &[], &Brush::Tiled(tile.clone(), 0, 0), (0, 0), 0x5a);
        assert_eq!(s.pixels[7..10], [0, w, 0]);
        assert!(!s.brush(Rect { right: 8, ..whole }, &[], &Brush::Tiled(tile, 0, 0), (0, 0), 0xf0), "出了画面");
        let empty = Arc::new(Tile { width: 0, height: 0, pixels: Vec::new(), holes: false });
        assert!(s.brush(whole, &[], &Brush::Tiled(empty, 0, 0), (0, 0), 0xf0));
    }
}
