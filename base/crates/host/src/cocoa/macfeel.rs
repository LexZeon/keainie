// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple「NSResponder.magnifyWithEvent:」「NSEvent.magnification」「NSApplication.effectiveAppearance」
//! 「NSWorkspace.openURL:」。Windows 一侧只借用现有按键和滚轮，网址不交给命令解释器。
use super::*;
use crate::mac_input::command;
use base_nt::registry::Key;
use std::sync::mpsc::{channel, Sender};

#[derive(Default)]
struct Pinch(f64);

impl Pinch {
    // 微软「WM_MOUSEWHEEL」的 WHEEL_DELTA。每累计 10% 送一格是本项目选的手感。
    fn turn(&mut self, amount: f64, phase: u64) -> i32 {
        // NSEventPhaseBegan、Cancelled、Ended；不把上次剩下的一点带进来。
        if phase & (1 | 16) != 0 {
            self.0 = 0.0;
        }
        if phase & 16 != 0 || !amount.is_finite() {
            return 0;
        }
        self.0 += amount.clamp(-1.0, 1.0) * 10.0;
        let ticks = self.0.trunc();
        self.0 = if phase & 8 != 0 { 0.0 } else { self.0 - ticks };
        ticks as i32 * 120
    }
}

// 安全：NSResponder 文档的 magnifyWithEvent:。只在内容视图收，不截全局手势。
pub(super) extern "C" fn magnify(_: Id, _: Id, event: Id) {
    thread_local! { static PINCH: std::cell::RefCell<Pinch> = std::cell::RefCell::new(Pinch::default()); }
    let Some(r) = runtime() else { return };
    let (change, phase) = unsafe {
        (
            send::<extern "C" fn(Id, Id) -> f64>(r)(event, sel(r, c"magnification")),
            send::<extern "C" fn(Id, Id) -> u64>(r)(event, sel(r, c"phase")),
        )
    };
    let delta = PINCH.with_borrow_mut(|p| p.turn(change, phase));
    if delta != 0 {
        command::send(command::keyboard(|k| k.zoom(delta)));
    }
}

unsafe extern "C" {
    /// 标题栏用不用深色：1 用、0 不用、-1 跟着系统
    pub(super) fn keainie_window_dark(window: super::Id, dark: i32);
    fn keainie_watch_appearance(tell: extern "C" fn(bool)) -> bool;
    fn keainie_open_link(text: Id) -> bool;
    fn keainie_edges(ids: *mut u32, sides: *mut [f64; 4], most: u32) -> u32;
}

static CHANGES: OnceLock<Sender<bool>> = OnceLock::new();

extern "C" fn changed(dark: bool) {
    if let Some(tx) = CHANGES.get() {
        let _ = tx.send(dark);
    }
}

fn apply(key: &Key, dark: bool) {
    // 微软的 UWPAppsUseLightTheme 约定，亮为 1、暗为 0。映射的是应用偏好；
    // 不改程序自己的颜色，不把 Mac 的外观当作用户写入的注册表改动。
    let name: Vec<u16> = "AppsUseLightTheme".encode_utf16().collect();
    let bytes = u32::from(!dark).to_le_bytes();
    let _ = key.set_value(&name, 4, &bytes);
}

// 按时区键的办法，等程序第一次打开才问主线程。以后 KVO 只往通道里送，
// 工作线程落在本进程的键上，RegNotifyChangeKeyValue 走原来的通知。
static PREFERENCE: OnceLock<Arc<Key>> = OnceLock::new();

#[cfg(target_arch = "x86_64")]
pub(crate) fn prepare(registry: &base_nt::registry::Registry, user: &str, time: u64) {
    if !headless() {
        if let Some(key) = registry.appearance_key(user, time) {
            let _ = PREFERENCE.set(key);
        }
    }
}

/// 每块屏的编号和 Mac 的菜单栏、程序坞占着的四边（左、上、右、下，多少点）。现在碰不了 AppKit 的答 None
pub(crate) fn edges() -> Option<Vec<(u32, [i32; 4])>> {
    const MOST: usize = 16;
    if !crate::main_thread::can_use_cocoa() {
        return None;
    }
    crate::main_thread::on_main(|| {
        runtime()?;
        let (mut ids, mut sides) = ([0u32; MOST], [[0f64; 4]; MOST]);
        // 安全：在主线程上，AppKit 装好了；两个数组都放得下 MOST 项
        let count = unsafe { keainie_edges(ids.as_mut_ptr(), sides.as_mut_ptr(), MOST as u32) } as usize;
        let whole = |sides: [f64; 4]| sides.map(|side| side.clamp(0.0, 4096.0).ceil() as i32);
        Some(ids.into_iter().zip(sides).take(count).map(|(id, sides)| (id, whole(sides))).collect())
    })
}

// Apple NSWindow.appearance 为 nil 时继承应用外观。只开窗口、不查设置的程序也要能收到变化。
pub(super) fn watch() {
    // 安全：首窗初始化在主线程，回调函数随进程有效。
    unsafe { keainie_displays(movement) }
    if let Some(key) = PREFERENCE.get() {
        opened(key);
    }
}

pub(crate) fn opened(key: &Arc<Key>) {
    if !PREFERENCE.get().is_some_and(|ours| Arc::ptr_eq(key, ours)) {
        return;
    }
    if CHANGES.get().is_some() {
        return;
    }
    let (tx, rx) = channel();
    if CHANGES.set(tx).is_ok() {
        if let Some(dark) = on_main(|_| unsafe { keainie_watch_appearance(changed) }) {
            apply(key, dark);
            let key = key.clone();
            let _ = std::thread::Builder::new().name("keainie-appearance".into()).spawn(move || {
                let mut previous = dark;
                for dark in rx {
                    if dark == previous {
                        continue;
                    }
                    previous = dark;
                    apply(&key, dark);
                    crate::mac_input::deliver(crate::mac_input::MacInput::Appearance);
                }
            });
        }
    }
}

// 补丁 0079 对接 ShellExecuteExW。NSURL 解析后还要复核一次 scheme 和 host。
pub(crate) const OPEN: u32 = 0x4b55_524c;

fn web(url: &str) -> bool {
    let Some((scheme, tail)) = url.split_once("://") else {
        return false;
    };
    let host = tail.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !host.is_empty()
        && !host.contains('@')
        && !url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '"')
}

pub(crate) fn open(url: String) -> bool {
    if headless() || !web(&url) {
        return false;
    }
    on_main(move |r| unsafe { keainie_open_link(pasteboard::string(r, &url)) }).unwrap_or(false)
}

// Apple FileManager.displayName(atPath:)。只在 AppKit 已装进来时问，命令行查卷无需启动 AppKit。
pub(crate) fn folder_name(path: &std::path::Path) -> Option<String> {
    if RUNTIME.get().is_some_and(Option::is_some) && !headless() {
        let path = path.to_str()?.to_owned();
        if let Some(name) = on_main(move |r| unsafe {
            let fm = object(r, class(r, c"NSFileManager"), c"defaultManager");
            pasteboard::text_of(r, with_object(r, fm, c"displayNameAtPath:", pasteboard::string(r, &path)))
        })
        .flatten()
        .filter(|s| !s.is_empty())
        {
            return Some(name);
        }
    }
    Some(path.file_name()?.to_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_is_paired_and_fractional() {
        let mut p = Pinch::default();
        assert_eq!(p.turn(0.05, 1), 0);
        assert_eq!(p.turn(0.06, 4), 120);
        assert_eq!(p.turn(-0.15, 4), -120);
        assert_eq!(p.turn(0.0, 16), 0);
        assert_eq!(p.turn(0.09, 1), 0);
        assert_eq!(p.turn(0.0, 8), 0);
        assert_eq!(p.turn(0.02, 1), 0);
    }

    #[test]
    fn appearance_is_an_application_preference() -> Result<(), base_nt::Status> {
        let user = "S-1-5-21-1";
        let registry = base_nt::registry::Registry::new(user);
        let key = registry.appearance_key(user, 123).ok_or(base_nt::Status::OBJECT_NAME_NOT_FOUND)?;
        let name = "AppsUseLightTheme".encode_utf16().collect::<Vec<_>>();
        for (dark, light) in [(true, 0u32), (false, 1), (true, 0)] {
            apply(&key, dark);
            assert_eq!(key.value(&name)?, (4, light.to_le_bytes().to_vec()));
        }
        Ok(())
    }

    #[test]
    fn only_web_links_reach_the_workspace() {
        for good in ["https://example.org/中文?x=a&b=c#d", "HTTP://[::1]:90/", "https://example.org/a%20b"] {
            assert!(web(good));
        }
        for bad in [
            "https://",
            "https:///x",
            "http://?a",
            "https://a@b/",
            "file:///tmp/a",
            "javascript:abc",
            "mailto:a",
            "app:foo",
            "https://a\\b",
            "http://a\nb",
            "https://a\" --test",
        ] {
            assert!(!web(bad));
        }
    }
}

unsafe extern "C" {
    fn keainie_displays(tell: extern "C" fn(Id, f64, f64, f64, f64));
}

thread_local! { pub(super) static PLACING:std::cell::Cell<bool>=const {std::cell::Cell::new(false)}; }

/// Apple「NSWindow.didMoveNotification、didResizeNotification」：位置和尺寸一起交，过滤本程序 setFrame 的回声。
extern "C" fn movement(window: Id, x: f64, y: f64, width: f64, height: f64) {
    use crate::mac_input::{deliver, MacInput};
    if window.is_null() {
        deliver(MacInput::Displays);
    } else if !PLACING.get() {
        let Some(r) = runtime() else { return };
        let (dx, dy) = crate::display::shown_at();
        // 安全：通知在 AppKit 主线程交付。保留半点，队列处理时才知道窗口当前的单位。
        let top = unsafe { main_screen_height(r) } - y - dy;
        let half = |v: f64| (v * 2.).round() as i32;
        let (left, top) = (half(x - dx), half(top));
        let (width, height) = (half(width), half(height));
        if width > 0 && height > 0 {
            let area = base_nt::metrics::Rect {
                left,
                top,
                right: left.saturating_add(width),
                bottom: top.saturating_add(height),
            };
            deliver(MacInput::Frame { window: window as usize, area });
        }
    }
}

// Apple NSAlert.beginSheetModalForWindow:completionHandler:。主线程不查 Windows 队列，
// 输入线程不等表单。主线程接手前窗口已经撤掉的，不再为它开表单。
unsafe extern "C" {
    fn keainie_ask_hung(
        window: Id,
        hwnd: u32,
        since: u64,
        title: Id,
        detail: Id,
        wait: Id,
        end: Id,
        rtl: bool,
        finish: extern "C" fn(Id, u32, u64),
    );
    fn keainie_hung_event(event: Id) -> bool;
}

pub(super) unsafe fn hung_event(event: Id) -> bool {
    keainie_hung_event(event)
}

pub(crate) fn ask_hung(window: Arc<Window>, hwnd: u32, since: u64) {
    use crate::texts::say;
    extern "C" fn finish(window: Id, hwnd: u32, since: u64) {
        crate::mac_input::deliver(crate::mac_input::MacInput::EndHung { window: window as usize, hwnd, since });
    }
    let mac = Arc::downgrade(&window);
    let labels = [say!("base.hung.title"), say!("base.hung.detail"), say!("base.hung.wait"), say!("base.hung.end")];
    crate::main_thread::later(move || {
        let Some(window) = mac.upgrade() else { return };
        // 安全：只在主线程拿窗口地址。AppKit 在返回前持有表单和文字。
        on_main(move |r| unsafe {
            let [title, detail, wait, end] = labels.map(|s| pasteboard::string(r, &s));
            keainie_ask_hung(window.window(), hwnd, since, title, detail, wait, end, crate::texts::rtl(), finish);
        });
    });
}
