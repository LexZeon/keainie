// SPDX-License-Identifier: LGPL-2.1-or-later
//! AppKit「NSDraggingDestination」「NSDraggingInfo」「NSView.registerForDraggedTypes」。
//! 只登记内容视图，子视图（包括 Metal 的）下面是哪扇 Windows 窗口由底座找。

use super::*;
use crate::calls::file_drop::{ask, Files};

// NSDragOperation 和 DROPEFFECT 的位不同。Generic 照 Wine 的 winemac.drv/event.c。
const COPY: u64 = 1;
const LINK: u64 = 2;
const GENERIC: u64 = 4;
const MOVE: u64 = 16;

fn effects(mask: u64) -> u32 {
    u32::from(mask & (COPY | GENERIC) != 0)
        | (u32::from(mask & MOVE != 0) << 1)
        | (u32::from(mask & (LINK | GENERIC) != 0) << 2)
}

fn operation(mask: u64, effect: u32) -> u64 {
    [(4, LINK), (1, COPY), (2, MOVE), (5, GENERIC)]
        .into_iter()
        .find(|&(e, m)| effect & e != 0 && mask & m != 0)
        .map_or(0, |(_, m)| m)
}

// NSDraggingInfo 和 NSDraggingSource 共用现有的屏幕换算。
pub(super) unsafe fn point(r: &Runtime, screen: Point) -> (i32, i32) {
    let (x, y) = windows_point(r, screen);
    (x.floor() as i32, y.floor() as i32)
}

// 安全：主线程上，info 在这次回调返回前可用。draggingLocation 是目的窗口的基坐标。
unsafe fn update(info: Id, release: bool) -> u64 {
    let Some(r) = runtime() else { return 0 };
    let window = object(r, info, c"draggingDestinationWindow");
    let mask = send::<extern "C" fn(Id, Id) -> u64>(r)(info, sel(r, c"draggingSourceOperationMask"));
    if window.is_null() || effects(mask) == 0 {
        return ask(None).into();
    }
    let p = send::<extern "C" fn(Id, Id) -> Point>(r)(info, sel(r, c"draggingLocation"));
    let screen = send::<extern "C" fn(Id, Id, Point) -> Point>(r)(window, sel(r, c"convertPointToScreen:"), p);
    let at = point(r, screen);
    // NSEventModifierFlagShift、Control、Option；拖进来的时候程序未必收到过按键。
    let flags = send::<extern "C" fn(Id, Id) -> u64>(r)(class(r, c"NSEvent"), sel(r, c"modifierFlags"));
    let keys = ((flags >> 17) as u32 & 3) << 2 | ((flags >> 19) as u32 & 1) << 5;
    let effect = incoming::send_item(
        r,
        info,
        Files {
            at,
            window: Some(window as usize),
            paths: vec![],
            content: None,
            allowed: effects(mask),
            keys: Some(keys),
            release,
        },
    );
    operation(mask, effect)
}

extern "C" fn over(_: Id, _: Id, info: Id) -> u64 {
    // 安全：NSDraggingDestination 的 draggingEntered: 和 draggingUpdated:。
    unsafe { update(info, false) }
}
extern "C" fn leave(_: Id, _: Id, _: Id) {
    incoming::clear();
    ask(None);
}
extern "C" fn perform(_: Id, _: Id, info: Id) -> bool {
    // 安全：NSDraggingDestination 的 performDragOperation:。
    unsafe { update(info, true) != 0 }
}

/// 安全：建窗口的主线程。窗口持有内容视图。
pub(super) unsafe fn install(r: &Runtime, window: Id, bounds: Rect) -> Id {
    static VIEW: OnceLock<usize> = OnceLock::new();
    let class_id = *VIEW.get_or_init(|| {
        let view = (r.allocate_class)(class(r, c"NSView"), c"KeainieFileView".as_ptr(), 0);
        if view.is_null() {
            return 0;
        }
        let boolean = if cfg!(target_arch = "x86_64") { c"c@:@" } else { c"B@:@" };
        for (name, imp, encoding) in [
            (c"magnifyWithEvent:", macfeel::magnify as *const c_void, c"v@:@"),
            (c"draggingEntered:", over as *const c_void, c"Q@:@"),
            (c"draggingUpdated:", over as *const c_void, c"Q@:@"),
            (c"draggingExited:", leave as *const c_void, c"v@:@"),
            (c"draggingEnded:", leave as *const c_void, c"v@:@"),
            (c"performDragOperation:", perform as *const c_void, boolean),
        ] {
            if !(r.add_method)(view, sel(r, name), imp, encoding.as_ptr()) {
                return 0;
            }
        }
        (r.register_class)(view);
        view as usize
    }) as Id;
    if !class_id.is_null() {
        let view = send::<extern "C" fn(Id, Id, Rect) -> Id>(r)(
            object(r, class_id, c"alloc"),
            sel(r, c"initWithFrame:"),
            bounds,
        );
        if !view.is_null() {
            with_object(r, window, c"setContentView:", view);
            incoming::register(r, view);
            object(r, view, c"release");
        }
    }
    object(r, window, c"contentView")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_offered_operation() {
        assert_eq!(effects(COPY | MOVE | LINK), 7);
        assert_eq!(operation(COPY, 2), 0);
        assert_eq!(operation(MOVE, 2), MOVE);
        assert_eq!(operation(LINK, 4), LINK);
        assert_eq!(operation(GENERIC, 1), GENERIC);
        assert_eq!(operation(u64::MAX, 0), 0);
    }
}
