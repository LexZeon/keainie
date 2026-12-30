// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口事件的钩子（文档「SetWinEventHook」「UnhookWinEvent」「WinEventProc」「Event Constants」「Object Identifiers」）：装、卸、
//! 一件事谁要听。规矩照真 Windows 2025 的 `Events/*`（tools/nt-answers/events.c，两种位数一样）：
//! - 装：次序反了 1426、过程是 NULL 1427、WINEVENT_INCONTEXT 没给模块 1428、标志不认得 1004、线程不在 1444；进程不在照样装得上（`errors`）；
//! - 卸：不是钩子的、别的线程装的、装它的线程没了的，答 FALSE、错误码 6（`errors` 的 unhook、`threads` 的 there、gone）；
//! - 后装的先叫（`threads` 的 last=1）；卸掉以后还没送到的不送了（`left`）；
//! - WINEVENT_INCONTEXT 的当场叫，别的等装它的线程取消息时叫（`incontext`、`when`）。

/// 文档「Event Constants」
pub const EVENT_SYSTEM_FOREGROUND: u32 = 0x3;
pub const EVENT_SYSTEM_MENUSTART: u32 = 0x4;
pub const EVENT_SYSTEM_MENUEND: u32 = 0x5;
pub const EVENT_SYSTEM_CAPTURESTART: u32 = 0x8;
pub const EVENT_SYSTEM_CAPTUREEND: u32 = 0x9;
pub const EVENT_SYSTEM_MOVESIZESTART: u32 = 0xA;
pub const EVENT_SYSTEM_MOVESIZEEND: u32 = 0xB;
pub const EVENT_SYSTEM_DIALOGEND: u32 = 0x11;
pub const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x16;
pub const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x17;
pub const EVENT_OBJECT_CREATE: u32 = 0x8000;
pub const EVENT_OBJECT_DESTROY: u32 = 0x8001;
pub const EVENT_OBJECT_SHOW: u32 = 0x8002;
pub const EVENT_OBJECT_HIDE: u32 = 0x8003;
pub const EVENT_OBJECT_REORDER: u32 = 0x8004;
pub const EVENT_OBJECT_FOCUS: u32 = 0x8005;
pub const EVENT_OBJECT_SELECTION: u32 = 0x8006;
pub const EVENT_OBJECT_STATECHANGE: u32 = 0x800A;
pub const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
pub const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
pub const EVENT_OBJECT_VALUECHANGE: u32 = 0x800E;
pub const EVENT_OBJECT_PARENTCHANGE: u32 = 0x800F;

/// 文档「Object Identifiers」
pub const OBJID_WINDOW: i32 = 0;
pub const OBJID_CLIENT: i32 = -4;
pub const OBJID_VSCROLL: i32 = -5;
pub const OBJID_HSCROLL: i32 = -6;
pub const OBJID_CARET: i32 = -8;

/// 文档「SetWinEventHook」的 dwFlags
pub const WINEVENT_SKIPOWNTHREAD: u32 = 1;
pub const WINEVENT_SKIPOWNPROCESS: u32 = 2;
pub const WINEVENT_INCONTEXT: u32 = 4;
/// 文档没写，真 Windows 收下（`errors` 的 flags8）；再往上的不收
const FLAGS: u32 = 0xF;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_FLAGS: u32 = 1004;
const ERROR_INVALID_HOOK_FILTER: u32 = 1426;
const ERROR_INVALID_FILTER_PROC: u32 = 1427;
const ERROR_HOOK_NEEDS_HMOD: u32 = 1428;
const ERROR_INVALID_THREAD_ID: u32 = 1444;

/// 出的一件事（文档「WinEventProc」的参数）：窗口的事算窗口那条线程的，不管谁动的手（`threads` 的 bythread 不带 !）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Happened {
    pub event: u32,
    pub hwnd: u32,
    pub object: i32,
    pub child: i32,
    pub process: u32,
    pub thread: u32,
    /// GetTickCount
    pub time: u32,
}

/// 一个钩子；装的时候 `handle` 不看
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hook {
    pub handle: u32,
    /// 听从哪一种到哪一种，两头都算
    pub first: u32,
    pub last: u32,
    pub procedure: u64,
    /// 只听这个进程、这条线程的，0 是都听
    pub process: u32,
    pub thread: u32,
    pub flags: u32,
    /// 装它的进程、线程
    pub home: u32,
    pub owner: u64,
}

impl Hook {
    /// 当场叫，不等装它的线程取消息
    pub fn at_once(&self) -> bool {
        self.flags & WINEVENT_INCONTEXT != 0
    }

    /// 还要听别的进程的
    pub fn looks_out(&self) -> bool {
        self.process != self.home
    }

    fn wants(&self, e: &Happened) -> bool {
        let own = e.process == self.home;
        (self.first..=self.last).contains(&e.event)
            && (self.process == 0 || self.process == e.process)
            && (self.thread == 0 || self.thread == e.thread)
            && !(self.flags & WINEVENT_SKIPOWNPROCESS != 0 && own)
            && !(self.flags & WINEVENT_SKIPOWNTHREAD != 0 && own && u64::from(e.thread) == self.owner)
    }
}

/// 一个进程装的钩子，按装的先后放
#[derive(Default)]
pub struct Hooks {
    list: Vec<Hook>,
    next: u32,
}

impl Hooks {
    /// 装，答句柄。`module` 是给了模块，`alive` 问给的线程在不在
    pub fn install(&mut self, hook: Hook, module: bool, alive: impl Fn(u32) -> bool) -> Result<u32, u32> {
        if hook.first > hook.last {
            return Err(ERROR_INVALID_HOOK_FILTER);
        }
        if hook.procedure == 0 {
            return Err(ERROR_INVALID_FILTER_PROC);
        }
        if hook.flags & !FLAGS != 0 {
            return Err(ERROR_INVALID_FLAGS);
        }
        if hook.at_once() && !module {
            return Err(ERROR_HOOK_NEEDS_HMOD);
        }
        if hook.thread != 0 && !alive(hook.thread) {
            return Err(ERROR_INVALID_THREAD_ID);
        }
        // 和窗口、别的钩子的句柄分开的一段，不会是 0
        self.next += 1;
        let handle = 0x0008_0000 + self.next * 2 + 1;
        self.list.push(Hook { handle, ..hook });
        Ok(handle)
    }

    /// 线程 `me` 来卸
    pub fn remove(&mut self, handle: u64, me: u64) -> Result<(), u32> {
        let at = self.list.iter().position(|h| u64::from(h.handle) == handle && h.owner == me);
        self.list.remove(at.ok_or(ERROR_INVALID_HANDLE)?);
        Ok(())
    }

    /// 线程没了，它装的跟着没
    pub fn forget_thread(&mut self, thread: u64) {
        self.list.retain(|h| h.owner != thread);
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn find(&self, handle: u32) -> Option<Hook> {
        self.list.iter().find(|h| h.handle == handle).copied()
    }

    /// 有没有听这种事的
    pub fn hears(&self, event: u32) -> bool {
        self.list.iter().any(|h| (h.first..=h.last).contains(&event))
    }

    /// 文档「SetWinEventHook」：只向别的进程订阅异步的。INCONTEXT 要在对方装 DLL。
    pub fn hears_abroad(&self, event: u32) -> bool {
        self.list.iter().any(|h| h.looks_out() && !h.at_once() && (h.first..=h.last).contains(&event))
    }

    /// 要听这件事的，先叫的在前
    pub fn listeners(&self, e: &Happened) -> Vec<Hook> {
        self.list.iter().rev().filter(|h| h.wants(e)).copied().collect()
    }
}

/// 交给 user32 叫过程的那一块（`include/ntuser.h` 的 `struct win_event_hook_params`，x64）：0 事件、8 窗口、0x10 对象、0x14 孩子、
/// 0x18 句柄、0x20 线程、0x24 时间、0x28 过程、0x30 模块名（总是空的：过程就在这个进程里）
pub fn params(hook: &Hook, e: &Happened) -> [u8; 0x38] {
    let mut b = [0u8; 0x38];
    b[0..4].copy_from_slice(&e.event.to_le_bytes());
    b[8..16].copy_from_slice(&u64::from(e.hwnd).to_le_bytes());
    b[0x10..0x14].copy_from_slice(&e.object.to_le_bytes());
    b[0x14..0x18].copy_from_slice(&e.child.to_le_bytes());
    b[0x18..0x20].copy_from_slice(&u64::from(hook.handle).to_le_bytes());
    b[0x20..0x24].copy_from_slice(&e.thread.to_le_bytes());
    b[0x24..0x28].copy_from_slice(&e.time.to_le_bytes());
    b[0x28..0x30].copy_from_slice(&hook.procedure.to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: Hook =
        Hook { handle: 0, first: 1, last: 2, procedure: 9, process: 0, thread: 0, flags: 0, home: 10, owner: 100 };

    /// `Events/errors`
    #[test]
    fn what_can_be_installed() {
        let mut hooks = Hooks::default();
        let mut code = |hook: Hook, module: bool| hooks.install(hook, module, |t| t == 100).err().unwrap_or(0);
        assert_eq!(code(Hook { first: 5, last: 4, ..ANY }, false), 1426);
        assert_eq!(code(Hook { procedure: 0, ..ANY }, false), 1427);
        assert_eq!(code(Hook { flags: WINEVENT_INCONTEXT, ..ANY }, false), 1428);
        assert_eq!(code(Hook { flags: WINEVENT_INCONTEXT, ..ANY }, true), 0);
        assert_eq!(code(Hook { flags: 0x100, ..ANY }, false), 1004);
        assert_eq!(code(Hook { flags: 8, ..ANY }, false), 0);
        assert_eq!(code(Hook { thread: 7, ..ANY }, false), 1444);
        assert_eq!(code(Hook { process: 7, ..ANY }, false), 0);
        assert_eq!(code(Hook { first: 0x8000_0000, last: u32::MAX, ..ANY }, false), 0);
    }

    /// `Events/threads`、`Events/skip`
    #[test]
    fn who_hears() {
        let mut hooks = Hooks::default();
        let mut add = |hook: Hook| hooks.install(hook, true, |_| true).unwrap();
        let all = add(ANY);
        let own = add(Hook { process: 10, ..ANY });
        let other = add(Hook { flags: WINEVENT_SKIPOWNPROCESS, ..ANY });
        let far = add(Hook { flags: WINEVENT_SKIPOWNTHREAD, ..ANY });
        let one = add(Hook { thread: 101, ..ANY });
        let e = Happened { event: 1, hwnd: 0, object: 0, child: 0, process: 10, thread: 100, time: 0 };
        let heard = |hooks: &Hooks, e| hooks.listeners(&e).iter().map(|h| h.handle).collect::<Vec<_>>();
        assert_eq!(heard(&hooks, e), [own, all]);
        assert_eq!(heard(&hooks, Happened { thread: 101, ..e }), [one, far, own, all]);
        assert_eq!(heard(&hooks, Happened { process: 11, ..e }), [far, other, all]);
        assert!(heard(&hooks, Happened { event: 3, ..e }).is_empty());
        assert!(!hooks.find(own).unwrap().looks_out() && hooks.find(all).unwrap().looks_out());
        assert_eq!((hooks.remove(own.into(), 101), hooks.remove(own.into(), 100)), (Err(6), Ok(())));
        assert_eq!((hooks.remove(own.into(), 100), hooks.remove(0, 100)), (Err(6), Err(6)));
        hooks.forget_thread(100);
        assert!(hooks.is_empty());
    }

    #[test]
    fn the_block_for_user32() {
        let e = Happened { event: 0x800c, hwnd: 0x1234, object: -4, child: 9, process: 1, thread: 77, time: 88 };
        let b = params(&Hook { handle: 5, procedure: 0x1_0000_0002, ..ANY }, &e);
        let long = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        assert_eq!([long(0), long(8), long(0x10)], [0x800c, 0x1234, 9 << 32 | 0xffff_fffc]);
        assert_eq!([long(0x18), long(0x20), long(0x28), long(0x30)], [5, 88 << 32 | 77, 0x1_0000_0002, 0]);
    }
}
