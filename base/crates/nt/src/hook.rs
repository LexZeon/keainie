// SPDX-License-Identifier: LGPL-2.1-or-later
//! 钩子（文档「SetWindowsHookExW」「CallNextHookEx」「UnhookWindowsHookEx」「Hooks Overview」）：装、卸、叫的次序。
//! 规矩照真 Windows 2022、2025 的 `Window/hook_*`（tools/nt-answers/w_hook.h）：
//! - 装：类型不对 1426、过程是 NULL 1427、低级钩子给了线程 1429、不是低级的全局钩子没给模块 1428、线程不在 87；
//!   低级钩子不给模块也行，本线程的钩子给了模块也行（`hook_errors`）。
//! - 卸：答 TRUE、错误码不动；卸过的、NULL 答 FALSE、1404。
//! - 叫：同一种钩子后装的先叫，它 CallNextHookEx 才轮到先装的；不往下传，先装的就叫不到（`hook_chain*`）。
//!
//! 别的类型的全局钩子（要把模块注进别的进程）底座只有一个进程，还没做；记钩子在哪条线程上叫的是装的线程。

/// 钩子的类型（文档「SetWindowsHookExW」的 idHook）
pub const WH_MSGFILTER: i32 = -1;
pub const WH_KEYBOARD: i32 = 2;
pub const WH_GETMESSAGE: i32 = 3;
pub const WH_CALLWNDPROC: i32 = 4;
pub const WH_CBT: i32 = 5;
pub const WH_MOUSE: i32 = 7;
pub const WH_CALLWNDPROCRET: i32 = 12;
pub const WH_KEYBOARD_LL: i32 = 13;
pub const WH_MOUSE_LL: i32 = 14;

/// 钩子过程的 code（文档「KeyboardProc」）：HC_ACTION 是取走了，HC_NOREMOVE 是只看没取（`hook_keyboard_noremove` 是 3）
pub const HC_ACTION: i32 = 0;
pub const HC_NOREMOVE: i32 = 3;

/// WH_CBT 的 code（文档「CBTProc」）
pub const HCBT_CREATEWND: i32 = 3;
pub const HCBT_DESTROYWND: i32 = 4;
pub const HCBT_ACTIVATE: i32 = 5;
pub const HCBT_SYSCOMMAND: i32 = 8;
pub const HCBT_SETFOCUS: i32 = 9;

pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INVALID_HOOK_HANDLE: u32 = 1404;
pub const ERROR_INVALID_HOOK_FILTER: u32 = 1426;
pub const ERROR_INVALID_FILTER_PROC: u32 = 1427;
pub const ERROR_HOOK_NEEDS_HMOD: u32 = 1428;
pub const ERROR_GLOBAL_ONLY_HOOK: u32 = 1429;

/// 一个钩子
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub handle: u64,
    pub id: i32,
    /// 管哪条线程的；0 是全局的（低级钩子）
    pub thread: u64,
    /// 装它的线程：低级钩子在这条线程上叫
    pub owner: u64,
    pub procedure: u64,
    /// 过程要 A 版的消息（SetWindowsHookExA）
    pub ansi: bool,
}

/// 装的时候要的
pub struct Install {
    pub id: i32,
    pub procedure: u64,
    /// 给了模块（hMod 不是 NULL）
    pub module: bool,
    /// 给的线程号，0 是全局
    pub thread: u64,
    pub ansi: bool,
}

/// 装不上：错误码，或者底座还没做的那种
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Error(u32),
    NotYet,
}

fn is_low_level(id: i32) -> bool {
    id == WH_KEYBOARD_LL || id == WH_MOUSE_LL
}

/// 一个进程的钩子，按装的先后放
#[derive(Default)]
pub struct Hooks {
    objects: crate::gui::UserObjects,
    list: Vec<Hook>,
    next: u64,
}

impl Hooks {
    pub fn counted(objects: crate::gui::UserObjects) -> Self {
        Self { objects, ..Self::default() }
    }

    /// 装（`hook_errors` 的次序）。`me` 是装的线程，`thread_alive` 问给的线程在不在
    pub fn install(&mut self, ask: Install, me: u64, thread_alive: impl Fn(u64) -> bool) -> Result<u64, Refused> {
        if !(WH_MSGFILTER..=WH_MOUSE_LL).contains(&ask.id) {
            return Err(Refused::Error(ERROR_INVALID_HOOK_FILTER));
        }
        if ask.procedure == 0 {
            return Err(Refused::Error(ERROR_INVALID_FILTER_PROC));
        }
        if is_low_level(ask.id) {
            if ask.thread != 0 {
                return Err(Refused::Error(ERROR_GLOBAL_ONLY_HOOK));
            }
        } else if ask.thread == 0 {
            if !ask.module {
                return Err(Refused::Error(ERROR_HOOK_NEEDS_HMOD));
            }
            return Err(Refused::NotYet);
        } else if !thread_alive(ask.thread) {
            return Err(Refused::Error(ERROR_INVALID_PARAMETER));
        }
        // 句柄：和窗口句柄分开的一段，单数，不会是 0
        self.next += 1;
        let handle = 0x0004_0000 + self.next * 2 + 1;
        self.list.push(Hook {
            handle,
            id: ask.id,
            thread: ask.thread,
            owner: me,
            procedure: ask.procedure,
            ansi: ask.ansi,
        });
        self.objects.add();
        Ok(handle)
    }

    /// 卸（`hook_errors` 的 unhook、again、null）
    pub fn remove(&mut self, handle: u64) -> Result<(), u32> {
        let at = self.list.iter().position(|h| h.handle == handle).ok_or(ERROR_INVALID_HOOK_HANDLE)?;
        self.list.remove(at);
        self.objects.remove();
        Ok(())
    }

    /// 文档「LowLevelKeyboardProc」：过程只能在安装线程上执行，卸掉以后排队的请求失效。
    pub fn keyboard_hook(&self, handle: u64, owner: u64) -> Option<Hook> {
        self.list.iter().find(|h| h.id == WH_KEYBOARD_LL && h.handle == handle && h.owner == owner).cloned()
    }

    /// 线程 `owner` 退了：它装的都跟着没，装在别的线程上的也一样，再卸答错误 1404（真 Windows 的 twenty/hookowner.c）
    pub fn forget_owner(&mut self, owner: u64) {
        let old = self.list.len();
        self.list.retain(|h| h.owner != owner);
        for _ in self.list.len()..old {
            self.objects.remove();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// 线程 `thread` 上这一种钩子先叫哪个：本线程的后装的先叫，再是全局的后装的先叫
    pub fn first(&self, id: i32, thread: u64) -> Option<Hook> {
        self.chain(id, thread).into_iter().next()
    }

    /// `current` 之后轮到哪个（CallNextHookEx）
    pub fn after(&self, current: u64, thread: u64) -> Option<Hook> {
        let id = self.list.iter().find(|h| h.handle == current)?.id;
        let chain = self.chain(id, thread);
        let at = chain.iter().position(|h| h.handle == current)?;
        chain.into_iter().nth(at + 1)
    }

    /// 有没有这一种（没有就不用打包、开回调）
    pub fn any(&self, id: i32, thread: u64) -> bool {
        self.list.iter().any(|h| h.id == id && (h.thread == thread || h.thread == 0))
    }

    fn chain(&self, id: i32, thread: u64) -> Vec<Hook> {
        let own = self.list.iter().rev().filter(|h| h.id == id && h.thread == thread);
        let global = self.list.iter().rev().filter(|h| h.id == id && h.thread == 0);
        own.chain(global).cloned().collect()
    }
}

/// 交给 user32 叫钩子的那一块（`include/ntuser.h` 的 `struct win_hook_params`，x64）：0 过程、8 句柄、0x10 进程号、0x14 线程号、
/// 0x18 类型、0x1c code、0x20 wParam、0x28 lParam、0x30 上一个是不是 W 版、0x34 这个是不是 W 版、0x38 模块名（这里总是空的：
/// 底座只有一个进程，过程就在这个进程里）。带数据的（CWPSTRUCT、MSG 那些）从模块名后面往上对齐到 16 的地方接着放，
/// user32 把 lParam 换成指着它，叫完带回 8 字节的结果和改过的数据（`dlls/user32/hook.c` 的 `User32CallWindowsHook`）
pub const HOOK_PARAMS: usize = 0x3a;
pub const HOOK_PACKED: usize = 0x40;

/// 摆好那一块。`data` 是空的就不带数据，lParam 原样给
pub fn params(hook: &Hook, code: i32, wparam: u64, lparam: u64, data: &[u8]) -> Vec<u8> {
    let mut block = vec![0u8; HOOK_PARAMS];
    block[0..8].copy_from_slice(&hook.procedure.to_le_bytes());
    block[8..16].copy_from_slice(&hook.handle.to_le_bytes());
    block[0x10..0x14].copy_from_slice(&1u32.to_le_bytes());
    block[0x14..0x18].copy_from_slice(&(hook.owner as u32).to_le_bytes());
    block[0x18..0x1c].copy_from_slice(&hook.id.to_le_bytes());
    block[0x1c..0x20].copy_from_slice(&code.to_le_bytes());
    block[0x20..0x28].copy_from_slice(&wparam.to_le_bytes());
    block[0x28..0x30].copy_from_slice(&lparam.to_le_bytes());
    // 消息都按 W 版给（和调窗口过程一样），A 版的过程由 user32 换
    block[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
    block[0x34..0x38].copy_from_slice(&u32::from(!hook.ansi).to_le_bytes());
    if !data.is_empty() {
        block.resize(HOOK_PACKED, 0);
        block.extend_from_slice(data);
    }
    block
}

/// CWPSTRUCT（64 位 32 字节）：lParam、wParam、message（后面空 4 字节）、hwnd
pub fn cwp(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[0..8].copy_from_slice(&lparam.to_le_bytes());
    b[8..16].copy_from_slice(&wparam.to_le_bytes());
    b[16..20].copy_from_slice(&message.to_le_bytes());
    b[24..32].copy_from_slice(&hwnd.to_le_bytes());
    b
}

/// CWPRETSTRUCT（64 位 40 字节）：lResult、lParam、wParam、message（后面空 4 字节）、hwnd
pub fn cwp_ret(hwnd: u64, message: u32, wparam: u64, lparam: u64, result: i64) -> [u8; 40] {
    let mut b = [0u8; 40];
    b[0..8].copy_from_slice(&result.to_le_bytes());
    b[8..40].copy_from_slice(&cwp(hwnd, message, wparam, lparam));
    b
}

/// MOUSEHOOKSTRUCTEX（64 位 40 字节，文档「MOUSEHOOKSTRUCTEX」）：pt、hwnd、wHitTestCode（后面空 4 字节）、dwExtraInfo、
/// mouseData（高 16 位是滚轮转了多少、哪个 X 键）
pub fn mouse(pt: (i32, i32), hwnd: u64, hit: u32, extra: u64, data: u32) -> [u8; 40] {
    let mut b = [0u8; 40];
    b[0..4].copy_from_slice(&pt.0.to_le_bytes());
    b[4..8].copy_from_slice(&pt.1.to_le_bytes());
    b[8..16].copy_from_slice(&hwnd.to_le_bytes());
    b[16..20].copy_from_slice(&hit.to_le_bytes());
    b[24..32].copy_from_slice(&extra.to_le_bytes());
    b[32..36].copy_from_slice(&data.to_le_bytes());
    b
}

/// CBTACTIVATESTRUCT（64 位 16 字节，文档「CBTACTIVATESTRUCT」）：fMouse（后面空 4 字节）、hWndActive
pub fn cbt_activate(mouse: bool, active: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&u32::from(mouse).to_le_bytes());
    b[8..16].copy_from_slice(&active.to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文档「CBTACTIVATESTRUCT」：BOOL、HWND，64 位上句柄在第 8 字节
    #[test]
    fn the_activate_struct_has_the_window_at_eight() {
        let b = cbt_activate(true, 0x1122_3344_5566_7788);
        assert_eq!(b[..8], [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(b[8..], 0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(cbt_activate(false, 0), [0; 16]);
    }

    fn ask(id: i32, procedure: u64, module: bool, thread: u64) -> Install {
        Install { id, procedure, module, thread, ansi: false }
    }

    #[test]
    fn installing_is_refused_like_the_real_one() {
        let mut hooks = Hooks::default();
        let alive = |t| t == 7;
        let e = |n| Err(Refused::Error(n));
        assert_eq!(hooks.install(ask(99, 1, false, 7), 7, alive), e(1426));
        assert_eq!(hooks.install(ask(-2, 1, false, 7), 7, alive), e(1426));
        assert_eq!(hooks.install(ask(WH_CALLWNDPROC, 0, false, 7), 7, alive), e(1427));
        assert_eq!(hooks.install(ask(WH_CALLWNDPROC, 1, false, 0), 7, alive), e(1428));
        assert_eq!(hooks.install(ask(WH_CALLWNDPROC, 1, true, 0), 7, alive), Err(Refused::NotYet));
        assert_eq!(hooks.install(ask(WH_CALLWNDPROC, 1, false, 0x7ffffff0), 7, alive), e(87));
        assert_eq!(hooks.install(ask(WH_MOUSE_LL, 1, true, 7), 7, alive), e(1429));
        assert!(hooks.install(ask(WH_MOUSE_LL, 1, false, 0), 7, alive).is_ok());
        let h = hooks.install(ask(WH_CALLWNDPROC, 1, true, 7), 7, alive).unwrap();
        assert_ne!(h, 0);
        assert_eq!(hooks.remove(h), Ok(()));
        assert_eq!(hooks.remove(h), Err(1404));
        assert_eq!(hooks.remove(0), Err(1404));
    }

    #[test]
    fn the_last_installed_is_called_first() {
        let mut hooks = Hooks::default();
        let alive = |_| true;
        let a = hooks.install(ask(WH_CALLWNDPROC, 0xa, false, 7), 7, alive).unwrap();
        let b = hooks.install(ask(WH_CALLWNDPROC, 0xb, false, 7), 7, alive).unwrap();
        let other = hooks.install(ask(WH_CALLWNDPROC, 0xc, false, 8), 8, alive).unwrap();
        let keyboard = hooks.install(ask(WH_KEYBOARD, 0xd, false, 7), 7, alive).unwrap();
        assert_eq!(hooks.first(WH_CALLWNDPROC, 7).map(|h| h.handle), Some(b));
        assert_eq!(hooks.after(b, 7).map(|h| h.handle), Some(a));
        assert_eq!(hooks.after(a, 7), None);
        assert_eq!(hooks.first(WH_CALLWNDPROC, 8).map(|h| h.handle), Some(other));
        assert_eq!(hooks.first(WH_KEYBOARD, 7).map(|h| h.handle), Some(keyboard));
        assert!(!hooks.any(WH_GETMESSAGE, 7));
        hooks.remove(b).unwrap();
        assert_eq!(hooks.first(WH_CALLWNDPROC, 7).map(|h| h.handle), Some(a));
        // 全局的（低级钩子）排在本线程的后面，哪条线程都叫得到
        let low = hooks.install(ask(WH_MOUSE_LL, 0xe, false, 0), 8, alive).unwrap();
        assert_eq!(hooks.first(WH_MOUSE_LL, 7).map(|h| (h.handle, h.owner)), Some((low, 8)));
    }

    #[test]
    fn the_block_is_laid_out_like_the_header() {
        let hook = Hook { handle: 0x40003, id: WH_CALLWNDPROC, thread: 7, owner: 7, procedure: 0x1234, ansi: true };
        let block = params(&hook, 0, 1, 2, &[]);
        assert_eq!(block.len(), HOOK_PARAMS);
        assert_eq!(u64::from_le_bytes(block[0..8].try_into().unwrap()), 0x1234);
        assert_eq!(u32::from_le_bytes(block[0x18..0x1c].try_into().unwrap()), 4);
        assert_eq!(u32::from_le_bytes(block[0x34..0x38].try_into().unwrap()), 0);
        // 模块名空：0x38 起两个 0 字节，数据从对齐到 16 的 0x40 起
        let with = params(&hook, 0, 0, 0, &cwp(5, 0x401, 5, 6));
        assert_eq!(with.len(), HOOK_PACKED + 32);
        assert_eq!(&with[0x38..0x3a], &[0, 0]);
        assert_eq!(u32::from_le_bytes(with[HOOK_PACKED + 16..HOOK_PACKED + 20].try_into().unwrap()), 0x401);
        assert_eq!(cwp_ret(5, 0x401, 5, 6, 0x77)[0], 0x77);
    }
}
