// SPDX-License-Identifier: LGPL-2.1-or-later
//! 拖标题栏挪窗口、拖边角改大小（文档「WM_SYSCOMMAND」的 SC_MOVE、SC_SIZE，「WM_ENTERSIZEMOVE」「WM_SIZING」「WM_MOVING」
//! 「WM_EXITSIZEMOVE」）。Mac 窗口自己的标题栏由 AppKit 管；走到这里的是程序自己画标题栏、自己画右下角手柄的窗口：
//! 它在客户区里答 HTCAPTION，或者按下时发 SC_SIZE。DefWindowProc 在这里转自己的循环，直到松开键、按了 Esc。
//!
//! 次序照真 Windows 的 `Window/zm_drag_*`、`Window/zn_grip_*`、`Window/zn_own_*`（tools/nt-answers/w_zoom.h、w_zoom2.h）：
//! 挪的先 WM_CAPTURECHANGED，WM_GETMINMAXINFO → WM_ENTERSIZEMOVE → 每动一下 WM_SIZING（WM_MOVING）。
//! SPI_GETDRAGFULLWINDOWS 开着时照改过的矩形摆一次（0x80214），关着只问矩形，底座还没画虚框。
//! 松开时 WM_CAPTURECHANGED、摆一次（开着挪位置用 0x205，其余 0x204）→ WM_EXITSIZEMOVE。

use super::*;
use base_nt::attach::Capture;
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

/// 标题栏按钮只等松手。挪窗和改大小还要按需处理方向键。两者都只认本次捕获。
#[derive(Clone, Copy)]
pub(super) enum Wait {
    Button(Capture),
    Drag(Capture, bool),
}

/// 拖动时来的一条
pub(super) enum Next {
    /// 光标到了这里
    To((i32, i32)),
    /// 在这里松开
    Drop((i32, i32)),
    /// 方向键移动的方向，或给 SC_SIZE 选边。
    Arrow(i32, i32),
    /// 按了 Esc：回到原来的地方
    Back,
    /// 窗口没了、鼠标给别人抓走了、程序要退出了：停在现在的地方
    Stop,
}

/// 文档「WM_SIZING」的 WMSZ_*，横纵两条边合成一个角。
/// 真 Windows（keydrag.c 的 2～4）：第一拍选边，下一拍移动；转向时先选第二条边。
fn choose_edge(edge: u32, (dx, dy): (i32, i32)) -> u32 {
    let horizontal = match edge {
        1 | 4 | 7 => 1,
        2 | 5 | 8 => 2,
        _ if dx < 0 => 1,
        _ if dx > 0 => 2,
        _ => 0,
    };
    let vertical = match edge {
        3..=5 => 3,
        6..=8 => 6,
        _ if dy < 0 => 3,
        _ if dy > 0 => 6,
        _ => 0,
    };
    horizontal + vertical
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// WM_SYSCOMMAND 的 SC_MOVE | HTCAPTION、SC_SIZE | WMSZ_*。不带方向时由方向键挪、选边（events.c 的 loop_move）。
    /// 最大化、最小化着的不拖
    pub(super) fn drag(&self, hwnd: u32, command: u32) {
        let at = u64::from(hwnd);
        let keyboard = command & 0xf == 0;
        let sizing = command & 0xfff0 == zoom::SC_SIZE;
        let mut edge = match (command & 0xFFF0, command & 0xF) {
            (zoom::SC_MOVE, 0 | 2) | (zoom::SC_SIZE, 0) => 0,
            (zoom::SC_SIZE, edge @ 1..=8) => edge,
            _ => return self.not_done("WM_SYSCOMMAND", command, Some("不认识的拖动方向")),
        };
        let Some((style, from, parent)) = self.windows.with(at, |w| (w.style, w.window, w.parent)) else { return };
        if State::of(style) != State::Normal || !self.owns(hwnd) {
            return;
        }
        let me = Self::thread_id();
        let original_scale = self.window_scale(at);
        let mut units = original_scale;
        let mut anchor = from;
        let mut start = self.inside_point(hwnd, self.message_point());
        // 微软 WM_CAPTURECHANGED、WM_CANCELMODE 和 Window/capture_switch：原来抓着的
        // 也要收到通知。窗口过程可以放开或另抓，回来不能再抓一次，哪怕窗口号没变。
        let (old, capture) = self.input.begin_capture(me, hwnd);
        let held = || self.input.still_captured(me, capture) && self.owns(hwnd);
        if old != 0 && old != hwnd {
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTUREEND, old);
            let _ = self.send(old, WM_CAPTURECHANGED, 0, at);
            if !held() {
                return;
            }
        }
        if old != hwnd && !sizing {
            let _ = self.send(hwnd, WM_CAPTURECHANGED, 0, 0);
            if !held() {
                return;
            }
        }
        let Some(info) = self.ask_min_max(hwnd) else { return };
        if !held() {
            return;
        }
        let (least, most) = ((info[6], info[7]), (info[8], info[9]));
        crate::cocoa::follow_cursor(true);
        // 微软 GUITHREADINFO、WM_ENTERSIZEMOVE、WM_EXITSIZEMOVE：只记实际进循环的窗口。
        // 窗口过程能再进一层。离开时外层窗口或整条队列都可能已经没了。
        let outer = self.with_own_queue(|q| std::mem::replace(&mut q.move_size, hwnd));
        // 真 Windows 2025 的 `Events/loop_move`
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_MOVESIZESTART, hwnd);
        // 微软 WM_ENTERSIZEMOVE、WM_EXITSIZEMOVE 成对。同步钩子和窗口过程里
        // 都能取消或销毁。已经失去捕获的不能再报取得，也不能替下一次拖动取键。
        let entered = held();
        if entered {
            let _ = self.send(hwnd, WM_ENTERSIZEMOVE, 0, 0);
            if held() {
                self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTURESTART, hwnd);
            }
        }
        let full = self.drag_full.load(Ordering::Relaxed);
        let mut now = from;
        let end = loop {
            if !held() {
                break now;
            }
            let next = self.drag_message(Wait::Drag(capture, keyboard));
            if let Next::Arrow(dx, dy) = next {
                if sizing {
                    let selected = choose_edge(edge, (dx, dy));
                    if edge != selected {
                        // 选边那一拍也问一次程序，框没动
                        edge = selected;
                        now = self.drag_step(capture, parent, edge, now, full);
                        continue;
                    }
                }
                // 真 Windows（keydrag.c）：一拍走 11 点，那台的标题栏按钮高（SM_CYSIZE）22。别的缩放没问过，照一半算
                const SM_CYSIZE: i32 = 31;
                let scale = self.caller_scale();
                let high = base_nt::metrics::system_metric_at(SM_CYSIZE, &self.screen_at(scale), 96 * scale as u32);
                let step = (high / 2).max(1);
                let limit = |p| base_nt::metrics::point_in(p, original_scale, units);
                let asked = zoom::dragged(now, edge, (dx * step, dy * step), limit(least), limit(most));
                if asked != now {
                    now = self.drag_step(capture, parent, edge, asked, full);
                }
                continue;
            }
            let (Next::To(point) | Next::Drop(point)) = next else {
                break if matches!(next, Next::Back) { from.in_scale(original_scale, units) } else { now };
            };
            if sizing && edge == 0 {
                if matches!(next, Next::Drop(_)) {
                    break now;
                }
                continue;
            }
            let here = self.window_point(hwnd, point);
            let limit = |p| base_nt::metrics::point_in(p, original_scale, units);
            let asked = zoom::dragged(anchor, edge, (here.0 - start.0, here.1 - start.1), limit(least), limit(most));
            if asked != now {
                now = self.drag_step(capture, parent, edge, asked, full);
                // WM_DPICHANGED 里程序可以另选大小。下一步从实际落点接着拖，松手时不能再套旧倍数。
                let updated = self.window_scale(at);
                if updated != units {
                    units = updated;
                    start = self.window_point(hwnd, point);
                    now = self.windows.with(at, |w| w.window).unwrap_or(now);
                    anchor = now;
                }
            }
            if matches!(next, Next::Drop(_)) {
                break now;
            }
        };
        crate::cocoa::follow_cursor(false);
        // Window/zn_own_caption、zn_grip：正常松开先通知再摆。中途失去捕获
        // 就停在已摆的位置，不能把上一轮还在问的矩形盖到程序自己摆好的位置上。
        if self.input.release_if_captured(me, capture) && self.owns(hwnd) {
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTUREEND, hwnd);
            let _ = self.send(hwnd, WM_CAPTURECHANGED, 0, 0);
            if self.owns(hwnd) {
                self.drag_place(hwnd, parent, end, SWP_NOOWNERZORDER | SWP_NOZORDER | u32::from(full && !sizing));
            }
        }
        let restore = if outer != 0 && self.owns(outer) { outer } else { 0 };
        self.with_queue_left(|q| q.move_size = restore);
        if entered && self.owns(hwnd) {
            let _ = self.send(hwnd, WM_EXITSIZEMOVE, 0, 0);
        }
        // 微软 WM_NCDESTROY：退出通知也可能是这个窗口最后一次回调。
        if self.owns(hwnd) {
            self.announce_window(base_nt::win_event::EVENT_SYSTEM_MOVESIZEEND, hwnd);
        }
    }

    /// 最后取到的那条消息光标在哪（GetMessagePos，TEB 里的）：按下的那一点。之后光标可能已经走远了，不能拿现在的
    fn message_point(&self) -> (i32, i32) {
        use crate::wine::{CLIENT_INFO_MESSAGE_POS, TEB_WIN32_CLIENT_INFO};
        let mut b = [0u8; 4];
        let teb = base_nt::thread::Thread::current().map_or(0, |t| t.teb());
        if teb != 0 && self.memory.read(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_MESSAGE_POS, &mut b) {
            return (i32::from(i16::from_le_bytes([b[0], b[1]])), i32::from(i16::from_le_bytes([b[2], b[3]])));
        }
        self.caller_cursor()
    }

    /// 动一下：WM_SIZING、WM_MOVING 带着要去的矩形（屏幕坐标），窗口过程可以改（文档），照改过的摆。答摆在哪
    fn drag_step(&self, capture: Capture, parent: u32, edge: u32, asked: Rect, full: bool) -> Rect {
        let hwnd = capture.window();
        let (message, code) = if edge == 0 { (WM_MOVING, MOVING_CODE) } else { (WM_SIZING, u64::from(edge)) };
        let scale = self.window_scale(hwnd.into());
        let desktop = self.caller_area(asked, scale);
        let back = self.send_to_procedure(hwnd, message, code, 0, &rect_bytes(desktop)).map(|(_, back)| back);
        let rect = match back.as_deref().and_then(rect_from) {
            Some(r) if r != desktop => self.desktop_area_in(r, scale),
            _ => asked,
        };
        // zn_grip_full、zn_own_caption_full：中途摆有 0x80000，松开那次没有。
        if full && self.input.still_captured(Self::thread_id(), capture) && self.owns(hwnd) {
            self.drag_place(hwnd, parent, rect, 0x80000 | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        rect
    }

    /// 摆到 `rect`（屏幕坐标；子窗口换成从父窗口客户区算的）
    fn drag_place(&self, hwnd: u32, parent: u32, rect: Rect, flags: u32) {
        let (x, y) = self.parent_client(hwnd, parent).position(rect);
        // 松开以后那次照样激活（`zn_own_caption` 的 204、205 没有 SWP_NOACTIVATE）
        self.place(hwnd, 0, x, y, rect.width(), rect.height(), flags);
    }

    /// 拖动时取下一条：鼠标、键盘归拖动，别的（WM_PAINT、WM_TIMER、投给别的窗口的）照常交给窗口过程，窗口里的东西接着画
    pub(super) fn drag_message(&self, wait: Wait) -> Next {
        use base_nt::queue::{Filter, Look, Window, WM_QUIT};
        const VK_ESCAPE: u64 = 0x1B;
        let me = Self::thread_id();
        // 真 Windows captionmore.c 的 child_*：等标题栏按钮松开时不分派排在前面的
        // WM_APP，留给外层消息循环。移动、改大小仍取所有消息。
        let down_ends = matches!(wait, Wait::Drag(..));
        let last = if down_ends { 0 } else { 0x7fff };
        let filter = Filter { window: Window::Any, first: 0, last, kinds: 0 };
        let (Wait::Button(capture) | Wait::Drag(capture, _)) = wait;
        loop {
            self.run_events(Some(&filter));
            // Window/capture_same、capture_switch：run_events 和下面的 dispatch_here
            // 都能让原窗口放开鼠标后再抓回来。旧循环不能取走新一轮的松开。
            if !self.input.still_captured(me, capture) || !self.owns(capture.window()) {
                return Next::Stop;
            }
            let found = {
                let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let now = self.queue_now();
                let queue = self.own_queue(&mut queues);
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
                        Self::sleep_on_queues(queues, left);
                        continue;
                    }
                }
            };
            match found.message {
                // WM_MOUSEMOVE、WM_NCMOUSEMOVE
                0x0200 | 0x00A0 => return Next::To(found.pt),
                // WM_LBUTTONUP、WM_NCLBUTTONUP；没按着键就进来的（程序自己发的 SC_MOVE），再点一下算放下
                0x0202 | 0x00A2 => return Next::Drop(found.pt),
                0x0201 | 0x00A1 if down_ends => return Next::Drop(found.pt),
                // CB/*_direct：按钮只等松开。
                0x0201 | 0x00A1 => {}
                0x0100 | 0x0104 if found.wparam == VK_ESCAPE => return Next::Back,
                // events.c 的 loop_move：方向键、回车。Esc 仍由上面那条回到原位。
                0x0100 | 0x0104 if matches!(wait, Wait::Drag(_, true)) => match found.wparam {
                    0x0d => return Next::Stop,
                    0x25 => return Next::Arrow(-1, 0),
                    0x26 => return Next::Arrow(0, -1),
                    0x27 => return Next::Arrow(1, 0),
                    0x28 => return Next::Arrow(0, 1),
                    _ => {}
                },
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

#[cfg(test)]
mod tests {
    use super::*;

    // Window/capture_same 和 zm_drag_corner：同窗新一轮拖动的移动和松开，
    // 外层不能取去。给第二轮留一条退出消息，误取时测试也能结束。
    #[test]
    fn new_capture_keeps_mouse_messages() -> Result<(), &'static str> {
        use base_nt::queue::Message;
        use objects::tests::{Alone, TestHost};

        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let thread = Arc::new(base_nt::thread::Thread::new(0));
        let _current = thread.enter();
        let hwnd = calls.windows.add(Window { thread: thread.id(), ..Window::default() }).ok_or("建窗口")?;
        let (_, outer) = calls.input.begin_capture(thread.id(), hwnd);
        let (_, inner) = calls.input.begin_capture(thread.id(), hwnd);
        calls.with_own_queue(|q| {
            for (message, pt) in [(0x200, (50, 90)), (0x202, (55, 91))] {
                q.post(Message { hwnd, message, wparam: 0, lparam: 0, time: 0, pt });
            }
            q.post_quit(1);
        });
        assert!(matches!(calls.drag_message(Wait::Drag(outer, false)), Next::Stop));
        assert!(matches!(calls.drag_message(Wait::Drag(inner, false)), Next::To((50, 90))));
        assert!(matches!(calls.drag_message(Wait::Drag(inner, false)), Next::Drop((55, 91))));
        Ok(())
    }

    // CB/close_direct、captionmore 的 child_*：先前的按下取消后，即使同窗又抓了一次，
    // 松开也得留给新一轮。按钮等松开时不应取走先到的 WM_APP。
    #[test]
    fn caption_release_belongs_to_the_new_capture() -> Result<(), &'static str> {
        use base_nt::queue::Message;
        use objects::tests::{Alone, TestHost};

        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let thread = Arc::new(base_nt::thread::Thread::new(0));
        let _current = thread.enter();
        let hwnd = calls.windows.add(Window { thread: thread.id(), ..Window::default() }).ok_or("建窗口")?;
        for up in [0x202, 0xa2] {
            let (_, old) = calls.change_capture(hwnd);
            calls.default_cancel_mode(hwnd);
            let (_, new) = calls.change_capture(hwnd);
            calls.with_own_queue(|q| {
                for message in [0x8000, up] {
                    q.post(Message { hwnd, message, wparam: 0, lparam: 0, time: 0, pt: (12, 34) });
                }
                q.post_quit(9);
            });
            assert!(matches!(calls.drag_message(Wait::Button(old)), Next::Stop));
            assert!(!calls.input.release_if_captured(thread.id(), old));
            assert!(matches!(calls.drag_message(Wait::Button(new)), Next::Drop((12, 34))));
            assert!(calls.input.release_if_captured(thread.id(), new));
            calls.with_own_queue(|q| {
                use base_nt::queue::{Filter, Window};
                let all = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
                for message in [0x8000, base_nt::queue::WM_QUIT] {
                    assert_eq!(q.take_marked(all, true, &calls.windows).map(|(m, _)| m.message), Some(message));
                }
            });
        }
        Ok(())
    }

    #[test]
    fn sizing_selects_a_side_then_a_corner() {
        for (dx, side) in [(-1, 1), (1, 2)] {
            assert_eq!(choose_edge(0, (dx, 0)), side);
            assert_eq!(choose_edge(side, (-dx, 0)), side);
            for (dy, row) in [(-1, 3), (1, 6)] {
                let corner = choose_edge(side, (0, dy));
                assert_eq!(corner, row + side);
                assert_eq!(choose_edge(row, (dx, 0)), corner);
                assert_eq!(choose_edge(corner, (0, -dy)), corner);
            }
        }
    }
}
