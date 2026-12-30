// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSApplicationDelegate.applicationDockMenu:、NSMenuItem、NSWindow.isMiniaturized、
//! 《Mac 键盘快捷键》。菜单保留窗口对象和完整句柄，标题相同也分得开。
use super::*;
use crate::mac_input::{deliver, MacInput};

pub(super) unsafe fn install(r: &Runtime, class: Id) {
    (r.add_method)(class, sel(r, c"applicationDockMenu:"), menu as *const c_void, c"@@:@".as_ptr());
    (r.add_method)(class, sel(r, c"keainieChoose:"), choose as *const c_void, c"v@:@".as_ptr());
}

extern "C" fn menu(delegate: Id, _: Id, app: Id) -> Id {
    let Some(r) = runtime() else { return std::ptr::null_mut() };
    let list = crate::calls::dock::items();
    if list.is_empty() {
        return std::ptr::null_mut();
    }
    unsafe {
        let menu = object(r, object(r, class(r, c"NSMenu"), c"new"), c"autorelease");
        // Apple NSMenu.userInterfaceLayoutDirection。标题由程序提供，保持原样。
        with_integer(r, menu, c"setUserInterfaceLayoutDirection:", crate::texts::rtl().into());
        let key = object(r, app, c"keyWindow");
        let empty = pasteboard::string(r, "");
        for entry in list {
            let window = entry.mac.window();
            let mut title = object(r, window, c"title");
            if pasteboard::text_of(r, title).is_none_or(|s| s.is_empty()) {
                title = object(r, object(r, class(r, c"NSProcessInfo"), c"processInfo"), c"processName");
            }
            let item = send::<extern "C" fn(Id, Id, Id, Id, Id) -> Id>(r)(
                menu,
                sel(r, c"addItemWithTitle:action:keyEquivalent:"),
                title,
                sel(r, c"keainieChoose:"),
                empty,
            );
            with_object(r, item, c"setTarget:", delegate);
            with_object(r, item, c"setRepresentedObject:", window);
            with_integer(r, item, c"setTag:", entry.hwnd.into());
            if key == window {
                with_integer(r, item, c"setState:", 1);
            }
        }
        menu
    }
}

extern "C" fn choose(_: Id, _: Id, sender: Id) {
    let Some(r) = runtime() else { return };
    let (hwnd, window) = unsafe {
        (
            send::<extern "C" fn(Id, Id) -> u64>(r)(sender, sel(r, c"tag")) as u32,
            object(r, sender, c"representedObject"),
        )
    };
    if crate::calls::dock::items().iter().any(|i| i.hwnd == hwnd && i.mac.window() == window) {
        deliver(MacInput::Choose(hwnd));
    }
}

// 按句柄的固定次序绕一圈，不能按会跟着激活改变的前后次序排。
fn next(list: &[u32], current: Option<u32>, back: bool) -> Option<u32> {
    let index = current.and_then(|h| list.iter().position(|i| *i == h));
    match index {
        Some(i) if back => list.get(i.wrapping_sub(1)).or_else(|| list.last()),
        Some(i) => list.get(i + 1).or_else(|| list.first()),
        None if back => list.last(),
        None => list.first(),
    }
    .copied()
    .filter(|n| Some(*n) != current)
}

pub(super) unsafe fn cycle(r: &Runtime, app: Id, back: bool) {
    let key = object(r, app, c"keyWindow");
    let mut current = None;
    let mut list = vec![];
    for i in crate::calls::dock::items() {
        if i.minimized || answer_bool(r, i.mac.window(), c"isMiniaturized") {
            continue;
        }
        if i.mac.window() == key {
            current = Some(i.hwnd)
        }
        list.push(i.hwnd);
    }
    if let Some(hwnd) = next(&list, current, back) {
        deliver(MacInput::Choose(hwnd))
    }
}

#[test]
fn cycles_all_and_wraps_both_ways() {
    let all = [11, 22, 33];
    assert_eq!(all.map(|i| next(&all, Some(i), false)), [Some(22), Some(33), Some(11)]);
    assert_eq!(all.map(|i| next(&all, Some(i), true)), [Some(33), Some(11), Some(22)]);
    assert_eq!(next(&[11], Some(11), false), None);
    assert_eq!(next(&[], None, true), None);
}
