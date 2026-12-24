// SPDX-License-Identifier: LGPL-2.1-or-later
//! 滚一块画面（`NtUserScrollWindowEx`、`NtUserScrollDC`；文档「ScrollWindowEx」「ScrollWindow」「ScrollDC」）：哪些点拷过去、
//! 哪些地方露出来在 [`base_nt::scroll_area`]；这里拷像素、记下要画的、挪子窗口。答什么照真 Windows 2025 的 `Window/sx_*`、
//! `Window/mo_scroll*`（`tools/nt-answers/w_scrollwin.h`、`w_more.h`）。参数的摆法照 Wine 的 ntuser.h（线索）。

use super::*;
use base_nt::region::Region;
use base_nt::scroll_area::{scroll, Scrolled};

/// 文档「ScrollWindowEx」的 flags
const SW_SCROLLCHILDREN: u32 = 1;
const SW_INVALIDATE: u32 = 2;
const SW_ERASE: u32 = 4;
/// 借来的 user32 的 ScrollWindow 带的（Wine 的 ntuser.h）：它是 BOOL
const SW_NODCCACHE: u32 = 0x8000;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 程序给的矩形，0 是 `whole`；读不到答 None
    fn rect_or(&self, at: u64, whole: Rect) -> Option<Rect> {
        if at == 0 {
            return Some(whole);
        }
        let mut b = [0u8; 16];
        self.memory.read(at, &mut b).then(|| rect_from(&b))
    }

    /// 在 `dc` 那块像素上把 `done`（设备坐标）里拷好的那些点从 (`dx`, `dy`) 以前的地方拷过来。来源、落点都得在画得到的地方里
    /// （[`Calls::base_pixels`] 的那块：画面是程序交来的窗口一点也没有）
    fn copy_scrolled(&self, dc: &Dc, done: &Scrolled, (dx, dy): (i32, i32)) {
        let Some((target, to, bounds)) = self.base_pixels(dc) else { return };
        let there = Region::rect(intersect(&bounds, &offset(&bounds, dx, dy)));
        let copied = done.copied.offset(to.0, to.1).combine(&there, base_nt::region::RGN_AND).unwrap_or_default();
        if copied.is_empty() {
            return;
        }
        let on = copied.bounds();
        self.note_pixels(dc, on);
        let from = offset(&on, -dx, -dy);
        // 来源和落点会叠着：先整块读出来
        let pixels = self.pixels_in(target, from);
        let width = on.width() as usize;
        // 别的进程的窗口（[`super::afar`]）只写拷好的，中间没动的不写回去
        let mask = matches!(target, bitmap::Target::Afar(..)).then_some(&copied);
        self.edit_in(mask, target, on, |surface, at| {
            let mut piece = Vec::new();
            for r in copied.rects() {
                piece.clear();
                for y in r.top..r.bottom {
                    let start = (y - on.top) as usize * width + (r.left - on.left) as usize;
                    piece.extend_from_slice(&pixels[start..start + r.width() as usize]);
                }
                surface.blt(offset(r, at.left - on.left, at.top - on.top), &piece, 0, 0xcc);
            }
        });
        if let bitmap::Target::Canvas(top) = target {
            self.present(top);
        }
    }

    /// 露出来的交给程序：区域、包住它的矩形
    fn give_exposed(&self, exposed: &Region, region: u64, rect: u64) {
        if region != 0 {
            self.replace_region(region as u32, exposed.clone());
        }
        if rect != 0 {
            self.memory.write(rect, &rect_bytes(&exposed.bounds()));
        }
    }

    /// `NtUserScrollWindowEx(窗口, dx, dy, 滚哪块, 裁剪, 区域, 矩形, flags)`：答露出来的区域是哪一种（文档「ScrollWindowEx」）。
    /// 看不见的窗口、挪 0 的答 NULLREGION；SW_INVALIDATE 把露出来的记成要画的，SW_ERASE 还要擦背景（自己单给没有用，
    /// `sx_erase_alone`）。窗口不在答 0、错误码 1400
    pub(in crate::calls) fn scroll_window(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(hwnd) = self.windows.full(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let by = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        let flags = a.get(7) as u32;
        let children = flags & SW_SCROLLCHILDREN != 0;
        let Some(client) = self.client_size(u64::from(hwnd)) else { return Status(0) };
        let Some((part, clip)) = self.rect_or(a.get(3), client).zip(self.rect_or(a.get(4), client)) else {
            self.set_last_error(998);
            return Status(0);
        };
        // 插入符先收起来，滚完再放（文档「ScrollWindowEx」）
        let caret = self.caret_away(hwnd);
        let done = self.scroll_canvas(hwnd, part, clip, by, children);
        self.give_exposed(&done.exposed, a.get(5), a.get(6));
        if children && by != (0, 0) {
            self.scroll_children(hwnd, (a.get(3) != 0).then_some(part), by);
        }
        if flags & SW_INVALIDATE != 0 && !done.exposed.is_empty() {
            let erase = flags & SW_ERASE != 0;
            self.windows.with(u64::from(hwnd), |w| w.update.invalidate_region(&done.exposed, erase));
            self.sync_paint(hwnd);
        }
        if caret {
            self.caret_back(hwnd, if children { by } else { (0, 0) });
        }
        // ScrollWindow 成了就答 TRUE（`Window/mo_scroll_window`）
        Status(if flags & SW_NODCCACHE != 0 { 1 } else { done.exposed.kind() as u32 })
    }

    /// 在窗口的画面上滚（客户区坐标）。带着子窗口滚的（`children`）子窗口的画面一起拷，不管 WS_CLIPCHILDREN（`sx_kids`）
    fn scroll_canvas(&self, hwnd: u32, part: Rect, clip: Rect, by: (i32, i32), children: bool) -> Scrolled {
        let Some(hdc) = self.new_dc(hwnd, false, None, false) else { return Scrolled::default() };
        let done = self.find_dc(u64::from(hdc)).and_then(|dc| {
            let ((x, y), _) = self.dc_place(&dc)?;
            let visible = self.visible_region(&dc, !children).offset(-x, -y);
            let pending = self.windows.with(u64::from(hwnd), |w| w.update.region.clone())?;
            let done = scroll(part, clip, &visible, &pending, by);
            self.copy_scrolled(&dc, &done, by);
            Some(done)
        });
        self.free_dc(u64::from(hdc));
        done.unwrap_or_default()
    }

    /// 子窗口（藏着的也算）跟着挪：给了滚动矩形的只挪碰得到它的，也不告诉它们；没给的都挪，每个收到 WM_MOVE
    /// （真 Windows 的 `Window/sx_kids`、`sx_kids_part`、`sx_kids_touch`、`sx_hidden_kid`）
    fn scroll_children(&self, hwnd: u32, part: Option<Rect>, (dx, dy): (i32, i32)) {
        let Some(client) = self.windows.with(u64::from(hwnd), |w| w.client) else { return };
        let part = part.map(|r| offset(&r, client.left, client.top));
        let mut moved = Vec::new();
        for child in self.windows.children(hwnd) {
            let hit = self.windows.with(u64::from(child), |w| {
                let hit = part.is_none_or(|part| !is_empty(&intersect(&part, &w.window)));
                if hit {
                    (w.window, w.client) = (offset(&w.window, dx, dy), offset(&w.client, dx, dy));
                }
                hit
            });
            if hit == Some(true) {
                self.windows.shift_descendants(child, dx, dy);
                moved.push(child);
            }
        }
        if part.is_none() {
            for child in moved {
                self.send_move(child);
            }
        }
    }

    /// `NtUserScrollDC(DC, dx, dy, 滚哪块, 裁剪, 区域, 矩形)`（文档「ScrollDC」）：只拷，不记要画的；露出来的是设备坐标
    /// （文档说矩形是客户区坐标，不管映射方式）。不是 DC 答 0
    pub(in crate::calls) fn scroll_dc(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let by = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        let visible = self.effective_region(&dc);
        let whole = visible.bounds();
        // 反着给的是空的，和 ScrollWindowEx 一样，不替它摆正
        let device = |at: u64| match at {
            0 => Some(whole),
            at => self.rect_or(at, whole).map(|r| if is_empty(&r) { r } else { dc.device_rect(r) }),
        };
        let Some((part, clip)) = device(a.get(3)).zip(device(a.get(4))) else {
            self.set_last_error(998);
            return Status(0);
        };
        let done = scroll(part, clip, &visible, &Region::empty(), by);
        self.copy_scrolled(&dc, &done, by);
        self.give_exposed(&done.exposed, a.get(5), a.get(6));
        Status(1)
    }
}
