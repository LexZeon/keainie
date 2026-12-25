// SPDX-License-Identifier: LGPL-2.1-or-later
//! 摆窗口（里程碑 M2）：`NtUserMoveWindow`（MoveWindow）、`NtUserBeginDeferWindowPos`、`NtUserDeferWindowPosAndBand`、
//! `NtUserEndDeferWindowPosEx`（BeginDeferWindowPos、DeferWindowPos、EndDeferWindowPos）、`NtUserSetParent`（SetParent）。
//! 7-Zip 的 7zFM 在 WM_SIZE 里用它们摆地址栏、列表、工具栏。答什么、发哪些消息照真 Windows 的 `Window/layout_*`
//! （`tools/nt-answers/w_layout.h`）；参数的摆法照 Wine 的 ntuser.h（线索）。真摆都走 [`Calls::place`]。

use super::*;

/// 文档「System Error Codes」
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_INVALID_DWP_HANDLE: u32 = 1405;
const ERROR_INVALID_PARAMETER: u32 = 87;
pub(super) const ERROR_INVALID_FLAGS: u32 = 1004;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口在：答完整的句柄。不在的设 1400 答 Err(Status(0))。别的线程的窗口一样摆，消息由 [`Calls::ask`] 送过去
    pub(super) fn real_window(&self, handle: u64) -> Result<u32, Status> {
        self.windows.full(handle).ok_or_else(|| {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            Status(0)
        })
    }

    /// 是这条线程的窗口
    pub(super) fn owns(&self, hwnd: u32) -> bool {
        self.windows.with(u64::from(hwnd), |w| w.thread) == Some(Self::thread_id())
    }

    /// `NtUserMoveWindow(窗口, x, y, 宽, 高, 重画)`（文档「MoveWindow」）：照 SetWindowPos 不改 Z 序、不激活那样摆，
    /// 不重画的带 SWP_NOREDRAW。答 TRUE
    pub(super) fn move_window(&self, a: &Arguments) -> Status {
        use base_nt::window::*;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let full = match self.real_window(a.get(0)) {
            Ok(full) => full,
            Err(status) => return status,
        };
        let int = |i: usize| a.get(i) as u32 as i32;
        let redraw = if a.get(5) as u32 == 0 { SWP_NOREDRAW } else { 0 };
        self.place(full, 0, int(1), int(2), int(3), int(4), SWP_NOZORDER | SWP_NOACTIVATE | redraw);
        Status(1)
    }

    /// `NtUserBeginDeferWindowPos(预计几个)`：负数设 87 答 0，别的开一份答句柄（[`base_nt::window::Deferred`]）
    pub(super) fn begin_defer_window_pos(&self, a: &Arguments) -> Status {
        let count = a.get(0) as u32 as i32;
        if count < 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        Status(self.deferred.lock().unwrap_or_else(std::sync::PoisonError::into_inner).begin(count as usize))
    }

    /// `NtUserDeferWindowPosAndBand(句柄, 窗口, 放在谁后面, x, y, 宽, 高, 标志, 0, 0)`：攒一条，答同一个句柄。
    /// 句柄不对设 1405 答 0；窗口不在设 1400 答 0，攒下的那一份留着，照样能 End（真 Windows 的 `Window/layout_defer_bad_window`）。
    /// 标志 SetWindowPos 不收的 1004，只有 SetWindowPos 收的 87（`Window/out_bits`）
    pub(super) fn defer_window_pos(&self, a: &Arguments) -> Status {
        let handle = a.get(0) as u32;
        let full = match self.real_window(a.get(1)) {
            Ok(full) => full,
            Err(status) => return status,
        };
        let int = |i: usize| a.get(i) as u32 as i32;
        let pos = base_nt::window::WindowPos {
            hwnd: u64::from(full),
            after: a.get(2),
            x: int(3),
            y: int(4),
            cx: int(5),
            cy: int(6),
            flags: a.get(7) as u32,
        };
        let bad = if pos.flags & !base_nt::window::SWP_ACCEPTED != 0 {
            ERROR_INVALID_FLAGS
        } else if pos.flags & base_nt::window::SWP_NOT_DEFERRED != 0 {
            ERROR_INVALID_PARAMETER
        } else {
            0
        };
        if bad != 0 {
            self.set_last_error(bad);
            return Status(0);
        }
        if !self.deferred.lock().unwrap_or_else(std::sync::PoisonError::into_inner).add(handle, pos) {
            self.set_last_error(ERROR_INVALID_DWP_HANDLE);
            return Status(0);
        }
        Status(handle)
    }

    /// `NtUserEndDeferWindowPosEx(句柄, 异步)`：一批一起摆（[`Calls::place_all`]，中间没了的窗口不算），答 TRUE；
    /// 句柄不对设 1405 答 FALSE。父窗口不都一样的整批不摆，照样答 TRUE（文档：一批里的窗口要有同一个父窗口；
    /// 真 Windows 的 `Window/layout_defer_more` 一个也没动）
    pub(super) fn end_defer_window_pos(&self, a: &Arguments) -> Status {
        let Some(list) = self.deferred.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take(a.get(0) as u32)
        else {
            self.set_last_error(ERROR_INVALID_DWP_HANDLE);
            return Status(0);
        };
        let list: Vec<_> = list.into_iter().filter(|pos| self.windows.full(pos.hwnd).is_some()).collect();
        let mut parents = list.iter().filter_map(|pos| self.windows.with(pos.hwnd, |w| w.parent));
        let first = parents.next();
        if parents.all(|parent| Some(parent) == first) {
            self.place_all(&list);
        }
        Status(1)
    }

    /// `NtUserSetParent(窗口, 新的父窗口)`（文档「SetParent」），新的父窗口是 0 的换到桌面：答旧的父窗口（原来在桌面上的答桌面）。
    /// 窗口、新父窗口不在设 1400 答 0；换给自己、自己的子孙设 87 答 0。
    /// 看得见的先藏起来，换了父窗口，照原来相对父窗口的位置摆到新父窗口里、兄弟里最上面，再显示（Wine 的 win32u 当线索）
    pub(super) fn set_parent(&self, a: &Arguments) -> Status {
        use base_nt::window::*;
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let full = match self.real_window(a.get(0)) {
            Ok(full) => full,
            Err(status) => return status,
        };
        let parent = match a.get(1) as u32 {
            0 | DESKTOP => 0,
            _ => match self.windows.full(a.get(1)) {
                Some(parent) => parent,
                None => {
                    self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                    return Status(0);
                }
            },
        };
        if parent == full || (parent != 0 && self.windows.descendants(full, None).contains(&parent)) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        // 别的线程的窗口藏着的，父窗口当场就换好，不等那条线程（真 Windows 2025 的 `Window/out_parent_gone_hidden`：它忙着的时候新父窗口
        // 没了，这个窗口跟着没）；剩下的摆一下、发消息还是请它做
        let far = self.windows.with(u64::from(full), |w| w.thread != Self::thread_id() && w.style & WS_VISIBLE == 0);
        let changed = if far == Some(true) { self.windows.set_parent(u64::from(full), parent) } else { None };
        let old = if let Some(old) = changed {
            self.join_input(full);
            self.by_owner(full, base_nt::letter::Act::Parented(old));
            if old == 0 {
                DESKTOP
            } else {
                old
            }
        } else {
            let done = self.by_owner(full, base_nt::letter::Act::Parent(parent));
            done.or_else(|| self.change_parent(full, parent, Asker::Me)).unwrap_or(0)
        };
        match old {
            // 没换上：轮到它换的时候新父窗口已经没了、成了它自己的子孙，窗口照旧；或者没换上窗口就没了（真 Windows 2025 的
            // `Window/thr_ends_parent_hid`）
            0 => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                Status(0)
            }
            // 换上了，旧的父窗口这时也没了（`thr_ends_unparent`）：答 0，错误码不动
            old if old != DESKTOP && self.windows.full(old.into()).is_none() => Status(0),
            old => Status(old),
        }
    }

    /// [`Calls::set_parent`] 做的事，在窗口自己的线程上；答旧的父窗口，换不成答 0
    pub(super) fn change_parent(&self, full: u32, parent: u32, asker: Asker) -> Option<u32> {
        use base_nt::window::*;
        let hwnd = u64::from(full);
        let (style, old_parent) = self.windows.with(hwnd, |w| (w.style, w.parent))?;
        let visible = style & WS_VISIBLE != 0;
        if visible {
            send::before_more(true, || self.show_here(full, style, SW_HIDE, asker));
        }
        let changed = self.windows.set_parent(hwnd, parent).is_some();
        if !changed {
            if visible {
                self.show_here(full, self.windows.with(hwnd, |w| w.style)?, SW_SHOW, asker);
            }
            return Some(0);
        }
        let old = if old_parent == 0 { DESKTOP } else { old_parent };
        send::promise(Some(old.into()));
        self.join_input(full);
        send::before_more(visible, || self.move_in(full, old_parent, asker));
        if visible {
            if let Some(style) = self.windows.with(hwnd, |w| w.style) {
                self.show_here(full, style, SW_SHOW, asker);
            }
        }
        Some(old)
    }

    /// 父窗口已经从 `old_parent` 换好了：照原来相对父窗口的位置摆进新父窗口，Mac 那一半跟着
    pub(super) fn move_in(&self, full: u32, old_parent: u32, asker: Asker) {
        use base_nt::window::*;
        let hwnd = u64::from(full);
        let Some((window, parent)) = self.windows.with(hwnd, |w| (w.window, w.parent)) else { return };
        self.announce_window(base_nt::win_event::EVENT_OBJECT_PARENTCHANGE, full);
        let origin = |p: u32| match p {
            0 => Some((0, 0)),
            p => self.windows.with(u64::from(p), |w| (w.client.left, w.client.top)),
        };
        let (x, y) =
            origin(old_parent).map_or((window.left, window.top), |(ox, oy)| (window.left - ox, window.top - oy));
        let after = self.top_for(full);
        if after != HWND_TOP {
            self.windows.put(Move { hwnd: full, after, topmost: None, stay: false });
        }
        // 顶层的换成子窗口：Mac 那一半拿掉；换到桌面上的看得见时 [`Calls::place`] 再建
        if parent != 0 {
            let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&full);
            drop(mac);
        }
        // 照原来相对父窗口的位置摆进新父窗口（x、y 从新父窗口的客户区算）；边框跟着显示器的 DPI 画的程序重算边框，别的不算
        // （[`base_nt::monitor::scales_frames`]，谁来换的都一样：真 Windows 的 `Window/layout_parent`、`xact_set_parent`、`out_reparent_plain`）
        let framed = base_nt::monitor::scales_frames(self.dpi_context.load(Ordering::Relaxed));
        let flags = SWP_NOSIZE | SWP_NOZORDER | if framed { SWP_FRAMECHANGED } else { 0 };
        self.place_as(&[WindowPos { hwnd, after: 0, x, y, cx: 0, cy: 0, flags }], None, Activation::Usual, asker);
    }
}
