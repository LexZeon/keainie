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
        let (origin, mut limit, window) = if hdc == 0 {
            ((0, 0), base_nt::monitor::EVERYWHERE, 0)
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
            limit = base_nt::paint::intersect(&limit, &clip);
        }
        // 窗口 DC 的原点、裁剪和 monitor_dc 都用窗口表的坐标，只有桌面 DC 用调用者的屏幕坐标。
        let monitors = if window == 0 {
            self.caller_monitors()
        } else {
            crate::display::monitors_at(self.window_scale(window.into()))
        };
        for (index, rect) in base_nt::monitor::enumerate(&monitors, origin, limit) {
            // 给了 DC 的：回调收到的是另一个 DC，只画在这个显示器和程序的 DC 交出来的那块（`Window/dm_enum_window_dc` 的 hdc_same=0）
            let given = if hdc == 0 {
                None
            } else {
                // 交集在原显示器内，加回原点后四条边一定能装进 LONG。
                let screen = base_nt::metrics::Rect {
                    left: (i64::from(rect.left) + origin.0) as i32,
                    top: (i64::from(rect.top) + origin.1) as i32,
                    right: (i64::from(rect.right) + origin.0) as i32,
                    bottom: (i64::from(rect.bottom) + origin.1) as i32,
                };
                self.monitor_dc(hdc, screen)
            };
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
    /// shcore 换成 HRESULT（[`base_nt::monitor::dpi_for`]，真 Windows 的 `Window/dm_dpi_*`）。有效 DPI 看感知（ADR 0331）
    pub(super) fn dpi_for_monitor(&self, a: &Arguments) -> Status {
        let (handle, kind, x, y) = (a.get(0), a.get(1) as u32, a.get(2), a.get(3));
        let map = crate::display::layout();
        let index = base_nt::monitor::index(handle, map.scales.len());
        let known = index.is_some();
        let dpi =
            if self.physical_desktop() { index.map_or(96, |i| 96 * map.scales[i] as u32) } else { self.caller_dpi() };
        let (write, error) = base_nt::monitor::dpi_for(kind, x != 0 && y != 0, known, dpi);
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

    /// 文档「LogicalToPhysicalPointForPerMonitorDPI」「PhysicalToLogicalPointForPerMonitorDPI」：
    /// 以指定窗口的感知为准，不随调用者切换。只改 POINT。
    pub(super) fn monitor_point(&self, a: &Arguments, physical: bool) -> Status {
        let Some(ctx) = self.windows.see(a.get(0), |w| w.dpi_context) else {
            return Status(0);
        };
        let (window, screen) = (crate::display::scale_for(ctx), crate::display::backing_scale());
        let (from, to) = if physical { (window, screen) } else { (screen, window) };
        let mut point = [0; 8];
        if !self.memory.read(a.get(1), &mut point) {
            return Status(0);
        }
        if crate::display::dynamic() {
            if !dpi::per_screen(ctx) {
                let v = |i: usize| i32::from_le_bytes(point[i..i + 4].try_into().unwrap_or_default());
                let (x, y) = crate::display::layout().mouse((v(0), v(4)), window, physical);
                point[..4].copy_from_slice(&x.to_le_bytes());
                point[4..].copy_from_slice(&y.to_le_bytes());
            }
            return Status(self.memory.write(a.get(1), &point).into());
        }
        for bytes in point.as_chunks_mut::<4>().0 {
            *bytes = base_nt::metrics::in_scale(i32::from_le_bytes(*bytes), from, to).to_le_bytes();
        }
        Status(self.memory.write(a.get(1), &point).into())
    }

    /// `NtUserEnumDisplaySettings(设备名, 第几种, DEVMODEW 放在哪, 标志)`（文档「EnumDisplaySettingsW」）：设备名是 NULL 的是主显示器，
    /// 不然照 `\\.\DISPLAY` 加号（大小写不管）找；填 188 个字节（[`base_nt::monitor::devmode`]，真 Windows 的 `Window/dm_settings_*`，
    /// 程序给的 dmSize 是 0 也填）。名字不认得、第几种没有答 FALSE，不设错误码
    pub(super) fn enum_display_settings(&self, a: &Arguments) -> Status {
        let (name_at, mode, at) = (a.get(0), a.get(1) as u32, a.get(2));
        let monitors = crate::display::modes();
        // user32 把 NULL 换成长度 0 的 UNICODE_STRING 交过来
        let name = if name_at == 0 { Some(Vec::new()) } else { self.unicode_string(name_at).ok() };
        let index = name.and_then(|name| base_nt::monitor::named(&String::from_utf16_lossy(&name), monitors.len()));
        let Some(index) = index else { return Status(0) };
        let hertz = crate::display::refresh_rates().get(index).copied().unwrap_or(60);
        match base_nt::monitor::devmode(&monitors[index], index, mode, hertz) {
            Some(mut d) => {
                // 文档「DEVMODEW」的 dmLogPixels 是逻辑 DPI，Window/dm_settings_* 只有当前模式填它。
                if mode == base_nt::monitor::ENUM_CURRENT_SETTINGS {
                    d[166..168].copy_from_slice(&(self.caller_dpi() as u16).to_le_bytes());
                }
                Status(u32::from(self.memory.write(at, &d)))
            }
            None => Status(0),
        }
    }

    /// `NtUserSetProcessDpiAwarenessContext(上下文, 0)`（文档「SetProcessDpiAwarenessContext」，真 Windows 的 `Window/dm_awareness_*`）：
    /// 不合法的答 FALSE、错误码 87；设过了（只能设一次）答 FALSE、错误码 5。底座和借来的 user32 用同一个系统 DPI
    pub(super) fn set_process_dpi_context(&self, a: &Arguments) -> Status {
        let context = a.get(0) as u32;
        // 微软「DPI_AWARENESS_CONTEXT」：清单也可以明确声明不感知，此时只认 96。
        let scale = crate::display::scale_for(context);
        if !base_nt::monitor::valid_dpi_context(context, 96 * scale as u32) {
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        if self.dpi_context.compare_exchange(0, context, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            self.set_last_error(5);
            return Status(0);
        }
        self.apply_process_dpi(context, scale);
        Status(1)
    }

    /// 微软 SetParent，farchild 的 dpi/before 和 dpi/after：重置子进程默认值，已经建好的孩子也跟着换。
    pub(super) fn inherit_dpi(&self, child: u32, parent: u32) {
        if parent == 0 || self.windows.has_block(parent.into()) {
            return;
        }
        let Some(p) = self.windows.raw_card(parent.into()).filter(|p| !p.mixed_host && p.dpi_context != 0) else {
            return;
        };
        let context = p.dpi_context;
        let scale = p.scale.clamp(1, 2);
        if self.process_context() != context {
            self.dpi_context.store(context, Ordering::Relaxed);
            self.apply_process_dpi(context, crate::display::scale_for(context));
        }
        if self.windows.with(child.into(), |w| {
            w.follows_process = true;
            w.declare_dpi(context, scale)
        }) == Some(true)
        {
            self.forget_canvas(child);
            self.sync_paint(child);
        }
    }

    fn apply_process_dpi(&self, context: u32, scale: i32) {
        base_nt::metrics::set_process_scale(scale);
        // HiDpi/4～6：不能只改进程默认值。先更新窗口牌，退出窗口表再碰画面和队列。
        for hwnd in self.windows.declare_dpi(context, scale) {
            self.forget_canvas(hwnd);
            let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
            if let Some(mac) = mac {
                mac.set_scale(scale);
                self.dress(hwnd);
            }
            self.sync_paint(hwnd);
        }
    }

    /// `NtUserGetDoubleClickTime()`（文档「GetDoubleClickTime」）：默认 500 毫秒，SetDoubleClickTime 改（ADR 0291）
    pub(super) fn double_click_time(&self, _: &Arguments) -> Status {
        Status(self.double_click.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use crate::display;

    // ADR 0331、0339。每轮另开进程，不能让别的测试预热过的桌面遮住启动时的查询。
    // 同一批进程各自第一次读，退出后再换主屏、改分辨率、拔副屏。没有共享写入或监听者。
    #[test]
    fn startup_without_a_display_query() -> std::io::Result<()> {
        const CASE: &str = "KEAINIE_TEST_STARTUP_DESKTOP";
        let Ok(config) = std::env::var(CASE) else {
            let test = "calls::monitor::tests::startup_without_a_display_query";
            let start = |config| {
                std::process::Command::new(std::env::current_exe()?)
                    .args(["--exact", test])
                    .env("KEAINIE_BASE_HEADLESS", "1")
                    .env_remove("KEAINIE_BASE_SCALE")
                    .env("KEAINIE_BASE_TEST_DISPLAYS", config)
                    .env("KEAINIE_BASE_STAGE", std::env::temp_dir())
                    .env(CASE, config)
                    .stdout(std::process::Stdio::piped())
                    .spawn()
            };
            for pair in [["1,2", "2,1"], ["wide", "2"]] {
                let children = pair.map(start);
                for child in children {
                    let out = child?.wait_with_output()?;
                    let log = String::from_utf8_lossy(&out.stdout);
                    assert!(out.status.success() && log.contains(test), "{log}");
                }
            }
            return Ok(());
        };
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.set_wine_checked(true);
        assert!(calls.place_gdi().is_ok());
        assert!(!display::queried());
        assert_eq!(calls.set_process_dpi_context(&Arguments::over(&[crate::wine::DPI_UNAWARE.into(), 0])), Status(1));
        assert!(!display::queried(), "清单明确说不感知也不必读屏");
        let (dpi, width, count) = match config.as_str() {
            "1,2" => (96, 1000, 2),
            "2,1" => (192, 1000, 2),
            "wide" => (192, 1200, 2),
            _ => (192, 1200, 1),
        };
        let system = || calls.system_dpi_for_process(&Arguments::over(&[0]));
        assert_eq!(system(), Status(dpi));
        assert!(display::queried());
        let screen = display::points();
        assert_eq!((screen.primary.width(), screen.monitors), (width, count));
        // ADR 0339：显示配置通知到达后，老进程的系统 DPI 不跟主屏一起换。
        assert!(display::stage_layout(if dpi == 96 { "2" } else { "1,2" }).is_some());
        assert_ne!(display::layout().scales[0] as u32 * 96, dpi);
        assert_eq!(system(), Status(dpi));
        // ADR 0339：唤醒时重读替身。屏幕醒来再查一次，不换掉窗口过程仍在用的快照。
        assert_eq!(display::refresh(), Some(true));
        assert_eq!(display::points(), screen);
        let saved = display::layout();
        assert_eq!(display::refresh(), Some(false));
        assert!(std::sync::Arc::ptr_eq(&saved, &display::layout()));
        assert_eq!(system(), Status(dpi));
        Ok(())
    }
}
