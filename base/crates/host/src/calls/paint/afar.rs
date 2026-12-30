// SPDX-License-Identifier: LGPL-2.1-or-later
//! 往别的进程的窗口上画（文档「GetDC」；真 Windows 的答案 tools/nt-answers/chromium/xdraw.c，题目「XG/…」）。
//!
//! 窗口的画面只有主人那一份。DC 在画的这个进程里，记的窗口是别人的；画以前问主人窗口在哪儿、看得见哪几块
//! （[`base_nt::view::View`]），要读的从主人那里抄过来，画完把画过的那块写回去，主人马上上屏。每一步都是一问一答，
//! 所以 ReleaseDC 以前主人就看得见（XG/fill 的 his）。
//!
//! 一次系统调用里只问一遍：[`Calls::find_dc`] 忘掉上一次的，头一个要用的地方再问（主人挪了窗口，手里的 DC 跟着变，XG/after_move）。
//!
//! 和真 Windows 不一样的：真 Windows 在显示驱动里一次做完「读、算、写」，这里读和写之间主人也在画同一块的话，
//! 那一下主人画的会被盖掉。只写画过的那几块（[`Surface::dirty`]、看得见的区域），别的地方碰不到。

use super::*;
use base_nt::region::Region;
use base_nt::view::View;
use std::cell::RefCell;

/// 问过的：哪扇窗口、是不是整个窗口的 DC、主人是哪个进程、它答的
type Seen = (u32, bool, u32, View);

thread_local! {
    static SEEN: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
}

/// 忘掉这条线程问过的 `window`
pub(super) fn forget(window: u32) {
    SEEN.with_borrow_mut(|seen| seen.retain(|one| one.0 != window));
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// DC 画在别的进程的窗口上：是哪个进程（Mac 的进程号），窗口在哪儿、看得见哪几块。自己的窗口、窗口没了的答 None
    pub(super) fn far_view(&self, dc: &Dc) -> Option<(u32, View)> {
        if dc.memory || dc.window == 0 {
            return None;
        }
        self.look_afar(dc.window, dc.whole)
    }

    fn look_afar(&self, window: u32, whole: bool) -> Option<(u32, View)> {
        let known = SEEN.with_borrow(|seen| {
            seen.iter().find(|one| (one.0, one.1) == (window, whole)).map(|one| (one.2, one.3.clone()))
        });
        if known.is_some() {
            return known;
        }
        let process = self.owner_abroad(window.into())?;
        let view = self.elsewhere.get()?.view(process, window, whole).ok()?;
        SEEN.with_borrow_mut(|seen| seen.push((window, whole, process, view.clone())));
        Some((process, view))
    }

    /// 别的进程的窗口，它在就答句柄（XG/get、XG/get_destroyed）
    pub(super) fn window_afar(&self, hwnd: u64) -> Option<u32> {
        forget(hwnd as u32);
        self.look_afar(hwnd as u32, false).map(|_| hwnd as u32)
    }

    /// 读别的进程的画面。那边没了的读出来是白的（和还没画过的窗口一样）
    pub(super) fn read_afar(&self, process: u32, top: u32, r: Rect, out: &mut Vec<u32>) {
        let read = self.elsewhere.get().map(|abroad| abroad.read_picture(process, top, r, out));
        if !matches!(read, Some(Ok(()))) {
            out.clear();
            out.resize(r.width().max(0) as usize * r.height().max(0) as usize, pixel(0xff_ffff));
        }
    }

    /// 在别的进程的画面的 `r` 上画：抄过来、`f` 画、把画过的写回去。`mask` 是只许碰哪几块（画面坐标）。
    /// `f` 拿到的画面和主人那张坐标一样（右下角到 `r` 为止，`r` 以外是空的）
    pub(super) fn edit_afar(
        &self,
        (process, top): (u32, u32),
        r: Rect,
        mask: Option<&[Rect]>,
        f: impl FnOnce(&mut Surface, Rect),
    ) {
        let r = intersect(&r, &Rect { left: 0, top: 0, right: i32::MAX, bottom: i32::MAX });
        if is_empty(&r) {
            return;
        }
        let mut pixels = Vec::new();
        self.read_afar(process, top, r, &mut pixels);
        let mut surface = Surface::blank(r.right, r.bottom, 0);
        surface.blt(r, &pixels, 0, 0xcc);
        surface.take_dirty();
        f(&mut surface, r);
        let Some(dirty) = surface.take_dirty() else { return };
        let dirty = intersect(&dirty, &r);
        if is_empty(&dirty) {
            return;
        }
        // XG/clipping_fill：写回的每一块都要在脏矩形里。画刷已经逐块裁好，能直接用原来的列表。
        let clipped;
        let parts = match mask {
            None => std::slice::from_ref(&dirty),
            Some([]) => return,
            Some(parts) if parts.iter().all(|p| intersect(p, &dirty) == *p) => parts,
            Some(parts) => {
                clipped = parts.iter().map(|p| intersect(p, &dirty)).filter(|p| !is_empty(p)).collect::<Vec<_>>();
                if clipped.is_empty() {
                    return;
                }
                &clipped
            }
        };
        surface.read_into(dirty, &mut pixels);
        if let Some(abroad) = self.elsewhere.get() {
            // 主人刚没了：画不上，和画在没了的窗口上一样
            let _ = abroad.write_picture(process, top, dirty, parts, &pixels);
        }
    }

    // ---------- 主人这边 ----------

    /// 别的进程要往 `window` 上画，它是什么样；不是这里的窗口答 None
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn look(&self, window: u32, whole: bool) -> Option<View> {
        let window = self.windows.full(window.into())?;
        let top = self.windows.canvas_root(window.into())?;
        let area = self.canvas_area(top)?;
        // 只拿来算看得见的那块，不进表
        let dc = Dc { window, whole, ..Dc::default() };
        let (_, bounds) = self.dc_place(&dc)?;
        let visible = if self.visible(window.into()) { self.system_region(&dc) } else { Region::empty() };
        Some(View { top, bounds, area, visible })
    }

    /// 别的进程要读顶层窗口 `top` 画面里的 `r`
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn give_picture(&self, top: u32, r: Rect, out: &mut [u32]) {
        let canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        match canvases.get(&top).and_then(|c| c.surface.as_ref()) {
            Some(surface) => base_nt::view::copy_out(&surface.pixels, (surface.width, surface.height), r, out),
            None => base_nt::view::copy_out(&[], (0, 0), r, out),
        }
    }

    /// 别的进程画好的 `r`，写进顶层窗口 `top` 画面里的 `parts`，上屏
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn take_strokes(&self, top: u32, r: Rect, parts: &[Rect], pixels: &[u32]) {
        if self.windows.full(top.into()).is_none() {
            return;
        }
        let width = r.width() as usize;
        self.edit(bitmap::Target::Canvas(top), r, |surface, _| {
            // 问完大小以后窗口又小了：只写还在的
            let now = Rect { left: 0, top: 0, right: surface.width, bottom: surface.height };
            let mut lines = Vec::new();
            for part in parts.iter().map(|part| intersect(part, &now)).filter(|part| !is_empty(part)) {
                lines.clear();
                for row in part.top..part.bottom {
                    let at = (row - r.top) as usize * width + (part.left - r.left) as usize;
                    lines.extend_from_slice(&pixels[at..at + part.width() as usize]);
                }
                surface.blt(part, &lines, 0, 0xcc);
            }
        });
        self.present(top);
    }
}
