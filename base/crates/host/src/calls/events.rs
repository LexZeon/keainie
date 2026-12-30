// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口事件（文档「SetWinEventHook」「NotifyWinEvent」；规矩在 [`base_nt::win_event`]）：窗口建了、显示、藏、挪、改字、有了焦点这些事，
//! 告诉装了钩子的。报哪些、谁先谁后照真 Windows 2025 的 `Events/*`（tools/nt-answers/events.c）。没人装钩子时只看一个标志。
//!
//! ADR 0328：别的进程的从共享表按次序取。本进程的照原样送。不往别的进程注入 DLL。

use super::*;
use base_nt::queue::Event;
use base_nt::win_event::*;

/// 用户态回调的号（`include/ntuser.h` 的 `ALL_USER32_CALLBACKS`，第 4 个是 CallWinEventHook）
const CALL_WIN_EVENT_HOOK: u32 = 3;

/// 没有窗口的桌面，报的是它的客户区（`Events/top` 的 D:8004:-4）
const DESKTOP: u32 = base_nt::window::DESKTOP;

#[derive(Default)]
pub(super) struct Local {
    hooks: Hooks,
    mask: u64,
    next: u64,
    // SetWinEventHook：装之前已经发生的，即使读得晚也不送。
    since: BTreeMap<u32, u64>,
}

pub(super) struct Feed {
    shared: &'static crate::shared::Shared,
    start: Box<dyn Fn() -> Option<std::thread::Thread> + Send + Sync>,
    worker: std::sync::OnceLock<Option<std::thread::Thread>>,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn event_hooks(&self) -> std::sync::MutexGuard<'_, Local> {
        self.event_hooks.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    // 第一次装跨进程钩子才起线程。只投队列，真正的回调留给登记线程取消息时做。
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn share_events(self: &Arc<Self>, shared: &'static crate::shared::Shared)
    where
        Self: Send + Sync + 'static,
    {
        let weak = Arc::downgrade(self);
        let start = Box::new(move || {
            let weak = weak.clone();
            let worker = std::thread::Builder::new()
                .name("keainie-events".into())
                .spawn(move || loop {
                    let wait = {
                        let calls = match weak.upgrade() {
                            Some(c) => c,
                            None => break,
                        };
                        let mut local = calls.event_hooks();
                        if local.mask == 0 {
                            None
                        } else {
                            calls.exchange(&mut local, None);
                            Some(local.next)
                        }
                    };
                    if let Some(seen) = wait {
                        shared.wait_event(seen);
                    } else {
                        std::thread::park();
                    }
                })
                .ok()?;
            Some(worker.thread().clone())
        });
        let _ = self.event_feed.set(Feed { shared, start, worker: Default::default() });
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn watch_event_mask(&mut self, mask: &'static AtomicU64) {
        self.event_mask = mask;
    }

    #[inline(always)]
    fn heard_abroad(&self, event: u32) -> bool {
        let mask = self.event_mask.load(Ordering::Acquire);
        mask != 0 && crate::shared::events::includes(mask, event)
    }

    /// 微软 IsWinEventHookInstalled 是报事前的提示，真正投递时仍要按进程、线程和跳过标志过滤。
    /// 真机 Events/errors 的 there=0、Window/we_kinds 的 there=1 都保留原来的错误码。
    pub(super) fn event_hook_installed(&self, event: u32) -> bool {
        if self.has_event_hooks.load(Ordering::Acquire) && self.event_hooks().hooks.hears(event) {
            return true;
        }
        crate::shared::events::may_hear_elsewhere(self.event_feed.get().map(|feed| feed.shared), event)
    }

    fn subscriptions(&self, local: &mut Local, added: Option<u32>) {
        self.has_event_hooks.store(!local.hooks.is_empty(), Ordering::Release);
        let Some(feed) = self.event_feed.get() else { return };
        let mask = crate::shared::events::interest(&local.hooks);
        local.since.retain(|h, _| local.hooks.find(*h).is_some());
        if mask == local.mask && (added.is_none() || mask == 0) {
            return;
        }
        let end = feed.shared.listen(local.mask, mask);
        if local.mask == 0 {
            local.next = end;
        }
        local.mask = mask;
        if let Some(handle) = added {
            local.since.insert(handle, end);
        }
    }

    fn exchange(&self, local: &mut Local, send: Option<&Happened>) {
        let Some(feed) = self.event_feed.get() else { return };
        let (next, events) = feed.shared.exchange(local.next, local.mask, send);
        local.next = next;
        // Events/threads：同一个事件后装的先收。锁只管到投递，绝不在这里调过程。
        for (n, what) in events {
            for hook in local.hooks.listeners(&what) {
                if !hook.at_once() && hook.looks_out() && local.since.get(&hook.handle).is_some_and(|&start| n >= start)
                {
                    self.push_event(hook.owner, Event::Happened { hook: hook.handle, what });
                }
            }
        }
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
        self.with_own_queue(|_| ());
        let mut local = self.event_hooks();
        let installed = local.hooks.install(hook, a.get(2) != 0, |_| alive);
        match installed {
            Ok(handle) => {
                self.subscriptions(&mut local, Some(handle));
                let listen = local.mask != 0;
                drop(local);
                if listen {
                    if let Some(feed) = self.event_feed.get() {
                        if let Some(worker) = feed.worker.get_or_init(&feed.start) {
                            worker.unpark();
                        } else {
                            diagnostic!("底座：没能开接收窗口事件的线程");
                        }
                    }
                }
                if hook.looks_out() && hook.at_once() {
                    self.not_done(
                        "NtUserSetWinEventHook",
                        hook.flags,
                        Some("往别的进程注入 DLL（本进程的照样当场送到）"),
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
        let done = hooks.hooks.remove(a.get(0), Self::thread_id());
        self.subscriptions(&mut hooks, None);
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
        hooks.hooks.forget_thread(thread);
        self.subscriptions(&mut hooks, None);
    }

    /// `NtUserNotifyWinEvent(事件, 窗口, 对象, 孩子)`（文档「NotifyWinEvent」）：程序自己报的，什么事件都收。没人听的什么也不看、
    /// 错误码不动（`Events/errors` 的 notify）。有人听的，窗口不在（坏的、0、毁掉的、HWND_MESSAGE）不叫谁、错误码 1400；
    /// 桌面窗口不是这个进程的；别的进程的窗口算那个进程、那条线程的（`Events/notify_*`、`abroad` 的 theirs）
    pub(super) fn notify_win_event(&self, a: &Arguments) -> Status {
        // Events/errors：无人收听时连窗口和事件号都不用读。
        if self.event_mask.load(Ordering::Acquire) == 0 && !self.has_event_hooks.load(Ordering::Acquire) {
            return Status(0);
        }
        self.notify_listeners(a)
    }

    #[cold]
    #[inline(never)]
    fn notify_listeners(&self, a: &Arguments) -> Status {
        const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
        let (event, hwnd) = (a.get(0) as u32, a.get(1) as u32);
        if !self.heard_abroad(event)
            && (!self.has_event_hooks.load(Ordering::Acquire) || !self.event_hooks().hooks.hears(event))
        {
            return Status(0);
        }
        // 真机 Events/abroad 的 theirs：按窗口的 Windows 进程号筛选，不能拿共享表里的
        // Mac 号直接比。notify_*_thread 的 desktop=other 也要和 GetWindowThreadProcessId 一致。
        // 两卷 low 只有 32 位能查到本进程线程。这里只查归属，事件参数仍按调用者传入的交。
        let owner = if base_nt::wow::is_on() && hwnd <= u16::MAX.into() {
            self.windows.event_thread_from_low_word(hwnd as u16).map(|thread| (base_nt::process::this_id(), thread))
        } else {
            self.maker_of(hwnd.into())
        };
        let Some((process, thread)) = owner else {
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
        if self.has_event_hooks.load(Ordering::Acquire) || self.heard_abroad(event) {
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
        let mut local = self.event_hooks();
        if local.mask != 0 || self.heard_abroad(e.event) {
            self.exchange(&mut local, Some(e));
        }
        let listeners = local.hooks.listeners(e);
        // 先把异步的一起投完，接收线程不能把后来的事插进这一件的几个钩子之间。
        for hook in &listeners {
            if !hook.at_once() {
                self.push_event(hook.owner, Event::Happened { hook: hook.handle, what: *e });
            }
        }
        drop(local);
        for hook in listeners.into_iter().filter(Hook::at_once) {
            self.deliver_win_event(hook.handle, e);
        }
    }

    /// 送一件（排着的是取消息的时候）：钩子已经卸了的不送
    pub(super) fn deliver_win_event(&self, hook: u32, what: &Happened) {
        let hook = self.event_hooks().hooks.find(hook);
        if let Some(hook) = hook {
            self.call_win_event(&hook, what);
        }
    }

    fn call_win_event(&self, hook: &Hook, what: &Happened) {
        let _ = crate::callback::user_callback(CALL_WIN_EVENT_HOOK, &params(hook, what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::queue::{Filter, Window as Target};
    use base_nt::window::Window;

    // Events/abroad 的 theirs=0,1,777,them。双表的对端用 Mac 号 1，
    // SetWinEventHook 给的是程序看见的号。只检查排好的事，不调用测试地址。
    #[test]
    fn reported_event_uses_window_owner() -> Result<(), &'static str> {
        let [a, b] = family::tests::tables();
        let me = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = me.enter();
        let local = a.windows.add(Window { thread: me.id(), ..Window::default() }).ok_or("本地窗口")?;
        let other = b.windows.add(Window { thread: 428, ..Window::default() }).ok_or("对端窗口")?;
        let event = u64::from(EVENT_OBJECT_VALUECHANGE);
        let listen = |pid: u32| {
            let args = [event, event, 0, 0, 1, pid.into(), 0, 0];
            a.set_win_event_hook(&Arguments::over(&args)).0
        };
        let mine = base_nt::process::this_id();
        let theirs = base_nt::process::id_from_mac(1);
        let all = listen(0);
        let here = listen(mine);
        let there = listen(theirs);
        let raw = listen(1);
        let desktop = base_nt::process::id_from_mac(crate::progman::DESKTOP_MAC);
        let desk = listen(desktop);
        assert!([all, here, there, raw, desk].iter().all(|&h| h != 0));
        let report = |hwnd: u32| {
            a.notify_win_event(&Arguments::over(&[event, hwnd.into(), OBJID_CLIENT as u64, 77]));
        };
        let any = Filter { window: Target::Any, first: 0, last: 0, kinds: 0 };
        let take = || a.with_own_queue(|q| q.pop_event(Some(&any)));
        report(other);
        report(local);
        report(DESKTOP);
        assert!(b.windows.remove(other.into()).is_some());
        report(other);
        for (hwnd, process, thread, expected) in [
            (other, theirs, 428, there),
            (local, mine, me.id() as u32, here),
            (DESKTOP, desktop, crate::progman::DESKTOP_THREAD, desk),
        ] {
            for want in [expected, all] {
                let Some(Event::Happened { hook, what }) = take() else { return Err("漏报") };
                assert_eq!((hook, what.hwnd, what.process, what.thread), (want, hwnd, process, thread));
                assert_eq!((what.event, what.object, what.child), (event as u32, OBJID_CLIENT, 77));
            }
        }
        assert!(take().is_none());
        Ok(())
    }
}
