// SPDX-License-Identifier: LGPL-2.1-or-later
//! 列窗口、找窗口、桌面窗口（ADR 0286）：`NtUserBuildHwndList`（EnumWindows、EnumThreadWindows、EnumChildWindows、
//! GetDlgItem 都靠它）、`NtUserFindWindowEx`（FindWindow、FindWindowEx）、`NtUserCallNoParam`（GetDesktopWindow、GetDialogBaseUnits）。
//! 次序、找不到时答什么照真 Windows 的 `Window/find_*`、`enum_*`（规矩在 [`base_nt::window::Windows`]）；参数的摆法照借来的 user32（Wine）。

use base_nt::window::{DESKTOP, SHELL};

use super::*;

/// 列表的最后一格（借来的 user32 数到它为止）
const HWND_BOTTOM: u64 = 1;
const HWND_MESSAGE: u64 = -3i64 as u64;
/// NtUserCallNoParam 的子号（接口照 Wine 的 ntuser.h）
const NO_PARAM_GET_DESKTOP_WINDOW: u32 = 0;
const NO_PARAM_GET_DIALOG_BASE_UNITS: u32 = 1;
const NO_PARAM_GET_LAST_INPUT_TIME: u32 = 2;
// 桌面图标那层、外壳、任务栏的窗口（没写进文档的 GetProgmanWindow、文档「GetShellWindow」、没写进文档的 GetTaskmanWindow）
const NO_PARAM_GET_PROGMAN_WINDOW: u32 = 3;
const NO_PARAM_GET_SHELL_WINDOW: u32 = 4;
const NO_PARAM_GET_TASKMAN_WINDOW: u32 = 5;
const NO_PARAM_EXITING_THREAD: u32 = 7;
const NO_PARAM_THREAD_DETACH: u32 = 8;

thread_local! {
    // 这条线程的窗口、热键、队列收过了
    static DETACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// NtUserBuildHwndList(桌面, 窗口, 要不要子孙, _, 线程号, 能放几格, 放在哪, 实际几格)：
    /// - 窗口是 0（或者给了桌面）：那个桌面上的顶层窗口，没给的是这条线程的桌面（xsta.c 的 `windows_there`、`windows_null`）；
    ///   给了线程号只要它的，不管在哪个桌面上（`thread_windows`；线程号不存在的答空，真 Windows 的 `enum_thread` 的 bad_thread 答 TRUE）；
    /// - 给了窗口、要子孙：先序列出所有子孙；只给窗口：从它往后列它这一层的；桌面窗口本身：只有它。
    ///
    /// 最后一格放 HWND_BOTTOM；放不下答 STATUS_BUFFER_TOO_SMALL，告诉它要几格
    pub(super) fn build_hwnd_list(&self, a: &Arguments) -> Status {
        let (hwnd, children, thread) = (a.get(1), a.get(2) as u32 != 0, a.get(4) as u32);
        let thread = (thread != 0).then_some(u64::from(thread));
        let list = if a.get(0) != 0 || hwnd == 0 {
            if children {
                Vec::new()
            } else {
                // 整个桌面的：几个进程的一起，按 Z 序（xwin.c 的 `enum`、`enum_thread`，two/fore.c 的 `first`）
                let Some(desktop) = self.desktop_of(a.handle(0)) else { return Status::INVALID_HANDLE };
                let mut all = self.windows.everywhere(|w| {
                    let wanted = thread.map_or(w.desktop == desktop, |thread| u64::from(w.thread) == thread);
                    w.parent == 0 && !w.message && wanted
                });
                all.extend(self.shell_listed(desktop, thread));
                all
            }
        } else if hwnd as u32 == DESKTOP {
            if children {
                let mut all = Vec::new();
                for top in self.windows.everywhere_on(self.desktop_id()) {
                    let its = |w: &base_nt::desk::Card| thread.is_none_or(|t| u64::from(w.thread) == t);
                    if self.windows.see(u64::from(top), its) == Some(true) {
                        all.push(top);
                    }
                    all.extend(self.windows.descendants(top, thread));
                }
                all.extend(self.shell_listed(self.desktop_id(), thread));
                all
            } else {
                vec![DESKTOP]
            }
        } else {
            let Some(me) = self.windows.see(hwnd, |w| w.hwnd) else { return Status::INVALID_HANDLE };
            if children {
                self.windows.descendants(me, thread)
            } else {
                let siblings = self.windows.siblings(hwnd);
                let from = siblings.iter().position(|&h| h == me).unwrap_or(siblings.len());
                siblings[from..]
                    .iter()
                    .copied()
                    .filter(|&h| {
                        let its = |w: &base_nt::desk::Card| thread.is_none_or(|t| u64::from(w.thread) == t);
                        self.windows.see(u64::from(h), its) == Some(true)
                    })
                    .collect()
            }
        };
        self.give_list(a, &list)
    }

    /// 列 `desktop` 上的（给了线程的只要它的）窗口时，最后要不要加上外壳的（progman.c 的 `listed`、`listed by thread`）
    fn shell_listed(&self, desktop: u64, thread: Option<u64>) -> Option<u32> {
        let card = self.windows.card(SHELL.into())?;
        (card.desktop == desktop && thread.is_none_or(|thread| thread == card.thread.into())).then_some(SHELL)
    }

    /// 把列出来的写到 `NtUserBuildHwndList` 的参数说的地方
    fn give_list(&self, a: &Arguments, list: &[u32]) -> Status {
        let need = list.len() as u64 + 1;
        if a.get(7) != 0 && !self.memory.write(a.get(7), &(need as u32).to_le_bytes()) {
            return Status::ACCESS_VIOLATION;
        }
        if u64::from(a.u32(5)) < need {
            return Status::BUFFER_TOO_SMALL;
        }
        let mut bytes = Vec::with_capacity(need as usize * 8);
        for h in list.iter().map(|&h| u64::from(h)).chain([HWND_BOTTOM]) {
            bytes.extend_from_slice(&h.to_le_bytes());
        }
        if !self.memory.write(a.get(6), &bytes) {
            return Status::ACCESS_VIOLATION;
        }
        Status::SUCCESS
    }

    /// NtUserFindWindowEx(父窗口, 从哪个子窗口往后, 类名, 标题, _)：答窗口，没有答 0、不设错误码（真 Windows 的 `Window/find_top` 的 none、noclass）。
    /// 只找下一层；父窗口是 0 的先找顶层窗口、再找消息窗口（`find_top` 的 message），给了从哪个往后找的只在它那一层；
    /// HWND_MESSAGE 的只找消息窗口；
    /// 类名和标题不分大小写、要整个一样；类名给的是整数原子（Buffer 比 0x10000 小）照原子找
    pub(super) fn find_window(&self, a: &Arguments) -> Status {
        let (parent, after) = (a.get(0), a.get(1));
        // 只在这条线程的桌面上找（xsta.c 的 `find_from_there`）；别的进程来问的，第 5 个参数是它的桌面
        let desktop = if abroad::is_for_another() { a.get(4) } else { self.desktop_id() };
        let list = match parent {
            // 从哪个往后找的只在它那一层（真 Windows 的 `Window/find_ex` 的 top_after_a：最后一个顶层窗口后面答 0，不接着找消息窗口）
            0 if after != 0 => self.windows.siblings(after),
            0 => {
                let mut all = self.windows.on_desktop(desktop);
                all.extend(self.windows.message_windows(desktop));
                all
            }
            HWND_MESSAGE => self.windows.message_windows(desktop),
            p if p as u32 == DESKTOP => self.windows.on_desktop(desktop),
            p => match self.windows.full(p).or_else(|| self.windows.see(p, |w| w.hwnd)) {
                // 别的进程摆在里头的也算（twenty/embedded.c 的 find any）
                Some(p) => self.windows.family(p),
                None => return Status(0),
            },
        };
        let start = match after {
            0 => 0,
            child => match self.windows.see(child, |w| w.hwnd).and_then(|c| list.iter().position(|&h| h == c)) {
                Some(at) => at + 1,
                None => return Status(0),
            },
        };
        let mut named_tray = false;
        // 别的进程的窗口照名字比：没注册过的类在这边没有号
        let mut class_name = Vec::new();
        let class = match a.get(2) {
            0 => None,
            at => {
                let mut head = [0u8; 16];
                if !self.memory.read(at, &mut head) {
                    return Status(0);
                }
                let buffer = u64::from_le_bytes(head[8..16].try_into().unwrap());
                if buffer < 0x10000 {
                    class_name = self.user_atoms.basic(buffer as u16).map_or(Vec::new(), |b| fold(&b.name));
                    Some(buffer as u16)
                } else {
                    let Ok(name) = self.unicode_string(at) else { return Status(0) };
                    class_name = fold(&name);
                    named_tray = name.len() == tray::CLASS.len() && class_name == fold(&units(tray::CLASS));
                    // 这个进程没注册过的类：这边没有（没有哪个窗口的类是 0），别的进程里还要找
                    Some(self.user_atoms.find(&name).ok().filter(|_| !name.is_empty()).unwrap_or(0))
                }
            }
        };
        let title = match a.get(3) {
            0 => None,
            at => match self.unicode_string(at) {
                Ok(text) => Some(fold(&text)),
                Err(_) => return Status(0),
            },
        };
        let found = list[start.min(list.len())..].iter().copied().find(|&h| {
            // 类名不看版本（真 Windows 的 `Window/cv_find_*`）
            let here = self.windows.with(u64::from(h), |w| {
                class.is_none_or(|c| c == w.class || c == self.classes.base(w.class))
                    && title.as_ref().is_none_or(|t| *t == fold(&w.text))
            });
            here.unwrap_or_else(|| self.called_abroad(h, class.is_some().then_some(&class_name[..]), title.as_deref()))
        });
        // 这边没有的，别的进程里找（`find`、`find_message`）
        let everywhere = after == 0 && (parent == 0 || parent == HWND_MESSAGE || parent as u32 == DESKTOP);
        let title = title.as_deref();
        // tray.c 的「窗口」：即使没有开任务栏也有接图标的地方。先找真的，记住这次
        // Shell_NotifyIconW 找到的接收者，发 WM_COPYDATA 时留在本进程（ADR 0325）。
        let tray = everywhere
            && parent != HWND_MESSAGE
            && !abroad::is_for_another()
            && named_tray
            && title.is_none_or(<[u16]>::is_empty)
            && desktop == base_nt::winstation::INPUT_DESKTOP;
        let shell = || {
            if tray {
                // 接着就会问它在哪
                crate::display::know_room();
                return base_nt::window::TRAY;
            }
            // 它在所有窗口下面，最后才轮到
            let here = everywhere && parent != HWND_MESSAGE && !abroad::is_for_another();
            let named =
                |at: u64| self.unicode_string(at).is_ok_and(|name| fold(&name) == fold(&units(crate::progman::CLASS)));
            let right = (a.get(2) == 0 || a.get(2) >= 0x10000 && named(a.get(2)))
                && title.is_none_or(|title| title == fold(&units(crate::progman::TITLE)));
            if here && right {
                self.shell_listed(desktop, None).unwrap_or(0)
            } else {
                0
            }
        };
        let result = found.unwrap_or_else(|| {
            let other = if everywhere { self.find_abroad(a, desktop) } else { 0 };
            if other != 0 {
                other
            } else {
                shell()
            }
        });
        if tray && result != base_nt::window::TRAY {
            self.tray.receiver.store(result, Ordering::Relaxed);
        }
        Status(result)
    }

    /// NtUserCallNoParam(子号)：桌面窗口、对话框基本单位；别的每种说一次、答「还没做」
    pub(super) fn call_no_param(&self, a: &Arguments) -> Status {
        match a.get(0) as u32 {
            // 微软「DisableProcessWindowsGhosting」，子号与底座 user32 补丁 0517 约定。
            0x4b4e_0001 => {
                self.no_ghost.store(true, Ordering::Release);
                Status(0)
            }
            NO_PARAM_GET_DESKTOP_WINDOW => Status(DESKTOP),
            // 文档「GetDialogBaseUnits」：低 16 位横、高 16 位竖（真 Windows 的 `Window/desktop_window` 的 units）
            NO_PARAM_GET_DIALOG_BASE_UNITS => Status(16 << 16 | 8),
            // 文档「GetLastInputInfo」：最后一次有输入时的 GetTickCount（`Window/mo_lock` 的 input）；整个 Mac 的，和真的一样不分程序
            NO_PARAM_GET_LAST_INPUT_TIME => {
                Status(Self::tick_count().wrapping_sub(crate::display::idle_milliseconds()))
            }
            // 线程要走了：先说一声（借来的 user32 接着调 ThreadDetach）
            NO_PARAM_EXITING_THREAD => Status(0),
            NO_PARAM_THREAD_DETACH => {
                self.thread_detach();
                Status(0)
            }
            NO_PARAM_GET_PROGMAN_WINDOW | NO_PARAM_GET_SHELL_WINDOW | NO_PARAM_GET_TASKMAN_WINDOW => {
                self.shell_window(a.get(0) as u32 != NO_PARAM_GET_TASKMAN_WINDOW)
            }
            code => {
                self.not_done("NtUserCallNoParam", code, None);
                Status::NOT_IMPLEMENTED
            }
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// NtUserModifyUserStartupInfoFlags(哪几位, 改成什么)：借来的 user32 建对话框前清 STARTF_USESHOWWINDOW，
    /// 让第一次 ShowWindow 不照启动参数。底座的第一次 ShowWindow 还不看启动参数（ADR 0286），记不记都一样，答 TRUE
    pub(super) fn modify_startup_flags(&self, _a: &Arguments) -> Status {
        Status(1)
    }

    /// NtUserSetWindowFNID(窗口, 种类)：自带控件第一次收到消息时记它是哪种（接口照 Wine 的 win32u）。
    /// 第一次记答 TRUE；记过了一样的答 TRUE，不一样的答 FALSE、错误码 87；窗口不在 1400，桌面 5
    pub(super) fn set_window_fnid(&self, a: &Arguments) -> Status {
        let (hwnd, fnid) = (a.get(0), a.get(1) as u16);
        if hwnd as u32 == DESKTOP {
            self.set_last_error(5);
            return Status(0);
        }
        match self.windows.with(hwnd, |w| w.note_kind(fnid)) {
            Some(true) => Status(1),
            Some(false) => {
                self.set_last_error(87);
                Status(0)
            }
            None => {
                self.set_last_error(1400);
                Status(0)
            }
        }
    }

    /// NtGdiOpenDCW(设备名, DEVMODE, 输出, 种类, 是不是显示器, ...)：显示器的（CreateDCW("DISPLAY")，借来的 user32 量图标用）
    /// 和 GetDC(NULL) 一样画在整个屏幕上。打印机用补丁 0330 的专用类型和清单号，画面走 gdi32 的 EMF
    pub(super) fn open_dc(&self, a: &Arguments) -> Status {
        let display = a.get(4) as u32 != 0
            || match a.get(0) {
                0 => false,
                at => self.unicode_string(at).is_ok_and(|name| {
                    let name = String::from_utf16_lossy(&name).to_ascii_uppercase();
                    name == "DISPLAY" || name.starts_with("\\\\.\\DISPLAY")
                }),
            };
        if !display {
            if a.get(3) as u32 == crate::print::HANDLE as u32 {
                return Status(self.print_dc(a.get(5) as u32 as usize, a.get(1), None).unwrap_or(0));
            }
            self.not_done("NtGdiOpenDCW", 0, Some("别的设备"));
            return Status(0);
        }
        Status(self.screen_dc().unwrap_or(0))
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口的类名：整数原子的是「#号」（自带的对话框类是 #32770，真 Windows 的 `Window/builtin_n32770`）
    pub(super) fn class_name_of(&self, hwnd: u64) -> Option<Vec<u16>> {
        if hwnd as u32 == base_nt::window::TRAY {
            return Some(units(tray::CLASS));
        }
        if hwnd as u32 == SHELL {
            return self.windows.card(hwnd).map(|_| units(crate::progman::CLASS));
        }
        let atom =
            if hwnd as u32 == DESKTOP { 32769 } else { self.classes.base(self.windows.with(hwnd, |w| w.class)?) };
        if atom < 0xC000 {
            return Some(format!("#{atom}").encode_utf16().collect());
        }
        self.user_atoms.basic(atom).ok().map(|basic| basic.name)
    }

    /// NtUserGetClassName(窗口, 是不是要真正的类, UNICODE_STRING *)（文档「GetClassNameW」）：放得下多少放多少、后面一个 0，
    /// 答放了几个字；放的地方只够一个 0 的答 0、错误码 122；窗口不在答 0、错误码 1400
    pub(super) fn get_class_name(&self, a: &Arguments) -> Status {
        let mut head = [0u8; 16];
        if !self.memory.read(a.get(2), &mut head) {
            return Status(0);
        }
        let room = usize::from(u16::from_le_bytes([head[2], head[3]])) / 2;
        if room <= 1 {
            self.set_last_error(122);
            return Status(0);
        }
        let Some(mut name) = self.class_name_of(a.get(0)) else {
            self.set_last_error(1400);
            return Status(0);
        };
        name.truncate(room - 1);
        let count = name.len();
        name.push(0);
        let bytes: Vec<u8> = name.iter().flat_map(|c| c.to_le_bytes()).collect();
        if !self.memory.write(u64::from_le_bytes(head[8..].try_into().unwrap()), &bytes) {
            return Status(0);
        }
        Status(count as u32)
    }

    /// NtUserInternalGetWindowText(窗口, 放在哪, 放得下几个字)（文档「InternalGetWindowText」）：不发 WM_GETTEXT，直接给窗口记着的字；
    /// 放不下的截断、后面一个 0，答放了几个字。桌面窗口是空的；窗口不在答 0、错误码 1400
    pub(super) fn internal_window_text(&self, a: &Arguments) -> Status {
        let (hwnd, at, count) = (a.get(0), a.get(1), a.get(2) as u32 as i32);
        let text = if hwnd as u32 == DESKTOP {
            Vec::new()
        } else if hwnd as u32 == SHELL && self.windows.card(hwnd).is_some() {
            units(crate::progman::TITLE)
        } else {
            match self.windows.with(hwnd, |w| w.text.clone()) {
                Some(text) => text,
                // 没了的窗口：放得下的给一个空串（deadwin.c 的 `gone/text_internal`、`text_internal_0`）
                None => {
                    if count > 0 {
                        self.memory.write(at, &[0; 2]);
                    }
                    self.set_last_error(1400);
                    return Status(0);
                }
            }
        };
        if count <= 0 {
            return Status(0);
        }
        let mut text: Vec<u16> = text.into_iter().take_while(|&c| c != 0).take(count as usize - 1).collect();
        let length = text.len();
        text.push(0);
        let bytes: Vec<u8> = text.iter().flat_map(|c| c.to_le_bytes()).collect();
        if !self.memory.write(at, &bytes) {
            return Status(0);
        }
        Status(length as u32)
    }

    pub(super) fn is_child(&self, parent: u64, child: u64) -> bool {
        self.windows.is_child(parent, child)
    }

    /// 给的窗口 `given` 能不能当主人：子窗口不能，换成它顶上第一个不是子窗口的（文档「Window Features」的 Owned Windows：
    /// 给的是子窗口就用它的顶层父窗口）；一路子窗口到桌面的是桌面（deskparent.c 的 family_owned_by_kid、family_owned_by_grandchild）
    pub(super) fn fit_to_own(&self, given: u32) -> u32 {
        use base_nt::window::{WS_CHILD, WS_POPUP};
        let mut at = given;
        while let Some((style, up)) = self.windows.see(u64::from(at), |w| (w.style, w.parent)) {
            match (style & (WS_CHILD | WS_POPUP), up) {
                (WS_CHILD, 0) => return DESKTOP,
                (WS_CHILD, up) => at = up,
                _ => break,
            }
        }
        at
    }

    /// 线程没了，[`Calls::thread_detach`] 还没做过的（TerminateThread 结束的，DllMain 收不到）现在做
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn thread_leaves(&self) {
        super::panels::thread_leaves();
        if !DETACHED.get() {
            self.thread_detach();
        }
    }

    /// 线程要走了（借来的 user32 的 DllMain 收到 DLL_THREAD_DETACH 时调 NtUserCallNoParam 的 ThreadDetach）：
    /// 它建的窗口都没了（文档「DestroyWindow」：线程结束时系统销毁它建的窗口），不再发消息；前台是它的，换一个（[`Calls::front_left`]）
    pub(super) fn thread_detach(&self) {
        DETACHED.set(true);
        let me = Self::thread_id();
        self.pointer.forget_thread(me);
        self.place.forget(me);
        self.release_hotkeys(|keys| keys.forget_thread(me));
        self.contexts.lock().unwrap_or_else(std::sync::PoisonError::into_inner).forget_thread(me);
        // 一个个收的时候前台还会换过来（主人先没了、别的线程正好交过来），清掉的是哪个以收的那一刻为准
        let mut front = None;
        let mut forget = |hwnd: u32| {
            let leaving = self.windows.leaving(hwnd);
            if self.forget_window(hwnd) {
                front = leaving;
            }
        };
        // 建在别的线程窗口里的子窗口也收：留着的话，再给它发消息的人等一条已经没了的线程
        for top in self.windows.of_thread(me) {
            // 盖着的那块父窗口、兄弟窗口要重画、要擦，都留到它们自己的 WM_PAINT（真 Windows 的 `Window/thr_child_left`、`thr_uncover_left`）
            if self.visible(u64::from(top)) {
                let look = self
                    .windows
                    .with(u64::from(top), |w| (w.extent(), w.style & base_nt::window::WS_CLIPSIBLINGS != 0));
                if let Some((was, clips)) = look {
                    let (now, kept) = Default::default();
                    let _ = self.uncover(top, base_nt::paint::Change { was, now, kept, clips }, None, top);
                }
            }
            for child in self.windows.descendants(top, None).into_iter().rev() {
                forget(child);
            }
            forget(top);
        }
        // 主线程是还在的里头一条开的
        let main = base_nt::thread::Thread::next_after(None).map(|thread| thread.id()).filter(|&id| id != me);
        // 说过「结束」的先交给主线程再忘掉：反过来，叫停的正好在中间看，两边都看不到它
        self.windows.thread_gone(me, main, self.end_told(me));
        self.end_forgets(me);
        self.forget_hooks_of(me);
        self.forget_event_hooks(me);
        self.windows.each(|w| w.joined = if w.joined == me { 0 } else { w.joined });
        let previous = self.input.previous(me);
        self.forget_input_thread(me);
        self.clipboard_thread_gone(me);
        if let Some(gone) = front {
            self.front_left(&gone, previous);
        }
        // 别的线程发来、没做的和做到一半的没人答了，叫醒等着的
        let queue = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&me);
        if let Some(mut queue) = queue {
            let _queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queue.close();
        }
        self.notify_all_queues();
    }

    /// 前台窗口 `gone` 跟着线程没了，或者它的线程还不知道它到了前台就把它销毁了，那条线程的上一个活动窗口是 `previous`：前台交给下一个，
    /// 挑谁和销毁活动窗口时一样（[`Calls::next_front`]），真 Windows 的 `Window/thr_front_left*`、`thr_front_late*`：一般的照样激活，
    /// WM_ACTIVATEAPP 的 lParam 是 0（那条线程已经没了）；在后台就激活着的补一条 WM_NCACTIVATE(1)、提到最上面（`thr_front_left_up_top`、
    /// `thr_front_next_behind_kill`）；交回主人的，一条消息也没有，活动窗口、焦点已经是它了（主人和弹窗在两条线程上，
    /// 它们的输入是连着的）
    pub(super) fn front_left(&self, gone: &base_nt::window::Left, previous: u32) {
        let (next, thread) = loop {
            let Some(next) = self.next_front(gone, previous) else {
                if self.input.foreground() == 0 {
                    self.settle_front(false);
                }
                return;
            };
            let Some(thread) = self.window_thread()(next) else { continue };
            // 收窗口的这一会儿，别的线程已经拿走了
            if !self.input.take_foreground(next) {
                return;
            }
            if self.windows.see(next.into(), |_| ()).is_some() {
                break (next, thread);
            }
            // 挑好它以后，它的线程把它销毁了。前台是这边清掉的就再挑；是那边清掉的，那边接着交
            if !self.input.forget(next) {
                return;
            }
        };
        self.input.desk().front_changed(Self::now());
        self.show_active();
        self.cursor_changed();
        let abroad = self.home_of(next).is_some();
        if abroad {
            self.settle_front(false);
        }
        if next != gone.owner || abroad {
            let from = if self.input.of(thread).active == next { Self::thread_id() } else { 0 };
            return self.push_front_event(next, thread, base_nt::queue::Event::Activate { hwnd: next, from });
        }
        if let Some(queue) = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(&thread) {
            queue.stay_active();
        }
        if self.input.of(thread).active != next {
            self.input.set_active(thread, next);
            self.input.set_focus(thread, next);
            self.show_active();
        }
        let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&next).cloned();
        if let Some(mac) = mac {
            mac.bring_forward();
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// NtUserGetAncestor(窗口, 哪种)（文档「GetAncestor」）：GA_PARENT 是父窗口，顶层窗口的是桌面窗口；GA_ROOT 一层层往上到桌面下面那一个；
    /// GA_ROOTOWNER 先到 GA_ROOT，再照 GetParent 一层层找主人。桌面窗口答 0；窗口不在答 0、错误码 1400；种类不认识的答 0
    pub(super) fn get_ancestor(&self, a: &Arguments) -> Status {
        const GA_PARENT: u32 = 1;
        const GA_ROOT: u32 = 2;
        const GA_ROOTOWNER: u32 = 3;
        let hwnd = a.get(0);
        if hwnd as u32 == DESKTOP {
            return Status(0);
        }
        let Some(me) = self.windows.see(hwnd, |w| w.hwnd) else {
            self.set_last_error(1400);
            return Status(0);
        };
        let root = |mut at: u32| {
            // 跨进程换父时，先后看到的牌可能接成环。
            for _ in 0..0x8000 {
                let Some(up) = self.windows.see(u64::from(at), |w| w.parent).filter(|&p| p != 0) else { return at };
                at = up;
            }
            0
        };
        Status(match a.get(1) as u32 {
            GA_PARENT => match self.windows.see(hwnd, |w| (w.parent, w.message)) {
                Some((0, false)) => DESKTOP,
                Some((parent, _)) => parent,
                None => 0,
            },
            GA_ROOT => root(me),
            GA_ROOTOWNER => {
                use base_nt::window::{WS_CHILD, WS_POPUP};
                let mut at = root(me);
                // GetParent 的规矩（`Window/parent_*`）：WS_POPUP 的是主人；桌面的孩子是桌面（deskparent.c 的 child、
                // family_desk_grandchild）；别的顶层窗口到这里为止
                for _ in 0..0x8000 {
                    let Some(owner) = self
                        .windows
                        .see(u64::from(at), |w| match w.style & (WS_CHILD | WS_POPUP) {
                            0 => 0,
                            WS_CHILD if w.message => 0,
                            WS_CHILD => DESKTOP,
                            _ => w.owner,
                        })
                        .filter(|&o| o != 0 && o != at)
                    else {
                        break;
                    };
                    at = root(owner);
                }
                at
            }
            _ => 0,
        })
    }

    /// NtUserGetGUIThreadInfo(线程号, GUITHREADINFO *)（文档「GetGUIThreadInfo」）：线程号是 0 的是前台窗口的线程。
    /// 别的进程的线程也问得到；没有这条线程、它还没有消息队列（没建过窗口、没取过消息）的答 FALSE、错误码 87
    /// （tools/nt-answers/firefox/xctl.c 的 `gui_*`），自己的总问得到。
    /// 有活动窗口、焦点、鼠标捕获和插入符（在哪个窗口、那块矩形，显示着的标志带 GUI_CARETBLINKING，真 Windows 2025 的
    /// `Window/mo_caret`）。菜单主人和拖动窗口按微软 GUITHREADINFO。cbSize 不对答 FALSE、错误码 87
    pub(super) fn gui_thread_info(&self, a: &Arguments) -> Status {
        const SIZE: usize = 72;
        let at = a.get(1);
        let mut size = [0u8; 4];
        if !self.memory.read(at, &mut size) || u32::from_le_bytes(size) as usize != SIZE {
            self.set_last_error(87);
            return Status(0);
        }
        let thread = match a.get(0) as u32 {
            0 => match self.front_window() {
                // 前台在别的进程里的，问它（two/fore.c 的 `first`）
                Some((_, thread, Some(process))) => {
                    return self.gui_thread_of(process, thread, at).unwrap_or_else(|| {
                        let mut none = [0u8; SIZE];
                        none[..4].copy_from_slice(&(SIZE as u32).to_le_bytes());
                        Status(self.memory.write(at, &none).into())
                    });
                }
                front => front.map_or(0, |(_, thread, _)| thread),
            },
            id => u64::from(id),
        };
        // 外壳的线程：什么也没有（progman.c 的 `gui`）
        let of_shell = thread == u64::from(crate::progman::THREAD);
        let has_queue =
            || of_shell || self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(&thread);
        if a.get(0) as u32 != 0 && thread != Self::thread_id() && !has_queue() {
            return self.gui_thread_abroad(a).unwrap_or_else(|| {
                self.set_last_error(87);
                Status(0)
            });
        }
        let focus = self.input.of(thread);
        let mut info = [0u8; SIZE];
        info[..4].copy_from_slice(&(SIZE as u32).to_le_bytes());
        info[8..16].copy_from_slice(&u64::from(focus.active).to_le_bytes());
        info[16..24].copy_from_slice(&u64::from(focus.focus).to_le_bytes());
        info[24..32].copy_from_slice(&u64::from(focus.capture).to_le_bytes());
        let (caret, moving) = {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&thread).map_or((None, 0), |q| (q.caret.info(), q.move_size))
        };
        // GUITHREADINFO：各标志是独立的位。跟踪中主人也可能随父窗口一起销毁，
        // 放开队列锁、菜单锁后再核对完整句柄和线程。
        const GUI_INMOVESIZE: u32 = 2;
        let live = |hwnd: u32| self.windows.handle_thread(hwnd.into()) == Some((hwnd, thread));
        let mut flags = 0;
        if let Some((owner, mode)) = self.menu_mode(thread).filter(|&(hwnd, _)| live(hwnd)) {
            flags |= mode;
            info[32..40].copy_from_slice(&u64::from(owner).to_le_bytes());
        }
        if moving != 0 && live(moving) {
            flags |= GUI_INMOVESIZE;
            info[40..48].copy_from_slice(&u64::from(moving).to_le_bytes());
        }
        if let Some((window, shown, rect)) = caret {
            flags |= u32::from(shown);
            info[48..56].copy_from_slice(&u64::from(window).to_le_bytes());
            info[56..72].copy_from_slice(&rect_bytes(rect));
        }
        info[4..8].copy_from_slice(&flags.to_le_bytes());
        Status(u32::from(self.memory.write(at, &info)))
    }
}

/// 属性的名字：比 0x10000 小的是原子本身，别的指着一串字（借来的 user32 直接把字串交过来，用全局原子表）
enum PropName {
    Atom(u16),
    Text(Vec<u16>),
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn prop_name(&self, at: u64) -> Option<PropName> {
        if at < 0x10000 {
            return Some(PropName::Atom(at as u16));
        }
        self.wide_z(at, base_nt::atom::MAX_CHARS).map(PropName::Text)
    }

    /// NtUserSetProp(窗口, 名字, 值)（文档「SetPropW」）：有了的换值，没有的加；用名字加的在全局原子表里加一次。
    /// 窗口不在答 FALSE、错误码 1400
    pub(super) fn set_prop(&self, a: &Arguments) -> Status {
        let (hwnd, value) = (a.get(0), a.get(2));
        if self.windows.full(hwnd).is_none() {
            self.set_last_error(1400);
            return Status(0);
        }
        let Some(name) = self.prop_name(a.get(1)) else { return Status(0) };
        let (atom, named) = match name {
            PropName::Atom(atom) => (atom, false),
            PropName::Text(text) => match self.atoms.find(&text) {
                Ok(atom) if self.windows.with(hwnd, |w| w.props.iter().any(|p| p.0 == atom)) == Some(true) => {
                    (atom, true)
                }
                _ => match self.atoms.add(&text) {
                    Ok(atom) => (atom, true),
                    Err(_) => return Status(0),
                },
            },
        };
        let done = self.windows.with(hwnd, |w| match w.props.iter_mut().find(|p| p.0 == atom) {
            Some(prop) => prop.1 = value,
            None => w.props.push((atom, value, named)),
        });
        Status(u32::from(done.is_some()))
    }

    /// NtUserGetProp(窗口, 名字)：没有答 0
    pub(super) fn get_prop(&self, a: &Arguments) -> Status {
        let Some(atom) = self.prop_atom(a.get(1)) else { return Status(0) };
        let value = self.windows.with(a.get(0), |w| w.props.iter().find(|p| p.0 == atom).map_or(0, |p| p.1));
        wide(value.unwrap_or(0))
    }

    /// NtUserRemoveProp(窗口, 名字)：拿掉，答原来的值；没有答 0
    pub(super) fn remove_prop(&self, a: &Arguments) -> Status {
        let Some(atom) = self.prop_atom(a.get(1)) else { return Status(0) };
        let removed = self.windows.with(a.get(0), |w| {
            let at = w.props.iter().position(|p| p.0 == atom)?;
            Some(w.props.swap_remove(at)) // 空出来的格子由最后一个补上，和真机列出来的次序一样
        });
        match removed.flatten() {
            Some((atom, value, named)) => {
                if named {
                    let _ = self.atoms.delete(atom);
                }
                wide(value)
            }
            None => Status(0),
        }
    }

    fn prop_atom(&self, at: u64) -> Option<u16> {
        match self.prop_name(at)? {
            PropName::Atom(atom) => Some(atom),
            PropName::Text(text) => self.atoms.find(&text).ok(),
        }
    }

    /// 窗口没了：用名字加的属性把全局原子减一次
    pub(super) fn drop_props(&self, hwnd: u32) {
        let props = self.windows.with(u64::from(hwnd), |w| std::mem::take(&mut w.props)).unwrap_or_default();
        for (atom, _, named) in props {
            if named {
                let _ = self.atoms.delete(atom);
            }
        }
    }

    /// NtUserAlterWindowStyle(窗口, 哪几位, 新的)：自带控件改自己的样式位，不发 WM_STYLECHANGING（接口照 Wine 的 win32u，
    /// 只许改控件自己的低 10 位、WS_TABSTOP 和两个滚动条）；答原来的样式是不是非 0
    pub(super) fn alter_window_style(&self, a: &Arguments) -> Status {
        const ALLOWED: u32 = 0x0001_0000 | 0x0020_0000 | 0x0010_0000 | 0x23f;
        let (mask, style) = (a.get(1) as u32 & ALLOWED, a.get(2) as u32);
        let old = self.windows.with(a.get(0), |w| {
            let old = w.style;
            w.style = (old & !mask) | (style & mask);
            old
        });
        Status(u32::from(old.is_some_and(|old| old != 0)))
    }

    /// NtUserSetWindowContextHelpId(窗口, 号)（文档「SetWindowContextHelpId」）
    pub(super) fn set_help_id(&self, a: &Arguments) -> Status {
        let id = a.get(1) as u32;
        Status(u32::from(self.windows.with(a.get(0), |w| w.help_id = id).is_some()))
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// 不分大小写比的样子（文档「FindWindowW」没说，真 Windows 的 `find_top` 的 case）
pub(super) fn fold(text: &[u16]) -> Vec<u16> {
    char::decode_utf16(text.iter().copied())
        .flat_map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER).to_lowercase())
        .flat_map(|c| {
            let mut units = [0u16; 2];
            c.encode_utf16(&mut units).to_vec()
        })
        .collect()
}
