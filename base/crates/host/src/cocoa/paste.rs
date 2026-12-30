// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple《AppKit updates》2025 年 4 月、NSPasteboard.AccessBehavior：用户在系统认作
//! 粘贴的界面上发起操作，才有机会免提示。NSMenu.performKeyEquivalent: 接原来的
//! NSEvent，在标准 paste: 动作里读；不给异步的 Windows 消息假定一个免提示时限。
use super::*;

/// 安全：事件队列的主线程；event 是刚取到的 keyDown。没有实际事件时不调用。
pub(super) unsafe fn equivalent(r: &Runtime, event: Id) {
    if !matches!(pasteboard::board(), pasteboard::Board::General) {
        return;
    }
    let Some(target) = application_delegate(r) else { return };
    let menu = object(r, class(r, c"NSMenu"), c"new");
    // Apple NSMenu.userInterfaceLayoutDirection。标题由程序提供，保持原样。
    with_integer(r, menu, c"setUserInterfaceLayoutDirection:", crate::texts::rtl().into());
    let item = send::<extern "C" fn(Id, Id, Id, Id, Id) -> Id>(r)(
        menu,
        sel(r, c"addItemWithTitle:action:keyEquivalent:"),
        pasteboard::string(r, &crate::texts::say!("base.paste")),
        sel(r, c"paste:"),
        pasteboard::string(r, "v"),
    );
    with_object(r, item, c"setTarget:", target);
    send::<extern "C" fn(Id, Id, Id) -> u8>(r)(menu, sel(r, c"performKeyEquivalent:"), event);
    object(r, menu, c"release");
}

pub(super) extern "C" fn paste(_: Id, _: Id, _: Id) {
    crate::calls::clipboard::paste::remember();
}
