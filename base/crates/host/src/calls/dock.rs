// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 Window Styles、Extended Window Styles、ShowWindow、SetForegroundWindow。
//! 只认当前进程自己的顶层窗口。菜单打开后窗口可能被关、被禁用，取消息时再查一次。
use super::*;
use crate::cocoa::Window;
use base_nt::window::{WS_CHILD, WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MINIMIZE, WS_VISIBLE};
use std::sync::OnceLock;

pub(crate) struct Item {
    pub hwnd: u32,
    pub mac: Arc<Window>,
    pub minimized: bool,
}

type List = Box<dyn Fn() -> Vec<Item> + Send + Sync>;
static LIST: OnceLock<List> = OnceLock::new();

pub(crate) fn items() -> Vec<Item> {
    LIST.get().map_or_else(Vec::new, |list| list())
}

fn eligible(style: u32, ex: u32) -> bool {
    style & (WS_VISIBLE | WS_CHILD | WS_DISABLED) == WS_VISIBLE && ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn start<H: Host<File = crate::files::MacFile>, P: ThisProcess>(calls: &Arc<Calls<H, P>>)
where
    Calls<H, P>: Send + Sync + 'static,
{
    if crate::cocoa::headless() {
        return;
    }
    let weak = Arc::downgrade(calls);
    let _ = LIST.set(Box::new(move || {
        let Some(calls) = weak.upgrade() else { return vec![] };
        // 正在建窗口的线程可能在等主线程，不能在程序坞回调里等它。
        let Ok(map) = calls.cocoa.try_lock() else { return vec![] };
        let entries: Vec<_> = map.iter().map(|(&h, w)| (h, w.clone())).collect();
        drop(map);
        let mut items: Vec<_> = entries
            .into_iter()
            .filter_map(|(hwnd, mac)| {
                let style = calls.dock_style(hwnd)?;
                Some(Item { hwnd, mac, minimized: style & WS_MINIMIZE != 0 })
            })
            .collect();
        items.sort_by_key(|i| i.hwnd);
        items
    }));
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn dock_style(&self, hwnd: u32) -> Option<u32> {
        self.windows.with(hwnd.into(), |w| {
            (w.parent == 0
                && !w.message
                && w.desktop == base_nt::winstation::INPUT_DESKTOP
                && eligible(w.style, w.ex_style))
            .then_some(w.style)
        })?
    }

    pub(super) fn choose_window(&self, hwnd: u32) {
        if !self.owns(hwnd) {
            return;
        }
        let Some(style) = self.dock_style(hwnd) else { return };
        if style & WS_MINIMIZE != 0 {
            self.show(hwnd, style, base_nt::zoom::SW_RESTORE);
        }
        if self.dock_style(hwnd).is_none() {
            return;
        }
        self.input.desk().unlock();
        if self.set_foreground(hwnd) && self.input.foreground() == hwnd {
            let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
            if let Some(mac) = mac {
                mac.minimize(false);
                mac.bring_forward();
            }
        }
    }
}

#[test]
fn hidden_disabled_and_tools_stay_out() {
    assert!(eligible(WS_VISIBLE | WS_MINIMIZE, 0));
    assert!(!eligible(WS_VISIBLE | WS_DISABLED, 0));
    assert!(!eligible(WS_VISIBLE | WS_CHILD, 0));
    assert!(!eligible(0, 0));
    assert!(!eligible(WS_VISIBLE, WS_EX_TOOLWINDOW));
    assert!(!eligible(WS_VISIBLE, WS_EX_NOACTIVATE));
}
