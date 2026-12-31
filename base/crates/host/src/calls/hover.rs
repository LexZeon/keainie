// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯鼠标（`NtUserTrackMouseEvent`，规矩在 [`base_nt::hover`]）、等消息（`NtUserWaitMessage`），和取消息、等消息时顺手做的
//! 底座自己的事（[`Calls::chores`]：插入符闪、鼠标停够了没有）。
//! 答什么照真 Windows 2025 的 `Window/mo_track*`、`mo_misc`（`tools/nt-answers/w_more.h`）；参数的摆法照 Wine 的 ntuser.h（线索）。

use super::*;
use base_nt::hover::*;

/// 文档「TRACKMOUSEEVENT」在 64 位程序里：cbSize 4、dwFlags 4、hwndTrack 8、dwHoverTime 4，对齐到 24
const TRACK_SIZE: usize = 24;
/// 文档「System Error Codes」
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_FLAGS: u32 = 1004;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 鼠标消息此刻给谁、是不是在它的客户区里（抓着鼠标的窗口当在客户区里）：照它上回对 WM_NCHITTEST 答的，还没问过的看矩形
    fn hover_under(&self) -> Under {
        let (hwnd, x, y) = self.under_cursor(self.buttons_held())?;
        let above = self.windows.with(u64::from(hwnd), |w| w.client)?;
        let scale = self.window_scale(hwnd.into());
        // 盖在上面、答「透过去」的不算，算底下收到消息的那个（[`Calls::hardware_mouse`]）
        let hwnd = self.passed_to(hwnd);
        let (client, thread) = self.windows.with(u64::from(hwnd), |w| (w.client, w.thread))?;
        let at = base_nt::metrics::plus((x, y), (above.left, above.top));
        let (x, y) = client.local(base_nt::metrics::point_in(at, scale, self.window_scale(hwnd.into())));
        let told = {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&thread).and_then(|q| q.hover.hit(hwnd))
        };
        let inside = told.unwrap_or(x >= 0 && y >= 0 && x < client.width() && y < client.height());
        Some((hwnd, inside || self.input.of(thread).capture == hwnd))
    }

    /// 光标挪了、抓着鼠标的换了、窗口动了：有窗口盯着鼠标的看看是不是离开了，离开了投一条。`told` 那条线程刚放了一条 WM_MOUSEMOVE，
    /// 等它取走那一条时再看（[`Calls::hover_taken`]）：真 Windows 里先是新窗口的 WM_MOUSEMOVE、后是原来那个的 WM_MOUSELEAVE（`Window/un_*`）
    pub(super) fn hover_moved(&self, told: Option<u64>) {
        {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !queues.iter().any(|(&thread, q)| q.hover.is_on() || (q.hot_caption.is_some() && Some(thread) != told)) {
                return;
            }
        }
        self.hover_now(self.hover_under(), |thread| Some(thread) != told);
    }

    /// 这条线程取走了一条给 `hwnd` 的鼠标消息，`inside` 是它答的在不在客户区里：它盯着的看看是不是离开了
    pub(super) fn hover_taken(&self, hwnd: u32, inside: bool) {
        let me = Self::thread_id();
        let mut left = None;
        let on = {
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get_mut(&me).is_some_and(|q| {
                if q.hot_caption.is_some_and(|h| h != hwnd || inside) {
                    left = q.hot_caption.take();
                }
                q.hover.landed(hwnd, inside);
                q.hover.is_on()
            })
        };
        if let Some(old) = left {
            self.light_caption(old, 0, false);
        }
        if on {
            self.hover_now(self.hover_under(), |thread| thread == me);
        }
    }

    /// 光标离开了这个程序的 Mac 窗口（到了别的程序上面）：盯着的都算离开；按着键拖出去的不算
    pub(super) fn hover_gone(&self) {
        if !self.buttons_held() {
            self.pointer_moved(None);
            self.hover_now(None, |_| true);
        }
    }

    /// `whose` 的那几条线程盯着的，鼠标此刻给 `under`
    fn hover_now(&self, under: Under, whose: impl Fn(u64) -> bool) {
        let now = self.queue_now();
        let mut said = Vec::new();
        for (&thread, queue) in
            self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter_mut().filter(|(&t, _)| whose(t))
        {
            // 文档「WM_NCMOUSELEAVE」：离开本线程管的窗口，回原线程撤高亮，不替程序登记跟踪。
            if queue.hot_caption.is_some_and(|h| under != Some((h, false))) {
                if let Some(h) = queue.hot_caption.take() {
                    queue.push_event(base_nt::queue::Event::LeaveCaption(h));
                    said.push(thread);
                }
            }
            if let Some((hwnd, message)) = queue.hover.moved(under, now.pt, now.at) {
                queue.post(base_nt::queue::Message { hwnd, message, wparam: 0, lparam: 0, time: now.tick, pt: now.pt });
                said.push(thread);
            }
        }
        for thread in said {
            self.notify_queue(thread);
        }
    }

    /// `NtUserTrackMouseEvent(TRACKMOUSEEVENT *)`（文档「TrackMouseEvent」）：大小不对设 87，认不得的标志设 1004，窗口不在设 1400，
    /// 都答 0；TME_QUERY 写回此刻盯着的
    pub(super) fn track_mouse_event(&self, a: &Arguments) -> Status {
        let mut b = [0u8; TRACK_SIZE];
        if !self.memory.read(a.get(0), &mut b) {
            self.set_last_error(998);
            return Status(0);
        }
        let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let (size, flags, time) = (word(0) as usize, word(4), word(16));
        let hwnd = u64::from_le_bytes(b[8..16].try_into().unwrap());
        if size != TRACK_SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let me = Self::thread_id();
        if flags & TME_QUERY != 0 {
            let (flags, window, time) = {
                let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                queues.get(&me).map_or((0, 0, 0), |q| q.hover.query())
            };
            b[4..8].copy_from_slice(&flags.to_le_bytes());
            b[8..16].copy_from_slice(&u64::from(window).to_le_bytes());
            b[16..20].copy_from_slice(&time.to_le_bytes());
            return Status(u32::from(self.memory.write(a.get(0), &b)));
        }
        if flags & !(TME_HOVER | TME_LEAVE | TME_NONCLIENT | TME_CANCEL) != 0 {
            self.set_last_error(ERROR_INVALID_FLAGS);
            return Status(0);
        }
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let thread = self.windows.with(hwnd, |w| w.thread).unwrap_or(me);
        let under = self.hover_under();
        let now = self.queue_now();
        let posted = {
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // 建窗口的线程有队列；没有的是线程已经没了，窗口也跟着没
            let Some(queue) = queues.get_mut(&thread) else { return Status(1) };
            if flags & TME_CANCEL != 0 {
                queue.hover.cancel(full, flags);
                None
            } else {
                let gone = queue.hover.start(full, flags, time, under, now.pt, now.at);
                if let Some((hwnd, message)) = gone {
                    let (time, pt) = (now.tick, now.pt);
                    queue.post(base_nt::queue::Message { hwnd, message, wparam: 0, lparam: 0, time, pt });
                }
                gone
            }
        };
        // 盯的是别的线程的窗口：它可能正睡着，要照新的到点时间重新算睡多久
        if posted.is_some() || thread != me {
            self.notify_queue(thread);
        }
        Status(1)
    }

    /// `NtUserWaitMessage()`（文档「WaitMessage」）：等到队列里有上次看过以后新来的（哪种都算），答 1
    pub(super) fn wait_message(&self, a: &Arguments) -> Status {
        /// 文档「GetQueueStatus」的 QS_ALLINPUT
        const QS_ALLINPUT: u32 = 0x04FF;
        Status(u32::from(self.wait_for_messages(a.at(), 0, 0, u32::MAX, QS_ALLINPUT, 0).0 != u32::MAX))
    }

    /// 这条线程顺手做的底座自己的事：插入符该闪的闪，鼠标停够了的投 WM_MOUSEHOVER（wParam 是按着的键，lParam 是光标在客户区里的位置；
    /// 非客户区的 wParam 是命中、lParam 是屏幕坐标，文档「WM_MOUSEHOVER」「WM_NCMOUSEHOVER」）。没有到点的很快回来
    pub(super) fn chores(&self) {
        let me = Self::thread_id();
        let (flip, rested) = {
            let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(queue) = queues.get_mut(&me) else { return };
            let Some(due) = queue.chores_due() else { return };
            let now = counter();
            if due > now {
                return;
            }
            (queue.caret.blink(now, Self::blink_time()), queue.hover.rested(now))
        };
        if let Some(flip) = flip {
            self.flip_caret(&flip);
        }
        let Some((hwnd, message)) = rested else { return };
        let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (x, y) = self.window_point(hwnd, (x, y));
        let (wparam, lparam) = if message == WM_MOUSEHOVER {
            let client = self.windows.with(u64::from(hwnd), |w| w.client).unwrap_or_default();
            let keys = self.desk().mouse_flags();
            let (x, y) = client.local((x, y));
            (keys, base_nt::input::point_lparam(x, y))
        } else {
            let at = low_high(x, y);
            (self.send(hwnd, base_nt::window::WM_NCHITTEST, 0, at).unwrap_or(0) as u64, at)
        };
        self.post(u64::from(hwnd), message, wparam, lparam);
    }
}
