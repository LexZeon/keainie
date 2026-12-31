// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口这一边零碎的调用：系统颜色、键盘状态、键盘布局、默认的排版方向、窗口的属性和 16 位格、换显示方式、响一声、外壳窗口、
//! 光标最近走过的点。规矩照文档和真 Windows 的 `Window/mo_*`、`as_*`、`od_*`；接口照 Wine 的 `include/ntuser.h`，只当对接线索。

use super::*;
use base_nt::class::ERROR_INVALID_PARAMETER;
use base_nt::window::{DESKTOP, SHELL};

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口在不在；不在的记错误码 1400
    pub(super) fn window_or_1400(&self, hwnd: u64) -> Option<u32> {
        let full = self.windows.full(hwnd);
        if full.is_none() {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        }
        full
    }

    /// `NtUserSetSysColors(几个, 号们, 颜色们)`（文档「SetSysColors」）：换颜色，画刷句柄不变、颜色跟着变；然后给顶层窗口发
    /// WM_SYSCOLORCHANGE，窗口全部重画（`Window/as_colors`）。不认识的号跳过，照样答 TRUE。只在这个进程里换：别的程序看不见
    pub(super) fn set_sys_colors(&self, a: &Arguments) -> Status {
        /// 文档「WM_SYSCOLORCHANGE」
        const WM_SYSCOLORCHANGE: u32 = 0x0015;
        let count = (a.get(0) as u32 as i32).clamp(0, 64) as usize;
        let (mut which, mut colors) = (vec![0u8; count * 4], vec![0u8; count * 4]);
        if count != 0 && !(self.memory.read(a.get(1), &mut which) && self.memory.read(a.get(2), &mut colors)) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let words = |b: &[u8]| b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect::<Vec<_>>();
        let mut changed = false;
        for (index, color) in words(&which).into_iter().zip(words(&colors)) {
            changed |= base_nt::metrics::set_system_color(index as i32, color & 0x00ff_ffff);
        }
        if !changed {
            return Status(1);
        }
        if let Some(table) = self.gdi.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            table.recolor_system();
        }
        let me = Self::thread_id();
        for top in self.to_everyone() {
            if self.windows.with(u64::from(top), |w| w.thread) == Some(me) {
                self.send(top, WM_SYSCOLORCHANGE, 0, 0);
            } else {
                self.post(u64::from(top), WM_SYSCOLORCHANGE, 0, 0);
            }
        }
        for top in self.to_everyone() {
            self.redraw_later(top);
        }
        Status(1)
    }

    /// 文档「SetKeyboardState」：这条线程看到的 256 个键，GetAsyncKeyState 看到的不变
    pub(super) fn set_keyboard_state(&self, a: &Arguments) -> Status {
        let mut keys = [0u8; 256];
        if !self.memory.read(a.get(0), &mut keys) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        self.with_own_queue(|queue| {
            queue.catch_up(self.desk());
            queue.set_keys(base_nt::input::Keys(keys));
        });
        Status(1)
    }

    /// 文档「GetProcessDefaultLayout」
    pub(super) fn process_layout(&self, a: &Arguments) -> Status {
        const ERROR_NOACCESS: u32 = 998;
        if self.memory.write(a.get(0), &self.default_layout.load(Ordering::Relaxed).to_le_bytes()) {
            Status(1)
        } else {
            self.set_last_error(ERROR_NOACCESS);
            Status(0)
        }
    }

    /// 文档「SetProcessDefaultLayout」：以后建的、没有主人也没有父窗口的窗口照它（`Window/od_layout`）
    pub(super) fn set_process_layout(&self, a: &Arguments) -> Status {
        const LAYOUT_RTL: u32 = 1;
        if a.get(0) as u32 & !LAYOUT_RTL != 0 {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        self.default_layout.store(a.get(0) as u32, Ordering::Relaxed);
        Status(1)
    }

    /// `NtUserBuildPropList(窗口, 放得下几个, 放在哪, 有几个)`（文档「EnumPropsExW」）：每个 16 个字节——值 8、原子 2、
    /// 是不是用名字加的 1（Wine 的 `struct ntuser_property_list`）
    pub(super) fn build_prop_list(&self, a: &Arguments) -> Status {
        let Some(props) = self.windows.with(a.get(0), |w| w.props.clone()) else { return Status::INVALID_HANDLE };
        if !self.memory.write(a.get(3), &(props.len() as u32).to_le_bytes()) {
            return Status::ACCESS_VIOLATION;
        }
        if (a.get(1) as u32 as usize) < props.len() {
            return Status::BUFFER_TOO_SMALL;
        }
        let mut out = Vec::with_capacity(props.len() * 16);
        for (atom, value, named) in props {
            out.extend(value.to_le_bytes());
            out.extend(atom.to_le_bytes());
            out.extend([u8::from(named), 0, 0, 0, 0, 0]);
        }
        if self.memory.write(a.get(2), &out) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 文档「GetWindowContextHelpId」
    pub(super) fn help_id(&self, a: &Arguments) -> Status {
        match self.window_or_1400(a.get(0)) {
            Some(_) => Status(self.windows.with(a.get(0), |w| w.help_id).unwrap_or(0)),
            None => Status(0),
        }
    }

    /// 能说让不让截的窗口：顶层的；子窗口、消息窗口、桌面的错误码 87（真 Windows 2025 的 `Affinity/*`，tools/nt-answers/affinity.c）
    fn shareable(&self, hwnd: u64) -> Option<u32> {
        use base_nt::window::{DESKTOP, WS_CHILD};
        let bad =
            hwnd as u32 == DESKTOP || self.windows.with(hwnd, |w| w.style & WS_CHILD != 0 || w.message) == Some(true);
        if bad {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return None;
        }
        self.window_or_1400(hwnd)
    }

    /// `NtUserGetWindowDisplayAffinity(窗口, 放在哪)`（文档「GetWindowDisplayAffinity」）
    pub(super) fn display_affinity(&self, a: &Arguments) -> Status {
        let Some(full) = self.shareable(a.get(0)) else { return Status(0) };
        let affinity = self.windows.with(full.into(), |w| w.affinity).unwrap_or(0);
        if !self.memory.write(a.get(1), &affinity.to_le_bytes()) {
            const ERROR_NOACCESS: u32 = 998;
            self.set_last_error(ERROR_NOACCESS);
            return Status(0);
        }
        Status(1)
    }

    /// 让不让别的程序截窗口（文档「SetWindowDisplayAffinity」）：不是 0 的，别的程序截不到这扇窗口。
    /// WDA_MONITOR 在 Windows 上截出来是黑的、WDA_EXCLUDEFROMCAPTURE 是没有这扇窗口，Mac 上都是后一样
    pub(super) fn set_display_affinity(&self, hwnd: u64, affinity: u32) -> Status {
        if hwnd as u32 == base_nt::window::DESKTOP {
            self.set_last_error(ERROR_ACCESS_DENIED);
            return Status(0);
        }
        let Some(full) = self.shareable(hwnd) else { return Status(0) };
        if !base_nt::window::affinity_ok(affinity) {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        self.windows.with(full.into(), |w| w.affinity = affinity);
        let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&full).cloned();
        if let Some(mac) = mac {
            mac.set_shared(affinity == 0);
        }
        Status(1)
    }

    /// 窗口多出来的字节里的 16 位（16 位时代的 GetWindowWord、SetWindowWord，文档只列了名字）：位置是负的、放不下的错误码 1413
    /// （`Window/as_text`、`od_word`）
    pub(super) fn window_word(&self, hwnd: u64, offset: i32, new: Option<u16>) -> Status {
        use base_nt::long::*;
        if self.window_or_1400(hwnd).is_none() {
            return Status(0);
        }
        let word = self.windows.with(hwnd, |w| match field(offset, 2, w.extra.len()) {
            // 自带控件自己的不给（`CtlBytes/*`）
            Ok(Field::Extra(at)) => w.program_bytes(at, 2, new.is_some()).map(|own| match new {
                Some(value) => write_extra(own, at, 2, u64::from(value)),
                None => read_extra(own, at, 2),
            }),
            _ => None,
        });
        match word.flatten() {
            Some(word) => Status(word as u32),
            None => {
                self.set_last_error(ERROR_INVALID_INDEX);
                Status(0)
            }
        }
    }

    pub(super) fn set_window_word(&self, a: &Arguments) -> Status {
        self.window_word(a.get(0), a.get(1) as u32 as i32, Some(a.get(2) as u16))
    }

    /// 文档「MessageBeep」：响一声就答，不等它响完；不开 Mac 窗口时（[`crate::cocoa::headless`]）不出声
    pub(super) fn message_beep(&self, _: &Arguments) -> Status {
        crate::cocoa::beep();
        Status(1)
    }

    /// `NtUserChangeDisplaySettings(显示器, DEVMODE, 窗口, 标志, ...)`（文档「ChangeDisplaySettingsExW」，`Window/as_mode`）：
    /// 底座只有现在这一种显示方式（[`base_nt::monitor::devmode`]），要的就是它的答 DISP_CHANGE_SUCCESSFUL（0），别的答
    /// DISP_CHANGE_BADMODE（-2）；显示器的名字不对答 DISP_CHANGE_BADPARAM（-5）。不给 DEVMODE 是回到注册表里的，
    /// 给顶层窗口发 WM_DISPLAYCHANGE（真 Windows 没换也发）
    pub(super) fn change_display_settings(&self, a: &Arguments) -> Status {
        const DISP_CHANGE_BADMODE: Status = Status(-2i32 as u32);
        const DISP_CHANGE_BADPARAM: Status = Status(-5i32 as u32);
        /// 文档「DEVMODEW」：哪几格有用
        const FIELDS: [(u32, usize); 4] = [(0x4_0000, 168), (0x8_0000, 172), (0x10_0000, 176), (0x40_0000, 184)];

        const CDS_TEST: u32 = 2;
        let monitors = crate::display::modes();
        let name = if a.get(0) == 0 { Some(Vec::new()) } else { self.unicode_string(a.get(0)).ok() };
        let Some(index) =
            name.and_then(|name| base_nt::monitor::named(&String::from_utf16_lossy(&name), monitors.len()))
        else {
            return DISP_CHANGE_BADPARAM;
        };
        let hertz = crate::display::refresh_rates().get(index).copied().unwrap_or(60);
        let Some(now) = monitors
            .get(index)
            .and_then(|m| base_nt::monitor::devmode(m, index, base_nt::monitor::ENUM_CURRENT_SETTINGS, hertz))
        else {
            return DISP_CHANGE_BADPARAM;
        };
        let word = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        if a.get(1) != 0 {
            let mut asked = [0u8; base_nt::monitor::DEVMODE_SIZE];
            if !self.memory.read(a.get(1), &mut asked) {
                return DISP_CHANGE_BADPARAM;
            }
            let fields = word(&asked, 72);
            // 刷新率 0、1 是「照硬件的」（文档「DEVMODEW」的 dmDisplayFrequency）
            let same = FIELDS
                .iter()
                .filter(|(bit, _)| fields & bit != 0)
                .all(|&(_, at)| word(&asked, at) == word(&now, at) || (at == 184 && word(&asked, at) <= 1));
            return if same { Status(0) } else { DISP_CHANGE_BADMODE };
        }
        if a.get(3) as u32 & CDS_TEST == 0 {
            self.displays_changed();
        }
        Status(0)
    }

    /// 外壳的窗口（文档「GetShellWindow」，没写进文档的 GetProgmanWindow，[`crate::progman`]）；GetTaskmanWindow 答 0：任务栏归 Mac
    pub(super) fn shell_window(&self, progman: bool) -> Status {
        let there = progman && self.windows.card(SHELL.into()).is_some();
        Status(if there { SHELL } else { 0 })
    }

    /// 当外壳（SetShellWindow 那几个，没写进文档）：有外壳的系统上答 FALSE、错误码 5（`Window/shell_window_set`）
    pub(super) fn set_shell_window(&self, _: &Arguments) -> Status {
        self.set_last_error(ERROR_ACCESS_DENIED);
        Status(0)
    }

    /// 文档「ArrangeIconicWindows」：最小化的子窗口从父窗口左下角起一个挨一个往右摆（SPI_GETMINIMIZEDMETRICS 默认的
    /// ARW_BOTTOMLEFT、每格 SM_CXMINSPACING × SM_CYMINSPACING），满一行往上一行；答一行多高，一个都没有答 0
    pub(super) fn arrange_iconic(&self, a: &Arguments) -> Status {
        use base_nt::window::{SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WS_MINIMIZE};
        const SM_CXMINSPACING: i32 = 47;
        const SM_CYMINSPACING: i32 = 48;
        let Some(parent) = self.window_or_1400(a.get(0)) else { return Status(0) };
        let Some((width, height)) = self.windows.with(u64::from(parent), |w| (w.client.width(), w.client.height()))
        else {
            return Status(0);
        };
        let screen = self.visible_screen();
        let metric = |index| base_nt::metrics::system_metric(index, &screen).max(1);
        let (across, up) = (metric(SM_CXMINSPACING), metric(SM_CYMINSPACING));
        let in_a_row = (width / across).max(1);
        let small: Vec<u32> = self
            .windows
            .children(parent)
            .into_iter()
            .filter(|&c| self.windows.with(u64::from(c), |w| w.style & WS_MINIMIZE != 0) == Some(true))
            .collect();
        for (i, &child) in small.iter().enumerate() {
            let (column, row) = (i as i32 % in_a_row, i as i32 / in_a_row);
            let (x, y) = (column * across, height - (row + 1) * up);
            self.place(child, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        Status(if small.is_empty() { 0 } else { up as u32 })
    }

    /// `NtUserDragDetect(窗口, x, y)`（文档「DragDetect」）：抓着鼠标等，挪出按下那一点的 SM_CXDRAG × SM_CYDRAG 就是在拖，答 TRUE；
    /// 松开了、按了 Esc 答 FALSE。左键没按着的当场答 FALSE（`Window/od_misc` 的 drag）
    pub(super) fn drag_detect(&self, a: &Arguments) -> Status {
        use super::scroll::bar::HeldEvent;
        const SM_CXDRAG: i32 = 68;
        const SM_CYDRAG: i32 = 69;
        let Some(window) = self.window_or_1400(a.get(0)) else { return Status(0) };
        let (x, y) = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        let me = Self::thread_id();
        let [held] = self.down_here([base_nt::input::VK_LBUTTON]);
        if !held {
            return Status(0);
        }
        let screen = self.visible_screen();
        let metric = |index| base_nt::metrics::system_metric(index, &screen);
        let (wide, high) = (metric(SM_CXDRAG), metric(SM_CYDRAG));
        self.capture(window);
        let dragged = loop {
            match self.held_event(None) {
                None | Some(HeldEvent::Cancel | HeldEvent::Pointer(_, _, true)) => break false,
                Some(HeldEvent::Pointer(px, py, false)) if (px - x).abs() > wide || (py - y).abs() > high => {
                    break true
                }
                Some(_) => {}
            }
        };
        if self.input.of(me).capture == window {
            self.capture(0);
        }
        Status(u32::from(dragged))
    }

    /// 文档「EnableMouseInPointer」：鼠标当指针给（WM_POINTER*）。没做，答 FALSE：程序照旧收鼠标消息
    pub(super) fn enable_mouse_in_pointer(&self, a: &Arguments) -> Status {
        if a.get(0) as u32 != 0 {
            self.not_done("NtUserEnableMouseInPointer", 0, Some("鼠标当指针给（WM_POINTER*）"));
            self.set_last_error(ERROR_ACCESS_DENIED);
            return Status(0);
        }
        Status(1)
    }

    /// user32 按编号要的 2561 号（twenty/dispatch.c）：只管这一条线程，IsMouseInPointerEnabled 照旧答没有。
    /// 真机答成功；指针消息这边还没做，程序照旧收鼠标消息
    pub(super) fn enable_mouse_in_pointer_for_thread(&self, _: &Arguments) -> Status {
        self.not_done("NtUserEnableMouseInPointerForThread", 0, Some("鼠标当指针给（WM_POINTER*）"));
        Status(1)
    }

    /// user32 按编号要的 2546 号（twenty/dispatch.c）：说自己认得触控板。没说过就来撤的答 0、错误 87，别的都答 1
    pub(super) fn register_touch_pad_capable(&self, a: &Arguments) -> Status {
        let on = a.get(0) as u32 != 0;
        if !self.touch_pad.swap(on, Ordering::Relaxed) && !on {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        Status(1)
    }

    /// user32 按编号要的 2582 号（twenty/dispatch.c）：排着的都取完了告诉窗口一声（0x60）。答 2；
    /// 窗口不在答 0、错误 1400，桌面和别的程序的答 0、错误 5
    pub(super) fn schedule_dispatch_notification(&self, a: &Arguments) -> Status {
        let hwnd = a.get(0);
        let Some((full, owner)) = self.windows.full(hwnd).zip(self.windows.with(hwnd, |w| w.thread)) else {
            // 桌面是别的程序的，答 5；真的别的程序的在 [`super::abroad`] 的表里也答 5
            let desktop = hwnd as u32 == DESKTOP;
            self.set_last_error(if desktop { ERROR_ACCESS_DENIED } else { ERROR_INVALID_WINDOW_HANDLE });
            return Status(0);
        };
        if let Some(queue) = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(&owner) {
            queue.ask_notice(full);
        }
        self.notify_queue(owner);
        Status(2)
    }

    /// 轮到了：窗口过程当场收 0x60，两个参数都是 0，InSendMessageEx 看不出是发来的
    pub(super) fn tell_dispatch(&self, hwnd: u32) {
        self.call_procedure(hwnd, 0x60, 0, 0, &[], false);
    }
}
