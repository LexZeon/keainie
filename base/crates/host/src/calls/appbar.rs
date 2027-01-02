// SPDX-License-Identifier: LGPL-2.1-or-later
//! `SHAppBarMessage`（[`base_nt::appbar`]）：任务栏在哪、停靠一条、自动藏的条，和工作区变了要做的事。
//! 条记在几个进程合用的表里（[`crate::shared::bars`]），真 Windows 是 explorer 记着。
use super::*;
use crate::shared::bars::Hidden;
use base_nt::appbar::{self, Ask, Bar, ASKED, BARS};

const WM_SETTINGCHANGE: u32 = 0x1a;
const SPI_SETWORKAREA: u64 = 0x2f;

/// 哪几个系统指标要看工作区：SM_CXFULLSCREEN、SM_CYFULLSCREEN、SM_CXMAXIMIZED、SM_CYMAXIMIZED
pub(super) fn is_about_room(index: i32) -> bool {
    matches!(index, 16 | 17 | 61 | 62)
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 连工作区一起的屏幕，调用者的单位
    pub(super) fn room_screen(&self) -> base_nt::metrics::Screen {
        crate::display::know_room();
        crate::display::layout().screen(if self.physical_desktop() { 0 } else { self.caller_scale() })
    }

    /// `NtPowerInformation` 的 [`appbar::NUMBER`]
    pub(super) fn appbar(&self, a: &Arguments) -> Status {
        let mut bytes = [0; ASKED];
        if a.get(2) as u32 as usize != ASKED
            || (a.get(4) as u32 as usize) < ASKED
            || !self.memory.read(a.get(1), &mut bytes)
        {
            return Status::INVALID_PARAMETER;
        }
        let mut ask = appbar::read(&bytes);
        let answer = self.appbar_message(&mut ask);
        match self.memory.write(a.get(3), &appbar::written(answer, &ask)) {
            true => Status::SUCCESS,
            false => Status::ACCESS_VIOLATION,
        }
    }

    fn appbar_message(&self, ask: &mut Ask) -> u32 {
        // 没有合用的表（开不了）时当没有外壳
        let Some(shared) = crate::shared::shared() else { return 0 };
        crate::display::know_room();
        let map = crate::display::layout();
        let scale = self.caller_scale();
        let whole = self.physical_desktop();
        // 表里记每块屏自己的像素；程序看到的是它自己的单位
        let near = |r| if whole { map.destination(r) } else { map.near(r, scale) };
        let outside = |r, n| if whole { r } else { map.outside(r, scale, n) };
        let inside = |r, n| if whole { r } else { map.inside(r, n, scale) };
        let corner = |n: usize| (map.physical[n].area.left, map.physical[n].area.top);
        match ask.what {
            appbar::ABM_NEW => shared.change_bars(|all| {
                if ask.hwnd == 0 {
                    return 1;
                }
                if all.docked.len() == BARS || all.docked.iter().any(|b| b.hwnd == ask.hwnd) {
                    return 0;
                }
                all.docked.push(Bar { hwnd: ask.hwnd, callback: ask.callback, ..Bar::default() });
                1
            }),
            appbar::ABM_REMOVE => {
                let gone = shared.change_bars(|all| {
                    let at = all.docked.iter().position(|b| b.hwnd == ask.hwnd)?;
                    Some(all.docked.remove(at))
                });
                if gone.is_some_and(|bar| bar.edge.is_some()) {
                    self.bars_moved(ask.hwnd);
                }
                1
            }
            appbar::ABM_QUERYPOS | appbar::ABM_SETPOS => {
                let n = near(ask.rect);
                let (screen, free) = (map.physical[n].area, map.free[n]);
                let (edge, asked) = (ask.edge, outside(ask.rect, n));
                let placed = |bars: &[Bar]| {
                    // 别的屏上的条不碍事；自己那条总要算上，认得出是第几个来的
                    let here: Vec<Bar> =
                        bars.iter().copied().filter(|b| b.hwnd == ask.hwnd || map.destination(b.rect) == n).collect();
                    appbar::placed(&here, ask.hwnd, edge, asked, screen, free)
                };
                let set = ask.what == appbar::ABM_SETPOS && edge <= appbar::BOTTOM;
                let (rect, moved) = if set {
                    shared.change_bars(|all| {
                        let rect = placed(&all.docked);
                        let bar = all.docked.iter_mut().find(|b| b.hwnd == ask.hwnd);
                        let moved = bar.is_some_and(|b| {
                            let new = Bar { edge: Some(edge), rect, ..*b };
                            std::mem::replace(b, new) != new
                        });
                        (rect, moved)
                    })
                } else {
                    (placed(&shared.bars().docked), false)
                };
                ask.rect = inside(rect, n);
                if moved {
                    self.bars_moved(ask.hwnd);
                }
                1
            }
            appbar::ABM_GETTASKBARPOS => {
                let (edge, rect) = appbar::taskbar(map.physical[0].area, map.free[0]);
                (ask.edge, ask.rect) = (edge, inside(rect, 0));
                1
            }
            appbar::ABM_ACTIVATE | appbar::ABM_WINDOWPOSCHANGED | appbar::ABM_SETSTATE => 1,
            appbar::ABM_GETAUTOHIDEBAR | appbar::ABM_GETAUTOHIDEBAREX => {
                let on = corner(if ask.what == appbar::ABM_GETAUTOHIDEBAREX { near(ask.rect) } else { 0 });
                let hidden = shared.bars().hidden;
                hidden.iter().find(|h| h.edge == ask.edge && h.screen == on).map_or(0, |h| h.hwnd)
            }
            appbar::ABM_SETAUTOHIDEBAR | appbar::ABM_SETAUTOHIDEBAREX => {
                if ask.edge > appbar::BOTTOM {
                    return 0;
                }
                let screen = corner(if ask.what == appbar::ABM_SETAUTOHIDEBAREX { near(ask.rect) } else { 0 });
                let mine = Hidden { hwnd: ask.hwnd, edge: ask.edge, process: 0, screen };
                shared.change_bars(|all| {
                    let owner = all.hidden.iter().position(|h| h.edge == mine.edge && h.screen == mine.screen);
                    match (ask.param as u32 != 0, owner) {
                        (true, Some(at)) => u32::from(all.hidden[at].hwnd == mine.hwnd),
                        (true, None) if all.hidden.len() < BARS => {
                            all.hidden.push(mine);
                            1
                        }
                        (true, None) => 0,
                        (false, at) => {
                            if let Some(at) = at.filter(|&at| all.hidden[at].hwnd == mine.hwnd) {
                                all.hidden.remove(at);
                            }
                            1
                        }
                    }
                })
            }
            _ => 0,
        }
    }

    /// 条 `hwnd` 停过来、走了：告诉别的条再问一遍，工作区跟着变
    fn bars_moved(&self, hwnd: u32) {
        let before = crate::display::layout();
        crate::display::know_room();
        let map = crate::display::layout();
        for bar in map.bars.iter().filter(|b| b.hwnd != hwnd && b.callback != 0) {
            self.post_anywhere(bar.hwnd, bar.callback, appbar::ABN_POSCHANGED, 0);
        }
        if map.only_room_changed(&before) && map.physical != before.physical {
            self.room_changed();
            self.tell_others_about_room();
        }
    }

    /// SPI_SETWORKAREA：主屏的工作区换成程序说的，`tell` 是要告诉每扇顶层窗口
    pub(super) fn set_work_area(&self, rect: base_nt::metrics::Rect, tell: bool) -> bool {
        let Some(shared) = crate::shared::shared() else { return false };
        crate::display::know_room();
        let map = crate::display::layout();
        let scale = self.caller_scale();
        let rect = if self.physical_desktop() { rect } else { map.outside(rect, scale, map.near(rect, scale)) };
        shared.change_bars(|all| all.set = Some(rect));
        crate::display::know_room();
        if crate::display::layout().physical != map.physical {
            self.room_changed();
            if tell {
                self.tell_others_about_room();
            }
        }
        true
    }

    /// 本进程的窗口：最大化着的重新摆，都说一声 WM_SETTINGCHANGE
    pub(super) fn room_changed(&self) {
        for h in self.to_everyone() {
            if let Some(thread) = self.windows.with(h.into(), |w| w.thread) {
                self.push_event(thread, base_nt::queue::Event::Room(h));
            }
        }
    }

    pub(super) fn room_event(&self, hwnd: u32) {
        self.maximize_again(hwnd);
        self.send(hwnd, WM_SETTINGCHANGE, SPI_SETWORKAREA, 0);
    }

    /// 别的进程的顶层窗口只收到消息，最大化着的不替它们摆（BACKLOG）
    fn tell_others_about_room(&self) {
        for window in self.windows.everywhere_on(self.desktop_id()) {
            if self.windows.with(window.into(), |_| ()).is_none() {
                self.post_anywhere(window, WM_SETTINGCHANGE, SPI_SETWORKAREA, 0);
            }
        }
    }

    fn post_anywhere(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64) {
        let args = [hwnd.into(), message.into(), wparam, lparam];
        if self.on_anothers_window("NtUserPostMessage", &Arguments::over(&args)).is_none() {
            self.post(args[0], message, wparam, lparam);
        }
    }
}
