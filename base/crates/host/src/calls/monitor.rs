// SPDX-License-Identifier: LGPL-2.1-or-later
//! 显示器的枚举（ADR 0291）：`NtUserEnumDisplayMonitors`（EnumDisplayMonitors）。参数和回调的摆法照借来的 user32（Wine 的
//! `struct enum_display_monitor_params`、回调表第 1 个 `NtUserCallEnumDisplayMonitor`）。

use super::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserEnumDisplayMonitors(DC, 裁剪的矩形, 回调, 参数)`（文档「EnumDisplayMonitors」）：主显示器先，每个碰得到的显示器
    /// 开一次回调，交给它句柄、DC、矩形（[`base_nt::monitor::enumerate`]）、参数；回调答 FALSE 就停、答 FALSE。
    /// 给了 DC 的：矩形是 DC 的坐标，限在 DC 真能画的那块里。user32 的回调带回 4 字节的 BOOL（Wine 的 `User32CallEnumDisplayMonitor`）
    pub(super) fn enum_display_monitors(&self, a: &Arguments) -> Status {
        let (hdc, clip_at, procedure, parameter) = (a.get(0), a.get(1), a.get(2), a.get(3));
        let (origin, mut limit) = if hdc == 0 {
            ((0, 0), base_nt::monitor::EVERYWHERE)
        } else {
            match self.dc_monitor_area(hdc) {
                Some(area) => area,
                None => return Status(0),
            }
        };
        if clip_at != 0 {
            let mut b = [0u8; 16];
            let Some(clip) = self.memory.read(clip_at, &mut b).then(|| rect_from(&b)).flatten() else {
                return Status(0);
            };
            limit = base_nt::metrics::Rect {
                left: limit.left.max(clip.left),
                top: limit.top.max(clip.top),
                right: limit.right.min(clip.right),
                bottom: limit.bottom.min(clip.bottom),
            };
        }
        for (index, rect) in base_nt::monitor::enumerate(&crate::display::monitors(), origin, limit) {
            // 给了 DC 的：回调收到的是另一个 DC，只画在这个显示器和程序的 DC 交出来的那块（`Window/dm_enum_window_dc` 的 hdc_same=0）
            let screen = base_nt::metrics::Rect {
                left: rect.left + origin.0,
                top: rect.top + origin.1,
                right: rect.right + origin.0,
                bottom: rect.bottom + origin.1,
            };
            let given = if hdc == 0 { None } else { self.monitor_dc(hdc, screen) };
            let mut params = Vec::with_capacity(48);
            params.extend(procedure.to_le_bytes());
            params.extend(u64::from(base_nt::monitor::handle(index)).to_le_bytes());
            params.extend(given.map_or(hdc, u64::from).to_le_bytes());
            for v in [rect.left, rect.top, rect.right, rect.bottom] {
                params.extend(v.to_le_bytes());
            }
            params.extend(parameter.to_le_bytes());
            let go_on = match crate::callback::user_callback(crate::wine::CALLBACK_ENUM_DISPLAY_MONITOR, &params) {
                Ok((0, answer)) => answer.get(..4).is_some_and(|b| b != [0; 4]),
                _ => false,
            };
            if let Some(given) = given {
                self.drop_monitor_dc(given);
            }
            if !go_on {
                return Status(0);
            }
        }
        Status(1)
    }

    /// `NtUserGetDpiForMonitor(显示器, 哪一种, x 放在哪, y 放在哪)`（文档「GetDpiForMonitor」）：答 BOOL，失败设错误码，
    /// shcore 换成 HRESULT（[`base_nt::monitor::dpi_for`]，真 Windows 的 `Window/dm_dpi_*`）。底座的 DPI 是 96（点，ADR 0218）
    pub(super) fn dpi_for_monitor(&self, a: &Arguments) -> Status {
        let (handle, kind, x, y) = (a.get(0), a.get(1) as u32, a.get(2), a.get(3));
        let known = base_nt::monitor::index(handle, crate::display::monitors().len()).is_some();
        let (write, error) = base_nt::monitor::dpi_for(kind, x != 0 && y != 0, known, 96);
        if let Some(dpi) = write {
            if !self.memory.write(x, &dpi.to_le_bytes()) || !self.memory.write(y, &dpi.to_le_bytes()) {
                self.set_last_error(base_nt::monitor::ERROR_INVALID_ADDRESS);
                return Status(0);
            }
        }
        match error {
            Some(code) => {
                self.set_last_error(code);
                Status(0)
            }
            None => Status(1),
        }
    }

    /// `NtUserEnumDisplaySettings(设备名, 第几种, DEVMODEW 放在哪, 标志)`（文档「EnumDisplaySettingsW」）：设备名是 NULL 的是主显示器，
    /// 不然照 `\\.\DISPLAY` 加号（大小写不管）找；填 188 个字节（[`base_nt::monitor::devmode`]，真 Windows 的 `Window/dm_settings_*`，
    /// 程序给的 dmSize 是 0 也填）。名字不认得、第几种没有答 FALSE，不设错误码
    pub(super) fn enum_display_settings(&self, a: &Arguments) -> Status {
        let (name_at, mode, at) = (a.get(0), a.get(1) as u32, a.get(2));
        let monitors = crate::display::monitors();
        // user32 把 NULL 换成长度 0 的 UNICODE_STRING 交过来
        let name = if name_at == 0 { Some(Vec::new()) } else { self.unicode_string(name_at).ok() };
        let index = name.and_then(|name| {
            if name.is_empty() {
                return Some(0);
            }
            let name = String::from_utf16_lossy(&name);
            (1..=monitors.len()).find(|n| name.eq_ignore_ascii_case(&format!("\\\\.\\DISPLAY{n}"))).map(|n| n - 1)
        });
        let Some(index) = index else { return Status(0) };
        let hertz = crate::display::refresh_rates().get(index).copied().unwrap_or(60);
        match base_nt::monitor::devmode(&monitors[index], index, mode, hertz) {
            Some(d) => Status(u32::from(self.memory.write(at, &d))),
            None => Status(0),
        }
    }

    /// `NtUserSetProcessDpiAwarenessContext(上下文, 0)`（文档「SetProcessDpiAwarenessContext」，真 Windows 的 `Window/dm_awareness_*`）：
    /// 不合法的答 FALSE、错误码 87；设过了（只能设一次）答 FALSE、错误码 5。底座画面不跟着缩放（Mac 那边按点画，ADR 0218）
    pub(super) fn set_process_dpi_context(&self, a: &Arguments) -> Status {
        let context = a.get(0) as u32;
        if !base_nt::monitor::valid_dpi_context(context, 96) {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        if self.dpi_context.compare_exchange(0, context, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            self.set_last_error(5);
            return Status(0);
        }
        Status(1)
    }

    /// `NtUserGetDoubleClickTime()`（文档「GetDoubleClickTime」）：默认 500 毫秒，SetDoubleClickTime 改（ADR 0291）
    pub(super) fn double_click_time(&self, _: &Arguments) -> Status {
        Status(self.double_click.load(Ordering::Relaxed))
    }
}
