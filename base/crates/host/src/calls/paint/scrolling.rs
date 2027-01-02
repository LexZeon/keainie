// SPDX-License-Identifier: LGPL-2.1-or-later
//! 滚一块画面（`NtUserScrollWindowEx`、`NtUserScrollDC`；文档「ScrollWindowEx」「ScrollWindow」「ScrollDC」）：哪些点拷过去、
//! 哪些地方露出来在 [`base_nt::scroll_area`]；这里拷像素、记下要画的、挪子窗口。答什么照真 Windows 2025 的 `Window/sx_*`、
//! `Window/sk_*`、`Window/mo_scroll*`（`tools/nt-answers/w_scrollwin.h`、`w_more.h`）。参数的摆法照 Wine 的 ntuser.h（线索）。

use super::*;
use base_nt::region::{Region, RGN_AND, RGN_DIFF, RGN_OR};
use base_nt::scroll_area::{caret_follows, scroll, within, Scrolled};
use base_nt::window::WS_CLIPCHILDREN;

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

    /// 在 `dc` 那块像素上把 `copied`（落点，设备坐标）里的点从 (`dx`, `dy`) 以前的地方拷过来，答真拷了的（设备坐标）。来源、落点都得在
    /// 画得到的地方里（[`Calls::base_pixels`] 的那块）：整窗 DC 伸到 Mac 画的标题栏、边框上，换进父窗口里的弹窗伸出去，那里没有像素
    fn copy_scrolled(&self, dc: &Dc, copied: &Region, (dx, dy): (i32, i32)) -> Region {
        let Some((target, to, bounds)) = self.base_pixels(dc) else { return Region::empty() };
        let copied = within(&copied.offset(to.0, to.1), bounds, (dx, dy));
        if copied.is_empty() {
            return copied;
        }
        let on = copied.bounds();
        self.note_pixels(dc, on);
        let from = on.seen_from(dx, dy);
        let (width, height) = (on.width() as usize, on.height() as usize);
        // 来源和落点会叠着：先整块读出来。窗口的画面到要改它的时候才跟上窗口现在的大小，别的线程也会这时候改窗口大小，所以窗口的、
        // 底座存的位图在改的那把锁里读；还是不够大的不拷
        let read = match target {
            bitmap::Target::Canvas(_) | bitmap::Target::Bitmap { .. } => None,
            _ => Some(self.pixels_in(target, from)),
        };
        let mut done = false;
        // 别的进程的窗口（[`super::afar`]）只写拷好的，中间没动的不写回去
        let mask = matches!(target, bitmap::Target::Afar(..)).then_some(&copied);
        self.edit_in(mask, target, on, |surface, at| {
            let (x, y) = (at.left - on.left, at.top - on.top);
            let pixels = read.unwrap_or_else(|| surface.read(offset(&from, x, y)));
            if pixels.len() != width * height {
                return;
            }
            let mut piece = Vec::new();
            done = copied.rects().iter().all(|r| {
                piece.clear();
                for row in r.top..r.bottom {
                    let start = (row - on.top) as usize * width + (r.left - on.left) as usize;
                    piece.extend_from_slice(&pixels[start..start + r.width() as usize]);
                }
                surface.blt(offset(r, x, y), &piece, 0, 0xcc)
            });
        });
        if let bitmap::Target::Canvas(top) = target {
            self.present(top);
        }
        if done {
            copied.seen_from(to.0, to.1)
        } else {
            Region::empty()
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
        // 「ScrollWindowEx」：位移和裁剪随调用线程，画面和待画区域随窗口。
        let (from, to) = (self.client_units(hwnd.into()), self.window_scale(hwnd.into()));
        let by = base_nt::metrics::point_in(by, from, to);
        let part = if a.get(3) == 0 { part } else { part.in_scale(from, to) };
        let clip = if a.get(4) == 0 { clip } else { clip.in_scale(from, to) };
        // 插入符先收起来，滚完再放（文档「ScrollWindowEx」）
        let caret = self.caret_away(hwnd);
        let done = self.scroll_canvas(hwnd, part, clip, by, children);
        self.give_exposed(&done.exposed.in_scale(to, from), a.get(5), a.get(6));
        if children && by != (0, 0) {
            self.scroll_children(hwnd, (a.get(3) != 0).then_some(part), by);
        }
        if flags & SW_INVALIDATE != 0 && !done.exposed.is_empty() {
            let erase = flags & SW_ERASE != 0;
            let look = self.windows.with(u64::from(hwnd), |w| {
                w.update.invalidate_region(&done.exposed, erase);
                (w.style, w.client)
            });
            self.sync_paint(hwnd);
            // 压到的子窗口也要画：带着滚的都算，不带着滚的看窗口有没有 WS_CLIPCHILDREN（`sk_stay`、`sk_stay_plain`）
            if let Some((_, client)) = look.filter(|(style, _)| children || style & WS_CLIPCHILDREN == 0) {
                self.uncover_children(hwnd, &done.exposed.offset(client.left, client.top));
            }
        }
        if let Some(caret) = caret {
            let follows = children && caret_follows((a.get(3) != 0).then_some(part), caret);
            self.caret_back(hwnd, if follows { by } else { (0, 0) });
        }
        // ScrollWindow 成了就答 TRUE（`Window/mo_scroll_window`）
        Status(if flags & SW_NODCCACHE != 0 { 1 } else { done.exposed.kind() as u32 })
    }

    /// 在窗口的画面上滚（客户区坐标）。带着子窗口滚的（`children`）子窗口的画面一起拷，不管 WS_CLIPCHILDREN（`sx_kids`）
    fn scroll_canvas(&self, hwnd: u32, part: Rect, clip: Rect, by: (i32, i32), children: bool) -> Scrolled {
        let Some(hdc) = self.new_dc(hwnd, false, None, false) else { return Scrolled::default() };
        let done = self.find_dc(u64::from(hdc)).and_then(|dc| {
            let ((x, y), _) = self.dc_place(&dc)?;
            // 伸到画面外面去的看不见（换进父窗口里的弹窗，真 Windows 的 `Window/sk_out`）；画面是程序交来的窗口没有这一块
            let (_, to, on) = self.base_pixels(&dc)?;
            let mut visible = self.visible_region(&dc, !children).seen_from(x, y);
            if !is_empty(&on) {
                visible = visible.combine(&Region::rect(on.seen_from(to.0, to.1)), RGN_AND)?;
            }
            let pending = self.windows.with(u64::from(hwnd), |w| w.update.region.clone())?;
            let mut done = scroll(part, clip, &visible, &pending, by);
            let copied = self.copy_scrolled(&dc, &done.copied, by);
            // 没拷成的都要重画
            done.exposed = done.exposed.combine(&done.copied.combine(&copied, RGN_DIFF)?, RGN_OR)?;
            done.copied = copied;
            Some(done)
        });
        self.free_dc(u64::from(hdc));
        done.unwrap_or_default()
    }

    /// 子窗口（藏着的也算）跟着挪：给了滚动矩形的只挪碰得到它的，也不告诉它们；没给的都挪，每个收到 WM_MOVE
    /// （真 Windows 的 `Window/sx_kids`、`sx_kids_part`、`sx_kids_touch`、`sx_hidden_kid`）
    fn scroll_children(&self, hwnd: u32, part: Option<Rect>, (dx, dy): (i32, i32)) {
        let Some((client, scale)) = self.windows.with(u64::from(hwnd), |w| (w.client, w.scale())) else { return };
        let part = part.map(|r| offset(&r, client.left, client.top));
        let mut moved = Vec::new();
        for child in self.windows.family(hwnd) {
            if !self.windows.has_block(child.into()) {
                self.scroll_guest(hwnd, child, part, (dx, dy));
                continue;
            }
            let hit = self.windows.with(u64::from(child), |w| {
                // DPI_HOSTING_BEHAVIOR_MIXED：滚动量和相交区域先换到子窗口。
                if part.is_some_and(|r| is_empty(&intersect(&r.in_scale(scale, w.scale()), &w.window))) {
                    return None;
                }
                let (dx, dy) = base_nt::metrics::point_in((dx, dy), scale, w.scale());
                (w.window, w.client) = (offset(&w.window, dx, dy), offset(&w.client, dx, dy));
                Some((dx, dy))
            });
            if let Some(Some((dx, dy))) = hit {
                self.shift_branch(child, dx, dy);
                moved.push(child);
            }
        }
        if !moved.is_empty() {
            self.settle_drawn(None);
        }
        if part.is_none() {
            for child in moved {
                self.send_move(child);
            }
        }
    }

    /// [`Calls::scroll_children`] 里别的进程的那一扇（twenty/embedded.c 的 scrolled）
    fn scroll_guest(&self, hwnd: u32, child: u32, part: Option<Rect>, by: (i32, i32)) {
        let scale = self.window_scale(hwnd.into());
        let place = |h: u32| self.windows.see(h.into(), |w| w.parent).zip(self.windows.raw_card(h.into()));
        let Some((_, card)) = place(child) else { return };
        let card = card.viewed(scale);
        if part.is_some_and(|r| is_empty(&intersect(&r, &card.window))) {
            return;
        }
        self.shift_guest(hwnd, child, by);
        if part.is_none() {
            let Some(client) = self.windows.with(hwnd.into(), |w| w.client) else { return };
            let at = (card.client.left + by.0 - client.left, card.client.top + by.1 - client.top);
            let (x, y) = base_nt::metrics::point_in(at, scale, self.window_scale(child.into()));
            let _ = self.family_message(child, base_nt::window::WM_MOVE, 0, base_nt::input::point_lparam(x, y));
        }
    }

    /// DC 的窗口还等着画的地方（DC 的设备坐标）；内存 DC、屏幕 DC 没有
    fn pending_on(&self, dc: &Dc) -> Region {
        let update =
            self.windows.with(u64::from(dc.window), |w| (w.update.region.clone(), w.client)).filter(|_| !dc.memory);
        match (update, self.dc_place(dc)) {
            (Some((region, client)), Some(((x, y), _))) => {
                let (x, y) = base_nt::metrics::less((client.left, client.top), (x, y));
                region.offset(x, y)
            }
            _ => Region::empty(),
        }
    }

    /// `NtUserScrollDC(DC, dx, dy, 滚哪块, 裁剪, 区域, 矩形)`（文档「ScrollDC」）：只拷，不记要画的；露出来的是设备坐标
    /// （文档说矩形是客户区坐标，不管映射方式）。窗口还等着画的地方没有对的像素，也不拷（真 Windows 的 `Window/sk_dc_pending`）。
    /// 整窗 DC 连边框、标题栏一起算（`sk_window_dc`）。不是 DC 答 0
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
        let done = scroll(part, clip, &visible, &self.pending_on(&dc), by);
        if self.copy_scrolled(&dc, &done.copied, by) != done.copied {
            // 标题栏、边框是 Mac 画的，画面里没有
            self.not_done("NtUserScrollDC", 0, Some("和 Mac 画的标题栏、边框之间的拷贝"));
        }
        self.give_exposed(&done.exposed, a.get(5), a.get(6));
        Status(1)
    }
}
