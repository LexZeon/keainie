// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0325：每个 Windows 进程自己持有的 Mac 菜单栏按钮。
use super::*;

#[derive(Clone, Default)]
pub(crate) struct Item {
    pub token: u64,
    pub tip: Vec<u16>,
    pub pixels: Option<Arc<Vec<u32>>>,
}

// AppKit「NSStatusBar」「NSStatusItem」：自己留一份，移走再放掉。
// 只有主线程用这些地址。向 AppKit 发消息以前就放掉表的借用。
use std::cell::{Cell, RefCell};
struct Button {
    token: u64,
    status: Id,
    window: Id,
}
thread_local! {
    static BUTTONS:RefCell<Vec<Button>>=const {RefCell::new(Vec::new())};
    static REVISION:Cell<u64>=const {Cell::new(0)};
}

pub(super) fn owns(window: Id) -> bool {
    !window.is_null() && BUTTONS.with_borrow(|buttons| buttons.iter().any(|b| b.window == window))
}

pub(crate) fn show(revision: u64, items: Vec<Item>) {
    if headless() {
        return;
    }
    // 安全：所有 AppKit 调用都在主线程，快照不带程序的指针。
    on_main(move |runtime| unsafe {
        if revision <= REVISION.get() {
            return;
        }
        REVISION.set(revision);
        if items.is_empty() && BUTTONS.with_borrow(Vec::is_empty) {
            return;
        }
        launch(runtime, false);
        let Some(target) = application_delegate(runtime) else { return };
        let bar = object(runtime, class(runtime, c"NSStatusBar"), c"systemStatusBar");
        let mut buttons = BUTTONS.take();
        buttons.retain(|entry| {
            if items.iter().any(|i| i.token == entry.token) {
                return true;
            }
            with_object(runtime, bar, c"removeStatusItem:", entry.status);
            object(runtime, entry.status, c"release");
            false
        });
        for item in items {
            let status = match buttons.iter().find(|b| b.token == item.token) {
                Some(b) => b.status,
                None => {
                    // NSSquareStatusItemLength
                    let make = send::<extern "C" fn(Id, Id, f64) -> Id>(runtime);
                    let status = make(bar, sel(runtime, c"statusItemWithLength:"), -2.);
                    let button = object(runtime, status, c"button");
                    if button.is_null() {
                        eprintln!("底座：没能建菜单栏按钮");
                        continue;
                    }
                    object(runtime, status, c"retain");
                    buttons.push(Button { token: item.token, status, window: object(runtime, button, c"window") });
                    with_integer(runtime, button, c"setTag:", item.token);
                    with_object(runtime, button, c"setTarget:", target);
                    with_object(runtime, button, c"setAction:", sel(runtime, c"keainieTray:"));
                    // NSControl.sendAction(on:)：左右键在松开时交给我们，双击看 NSEvent.clickCount。
                    let mask = (1 << event_type::LEFT_UP) | (1 << event_type::RIGHT_UP);
                    send::<extern "C" fn(Id, Id, u64) -> u64>(runtime)(button, sel(runtime, c"sendActionOn:"), mask);
                    status
                }
            };
            let button = object(runtime, status, c"button");
            let tip = if item.tip.is_empty() {
                std::ptr::null_mut()
            } else {
                send::<extern "C" fn(Id, Id, *const u16, usize) -> Id>(runtime)(
                    class(runtime, c"NSString"),
                    sel(runtime, c"stringWithCharacters:length:"),
                    item.tip.as_ptr(),
                    item.tip.len(),
                )
            };
            with_object(runtime, button, c"setToolTip:", tip);
            let image = item
                .pixels
                .and_then(|pixels| {
                    let p =
                        cursor::Picture { width: 36, height: 36, hot: (0, 0), pixels: Arc::unwrap_or_clone(pixels) };
                    cursor::image(runtime, &p, Point { x: 18., y: 18. })
                })
                .unwrap_or(std::ptr::null_mut());
            with_object(runtime, button, c"setImage:", image);
            object(runtime, image, c"release");
        }
        BUTTONS.set(buttons);
    });
}

/// NSStatusBarButton 的 action。在按钮下沿取锚点，菜单不盖住菜单栏（AppKit「NSView」「NSWindow」）。
pub(super) extern "C" fn clicked(_: Id, _: Id, sender: Id) {
    use crate::mac_input::{deliver, MacInput, TrayButton};
    let Some(runtime) = runtime() else { return };
    // 安全：AppKit 在主线程上叫。没有鼠标事件的动作（键盘等）也能用按钮的位置。
    unsafe {
        let app = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
        let event = object(runtime, app, c"currentEvent");
        let number = send::<extern "C" fn(Id, Id) -> u64>(runtime);
        let button = match number(event, sel(runtime, c"type")) {
            event_type::RIGHT_UP | event_type::RIGHT_DOWN => TrayButton::Right,
            event_type::LEFT_UP | event_type::LEFT_DOWN if number(event, sel(runtime, c"clickCount")) == 2 => {
                TrayButton::Double
            }
            _ => TrayButton::Left,
        };
        let token = number(sender, sel(runtime, c"tag"));
        let bounds = answer_rect(runtime, sender, c"bounds");
        let lower = if answer_bool(runtime, sender, c"isFlipped") { bounds.height } else { 0. };
        let at = Point { x: bounds.x + bounds.width / 2., y: bounds.y + lower };
        let at = send::<extern "C" fn(Id, Id, Point, Id) -> Point>(runtime)(
            sender,
            sel(runtime, c"convertPoint:toView:"),
            at,
            std::ptr::null_mut(),
        );
        let at = send::<extern "C" fn(Id, Id, Point) -> Point>(runtime)(
            object(runtime, sender, c"window"),
            sel(runtime, c"convertPointToScreen:"),
            at,
        );
        let (x, y) = windows_point(runtime, at);
        activate_app(runtime, app);
        deliver(MacInput::Tray { token, button, x: x.floor() as i32, y: y.ceil() as i32 });
    }
}
