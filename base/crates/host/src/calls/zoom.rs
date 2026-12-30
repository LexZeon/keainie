// SPDX-License-Identifier: LGPL-2.1-or-later
//! 最大化、最小化、还原（文档「ShowWindow」「MINMAXINFO」「WINDOWPLACEMENT」「WM_SYSCOMMAND」）：变成什么样、用什么标志、摆在哪在
//! [`base_nt::zoom`]；这里照真 Windows 的次序发消息（`Window/zm_*`、`Window/zn_*`，出题在 tools/nt-answers/w_zoom.h、w_zoom2.h）。

use super::*;
use base_nt::metrics::Rect;
use base_nt::window::*;
use base_nt::zoom::{self, State, Step};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口换样子（ShowWindow 的 SW_SHOWMAXIMIZED、SW_MINIMIZE、SW_RESTORE 这些）。次序：
    /// - 最大化先问 WM_GETMINMAXINFO 拿摆在哪、多大；最小化着的要变，再问 WM_QUERYOPEN，答 0 就不变（`zm_max`、`zm_min_restore`、
    ///   `zm_max_min_restore`）；
    /// - 最小化先叫它的弹窗藏起来（WM_SHOWWINDOW(0, SW_PARENTCLOSING)），焦点在它里面的拿走（`zn_owner_min`、`zn_min` 的 08）；
    /// - 摆（[`Calls::place_as`]，带 SWP_STATECHANGED|SWP_FRAMECHANGED）；SW_MINIMIZE、SW_SHOWMINNOACTIVE 沉到最底下（`zn_minnoactive`）；
    /// - 从最小化回来的叫弹窗出来（SW_PARENTOPENING），焦点还给它，再补一条 WM_ACTIVATE（`zn_owner_restore`、`zn_showmin_restore`）；
    /// - SW_MINIMIZE 换别的窗口当活动窗口（`zn_min`）
    ///
    /// 输入没连着的线程请的：最小化的不拿走焦点，是前台窗口才换一个（真 Windows 2025 的 `Window/seam_third_min`、`seam_third_min_active`）。
    /// 后台的线程的窗口从最小化还原，它没有别的窗口开着的，谁请的都到前台来，也不算用掉那一回（`seam_own_restore`、`seam_restore_*`）
    pub(super) fn change_state(&self, hwnd: u32, step: Step, asker: Asker) {
        let at = u64::from(hwnd);
        let Some(now) = self.windows.with(at, |w| State::of(w.style)) else { return };
        let info = match step.to {
            State::Maximized => match self.ask_min_max(hwnd) {
                Some(info) => Some(info),
                None => return,
            },
            _ => None,
        };
        if now == State::Minimized && self.send(hwnd, zoom::WM_QUERYOPEN, 0, 0).unwrap_or(0) == 0 {
            return;
        }
        if step.to == State::Minimized {
            self.tell_popups(hwnd, false);
            let focus = self.input.of(Self::thread_id()).focus;
            let inside = || focus == hwnd || self.windows.descendants(hwnd, None).contains(&focus);
            if asker.inside() && focus != 0 && inside() {
                self.change_focus(0);
            }
        }
        let me = Self::thread_id();
        let comes = now == State::Minimized && !self.in_front(me) && !self.has_open(me);
        let activation = if comes { Activation::Come } else { Activation::Usual };
        // 摆完还有要发的：叫弹窗出来、补 WM_ACTIVATE、换活动窗口（下面三段）。这三段里哪条最后说不准，都不当最后一条
        let active = self.input.of(me).active == hwnd;
        let parked = |popup: &u32| self.windows.with(u64::from(*popup), |w| w.parked) == Some(true);
        let more = now == State::Minimized && self.windows.owned(hwnd).iter().any(parked)
            || step.reopen && (active || comes || asker.activates())
            || step.next && active && (asker.inside() || self.input.foreground() == hwnd);
        if !send::before_more(more, || self.go_to_state(hwnd, now, step, info, activation, asker)) {
            return;
        }
        // 真 Windows 2025 的 `Events/top_state`
        match (now == State::Minimized, step.to == State::Minimized) {
            (false, true) => self.announce_window(base_nt::win_event::EVENT_SYSTEM_MINIMIZESTART, hwnd),
            (true, false) => self.announce_window(base_nt::win_event::EVENT_SYSTEM_MINIMIZEEND, hwnd),
            _ => {}
        }
        if now == State::Minimized {
            self.tell_popups(hwnd, true);
        }
        // 照 SetFocus 的样子给它：激活时它的窗口过程把焦点给了子窗口的也换回它自己、又激活了别人的再激活它一回，
        // 再补 WM_ACTIVATE（真 Windows 2025 的 `Activating/restore_2`、`restore_4`、`restore_7`）
        let again = active || comes || asker.activates() || self.input.of(me).active == hwnd;
        if step.reopen && again && self.windows.full(at).is_some() {
            self.focus(hwnd);
            let _ = self.send(hwnd, WM_ACTIVATE, WA_ACTIVE.into(), 0);
        }
        if step.next && (asker.inside() || self.input.foreground() == hwnd) {
            send::before_more(true, || self.activate_next(hwnd, Gone::Minimized { by: Self::asked_by(asker) }));
        }
    }

    /// `thread` 有没有开着的顶层窗口（看得见、没最小化）
    fn has_open(&self, thread: u64) -> bool {
        let open = |w: &Window| w.style & (WS_VISIBLE | WS_MINIMIZE) == WS_VISIBLE;
        self.windows
            .top_levels(thread)
            .into_iter()
            .any(|hwnd| self.windows.with(hwnd.into(), |w| open(w)) == Some(true))
    }

    /// 算出新的矩形、记下还原要的，摆过去。`info` 是最大化问回来的 MINMAXINFO。答窗口还在不在
    fn go_to_state(
        &self,
        hwnd: u32,
        now: State,
        step: Step,
        info: Option<[i32; 10]>,
        activation: Activation,
        asker: Asker,
    ) -> bool {
        let at = u64::from(hwnd);
        // 从平常的样子变走，记下现在的矩形
        let kept = self.windows.with(at, |w| {
            if now == State::Normal {
                w.normal = w.window;
            }
            // 微软 MonitorFromWindow、MINMAXINFO 和 Window/zm_max_min_restore：
            // 回到最大化时按最小化前的窗口选屏。回到普通大小仍摆回 normal。
            let near = if now == State::Minimized && step.to == State::Maximized { w.monitor_rect() } else { w.normal };
            (w.normal, near, w.parent, w.style, w.ex_style)
        });
        let Some((normal, near, parent, style, ex_style)) = kept else { return false };
        let scale = self.window_scale(hwnd.into());
        let _units = base_nt::metrics::layout_at(scale);
        let room = self.room(parent, near, scale);
        let origin = if parent == 0 { (0, 0) } else { (room.area.left, room.area.top) };
        let rect = match (step.to, info) {
            (State::Maximized, Some(info)) => {
                let (primary, area) = if parent == 0 {
                    let screen = self.screen_at(scale).primary;
                    ((screen.width(), screen.height()), room.area)
                } else {
                    ((room.area.width(), room.area.height()), room.area)
                };
                let rect = zoom::maximized(&info, primary, area);
                let (x, y) = border(style, ex_style);
                // 摆在平常地方的不记（`zm_max` 的 max=-1,-1），程序自己给的、子窗口的记下（`zm_limit_max`、`zm_child_max`）
                if parent != 0 || (rect.left, rect.top) != (area.left - x, area.top - y) {
                    let spot = (rect.left - origin.0, rect.top - origin.1);
                    self.windows.with(at, |w| w.max_position = spot);
                }
                rect
            }
            (State::Maximized, None) => return true,
            (State::Minimized, _) => {
                let taken: Vec<Rect> = self
                    .windows
                    .siblings(at)
                    .into_iter()
                    .filter(|&w| w != hwnd)
                    .filter_map(|w| {
                        self.windows.with(u64::from(w), |w| {
                            (w.style & WS_MINIMIZE != 0).then(|| w.window.in_scale(w.scale(), scale))
                        })
                    })
                    .flatten()
                    .collect();
                let rect = zoom::minimized(self.on_taskbar(hwnd), room.work, &taken);
                self.windows.with(at, |w| w.min_position = (rect.left - origin.0, rect.top - origin.1));
                rect
            }
            (State::Normal, _) => normal,
        };
        self.windows.with(at, |w| {
            // 还原时回不回到最大化（WPF_RESTORETOMAXIMIZED）
            match step.to {
                // state_max_1 和 zm_max_normal：最大化本身由样式报 flags=2，只有从最大化
                // 最小化过才另记一份。直接还原后不能平白多出 WPF_RESTORETOMAXIMIZED。
                State::Maximized => {}
                State::Minimized => w.restore_max = now == State::Maximized,
                State::Normal if step.forget => w.restore_max = false,
                State::Normal => {}
            }
        });
        // 沉到最底下的：SW_MINIMIZE、SW_SHOWMINNOACTIVE
        let sinks = step.to == State::Minimized && step.flags & SWP_NOACTIVATE != 0;
        // 沉到底报的是现在最底下那个窗口，不是 HWND_BOTTOM（`Window/zn_min`）
        let last = self.windows.order(hwnd).into_iter().rev().find(|&(w, topmost)| w != hwnd && !topmost);
        let bottom = last.map_or(HWND_BOTTOM, |(w, _)| w);
        let pos = WindowPos {
            hwnd: at,
            after: if sinks { bottom.into() } else { HWND_TOP.into() },
            x: rect.left - origin.0,
            y: rect.top - origin.1,
            cx: rect.width(),
            cy: rect.height(),
            flags: step.flags,
        };
        self.place_as(&[pos], Some(step.to), activation, asker);
        self.windows.full(at).is_some()
    }

    /// 带 WS_MAXIMIZE、WS_MINIMIZE 建的窗口，WM_CREATE 以后摆成那个样子，不显示、不激活（`zn_create_max`、`zn_create_min`）
    pub(super) fn zoom_at_creation(&self, hwnd: u32) {
        let Some(style) = self.windows.with(u64::from(hwnd), |w| w.style) else { return };
        let to = State::of(style);
        let copy = match to {
            State::Normal => return,
            State::Minimized => SWP_NOCOPYBITS,
            State::Maximized => 0,
        };
        let info = match to {
            State::Maximized => match self.ask_min_max(hwnd) {
                Some(info) => Some(info),
                None => return,
            },
            _ => None,
        };
        let flags = SWP_STATECHANGED | SWP_FRAMECHANGED | SWP_NOACTIVATE | copy;
        let step = Step { to, flags, reopen: false, next: false, forget: false };
        self.go_to_state(hwnd, to, step, info, Activation::Usual, Asker::Me);
    }

    /// 谁叫这条线程动窗口的
    fn asked_by(asker: Asker) -> u64 {
        match asker {
            Asker::Other(from) => from,
            _ => Self::thread_id(),
        }
    }

    /// 真 Windows 的 Window/state_normal_11、state_max_11 和 seam_third_force_min 都用 8130。
    /// 不带 SWP_SHOWWINDOW，也不在摆完后再次换活动窗口。
    fn force_step() -> Step {
        let flags = SWP_STATECHANGED | SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOCOPYBITS;
        Step { to: State::Minimized, flags, reopen: false, next: false, forget: false }
    }

    /// SW_FORCEMINIMIZE：旁边有窗口接手的，当场藏起来、换活动窗口（`zm_forcemin`）。
    /// 只剩这一扇的，失去焦点、摆到最小化的位置都在取消息时，仍是活动窗口（`state_normal_11`、`state_max_11`）。
    /// 别的线程请的不藏：先换别的窗口激活，再最小化（真 Windows 2025 的 `Window/seam_third_force_min`、`seam_joined_force_min`）
    pub(super) fn force_minimize(&self, hwnd: u32, asker: Asker) {
        // state_new_11、state_hidmax_11、state_min_11、state_maxmin_11：隐藏或已经最小化的保持原样。
        let Some((style, top)) = self.windows.with(hwnd.into(), |w| (w.style, w.is_top())) else { return };
        if style & (WS_VISIBLE | WS_MINIMIZE) != WS_VISIBLE {
            return;
        }
        if asker != Asker::Me {
            self.tell_popups(hwnd, false);
            send::before_more(true, || self.activate_next(hwnd, Gone::Minimized { by: Self::asked_by(asker) }));
            self.go_to_state(hwnd, State::of(style), Self::force_step(), None, Activation::Usual, asker);
            return;
        }
        let me = Self::thread_id();
        if top && self.input.of(me).active == hwnd {
            let Some(left) = self.windows.leaving(hwnd) else { return };
            if self.windows.next_active(&left, &[], Fallback::Top).is_none() {
                self.push_event(me, base_nt::queue::Event::ForceMinimize(hwnd));
                return;
            }
        }
        if self
            .windows
            .with(hwnd.into(), |w| {
                w.style &= !WS_VISIBLE;
                w.update.clear();
            })
            .is_none()
        {
            return;
        }
        self.sync_paint_tree(hwnd);
        let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
        if let Some(mac) = mac {
            mac.hide();
            self.check_covering();
        }
        self.activate_next(hwnd, Gone::Hidden);
    }

    /// 取消息时按完整句柄再看一遍。队列里不存矩形，最大化过的仍按 WINDOWPLACEMENT 还原。
    pub(super) fn finish_force_minimize(&self, hwnd: u32) {
        let me = Self::thread_id();
        let ready = self.windows.with(hwnd.into(), |w| w.thread == me && w.seen() && w.style & WS_MINIMIZE == 0);
        if ready == Some(true) {
            self.change_state(hwnd, Self::force_step(), Asker::Me);
        }
    }

    /// 发 WM_GETMINMAXINFO 以前填好的（[`zoom::min_max_info`]）。窗口没了答 None
    pub(super) fn min_max(&self, hwnd: u32) -> Option<[i32; 10]> {
        let scale = self.window_scale(hwnd.into());
        let _units = base_nt::metrics::layout_at(scale);
        let screen = self.screen_at(scale);
        let (style, ex_style, parent) = self.windows.with(u64::from(hwnd), |w| (w.style, w.ex_style, w.parent))?;
        let size = |r: Rect| (r.width(), r.height());
        let room = match parent {
            0 => size(screen.primary),
            parent => {
                self.windows.with(u64::from(parent), |p| size(p.client.in_scale(p.scale(), scale))).unwrap_or_default()
            }
        };
        Some(zoom::min_max_info(style, ex_style, room, &screen))
    }

    /// 文档「WM_GETMINMAXINFO」：填好默认的问窗口过程，答它带回来的 MINMAXINFO（10 个数，[`zoom::min_max_info`]）。窗口没了答 None
    pub(super) fn ask_min_max(&self, hwnd: u32) -> Option<[i32; 10]> {
        let info = self.min_max(hwnd)?;
        let bytes: Vec<u8> = info.iter().flat_map(|v| v.to_le_bytes()).collect();
        let back = self.send_to_procedure(hwnd, WM_GETMINMAXINFO, 0, 0, &bytes).map(|(_, back)| back);
        self.windows.full(u64::from(hwnd))?;
        let Some(back) = back.filter(|b| b.len() >= 40) else { return Some(info) };
        let mut out = [0; 10];
        for (v, b) in out.iter_mut().zip(back.as_chunks::<4>().0) {
            *v = i32::from_le_bytes(*b);
        }
        Some(out)
    }

    /// 窗口能摆的那一块：顶层窗口是 `near` 在的那台显示器，子窗口是父窗口的客户区（两样一样）
    fn room(&self, parent: u32, near: Rect, scale: i32) -> base_nt::monitor::Monitor {
        if parent != 0 {
            let client =
                self.windows.with(u64::from(parent), |p| p.client.in_scale(p.scale(), scale)).unwrap_or_default();
            return base_nt::monitor::Monitor { area: client, work: client };
        }
        let monitors = crate::display::monitors_at(scale);
        let index = base_nt::monitor::pick(&monitors, near, base_nt::monitor::MONITOR_DEFAULTTONEAREST).unwrap_or(0);
        monitors[index]
    }

    /// 盖满整台显示器的最大化让出任务栏（[`zoom::leave_taskbar`]）
    pub(super) fn off_the_taskbar(&self, hwnd: u32, style: u32, ex_style: u32, asked: Rect) -> Rect {
        let scale = self.window_scale(hwnd.into());
        let _units = base_nt::metrics::layout_at(scale);
        let room = self.room(0, asked, scale);
        zoom::leave_taskbar(style, ex_style, asked, room.area, room.work)
    }

    /// 任务栏上有没有它的按钮（[`zoom::on_taskbar`]）
    pub(super) fn on_taskbar(&self, hwnd: u32) -> bool {
        self.windows
            .with(u64::from(hwnd), |w| w.parent == 0 && zoom::on_taskbar(w.style, w.ex_style, w.owner))
            .unwrap_or(false)
    }

    /// 主人最小化、还原了告诉弹窗（文档「WM_SHOWWINDOW」的 SW_PARENTCLOSING、SW_PARENTOPENING）：最小化时告诉看得见的，
    /// 还原时告诉那时藏起来的（`zn_owner_min`、`zn_owner_restore`、`zo_popups_restore`：本来就藏着的不出来）；
    /// 只告诉下一层（`zo_nested_min`：弹窗的弹窗还看得见）。藏、显示由 DefWindowProc 做（[`Calls::default_show_window`]）
    pub(super) fn tell_popups(&self, owner: u32, opening: bool) {
        for popup in self.windows.owned(owner) {
            let due =
                self.windows.with(u64::from(popup), |w| if opening { w.parked } else { w.style & WS_VISIBLE != 0 });
            if due != Some(true) {
                continue;
            }
            let why = if opening { zoom::SW_PARENTOPENING } else { zoom::SW_PARENTCLOSING };
            let _ = self.send(popup, WM_SHOWWINDOW, opening.into(), why);
        }
    }

    /// DefWindowProc 收到带原因的 WM_SHOWWINDOW（文档：lParam 不是 0 是主人最小化、还原了）：弹窗跟着藏起来、出来，不激活
    pub(super) fn default_show_window(&self, hwnd: u32, shown: bool, why: u64) {
        let Some((style, owner)) = self.windows.with(u64::from(hwnd), |w| (w.style, w.owner)) else { return };
        if owner == 0 {
            return;
        }
        match why {
            zoom::SW_PARENTCLOSING if !shown && style & WS_VISIBLE != 0 => {
                self.windows.with(u64::from(hwnd), |w| w.parked = true);
                self.show(hwnd, style, SW_HIDE);
            }
            zoom::SW_PARENTOPENING
                if shown
                    && style & WS_VISIBLE == 0
                    && self.windows.with(u64::from(hwnd), |w| std::mem::replace(&mut w.parked, false))
                        == Some(true) =>
            {
                self.show(hwnd, style, SW_SHOWNOACTIVATE);
            }
            _ => {}
        }
    }

    /// WINDOWPLACEMENT 里的 ptMaxPosition：最大化着、又被挪开的报现在的位置（`zm_max_place`），别的是记下的
    pub(super) fn max_position(&self, hwnd: u32) -> (i32, i32) {
        let kept =
            self.windows.with(u64::from(hwnd), |w| (w.style, w.ex_style, w.parent, w.window, w.normal, w.max_position));
        let Some((style, ex_style, parent, window, normal, kept)) = kept else { return (-1, -1) };
        if State::of(style) != State::Maximized {
            return kept;
        }
        let scale = self.window_scale(hwnd.into());
        let _units = base_nt::metrics::layout_at(scale);
        let room = self.room(parent, normal, scale);
        let (x, y) = border(style, ex_style);
        // state_info_track：起点还是 -8,-8，程序限制了宽高，没盖满也要报这个起点。
        let covers = |r: Rect| {
            (window.left, window.top) == (r.left - x, r.top - y)
                && (window.right, window.bottom) == (r.right + x, r.bottom + y)
        };
        if parent == 0 && (covers(room.area) || covers(room.work)) {
            return kept;
        }
        let origin = if parent == 0 { (room.work.left, room.work.top) } else { (room.area.left, room.area.top) };
        (window.left - origin.0, window.top - origin.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use base_nt::queue::Filter;

    // Window/out_nosend_other、thr_reply_move_edits：两处提前答复都要按父客户区比。
    #[test]
    fn child_move_checks_the_parent_before_replying() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let client = Rect { left: 40, top: -60, right: 360, bottom: 180 };
        let parent = calls.windows.add(Window { client, ..Default::default() }).ok_or("建父窗")?;
        let window = Rect { left: 50, top: -40, right: 90, bottom: 10 };
        let style = WS_CHILD | WS_MINIMIZE;
        let h = calls.windows.add(Window { parent, style, window, ..Default::default() }).ok_or("建子窗")?;
        for (x, y, same) in [(10, 20, true), (50, -40, false), (i32::MAX, 20, false), (10, i32::MIN, false)] {
            let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_NOSENDCHANGING;
            let pos = WindowPos { hwnd: h.into(), after: 0, x, y, cx: 0, cy: 0, flags };
            assert_eq!(calls.already_placed(&pos), same);
            assert_eq!(calls.stays_put(&pos, None), same);
            let p = calls.prepare_place(pos, None, None, false).ok_or("子窗不在")?;
            assert_eq!((p.still, p.window), (same, window));
        }
        Ok(())
    }

    // Window/zn_min_place、zn_min_place_rect：已经最小化的仍要报移动，实际矩形不变。
    // 另给足以让右、下边越界的位置，检查底座不依赖用不上的边。
    #[test]
    fn minimized_move_keeps_the_rect_but_reports_the_request() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let window = Rect { left: -32000, top: -32000, right: -31840, bottom: -31972 };
        let client = Rect { right: window.left, bottom: window.top, ..window };
        let style = WS_VISIBLE | WS_MINIMIZE | WS_CAPTION | WS_THICKFRAME;
        let thread = Calls::<TestHost, Alone>::thread_id();
        let h = calls.windows.add(Window { thread, style, window, client, ..Default::default() }).ok_or("建窗")?;
        for (x, y) in [(77, 88), (i32::MAX, 88), (77, i32::MAX), (window.left, window.top)] {
            for extra in [0, SWP_NOMOVE, SWP_NOSIZE, SWP_NOMOVE | SWP_NOSIZE] {
                let flags = SWP_NOACTIVATE | SWP_NOZORDER | extra;
                let pos = WindowPos { hwnd: h.into(), after: 0, x, y, cx: 210, cy: 190, flags };
                let moved = flags & SWP_NOMOVE == 0 && (x, y) != (window.left, window.top);
                assert_eq!(calls.stays_put(&pos, None), !moved);
                let p = calls.prepare_place(pos, None, None, false).ok_or("窗口不在")?;
                assert_eq!((p.window, p.client), (window, client));
                assert_eq!((p.still, p.moved, p.resized), (!moved, moved, false));
                assert_eq!(p.stuck, flags & SWP_NOMOVE == 0);
            }
        }
        Ok(())
    }

    // 真 Windows 2025 的 Window/state_*_11。第一次取消息才摆，已经最小化的不再摆。
    #[test]
    fn force_minimize_on_next_peek() -> Result<(), &'static str> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let thread = Calls::<TestHost, Alone>::thread_id();
        calls.with_own_queue(|_| ());
        let filter = Filter { window: base_nt::queue::Window::Any, first: 0, last: 0, kinds: 0 };
        for extra in [0, WS_MAXIMIZE, WS_MINIMIZE] {
            let style = WS_VISIBLE | WS_CAPTION | extra;
            let window = Rect { left: 100, top: 100, right: 420, bottom: 340 };
            let h = calls
                .windows
                .add(Window { thread, style, window, client: window, ..Default::default() })
                .ok_or("建窗")?;
            calls.input.set_active(thread, h);
            assert_eq!(calls.show_here(h, style, zoom::SW_FORCEMINIMIZE, Asker::Me), WAS_VISIBLE);
            assert_eq!(calls.with_own_queue(|q| q.has_due(Some(&filter))), extra != WS_MINIMIZE);
            calls.run_events(Some(&filter));
            let result = calls.windows.remove(h.into()).ok_or("窗口不在")?;
            assert_eq!(result.style & (WS_VISIBLE | WS_MINIMIZE | WS_MAXIMIZE), WS_VISIBLE | WS_MINIMIZE);
            assert_eq!(result.restore_max, extra == WS_MAXIMIZE);
            assert_eq!(result.minimized_from_max, (extra == WS_MAXIMIZE).then_some(window));
            assert_eq!(calls.input.of(thread).active, h);
        }
        Ok(())
    }
}
