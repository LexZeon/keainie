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
const ERROR_INVALID_FLAGS: u32 = 1004;
pub(super) const ERROR_NO_MORE_USER_HANDLES: u32 = 1158;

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
        let int = |i: usize| a.get(i) as i32;
        let redraw = if a.get(5) as u32 == 0 { SWP_NOREDRAW } else { 0 };
        self.place_all(&[self.placement(WindowPos {
            hwnd: full.into(),
            after: 0,
            x: int(1),
            y: int(2),
            cx: int(3),
            cy: int(4),
            flags: SWP_NOZORDER | SWP_NOACTIVATE | redraw,
        })]);
        Status(1)
    }

    /// 微软「SetWindowPos」「DeferWindowPos」和真机 Window/out_bits。批量摆窗在最前面多一个
    /// HDWP。先由各自的入口查窗口，再按相同的次序读位置，区分两种不收的标志。
    pub(super) fn position_args<const DEFER: bool>(
        &self,
        full: u32,
        a: &Arguments,
    ) -> Result<base_nt::window::WindowPos, Status> {
        use base_nt::window::*;
        let start = usize::from(DEFER);
        let flags = a.u32(start + 6);
        if flags & !SWP_ACCEPTED != 0 {
            self.set_last_error(ERROR_INVALID_FLAGS);
            return Err(Status(0));
        }
        if DEFER && flags & SWP_NOT_DEFERRED != 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Err(Status(0));
        }
        let asked = WindowPos {
            hwnd: full.into(),
            after: a.get(start + 1),
            x: a.u32(start + 2) as i32,
            y: a.u32(start + 3) as i32,
            cx: a.u32(start + 4) as i32,
            cy: a.u32(start + 5) as i32,
            flags,
        };
        Ok(if self.windows.full(full.into()).is_some() { self.placement(asked) } else { asked })
    }

    fn deferred(&self) -> std::sync::MutexGuard<'_, base_nt::window::Deferred> {
        self.deferred.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `NtUserBeginDeferWindowPos(预计几个)`：负数设 87 答 0，成功答句柄（[`base_nt::window::Deferred`]）
    pub(super) fn begin_defer_window_pos(&self, a: &Arguments) -> Status {
        let count = a.u32(0) as i32;
        if count < 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let handle = self.deferred().begin(count as usize);
        if handle == 0 {
            // 微软「System Error Codes」1158：本进程的窗口管理器句柄用完。这里只报底座
            // 自己的表满，不把这个数目当成 Windows 的限额。
            self.set_last_error(ERROR_NO_MORE_USER_HANDLES);
        }
        Status(handle)
    }

    /// `NtUserDeferWindowPosAndBand(句柄, 窗口, 放在谁后面, x, y, 宽, 高, 标志, 0, 0)`：攒一条，答同一个句柄。
    /// 句柄不对设 1405 答 0；窗口不在设 1400 答 0，攒下的那一份留着，照样能 End（真 Windows 的 `Window/layout_defer_bad_window`）。
    /// 标志 SetWindowPos 不收的 1004，只有 SetWindowPos 收的 87（`Window/out_bits`）
    pub(super) fn defer_window_pos(&self, a: &Arguments) -> Status {
        let handle = a.get(0) as u32;
        // 别的进程的也攒（twenty/embedded.c 的 deferred）：数原样留着，摆的时候由那边照程序的单位换
        let away = self.windows.full(a.get(1)).is_none() && self.home_of(a.get(1) as u32).is_some();
        let full = if away {
            a.get(1) as u32
        } else {
            match self.real_window(a.get(1)) {
                Ok(full) => full,
                Err(status) => return status,
            }
        };
        let pos = match self.position_args::<true>(full, a) {
            Ok(pos) => pos,
            Err(status) => return status,
        };
        if !self.deferred().add(handle, pos) {
            self.set_last_error(ERROR_INVALID_DWP_HANDLE);
            return Status(0);
        }
        Status(handle)
    }

    /// `NtUserEndDeferWindowPosEx(句柄, 异步)`：一批一起摆（[`Calls::place_all`]，中间没了的窗口不算），答 TRUE；
    /// 句柄不对设 1405 答 FALSE。父窗口不都一样的整批不摆，照样答 TRUE（文档：一批里的窗口要有同一个父窗口；
    /// 真 Windows 的 `Window/layout_defer_more` 一个也没动）
    pub(super) fn end_defer_window_pos(&self, a: &Arguments) -> Status {
        // Window/layout_defer_two：摆窗会问窗口过程。先拿走这一份、放开锁，回调里才能再开一批。
        let batch = self.deferred().take(a.u32(0));
        let Some(list) = batch else {
            self.set_last_error(ERROR_INVALID_DWP_HANDLE);
            return Status(0);
        };
        let list: Vec<_> = list.into_iter().filter(|pos| self.windows.see(pos.hwnd, |_| ()).is_some()).collect();
        let mut parents = list.iter().filter_map(|pos| self.windows.see(pos.hwnd, |w| w.parent));
        let first = parents.next();
        if parents.all(|parent| Some(parent) == first) {
            let (here, away): (Vec<_>, Vec<_>) =
                list.into_iter().partition(|pos| self.windows.full(pos.hwnd).is_some());
            self.place_all(&here);
            for p in away {
                self.place_abroad(&p);
            }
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
            _ => match self.windows.see(a.get(1), |w| w.hwnd) {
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
        // 「SetParent」Windows 10 1703 起：同进程不能换到不同感知的父窗口。
        // 「DPI_HOSTING_BEHAVIOR_MIXED」允许混合。进程默认的标志不属于感知本身。
        if parent != 0 {
            let mask = !base_nt::monitor::DPI_CONTEXT_PROCESS;
            let child = self.windows.with(full.into(), |w| w.dpi_context & mask);
            let host = self.windows.with(parent.into(), |w| (w.dpi_context & mask, w.mixed_host));
            if matches!((child,host),(Some(a),Some((b,false))) if a!=b) {
                const ERROR_INVALID_STATE: u32 = 5023;
                self.set_last_error(ERROR_INVALID_STATE);
                return Status(0);
            }
        }
        // 别的线程的窗口藏着的，父窗口当场就换好，不等那条线程（真 Windows 2025 的 `Window/out_parent_gone_hidden`：它忙着的时候新父窗口
        // 没了，这个窗口跟着没）；剩下的摆一下、发消息还是请它做
        let far = self.windows.with(u64::from(full), |w| w.thread != Self::thread_id() && w.style & WS_VISIBLE == 0);
        let changed = if far == Some(true) { self.windows.set_parent(u64::from(full), parent) } else { None };
        let old = if let Some(old) = changed {
            self.inherit_dpi(full, parent);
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
            old if old != DESKTOP && self.windows.peek(old.into()).is_none() => Status(0),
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
            if old_parent != 0 && parent != 0 && old_parent != parent && self.has_family() {
                self.before_family_change(full, old_parent, parent);
            }
            send::before_more(true, || self.hide(full, style, asker, Some(parent)));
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
        self.inherit_dpi(full, parent);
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
        if old_parent != 0 && !self.windows.has_block(old_parent.into()) {
            self.leave_panel(full);
        }
        self.announce_window(base_nt::win_event::EVENT_OBJECT_PARENTCHANGE, full);
        let scale = self.window_scale(hwnd);
        let origin = |p: u32| match p {
            0 => Some((0, 0)),
            p => self.windows.rects_at(p.into(), scale).map(|(_, r)| (r.left, r.top)),
        };
        let (x, y) = base_nt::metrics::less((window.left, window.top), origin(old_parent).unwrap_or_default());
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
        let framed = self.windows.with(hwnd, |w| base_nt::monitor::scales_frames(w.dpi_context)).unwrap_or(false);
        let flags = SWP_NOSIZE | SWP_NOZORDER | if framed { SWP_FRAMECHANGED } else { 0 };
        self.place_as(&[WindowPos { hwnd, after: 0, x, y, cx: 0, cy: 0, flags }], None, Activation::Usual, asker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use base_nt::window::*;

    // 微软「BeginDeferWindowPos」「System Error Codes」和 Window/layout_defer_negative、end_twice。
    // 用代办调用的错误槽读回错误码，不需要真的另开进程。
    #[test]
    fn full_batch_table_can_still_end_and_reopen() {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let begin = |n| abroad::for_another(1, || c.begin_defer_window_pos(&Arguments::over(&[n])));
        let end = |h| abroad::for_another(1, || c.end_defer_window_pos(&Arguments::over(&[h, 0])));
        let (first, error) = begin(0);
        assert_ne!(first, Status(0));
        assert_eq!(error, None);
        for _ in 1..32768 {
            assert_ne!(begin(0).0, Status(0));
        }
        assert_eq!(begin(u64::MAX), (Status(0), Some(87)));
        assert_eq!(begin(1), (Status(0), Some(1158)));
        assert_eq!(end(first.0.into()), (Status(1), None));
        assert_eq!(end(first.0.into()), (Status(0), Some(1405)));
        assert_eq!(begin(0), (first, None));
    }

    // 真 Windows 2025 的 Window/out_bits、layout_move_negative、layout_defer_two。
    // x64 调用约定允许窄参数的高位有旧值，带 HDWP 的所有下标都要往后挪一格。
    #[test]
    fn direct_and_deferred_position_arguments() {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let junk = 0x1234_5678_0000_0000;
        let base = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        for bit in 10..32 {
            let flags = base | (1 << bit);
            let args = [
                0x7fff_0001,
                0x20,
                0x22,
                junk | 0xffff_fffb,
                junk | 6,
                junk | 25,
                junk | 35,
                junk | u64::from(flags),
                0,
                0,
            ];
            let direct = abroad::for_another(1, || c.position_args::<false>(0x20, &Arguments::over(&args[1..])));
            let batch = abroad::for_another(1, || c.position_args::<true>(0x20, &Arguments::over(&args)));
            let yes = (Ok(WindowPos { hwnd: 0x20, after: 0x22, x: -5, y: 6, cx: 25, cy: 35, flags }), None);
            let no = (Err(Status(0)), Some(1004));
            let want = match bit {
                10 | 13 | 14 | 17 => (yes, (Err(Status(0)), Some(87))),
                16 => (yes, yes),
                _ => (no, no),
            };
            assert_eq!((direct, batch), want, "第 {bit} 位");
        }
    }
}
