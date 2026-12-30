// SPDX-License-Identifier: LGPL-2.1-or-later
//! 禁用窗口（ADR 0290）：`NtUserEnableWindow`（EnableWindow）、`NtUserWindowFromPoint`（WindowFromPoint），
//! DefWindowProc 的 WM_CANCELMODE。消息、答什么照真 Windows 的 `Window/enable_*`；参数的摆法照借来的 user32（Wine）。

use super::*;

/// 文档「WM_ENABLE」「WM_CANCELMODE」
pub(super) const WM_ENABLE: u32 = 0x000A;
pub(super) const WM_CANCELMODE: u32 = 0x001F;
/// 文档「WM_CTLCOLORMSGBOX」……「WM_CTLCOLORSTATIC」：0x132～0x138
pub(super) const WM_CTLCOLORMSGBOX: u32 = 0x0132;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_CTLCOLORLISTBOX: u32 = 0x0134;
const WM_CTLCOLORSCROLLBAR: u32 = 0x0137;
pub(super) const WM_CTLCOLORSTATIC: u32 = 0x0138;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserEnableWindow(窗口, 能不能用)`（文档「EnableWindow」）：答以前是不是禁用的（真 Windows 的 `Window/enable_child_*`）。
    /// 禁用：不管以前怎样都先发 WM_CANCELMODE（`enable_child_off_again` 再禁用一次也发）；真变了才加上 WS_DISABLED，
    /// 键盘焦点正好在它上面的拿掉（WM_KILLFOCUS，焦点在它的子窗口上的不动，`enable_top_off`），再发 WM_ENABLE(FALSE)。
    /// 打开：真变了才去掉 WS_DISABLED、发 WM_ENABLE(TRUE)。子窗口自己的样式不变（`enable_top_child`）。窗口不在答 0、错误码 1400
    pub(super) fn enable_window(&self, a: &Arguments) -> Status {
        let Some(full) = self.windows.full(a.get(0)) else {
            self.set_last_error(1400);
            return Status(0);
        };
        self.enable(full, a.get(1) as u32 != 0)
    }

    /// 窗口 `full` 能不能用：见 [`Self::enable_window`]
    pub(super) fn enable(&self, full: u32, enable: bool) -> Status {
        use base_nt::window::WS_DISABLED;
        let Some((was_disabled, thread)) =
            self.windows.with(u64::from(full), |w| (w.style & WS_DISABLED != 0, w.thread))
        else {
            return Status(0);
        };
        if enable {
            if was_disabled {
                self.windows.with(u64::from(full), |w| w.style &= !WS_DISABLED);
                self.announce_window(base_nt::win_event::EVENT_OBJECT_STATECHANGE, full);
                let _ = self.send(full, WM_ENABLE, 1, 0);
            }
        } else {
            // 微软「EnableWindow」「WM_CANCELMODE」：取消模式的消息没有否决权。
            // ADR 0355：等不到通知回话也要改 WS_DISABLED，窗口已经销毁才停。
            if self.send(full, WM_CANCELMODE, 0, 0).is_none() && !self.is_there(full) {
                return Status(u32::from(was_disabled));
            }
            if !was_disabled {
                self.windows.with(u64::from(full), |w| w.style |= WS_DISABLED);
            }
            // 有焦点的拿走，本来就禁用着的也一样（激活时系统补给它的，真 Windows 2025 的 `Activating/restore_6`）；
            // 拿走以前也问 WH_CBT（`Window/cbt_dialog`：建对话框先禁用主人）
            if thread == Self::thread_id() && self.input.of(thread).focus == full && self.cbt_focus(0) {
                self.change_focus(0);
            }
            if !was_disabled {
                self.announce_window(base_nt::win_event::EVENT_OBJECT_STATECHANGE, full);
                let _ = self.send(full, WM_ENABLE, 0, 0);
            }
        }
        Status(u32::from(was_disabled))
    }

    /// `NtUserWindowFromPoint(x, y)`（文档「WindowFromPoint」）：那一点上的窗口（[`base_nt::window::Windows::window_at`]：
    /// 禁用的子窗口落在父窗口上，禁用的顶层窗口照样答），自己线程的问过 WM_NCHITTEST、答「透过去」的算底下那个
    /// （`Window/through_*` 的 from）；没有答 0
    pub(super) fn window_from_point(&self, a: &Arguments) -> Status {
        let pt = self.input_point(a.get(0) as i32, a.get(1) as i32);
        let desktop = self.desktop_id();
        let at = |skip: &[u32]| {
            let mut clear = skip.to_vec();
            let local = loop {
                let Some(hit) = self.window_under_but(pt.0, pt.1, &clear) else { break None };
                let top = self.windows.top_level(hit.into())?;
                if self.windows.see(top.into(), |w| w.desktop) == Some(desktop) {
                    break Some(hit);
                }
                clear.push(top);
            };
            self.windows.desktop_hit_at(desktop, pt, crate::display::input_scale(), local)
        };
        let found = at(&[]).and_then(|first| self.hit_from(first, pt, false, at));
        Status(found.map_or(0, |(hwnd, _)| hwnd))
    }

    /// 那一点归哪个窗口（文档「WM_NCHITTEST」的 HTTRANSPARENT）：从 `first` 起问 WM_NCHITTEST，答「透过去」的不算，问底下的：
    /// 先是它的兄弟，再是父窗口，再是底下的顶层窗口（真 Windows 的 `Window/through_*`）。只问这条线程的窗口，碰到别的线程的就停。
    /// 答窗口和它答的命中（没问、问的时候窗口没了是 None）；一个也不剩答 None
    pub(super) fn pass_through(&self, first: u32, pt: (i32, i32)) -> Option<(u32, Option<i64>)> {
        self.hit_from(first, pt, true, |skip| self.window_under_but(pt.0, pt.1, skip))
    }

    fn hit_from(
        &self,
        first: u32,
        pt: (i32, i32),
        input: bool,
        next: impl Fn(&[u32]) -> Option<u32>,
    ) -> Option<(u32, Option<i64>)> {
        use base_nt::window::WM_NCHITTEST;
        /// 文档「WM_NCHITTEST」
        const HTTRANSPARENT: i64 = -1;
        let mut skip = Vec::new();
        let mut hwnd = first;
        loop {
            // CB/close_click 和 close_whole：系统标题栏先认按钮，客户区留给程序。
            // 和查线程共用一次窗口表，通常的客户区不算按钮。
            let me = Self::thread_id();
            let found = self.windows.with(hwnd.into(), |w| {
                if w.thread != me {
                    return None;
                }
                let at = base_nt::metrics::point_in(pt, crate::display::input_scale(), w.scale());
                let hit = if input && w.style & base_nt::window::WS_CHILD == 0 && at.1 < w.client.top {
                    caption::system_hit(w.style, w.ex_style, w.window, w.client, at, w.scale())
                } else {
                    None
                };
                Some((hit, at, w.parent, w.style & base_nt::window::WS_DISABLED != 0))
            });
            let Some(Some((hit, at, parent, disabled))) = found else { return Some((hwnd, None)) };
            // Window/enable_click_top、enable_top_child、微软「EnableWindow」：入队后主人
            // 可能被对话框禁用，子窗口自己的样式不变。松开窗口表再查顶层。
            // 抓着鼠标时不走这里，直接问 WindowFromPoint 仍照常答。
            if input && (disabled || (parent != 0 && !self.takes_mouse(parent))) {
                return None;
            }
            if hit.is_some() {
                return Some((hwnd, hit));
            }
            // ADR 0339：混合桌面还要换屏幕原点，普通桌面沿用刚才的坐标。
            let (x, y) = if crate::display::dynamic() { self.screen_point_for(hwnd, pt) } else { at };
            let hit = self.send(hwnd, WM_NCHITTEST, 0, low_high(x, y));
            if hit != Some(HTTRANSPARENT) {
                return Some((hwnd, hit));
            }
            skip.push(hwnd);
            hwnd = next(&skip)?;
        }
    }

    /// 鼠标消息能不能给 `hwnd`：它的顶层窗口禁用了的不给（真 Windows 的 `Window/enable_click_top`：点禁用的顶层窗口什么也不发、前台不换）
    pub(super) fn takes_mouse(&self, hwnd: u32) -> bool {
        use base_nt::window::WS_DISABLED;
        let Some(top) = self.windows.root(hwnd.into()) else { return false };
        self.windows.see(u64::from(top), |w| w.style & WS_DISABLED == 0).unwrap_or(false)
    }

    /// 禁用的顶层窗口 `hwnd` 拥有的、看得见又能用的窗口（GetWindow 的 GW_ENABLEDPOPUP）有 Mac 窗口的，摆到最前、成为 key 窗口。
    /// 只动 Mac 那一边，不发 Windows 的消息（那个窗口本来就是前台的：出错框、模态对话框）
    pub(super) fn bring_enabled_popup(&self, hwnd: u32) {
        use base_nt::window::{WS_DISABLED, WS_VISIBLE};
        let popup = self.windows.owned(hwnd).into_iter().find(|&h| {
            self.windows.with(u64::from(h), |w| w.style & (WS_VISIBLE | WS_DISABLED) == WS_VISIBLE) == Some(true)
        });
        let mac =
            popup.and_then(|p| self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&p).cloned());
        if let Some(mac) = mac {
            mac.bring_forward();
        }
    }

    /// DefWindowProc 的 WM_CTLCOLORMSGBOX……WM_CTLCOLORSTATIC（文档「WM_CTLCOLORDLG」等：DefWindowProc 选系统的默认颜色）：
    /// 照真 Windows 的 `Window/enable_ctlcolor_*` 改 wParam 那个 DC 的字色、底色（底的模式不动），答画刷。
    /// 编辑框、列表框：窗口色的画刷，字是窗口字色、底是窗口色；滚动条：字是 3D 面色、底是窗口色，画刷见 [`crate::gdi::Table::scroll_bar_brush`]；
    /// 别的（出错框、按钮、对话框、静态控件）：3D 面色的画刷，字是窗口字色、底是 3D 面色。认不得的 DC 照样答画刷
    pub(super) fn default_control_color(&self, message: u32, hdc: u64) -> i64 {
        use base_nt::metrics::system_color;
        const COLOR_WINDOW: i32 = 5;
        const COLOR_WINDOWTEXT: i32 = 8;
        const COLOR_3DFACE: i32 = 15;
        let (text, back) = match message {
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => (COLOR_WINDOWTEXT, COLOR_WINDOW),
            WM_CTLCOLORSCROLLBAR => (COLOR_3DFACE, COLOR_WINDOW),
            _ => (COLOR_WINDOWTEXT, COLOR_3DFACE),
        };
        self.set_dc_colors(hdc, system_color(text), system_color(back));
        let brush = if message == WM_CTLCOLORSCROLLBAR {
            let mut gdi = self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match gdi.as_mut().and_then(|t| t.scroll_bar_brush()) {
                Some((handle, Some((at, entry)))) => {
                    if self.memory.write(at, &entry) {
                        handle
                    } else {
                        0
                    }
                }
                Some((handle, None)) => handle,
                None => 0,
            }
        } else {
            let index = if back == COLOR_WINDOW { COLOR_WINDOW } else { COLOR_3DFACE };
            self.sys_color_brush(index).0
        };
        i64::from(brush)
    }

    /// DefWindowProc 的 WM_CANCELMODE（文档「WM_CANCELMODE」：DefWindowProc 放开鼠标捕获）：这条线程抓着鼠标的是它就放开
    pub(super) fn default_cancel_mode(&self, hwnd: u32) {
        let me = Self::thread_id();
        if self.input.of(me).capture == hwnd {
            self.input.set_capture(me, 0);
            let _ = self.send(hwnd, 0x0215, 0, 0);
        }
    }
}
