// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口事件（文档「SetWinEventHook」「NotifyWinEvent」；规矩在 [`base_nt::win_event`]）：窗口建了、显示、藏、挪、改字、有了焦点这些事，
//! 告诉装了钩子的。报哪些、谁先谁后照真 Windows 2025 的 `Events/*`（tools/nt-answers/events.c）。没人装钩子时只看一个标志。
//!
//! 还没做的（装的时候出声）：听别的进程的，注进别的进程当场叫的。本进程的照样送到。

use super::*;
use base_nt::queue::Event;
use base_nt::win_event::*;

/// 用户态回调的号（`include/ntuser.h` 的 `ALL_USER32_CALLBACKS`，第 4 个是 CallWinEventHook）
const CALL_WIN_EVENT_HOOK: u32 = 3;

/// 没有窗口的桌面，报的是它的客户区（`Events/top` 的 D:8004:-4）
const DESKTOP: u32 = base_nt::window::DESKTOP;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn event_hooks(&self) -> std::sync::MutexGuard<'_, Hooks> {
        self.event_hooks.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `NtUserSetWinEventHook(从哪种, 到哪种, 模块, 模块名, 过程, 进程, 线程, 标志)`：答钩子句柄，装不上答 0、设错误码
    pub(super) fn set_win_event_hook(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hook = Hook {
            handle: 0,
            first: a.get(0) as u32,
            last: a.get(1) as u32,
            procedure: a.get(4),
            process: a.get(5) as u32,
            thread: a.get(6) as u32,
            flags: a.get(7) as u32,
            home: base_nt::process::this_id(),
            owner: Self::thread_id(),
        };
        // 别的进程的线程也装得上（`Events/abroad` 的 thread）；先问好，问的时候不拿锁
        let thread = hook.thread;
        let alive =
            thread == 0 || base_nt::thread::Thread::by_id(thread.into()).is_some() || self.has_thread_abroad(thread);
        let installed = self.event_hooks().install(hook, a.get(2) != 0, |_| alive);
        match installed {
            Ok(handle) => {
                self.with_own_queue(|_| ());
                self.has_event_hooks.store(true, Ordering::Relaxed);
                if hook.looks_out() {
                    self.not_done(
                        "NtUserSetWinEventHook",
                        hook.flags,
                        Some("听别的进程的窗口事件（本进程的照样送到）"),
                    );
                }
                Status(handle)
            }
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// `NtUserUnhookWinEvent(句柄)`：卸掉以后，排着还没送的也不送了
    pub(super) fn unhook_win_event(&self, a: &Arguments) -> Status {
        let mut hooks = self.event_hooks();
        let done = hooks.remove(a.get(0), Self::thread_id());
        self.has_event_hooks.store(!hooks.is_empty(), Ordering::Relaxed);
        drop(hooks);
        match done {
            Ok(()) => Status(1),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    pub(super) fn forget_event_hooks(&self, thread: u64) {
        let mut hooks = self.event_hooks();
        hooks.forget_thread(thread);
        self.has_event_hooks.store(!hooks.is_empty(), Ordering::Relaxed);
    }

    /// `NtUserNotifyWinEvent(事件, 窗口, 对象, 孩子)`（文档「NotifyWinEvent」）：程序自己报的，什么事件都收。没人听的什么也不看、
    /// 错误码不动（`Events/errors` 的 notify）。有人听的，窗口不在（坏的、0、毁掉的、HWND_MESSAGE）不叫谁、错误码 1400；
    /// 桌面窗口不是这个进程的；别的进程的窗口算那个进程、那条线程的（`Events/notify_*`、`abroad` 的 theirs）
    pub(super) fn notify_win_event(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let (event, hwnd) = (a.get(0) as u32, a.get(1) as u32);
        if !self.has_event_hooks.load(Ordering::Relaxed) || !self.event_hooks().hears(event) {
            return Status(0);
        }
        let owner = match self.windows.with(hwnd.into(), |w| w.thread as u32) {
            Some(thread) => Some((base_nt::process::this_id(), Some(thread))),
            None if hwnd == DESKTOP => Some((0, Some(0))),
            None => self
                .owner_abroad(hwnd.into())
                .map(|process| (process, self.windows.card(hwnd.into()).map(|w| w.thread))),
        };
        let Some((process, Some(thread))) = owner else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let (object, child, time) = (a.get(2) as u32 as i32, a.get(3) as u32 as i32, Self::tick_count());
        self.pass_on(&Happened { event, hwnd, object, child, process, thread, time });
        Status(0)
    }

    /// 窗口 `hwnd` 自己的一件事
    #[inline]
    pub(super) fn announce_window(&self, event: u32, hwnd: u32) {
        self.announce(event, hwnd, OBJID_WINDOW, 0);
    }

    /// 顶层窗口的前后变了
    pub(super) fn announce_order(&self) {
        self.announce(EVENT_OBJECT_REORDER, DESKTOP, OBJID_CLIENT, 0);
    }

    /// 出了一件事：告诉要听的。当场叫的会进程序的代码，拿着锁的时候不能叫这个
    #[inline]
    pub(super) fn announce(&self, event: u32, hwnd: u32, object: i32, child: i32) {
        if self.has_event_hooks.load(Ordering::Relaxed) {
            self.tell_listeners(event, hwnd, object, child);
        }
    }

    #[cold]
    #[inline(never)]
    fn tell_listeners(&self, event: u32, hwnd: u32, object: i32, child: i32) {
        let owner = self.windows.full(hwnd.into()).zip(self.windows.with(hwnd.into(), |w| w.thread));
        let (hwnd, thread) = owner.unwrap_or((hwnd, Self::thread_id()));
        let process = base_nt::process::this_id();
        let e = Happened { event, hwnd, object, child, process, thread: thread as u32, time: Self::tick_count() };
        self.pass_on(&e);
    }

    /// 要听的一个个告诉：当场叫的叫到它以前再看一眼还在不在，前一个的过程可能刚把它卸了（`Events/unhook_inside_0`）；
    /// 这当中新装的不叫
    fn pass_on(&self, e: &Happened) {
        let listeners = self.event_hooks().listeners(e);
        for hook in listeners {
            if hook.at_once() {
                self.deliver_win_event(hook.handle, e);
            } else {
                self.push_event(hook.owner, Event::Happened { hook: hook.handle, what: *e });
            }
        }
    }

    /// 送一件（排着的是取消息的时候）：钩子已经卸了的不送
    pub(super) fn deliver_win_event(&self, hook: u32, what: &Happened) {
        let hook = self.event_hooks().find(hook);
        if let Some(hook) = hook {
            self.call_win_event(&hook, what);
        }
    }

    fn call_win_event(&self, hook: &Hook, what: &Happened) {
        let _ = crate::callback::user_callback(CALL_WIN_EVENT_HOOK, &params(hook, what));
    }
}
