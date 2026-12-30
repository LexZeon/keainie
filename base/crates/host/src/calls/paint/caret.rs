// SPDX-License-Identifier: LGPL-2.1-or-later
//! 插入符（`NtUserCreateCaret` 这几个，规矩在 [`base_nt::caret`]）：画在窗口的画面上，画一遍、擦一遍都是把那块反色（真 Windows 2025 的
//! `Window/mo_caret_paint`）。闪是取消息、等消息时顺手做的（[`Calls::chores`]），程序一直不取消息就不闪，和 Windows 看着一样。
//! 参数的摆法照 Wine 的 ntuser.h（线索）。

use super::*;
use base_nt::caret::{Carets, Flip, Look};
use base_nt::metrics::{less, plus};
use base_nt::win_event::*;

/// 文档「CreateCaret」：hBitmap 给 1 是灰的
const GRAY: u64 = 1;
/// 文档「GetSystemMetrics」的 SM_CXBORDER、SM_CYBORDER：宽、高给 0 的用窗口边框那么宽
const SM_CXBORDER: i32 = 5;
const SM_CYBORDER: i32 = 6;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 这条线程的插入符
    fn with_caret<R>(&self, f: impl FnOnce(&mut Carets) -> R) -> R {
        self.with_own_queue(|queue| f(&mut queue.caret))
    }

    /// 把窗口客户区的一块翻一遍；窗口看不见的不画
    pub(in crate::calls) fn flip_caret(&self, flip: &Flip) {
        if !self.visible(u64::from(flip.window)) {
            return;
        }
        let Some(hdc) = self.new_dc(flip.window, false, None, false) else { return };
        if let Some(dc) = self.find_dc(u64::from(hdc)) {
            let (width, whole) = (flip.rect.width(), flip.rect);
            // 裁掉的那几行、几列还要对得上位图：先看窗口坐标到画面坐标差多少
            if let Some(place) = self.place_of(&dc) {
                let (dx, dy) = place.to;
                self.paint_in(&dc, &place, whole, |surface, r| match &flip.look {
                    Look::Solid => {
                        surface.blt(r, &[], 0, 0x55);
                    }
                    look => {
                        for y in r.top..r.bottom {
                            for x in r.left..r.right {
                                let (cx, cy) = whole.local(less((x, y), (dx, dy)));
                                let mask = match look {
                                    Look::Bitmap(pixels) => {
                                        pixels.get((cy * width + cx) as usize).copied().unwrap_or(0) & 0xff_ffff
                                    }
                                    _ if (cx + cy) & 1 == 0 => 0xff_ffff,
                                    _ => 0,
                                };
                                if let Some(p) = surface.pixels.get_mut((y * surface.width + x) as usize) {
                                    *p ^= mask;
                                }
                            }
                        }
                        surface.touch(r);
                    }
                });
            }
        }
        self.free_dc(u64::from(hdc));
    }

    fn flip_all(&self, flips: impl IntoIterator<Item = Flip>) {
        for flip in flips {
            self.flip_caret(&flip);
        }
    }

    /// `NtUserCreateCaret(窗口, 位图, 宽, 高)`（文档「CreateCaret」）：这条线程原来的毁掉，新的藏着。给了位图的照位图的大小。
    /// 窗口不在、不是这条线程的答 0（前一种错误码 1400）
    pub(in crate::calls) fn create_caret(&self, a: &Arguments) -> Status {
        let Some(full) = self.windows.full(a.get(0)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if self.windows.with(a.get(0), |w| w.thread) != Some(Self::thread_id()) {
            self.set_last_error(base_nt::caret::ERROR_ACCESS_DENIED);
            return Status(0);
        }
        let (mut width, mut height) = (a.get(2) as u32 as i32, a.get(3) as u32 as i32);
        let mut look = if a.get(1) == GRAY { Look::Gray } else { Look::Solid };
        if a.get(1) > GRAY {
            let Some((target, whole)) = self.bitmap_target(a.get(1) as u32) else { return Status(0) };
            let pixels = self.pixels_in(target, whole);
            (width, height) = (whole.width(), whole.height());
            look = Look::Bitmap(std::sync::Arc::new(pixels));
        }
        // 「CreateCaret」的尺寸是窗口逻辑单位，给位图时直接取位图尺寸。
        let scale = self.window_scale(full.into());
        let border = |given: i32, index| {
            if given == 0 {
                base_nt::metrics::system_metric_at(index, &self.screen_at(scale), 96 * scale as u32)
            } else {
                given
            }
        };
        let (width, height) = (border(width, SM_CXBORDER), border(height, SM_CYBORDER));
        let before = self.caret_before();
        let old = self.with_caret(|c| c.create(full, width, height, look));
        self.flip_all(old);
        if let Some((window, ..)) = before {
            self.announce(EVENT_OBJECT_DESTROY, window, OBJID_CARET, 0);
        }
        self.announce(EVENT_OBJECT_CREATE, full, OBJID_CARET, 0);
        Status(1)
    }

    /// `NtUserDestroyCaret()`（文档「DestroyCaret」）：没有的答 0、错误码 5
    pub(in crate::calls) fn destroy_caret(&self, _: &Arguments) -> Status {
        let before = self.caret_before();
        match self.with_caret(Carets::destroy) {
            Ok(old) => {
                self.flip_all(old);
                self.announce_caret(before);
                Status(1)
            }
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// 动插入符以前是什么样，给 [`Self::announce_caret`]；没人装钩子的不看
    fn caret_before(&self) -> Option<(u32, bool, Rect)> {
        // ADR 0328：只在另一进程听 Events/edit 的显隐、位置和销毁，也要留旧状态。
        // 和 announce 一样先看两边有没有人听，具体种类由它筛。
        if self.has_event_hooks.load(Ordering::Acquire) || self.event_mask.load(Ordering::Acquire) != 0 {
            self.with_caret(|c| c.info())
        } else {
            None
        }
    }

    /// 插入符和刚才（`before`）比变了什么，报给窗口事件的钩子（真 Windows 2025 的 `Events/kid`、`edit`：藏着挪也报；
    /// 显示着就毁掉的先报藏）
    fn announce_caret(&self, before: Option<(u32, bool, Rect)>) {
        let Some((window, shown, at)) = before else { return };
        let now = self.with_caret(|c| c.info());
        if shown && now.is_none_or(|(_, still, _)| !still) {
            self.announce(EVENT_OBJECT_HIDE, window, OBJID_CARET, 0);
        }
        match now {
            None => self.announce(EVENT_OBJECT_DESTROY, window, OBJID_CARET, 0),
            Some((.., place)) if place != at => self.announce(EVENT_OBJECT_LOCATIONCHANGE, window, OBJID_CARET, 0),
            Some((_, true, _)) if !shown => self.announce(EVENT_OBJECT_SHOW, window, OBJID_CARET, 0),
            Some(_) => {}
        }
    }

    /// ShowCaret、HideCaret 给的窗口：0 是不管哪个；不在的错误码 1400
    fn caret_window(&self, hwnd: u64) -> Result<Option<u32>, ()> {
        if hwnd == 0 {
            return Ok(None);
        }
        let full = self.windows.full(hwnd);
        if full.is_none() {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        }
        full.map(Some).ok_or(())
    }

    fn caret_answer(&self, answer: Result<Option<Flip>, Option<u32>>) -> Status {
        match answer {
            Ok(flip) => {
                self.flip_all(flip);
                Status(1)
            }
            Err(code) => {
                if let Some(code) = code {
                    self.set_last_error(code);
                }
                Status(0)
            }
        }
    }

    /// `NtUserShowCaret(窗口)`（文档「ShowCaret」）
    pub(in crate::calls) fn show_caret(&self, a: &Arguments) -> Status {
        let Ok(window) = self.caret_window(a.get(0)) else { return Status(0) };
        let before = self.caret_before();
        let status = self.caret_answer(self.with_caret(|c| c.show(window, counter(), Self::blink_time())));
        self.announce_caret(before);
        status
    }

    /// `NtUserHideCaret(窗口)`（文档「HideCaret」）
    pub(in crate::calls) fn hide_caret(&self, a: &Arguments) -> Status {
        let Ok(window) = self.caret_window(a.get(0)) else { return Status(0) };
        let before = self.caret_before();
        let status = self.caret_answer(self.with_caret(|c| c.hide(window)));
        self.announce_caret(before);
        status
    }

    /// `NtUserSetCaretPos(x, y)`（文档「SetCaretPos」）：没有插入符答 0、错误码 5
    pub(in crate::calls) fn set_caret_pos(&self, a: &Arguments) -> Status {
        let (x, y) = (a.get(0) as u32 as i32, a.get(1) as u32 as i32);
        let before = self.caret_before();
        // 微软「SetCaretPos」「GetCaretPos」的 DPI 说明：用窗口客户区的逻辑坐标，
        // 不随调用线程的 DPI 感知换算。事件钩子只决定要不要通知。
        super::super::edit::changed();
        match self.with_caret(|c| c.place(x, y, counter(), Self::blink_time())) {
            Ok(flips) => {
                self.flip_all(flips.into_iter().flatten());
                self.announce_caret(before);
                Status(1)
            }
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// `NtUserGetCaretPos(POINT *)`（文档「GetCaretPos」）：没有插入符也答上次的位置
    pub(in crate::calls) fn get_caret_pos(&self, a: &Arguments) -> Status {
        let (x, y) = self.with_caret(|c| c.pos());
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&x.to_le_bytes());
        b[4..].copy_from_slice(&y.to_le_bytes());
        Status(u32::from(self.memory.write(a.get(0), &b)))
    }

    /// 滚画面以前：这个窗口上的插入符先藏起来，答它在哪（客户区坐标，之后 [`Self::caret_back`]）；没有答 None
    pub(super) fn caret_away(&self, hwnd: u32) -> Option<Rect> {
        let (flip, rect) = self.with_caret(|c| Some((c.hide(Some(hwnd)).ok()?, c.info()?.2)))?;
        self.flip_all(flip);
        Some(rect)
    }

    /// 滚完放回来，挪 (`dx`, `dy`)：带着子窗口滚、碰得到滚动矩形的才跟着挪（[`base_nt::scroll_area::caret_follows`]）
    pub(super) fn caret_back(&self, hwnd: u32, (dx, dy): (i32, i32)) {
        if (dx, dy) != (0, 0) {
            // ScrollWindowEx 进来时已换成窗口单位。
            let (x, y) = plus(self.with_caret(|c| c.pos()), (dx, dy));
            if let Ok(flips) = self.with_caret(|c| c.place(x, y, counter(), Self::blink_time())) {
                self.flip_all(flips.into_iter().flatten());
            }
        }
        if let Ok(flip) = self.with_caret(|c| c.show(Some(hwnd), counter(), Self::blink_time())) {
            self.flip_all(flip);
        }
    }

    /// BeginPaint 之前：这个窗口上的插入符先藏起来（文档「BeginPaint」）
    pub(super) fn caret_begin_paint(&self, hwnd: u32) {
        let flip = self.with_caret(|c| c.begin_paint(hwnd));
        self.flip_all(flip);
    }

    /// EndPaint 之后放回来（文档「EndPaint」）
    pub(super) fn caret_end_paint(&self, hwnd: u64) {
        let Some(full) = self.windows.full(hwnd) else { return };
        let flip = self.with_caret(|c| c.end_paint(full, counter(), Self::blink_time()));
        self.flip_all(flip);
    }
}
