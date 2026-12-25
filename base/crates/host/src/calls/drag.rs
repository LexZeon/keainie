// SPDX-License-Identifier: LGPL-2.1-or-later
//! 拖标题栏挪窗口、拖边角改大小（文档「WM_SYSCOMMAND」的 SC_MOVE、SC_SIZE，「WM_ENTERSIZEMOVE」「WM_SIZING」「WM_MOVING」
//! 「WM_EXITSIZEMOVE」）。Mac 窗口自己的标题栏由 AppKit 管；走到这里的是程序自己画标题栏、自己画右下角手柄的窗口：
//! 它在客户区里答 HTCAPTION，或者按下时发 SC_SIZE。DefWindowProc 在这里转自己的循环，直到松开键、按了 Esc。
//!
//! 次序照真 Windows 的 `Window/zm_drag_*`、`Window/zn_grip_*`、`Window/zn_own_*`（tools/nt-answers/w_zoom.h、w_zoom2.h）：
//! 挪的先 WM_CAPTURECHANGED；WM_GETMINMAXINFO → WM_ENTERSIZEMOVE → 每动一下 WM_SIZING（WM_MOVING），照窗口过程改过的矩形摆一次
//! （0x214） → 松开：WM_CAPTURECHANGED、再摆一次（大小 0x204、位置 0x205）→ WM_EXITSIZEMOVE。
//! 边拖边画整个窗口（SPI_GETDRAGFULLWINDOWS 是 1 时那样）：真 Windows 的那台服务器关着它、只画一个虚框，Mac 上的窗口都是跟着走的。

use super::*;
use base_nt::metrics::Rect;
use base_nt::window::*;
use base_nt::zoom::{self, State};

const WM_SIZING: u32 = 0x0214;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_MOVING: u32 = 0x0216;
const WM_ENTERSIZEMOVE: u32 = 0x0231;
const WM_EXITSIZEMOVE: u32 = 0x0232;
/// WM_MOVING 的 wParam：文档没写，真 Windows 每次都是 9（`Window/zn_own_caption`）
const MOVING_CODE: u64 = 9;

/// 拖动时来的一条
enum Next {
    /// 光标到了这里
    To((i32, i32)),
    /// 在这里松开
    Drop((i32, i32)),
    /// 按了 Esc：回到原来的地方
    Back,
    /// 窗口没了、鼠标给别人抓走了、程序要退出了：停在现在的地方
    Stop,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// WM_SYSCOMMAND 的 SC_MOVE | HTCAPTION、SC_SIZE | WMSZ_*。用键盘挪、改大小的（SC_MOVE、SC_SIZE 不带方向，窗口菜单里选的）还没做。
    /// 最大化、最小化着的不拖
    pub(super) fn drag(&self, hwnd: u32, command: u32) {
        let at = u64::from(hwnd);
        let edge = match (command & 0xFFF0, command & 0xF) {
            (zoom::SC_MOVE, 2) => 0,
            (zoom::SC_SIZE, edge @ 1..=8) => edge,
            _ => return self.not_done("WM_SYSCOMMAND", command, Some("用键盘挪窗口、改大小")),
        };
        let Some((style, from, parent)) = self.windows.with(at, |w| (w.style, w.window, w.parent)) else { return };
        if State::of(style) != State::Normal || !self.owns(hwnd) {
            return;
        }
        let me = Self::thread_id();
        let start = self.message_point();
        if self.input.set_capture(me, hwnd) != hwnd && edge == 0 {
            let _ = self.send(hwnd, WM_CAPTURECHANGED, 0, 0);
        }
        let Some(info) = self.ask_min_max(hwnd) else { return };
        let (least, most) = ((info[6], info[7]), (info[8], info[9]));
        self.input.set_capture(me, hwnd);
        crate::cocoa::follow_cursor(true);
        // 真 Windows 2025 的 `Events/loop_move`
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_MOVESIZESTART, hwnd);
        let _ = self.send(hwnd, WM_ENTERSIZEMOVE, 0, 0);
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTURESTART, hwnd);
        let mut now = from;
        let end = loop {
            let next = self.drag_message(hwnd);
            let (Next::To(point) | Next::Drop(point)) = next else {
                break if matches!(next, Next::Back) { from } else { now };
            };
            let asked = zoom::dragged(from, edge, (point.0 - start.0, point.1 - start.1), least, most);
            if asked != now {
                now = self.drag_step(hwnd, parent, edge, asked);
            }
            if matches!(next, Next::Drop(_)) {
                break now;
            }
        };
        crate::cocoa::follow_cursor(false);
        if self.input.of(me).capture == hwnd {
            self.input.set_capture(me, 0);
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTUREEND, hwnd);
            let _ = self.send(hwnd, WM_CAPTURECHANGED, 0, 0);
        }
        self.drag_place(hwnd, parent, end, SWP_NOOWNERZORDER | SWP_NOZORDER | u32::from(edge == 0));
        let _ = self.send(hwnd, WM_EXITSIZEMOVE, 0, 0);
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_MOVESIZEEND, hwnd);
    }

    /// 最后取到的那条消息光标在哪（GetMessagePos，TEB 里的）：按下的那一点。之后光标可能已经走远了，不能拿现在的
    fn message_point(&self) -> (i32, i32) {
        use crate::wine::{CLIENT_INFO_MESSAGE_POS, TEB_WIN32_CLIENT_INFO};
        let mut b = [0u8; 4];
        let teb = base_nt::thread::Thread::current().map_or(0, |t| t.teb());
        if teb != 0 && self.memory.read(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_POS, &mut b) {
            return (i32::from(i16::from_le_bytes([b[0], b[1]])), i32::from(i16::from_le_bytes([b[2], b[3]])));
        }
        *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 动一下：WM_SIZING、WM_MOVING 带着要去的矩形（屏幕坐标），窗口过程可以改（文档），照改过的摆。答摆在哪
    fn drag_step(&self, hwnd: u32, parent: u32, edge: u32, asked: Rect) -> Rect {
        let (message, code) = if edge == 0 { (WM_MOVING, MOVING_CODE) } else { (WM_SIZING, u64::from(edge)) };
        let back = self.send_to_procedure(hwnd, message, code, 0, &rect_bytes(asked)).map(|(_, back)| back);
        let rect = back.as_deref().and_then(rect_from).unwrap_or(asked);
        self.drag_place(hwnd, parent, rect, SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOACTIVATE);
        rect
    }

    /// 摆到 `rect`（屏幕坐标；子窗口换成从父窗口客户区算的）
    fn drag_place(&self, hwnd: u32, parent: u32, rect: Rect, flags: u32) {
        let origin = match parent {
            0 => (0, 0),
            parent => self.windows.with(u64::from(parent), |p| (p.client.left, p.client.top)).unwrap_or((0, 0)),
        };
        // 松开以后那次照样激活（`zn_own_caption` 的 204、205 没有 SWP_NOACTIVATE）
        self.place(hwnd, 0, rect.left - origin.0, rect.top - origin.1, rect.width(), rect.height(), flags);
    }

    /// 拖动时取下一条：鼠标、键盘归拖动，别的（WM_PAINT、WM_TIMER、投给别的窗口的）照常交给窗口过程，窗口里的东西接着画
    fn drag_message(&self, hwnd: u32) -> Next {
        use base_nt::queue::{Filter, Look, Window, WM_QUIT};
        const VK_ESCAPE: u64 = 0x1B;
        let me = Self::thread_id();
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        loop {
            self.run_events(Some(&filter));
            if self.windows.full(u64::from(hwnd)).is_none() || self.input.of(me).capture != hwnd {
                return Next::Stop;
            }
            let found = {
                let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let now = self.queue_now();
                let queue = Self::own_queue(&mut queues);
                queue.tick(now);
                queue.looked(now.at, Look::ALL);
                match queue.take_marked(filter, true, &self.windows) {
                    Some((found, _)) => found,
                    // 上面做完以后又来的：睡下去就没人叫了
                    None if queue.has_due(Some(&filter)) => continue,
                    None => {
                        queue.sleep(Look::ALL);
                        let due = queue.next_due();
                        let left = due.map(|due| std::time::Duration::from_nanos(due.saturating_sub(now.at) * 100));
                        match left {
                            Some(left) => drop(
                                self.queue_changed
                                    .wait_timeout(queues, left)
                                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                            ),
                            None => {
                                drop(self.queue_changed.wait(queues).unwrap_or_else(std::sync::PoisonError::into_inner))
                            }
                        }
                        continue;
                    }
                }
            };
            match found.message {
                // WM_MOUSEMOVE、WM_NCMOUSEMOVE
                0x0200 | 0x00A0 => return Next::To(found.pt),
                // WM_LBUTTONUP、WM_NCLBUTTONUP；没按着键就进来的（程序自己发的 SC_MOVE），再点一下算放下
                0x0202 | 0x00A2 | 0x0201 | 0x00A1 => return Next::Drop(found.pt),
                0x0100 | 0x0104 if found.wparam == VK_ESCAPE => return Next::Back,
                // 别的鼠标键、按键
                0x0100..=0x0109 | 0x0203..=0x020E | 0x00A3..=0x00AD => {}
                WM_QUIT => {
                    self.with_own_queue(|queue| queue.post_quit(found.wparam as u32 as i32));
                    return Next::Stop;
                }
                // 带回调的计时器叫回调，没有窗口的也叫（文档「WM_TIMER」，`Window/wh_drag_timers`）
                _ => self.dispatch_here(&found),
            }
        }
    }
}
