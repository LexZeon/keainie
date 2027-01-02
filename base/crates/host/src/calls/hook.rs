// SPDX-License-Identifier: LGPL-2.1-or-later
//! 钩子（文档「SetWindowsHookExW」「CallNextHookEx」「UnhookWindowsHookEx」）：装、卸、往下传在 [`base_nt::hook`]；
//! 这里叫程序的钩子过程（5 号用户态回调，借来的 user32 的 `User32CallWindowsHook`），和在哪儿叫：
//! - WH_CALLWNDPROC、WH_CALLWNDPROCRET：发给窗口过程的前后（[`Calls::send_to_procedure`]）；DispatchMessage 派发投递的不叫
//!   （`Window/hook_post`），wParam 是「别的线程发的」（本线程发的、系统自己发的是 0，`hook_send`、`hook_focus`）。
//! - WH_KEYBOARD：取到输入队列里的按键消息时，取走的 code 0、只看的 3（`hook_keyboard_noremove`），lParam 是消息的 lParam；
//!   答非 0 的这条扔掉（`hook_keyboard_block`）。
//! - WH_MOUSE：取走鼠标消息、问过点在哪以后（[`Calls::hardware_mouse`]），带 MOUSEHOOKSTRUCT；答非 0 的扔掉。
//! - WH_GETMESSAGE：GetMessage、PeekMessage 答出一条以前，wParam 是取没取走，钩子改了 MSG 程序拿到的是改过的（`hook_getmessage*`）。
//!
//! Mac 的按键在改异步状态前问本进程的 WH_KEYBOARD_LL（文档「LowLevelKeyboardProc」），WH_MOUSE_LL 还没叫。
mod keyboard;

use super::*;
use base_nt::hook::{self, Hook, Install, Refused};
use std::cell::RefCell;

/// 用户态回调的号（`include/ntuser.h` 的 `ALL_USER32_CALLBACKS`，第 6 个是 CallWindowsHook）
const CALL_WINDOWS_HOOK: u32 = 5;

thread_local! {
    /// 这条线程上正在叫的钩子（叫的里面又叫别的，一层层往上放）：CallNextHookEx 从最上面那个往下传
    static RUNNING: RefCell<Vec<Hook>> = const { RefCell::new(Vec::new()) };
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserSetWindowsHookEx(实例, 模块名, 线程号, 类型, 过程, 是不是 A 版)`：答钩子句柄，装不上答 0、设错误码
    pub(super) fn set_windows_hook(&self, a: &Arguments) -> Status {
        let ask = Install {
            id: a.get(3) as i32,
            procedure: a.get(4),
            module: a.get(0) != 0,
            thread: u64::from(a.get(2) as u32),
            ansi: a.get(5) as u8 != 0,
        };
        let id = ask.id;
        let alive = |thread| base_nt::thread::Thread::by_id(thread).is_some();
        let installed = {
            let mut hooks = self.hooks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let installed = hooks.install(ask, Self::thread_id(), alive);
            self.has_hooks.store(!hooks.is_empty(), Ordering::Relaxed);
            installed
        };
        match installed {
            Ok(handle) => {
                if id == hook::WH_KEYBOARD_LL {
                    self.with_own_queue(|_| ());
                }
                Status(handle as u32)
            }
            Err(Refused::Error(code)) => {
                self.set_last_error(code);
                Status(0)
            }
            Err(Refused::NotYet) => {
                if crate::verbose() {
                    eprintln!("底座还没做别的进程也要叫的全局钩子（类型 {id}）");
                }
                Status(0)
            }
        }
    }

    pub(super) fn unhook_windows_hook(&self, a: &Arguments) -> Status {
        let removed = {
            let mut hooks = self.hooks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let removed = hooks.remove(a.get(0));
            self.has_hooks.store(!hooks.is_empty(), Ordering::Relaxed);
            removed
        };
        match removed {
            Ok(()) => Status(1),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// `NtUserCallNextHookEx(句柄, code, wParam, lParam)`：句柄不看，从这条线程正在叫的那个往下传；lParam 原样给
    /// （指着的还是上一个钩子那一块里的数据）。没有下一个答 0
    pub(super) fn call_next_hook(&self, a: &Arguments) -> Status {
        let Some(current) = RUNNING.with(|running| running.borrow().last().cloned()) else { return Status(0) };
        let next = self
            .hooks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .after(current.handle, Self::thread_id());
        let Some(next) = next else { return Status(0) };
        if next.id == hook::WH_KEYBOARD_LL && next.owner != Self::thread_id() {
            // 文档「CallNextHookEx」「KBDLLHOOKSTRUCT」：参数在这一层的回调栈上，先拷好再交出去。
            let mut data = [0; 24];
            if !self.memory.read(a.get(3), &mut data) {
                return Status(0);
            }
            return wide(self.ask_keyboard_hook(next.owner, next.handle, a.get(2) as u32, &data) as u64);
        }
        let result = self.call_hook(&next, a.get(1) as i32, a.get(2), a.get(3), &[]).map_or(0, |(result, _)| result);
        // 系统调用答 64 位：结果放 RAX
        wide(result as u64)
    }

    /// 叫一个钩子过程：答它的结果和带回来的数据（带了数据的）
    fn call_hook(&self, hook: &Hook, code: i32, wparam: u64, lparam: u64, data: &[u8]) -> Option<(i64, Vec<u8>)> {
        let block = hook::params(hook, code, wparam, lparam, data);
        RUNNING.with(|running| running.borrow_mut().push(hook.clone()));
        let answer = crate::callback::user_callback(CALL_WINDOWS_HOOK, &block);
        RUNNING.with(|running| running.borrow_mut().pop());
        let (status, back) = answer.ok()?;
        if status != 0 || back.len() < 8 {
            return None;
        }
        Some((i64::from_le_bytes(back[..8].try_into().unwrap()), back[8..].to_vec()))
    }

    /// 这条线程上这一种钩子有没有。正叫着的也照样再叫：钩子里又引来同一种的，真 Windows 2025 一层层套下去，
    /// 到回调最多几层为止（`Nesting/in_hook`）。
    ///
    /// 每条消息前后各问一回，多半一个钩子也没装：先看有没有。别的线程给这条线程装上再发消息来的，信经过队列的锁，这边看得到
    fn hooked(&self, id: i32) -> Option<Hook> {
        if !self.has_hooks.load(Ordering::Relaxed) {
            return None;
        }
        self.hooks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).first(id, Self::thread_id())
    }

    /// 叫这一种钩子的头一个（后面的由它 CallNextHookEx）；没装答 None
    pub(super) fn run_hooks(
        &self,
        id: i32,
        code: i32,
        wparam: u64,
        lparam: u64,
        data: &[u8],
    ) -> Option<(i64, Vec<u8>)> {
        let first = self.hooked(id)?;
        self.call_hook(&first, code, wparam, lparam, data)
    }

    /// 发给窗口过程以前：WH_CALLWNDPROC。消息带数据的，数据接在 CWPSTRUCT 后面（user32 照调窗口过程的样子换好 lParam）
    pub(super) fn before_procedure(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64, packed: &[u8]) {
        if self.hooked(hook::WH_CALLWNDPROC).is_none() {
            return;
        }
        let mut data = hook::cwp(u64::from(hwnd), message, wparam, lparam).to_vec();
        data.extend_from_slice(packed);
        self.run_hooks(hook::WH_CALLWNDPROC, hook::HC_ACTION, 0, 0, &data);
    }

    /// 窗口过程答完：WH_CALLWNDPROCRET，带上结果；数据接在 CWPRETSTRUCT（40 字节）往上对齐到 16 的地方
    pub(super) fn after_procedure(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        result: i64,
        packed: &[u8],
    ) {
        if self.hooked(hook::WH_CALLWNDPROCRET).is_none() {
            return;
        }
        let mut data = hook::cwp_ret(u64::from(hwnd), message, wparam, lparam, result).to_vec();
        if !packed.is_empty() {
            data.resize(48, 0);
            data.extend_from_slice(packed);
        }
        self.run_hooks(hook::WH_CALLWNDPROCRET, hook::HC_ACTION, 0, 0, &data);
    }

    /// 程序在本线程 SendMessage：装了 WH_CALLWNDPROC、WH_CALLWNDPROCRET 的，经 4 号回调调窗口过程（`block` 是给 user32 的那块），
    /// 前后叫钩子，答窗口过程的结果；没装答 None，照旧交给 user32 自己调
    pub(super) fn send_hooked(&self, block: &[u8], hwnd: u32, message: u32, wparam: u64, lparam: u64) -> Option<i64> {
        if self.hooked(hook::WH_CALLWNDPROC).is_none() && self.hooked(hook::WH_CALLWNDPROCRET).is_none() {
            return None;
        }
        // 回调套到顶了：当它答了 0（真 Windows 的 `Nesting/hooked`），不能答 None 让 user32 自己调
        if crate::callback::full() {
            return Some(0);
        }
        self.before_procedure(hwnd, message, wparam, lparam, &[]);
        let (status, back) = crate::callback::user_callback(crate::wine::CALL_WIN_PROC, block).ok()?;
        let result = if status == 0 && back.len() >= 8 { i64::from_le_bytes(back[..8].try_into().unwrap()) } else { 0 };
        self.after_procedure(hwnd, message, wparam, lparam, result, &[]);
        Some(result)
    }

    /// 取到一条、交给程序以前（MSG 已经写在 `at`）：输入队列来的按键先问 WH_KEYBOARD，再问 WH_GETMESSAGE。
    /// 答 false 是钩子要扔掉这条
    pub(super) fn hooks_on_taken(&self, out: &mut base_nt::queue::Message, remove: bool, input: bool) -> bool {
        let message = *out;
        if remove && matches!(message.message,0x100..=0x109 | 0x201 | 0x202 | 0x203 | 0x300..=0x304) {
            super::edit::text_changed();
        }
        // 浏览器键、媒体键按下：先给一条 WM_APPCOMMAND（文档「WM_APPCOMMAND」；真 Windows 的 `Window/sd_back_key`：在 WM_KEYDOWN 前面，
        // lParam 的高 16 位是命令，低 16 位是按着的键）
        if input && remove && message.message == base_nt::keyboard::WM_KEYDOWN {
            if let Some(command) = base_nt::input::app_command_key(message.wparam) {
                const WM_APPCOMMAND: u32 = 0x0319;
                let _ = self.send(message.hwnd, WM_APPCOMMAND, u64::from(message.hwnd), u64::from(command) << 16);
            }
        }
        // 文档「WH_KEYBOARD」「ImmGetVirtualKey」：钩子丢掉的键不再送字。取走以后才
        // 排进本线程的系统事件，窗口过程先见到 VK_PROCESSKEY，下一次取消息时才见到组字。
        let ime = if input && message.message == 0x100 && message.wparam == 0xe5 && remove {
            self.with_own_queue(|q| q.take_ime(message.hwnd))
        } else {
            None
        };
        if input && (0x0100..=0x0109).contains(&message.message) {
            let code = if remove { hook::HC_ACTION } else { hook::HC_NOREMOVE };
            let answer = self.run_hooks(hook::WH_KEYBOARD, code, message.wparam, message.lparam, &[]);
            if answer.is_some_and(|(result, _)| result != 0) {
                return false;
            }
        }
        if let Some(input) = ime {
            self.push_event(Self::thread_id(), base_nt::queue::Event::Ime(input));
        }
        if self.hooked(hook::WH_GETMESSAGE).is_some() {
            if let Some((_, back)) =
                self.run_hooks(hook::WH_GETMESSAGE, hook::HC_ACTION, u64::from(remove), 0, &message.to_bytes())
            {
                if let Some(back) = back.first_chunk::<{ base_nt::queue::MSG_SIZE }>() {
                    *out = base_nt::queue::Message::from_bytes(back);
                }
            }
        }
        true
    }

    /// 鼠标消息问过点在哪以后：WH_MOUSE。答 false 是钩子要扔掉这条
    pub(super) fn mouse_hook(&self, m: (u32, u64), pt: (i32, i32), hwnd: u32, hit: u32) -> bool {
        self.mouse_hook_as(hook::HC_ACTION, m, pt, hwnd, hit)
    }

    /// 同 [`Self::mouse_hook`]；`code` 是 HC_ACTION，只看没取的是 HC_NOREMOVE。`m` 是消息号和鼠标消息的 wParam：
    /// 高 16 位（滚轮转了多少、哪个 X 键）钩子在 mouseData 里看得到（twenty/msgbuf.c 的 data）
    pub(super) fn mouse_hook_as(&self, code: i32, m: (u32, u64), pt: (i32, i32), hwnd: u32, hit: u32) -> bool {
        if self.hooked(hook::WH_MOUSE).is_none() {
            return true;
        }
        let data = hook::mouse(pt, u64::from(hwnd), hit, self.message_extra(), m.1 as u32 & 0xffff_0000);
        let answer = self.run_hooks(hook::WH_MOUSE, code, u64::from(m.0), 0, &data);
        !answer.is_some_and(|(result, _)| result != 0)
    }

    /// WH_CBT（文档「CBTProc」）：系统要做一件事以前问它，答非 0 是不让做。没装的答 false
    pub(super) fn cbt_refuses(&self, code: i32, wparam: u64, lparam: u64, data: &[u8]) -> bool {
        self.run_hooks(hook::WH_CBT, code, wparam, lparam, data).is_some_and(|(result, _)| result != 0)
    }

    /// HCBT_CREATEWND：窗口已经在表里，头一条消息还没发。钩子在这里换窗口过程（MFC 写的程序全靠这一下，`Window/cbt_swap`：
    /// WM_GETMINMAXINFO 起就到新的过程）、改 CREATESTRUCT 的位置大小（`cbt_changed`），`cs` 换成改过的。答 false 是钩子不让建。
    /// 这时候窗口还没有父窗口、主人和位置，样式是程序给的（`cbt_create_top`、`cbt_create_child`、`cbt_create_owned`）。
    /// 数据和 WM_CREATE 摆得一样；CBT_CREATEWND 的 hwndInsertAfter 是借来的 user32 自己填的（总是 0），改了带不回来
    pub(super) fn cbt_create(
        &self,
        hwnd: u32,
        cs: &mut base_nt::window::CreateStruct,
        title: Option<&[u16]>,
        class: Option<&[u16]>,
    ) -> bool {
        use base_nt::window::{CreateStruct, WS_VISIBLE};
        if self.hooked(hook::WH_CBT).is_none() {
            return true;
        }
        let bare = self.windows.with(u64::from(hwnd), |w| {
            let kept = (w.parent, w.owner, w.style, w.window, w.client);
            (w.parent, w.owner, w.style) = (0, 0, cs.style & !WS_VISIBLE);
            (w.window, w.client) = Default::default();
            kept
        });
        let packed = crate::wine::pack_create_struct(cs, title, class);
        let answer = self.run_hooks(hook::WH_CBT, hook::HCBT_CREATEWND, u64::from(hwnd), 0, &packed);
        if let Some(kept) = bare {
            self.windows.with(u64::from(hwnd), |w| (w.parent, w.owner, w.style, w.window, w.client) = kept);
        }
        let Some((result, back)) = answer else { return true };
        if let Some(changed) = CreateStruct::from_bytes(&back) {
            *cs = CreateStruct { name: cs.name, class: cs.class, ..changed };
        }
        result == 0
    }

    /// HCBT_DESTROYWND：DestroyWindow 的那个窗口、它拥有的窗口各问一次，子窗口不问（`Window/cbt_destroy_child`）
    pub(super) fn cbt_destroy(&self, hwnd: u32) -> bool {
        !self.cbt_refuses(hook::HCBT_DESTROYWND, u64::from(hwnd), 0, &[])
    }

    /// HCBT_ACTIVATE：换活动窗口以前，头一条 WM_NCACTIVATE 还没发（`Window/cbt_active_a`）。
    /// CBTACTIVATESTRUCT 的 hWndActive 真 Windows 给的就是要激活的那个，不是原来的（`cbt_show_a` 起每一题都是）。
    /// 已经是活动窗口的不问。答 false 是不让
    pub(super) fn cbt_activate(&self, hwnd: u32, how: u32) -> bool {
        if self.input.of(Self::thread_id()).active == hwnd {
            return true;
        }
        let data = hook::cbt_activate(how == base_nt::window::WA_CLICKACTIVE, u64::from(hwnd));
        !self.cbt_refuses(hook::HCBT_ACTIVATE, u64::from(hwnd), 0, &data)
    }

    /// HCBT_SETFOCUS：换焦点以前（`hwnd` 是 0 是拿走），lParam 是原来的；焦点没变的不问（`Window/cbt_focus_again`），
    /// 本来就没有、又拿走的照问（`Again/focus_none_nobody`）
    pub(super) fn cbt_focus(&self, hwnd: u32) -> bool {
        let old = self.input.of(Self::thread_id()).focus;
        old == hwnd && hwnd != 0 || !self.cbt_refuses(hook::HCBT_SETFOCUS, u64::from(hwnd), u64::from(old), &[])
    }
}
