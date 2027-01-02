//! Mac 的窗口（ADR 0238，接 ADR 0234、ADR 0237）。
//!
//! - Cocoa 的东西只在 Mac 的主线程上碰：经 [`crate::main_thread::on_main`] 交过去，每件事包在自己的 autorelease pool 里。
//! - 头一回要窗口时才装 AppKit（不开窗口的程序不付那 17～56 毫秒，ADR 0234 量的）。
//! - 只用苹果公开的接口：Objective-C 运行时的 `objc_getClass`、`sel_registerName`、`objc_msgSend`（x86_64 上返回大结构的用
//!   `objc_msgSend_stret`），建子类的 `objc_allocateClassPair`、`class_addMethod`、`objc_registerClassPair`（`objc/runtime.h`），
//!   AppKit、QuartzCore 文档里的类和方法，CoreGraphics 的 `CGMainDisplayID`、`CGDisplayBounds`；
//!   窗口画面（ADR 0277）用 CoreGraphics 文档里的 `CGDataProviderCreateWithData`、`CGImageCreate` 做成 CGImage，
//!   交给 `CALayer.contents`（QuartzCore 文档写明可以是 CGImage），不直接给 IOSurface。
//! - 窗口、视图用点，画面用 Windows 像素（ADR 0331）；Windows 的屏幕坐标从主屏左上角往下算，Mac 的从左下角往上算。

use std::ffi::{c_char, c_void, CStr};
use std::sync::{Arc, OnceLock};

/// Objective-C 的对象（`id`）、选择子（`SEL`）、类
pub type Id = *mut c_void;

/// `CGRect` / `NSRect`：原点、大小，都是 `double`（64 位上）
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 装 AppKit 以后从 Objective-C 运行时、CoreGraphics 拿的函数
struct Runtime {
    get_class: unsafe extern "C" fn(*const c_char) -> Id,
    selector: unsafe extern "C" fn(*const c_char) -> Id,
    send: *const c_void,
    /// x86_64 上返回 32 字节的结构（`NSRect`）走这个；arm64 上没有，都走 `objc_msgSend`
    send_struct: *const c_void,
    main_display: unsafe extern "C" fn() -> u32,
    display_bounds: unsafe extern "C" fn(u32) -> Rect,
    /// 建子类（[`window_class`]）
    allocate_class: unsafe extern "C" fn(Id, *const c_char, usize) -> Id,
    add_method: unsafe extern "C" fn(Id, Id, *const c_void, *const c_char) -> bool,
    register_class: unsafe extern "C" fn(Id),
}

// 安全：只放函数的地址
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

/// 头一回要时装 AppKit（带上 Foundation、QuartzCore、CoreGraphics 和 Objective-C 运行时）。装不上答 None
static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
fn runtime() -> Option<&'static Runtime> {
    RUNTIME
        .get_or_init(|| {
            let appkit = c"/System/Library/Frameworks/AppKit.framework/AppKit";
            // 安全：路径以 0 结尾；装进来的一直不关
            if unsafe { libc::dlopen(appkit.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() {
                return None;
            }
            // 安全：名字以 0 结尾
            let find = |name: &CStr| unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            let send_struct = if cfg!(target_arch = "x86_64") { c"objc_msgSend_stret" } else { c"objc_msgSend" };
            let (get_class, selector, send, send_struct, main_display, display_bounds) = (
                find(c"objc_getClass"),
                find(c"sel_registerName"),
                find(c"objc_msgSend"),
                find(send_struct),
                find(c"CGMainDisplayID"),
                find(c"CGDisplayBounds"),
            );
            let (allocate_class, add_method, register_class) =
                (find(c"objc_allocateClassPair"), find(c"class_addMethod"), find(c"objc_registerClassPair"));
            let all =
                [get_class, selector, send, send_struct, main_display, display_bounds, allocate_class, add_method];
            if all.iter().chain([&register_class]).any(|f| f.is_null()) {
                return None;
            }
            trace_exceptions(find(c"objc_setExceptionPreprocessor"));
            // 安全：都是这几个公开函数，类型照苹果的头文件
            unsafe {
                Some(Runtime {
                    get_class: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char) -> Id>(get_class),
                    selector: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char) -> Id>(selector),
                    send,
                    send_struct,
                    main_display: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> u32>(main_display),
                    display_bounds: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> Rect>(
                        display_bounds,
                    ),
                    allocate_class: std::mem::transmute::<
                        *mut c_void,
                        unsafe extern "C" fn(Id, *const c_char, usize) -> Id,
                    >(allocate_class),
                    add_method: std::mem::transmute::<
                        *mut c_void,
                        unsafe extern "C" fn(Id, Id, *const c_void, *const c_char) -> bool,
                    >(add_method),
                    register_class: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id)>(register_class),
                })
            }
        })
        .as_ref()
}

/// 设了 `KEAINIE_BASE_OBJC_EXCEPTIONS` 时，Objective-C 抛异常以前打出名字、原因和调用栈（`objc/objc-exception.h` 的
/// `objc_setExceptionPreprocessor`）。查崩溃用（ADR 0307：外来的异常穿过底座时 Rust 只说 foreign exception，不说是什么）
fn trace_exceptions(set: *mut c_void) {
    if set.is_null() || std::env::var_os("KEAINIE_BASE_OBJC_EXCEPTIONS").is_none() {
        return;
    }
    extern "C" fn before(exception: Id) -> Id {
        let text = |name: &CStr| -> String {
            let Some(runtime) = runtime() else { return String::new() };
            // 安全：exception 是正在抛的 NSException，name、reason 答 NSString，UTF8String 答以 0 结尾的字
            unsafe {
                let string = object(runtime, exception, name);
                if string.is_null() {
                    return String::new();
                }
                let utf8 = send::<extern "C" fn(Id, Id) -> *const c_char>(runtime)(string, sel(runtime, c"UTF8String"));
                if utf8.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(utf8).to_string_lossy().into_owned()
                }
            }
        };
        eprintln!(
            "Objective-C 异常：{}：{}\n{}",
            text(c"name"),
            text(c"reason"),
            std::backtrace::Backtrace::force_capture()
        );
        exception
    }
    // 安全：照头文件，参数是 `id (*)(id)`
    unsafe {
        let set = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(extern "C" fn(Id) -> Id) -> *mut c_void>(set);
        set(before);
    }
}

/// 发一条消息。`F` 是照方法的参数、返回值写的 `extern "C" fn(Id, Id, …) -> …`
///
/// 安全：调用方保证 `F` 和这个方法真的类型对得上，对象活着，在主线程上（AppKit 的东西）
unsafe fn send<F: Copy>(runtime: &Runtime) -> F {
    debug_assert_eq!(size_of::<F>(), size_of::<*const c_void>());
    std::mem::transmute_copy::<*const c_void, F>(&runtime.send)
}

fn class(runtime: &Runtime, name: &CStr) -> Id {
    // 安全：名字以 0 结尾
    unsafe { (runtime.get_class)(name.as_ptr()) }
}

fn sel(runtime: &Runtime, name: &CStr) -> Id {
    // 安全：名字以 0 结尾
    unsafe { (runtime.selector)(name.as_ptr()) }
}

/// 不带参数、答一个对象（或者不答）的消息
///
/// 安全：同 [`send`]
unsafe fn object(runtime: &Runtime, target: Id, name: &CStr) -> Id {
    send::<extern "C" fn(Id, Id) -> Id>(runtime)(target, sel(runtime, name))
}

/// 带一个对象参数的
///
/// 安全：同 [`send`]
unsafe fn with_object(runtime: &Runtime, target: Id, name: &CStr, argument: Id) -> Id {
    send::<extern "C" fn(Id, Id, Id) -> Id>(runtime)(target, sel(runtime, name), argument)
}

/// 带一个 `BOOL` 参数的（x86_64 上是 signed char，arm64 上是 bool：都是一个字节的 0 或 1）
///
/// 安全：同 [`send`]
unsafe fn with_bool(runtime: &Runtime, target: Id, name: &CStr, argument: bool) {
    send::<extern "C" fn(Id, Id, bool)>(runtime)(target, sel(runtime, name), argument)
}

/// 带一个无符号整数参数的（`NSUInteger`、`NSInteger` 的枚举）
///
/// 安全：同 [`send`]
unsafe fn with_integer(runtime: &Runtime, target: Id, name: &CStr, argument: u64) {
    send::<extern "C" fn(Id, Id, u64)>(runtime)(target, sel(runtime, name), argument)
}

/// 答 `BOOL` 的
///
/// 安全：同 [`send`]
unsafe fn answer_bool(runtime: &Runtime, target: Id, name: &CStr) -> bool {
    send::<extern "C" fn(Id, Id) -> u8>(runtime)(target, sel(runtime, name)) != 0
}

/// 让这个程序到前台，不硬抢别的程序（ADR 0273）：macOS 14 起用 `activate`（AppKit 头文件 NSApplication.h：协作式，
/// 前台的程序让出来才成，不保证成）；以前的系统用 `activateIgnoringOtherApps:NO`（别的程序在前台时不抢）
///
/// 安全：在主线程上，`application` 是 NSApp
unsafe fn activate_app(runtime: &Runtime, application: Id) {
    let responds: extern "C" fn(Id, Id, Id) -> u8 = send(runtime);
    if responds(application, sel(runtime, c"respondsToSelector:"), sel(runtime, c"activate")) != 0 {
        object(runtime, application, c"activate");
    } else {
        with_bool(runtime, application, c"activateIgnoringOtherApps:", false);
    }
}

/// 前台这就换给 Mac 进程 `process` 的窗口：这个程序在 Mac 上也在前面的，让给它，再替它请一回到前面来（AppKit 文档「NSApplication」的
/// `yieldActivationToApplication:`、「NSRunningApplication」的 `activateFromApplication:options:`，都是 macOS 14 起；以前的系统不用让，
/// 它自己 [`activate_app`] 就成）。没让的，Mac 上还是这个程序在前面，用户接着打的字又进了这边；只让、等它自己请的，它没被用户点过的时候
/// 系统照样不理（two-fronts.py 头一回换就是）
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub fn yield_to(process: u32) {
    on_main(move |runtime| {
        // 安全：在主线程上；三个方法照 AppKit 文档「NSApplication」「NSRunningApplication」，进程号是 32 位的 pid_t
        unsafe {
            let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
            let (yields, responds) =
                (sel(runtime, c"yieldActivationToApplication:"), send::<extern "C" fn(Id, Id, Id) -> u8>(runtime));
            if !answer_bool(runtime, application, c"isActive")
                || responds(application, sel(runtime, c"respondsToSelector:"), yields) == 0
            {
                return;
            }
            let other = send::<extern "C" fn(Id, Id, i32) -> Id>(runtime)(
                class(runtime, c"NSRunningApplication"),
                sel(runtime, c"runningApplicationWithProcessIdentifier:"),
                process as i32,
            );
            if !other.is_null() {
                with_object(runtime, application, c"yieldActivationToApplication:", other);
                let me = object(runtime, class(runtime, c"NSRunningApplication"), c"currentApplication");
                send::<extern "C" fn(Id, Id, Id, u64) -> u8>(runtime)(
                    other,
                    sel(runtime, c"activateFromApplication:options:"),
                    me,
                    0,
                );
            }
        }
    });
}

/// 答 `NSRect` 的（`bounds`、`frame`）
///
/// 安全：同 [`send`]
unsafe fn answer_rect(runtime: &Runtime, target: Id, name: &CStr) -> Rect {
    std::mem::transmute_copy::<*const c_void, extern "C" fn(Id, Id) -> Rect>(&runtime.send_struct)(
        target,
        sel(runtime, name),
    )
}

/// 在主线程上做 `f`，包在一个 autorelease pool 里（主线程转的是 CFRunLoop，不是 `[NSApp run]`，没人替我们开 pool）。
/// 装不上 AppKit、主线程收工了答 None
fn on_main<R: Send + 'static>(f: impl FnOnce(&'static Runtime) -> R + Send + 'static) -> Option<R> {
    let runtime = runtime()?;
    if !crate::main_thread::can_use_cocoa() {
        return None;
    }
    Some(crate::main_thread::on_main(move || {
        // 安全：NSAutoreleasePool 是 Foundation 公开的类，new 和 drain 配对
        unsafe {
            let pool = object(runtime, class(runtime, c"NSAutoreleasePool"), c"new");
            let answer = f(runtime);
            object(runtime, pool, c"drain");
            answer
        }
    }))
}

/// ADR 0331：只有过 AppKit 边界才换成点，奇数像素留下半点。
fn pixels_per_point() -> f64 {
    f64::from(crate::display::input_scale())
}

/// 主屏多高（Mac 的点）：Windows 的 y 往下长，换成 Mac 的往上长要它
///
/// 安全：在主线程上（CoreGraphics 的这两个哪条线程都行）
unsafe fn main_screen_height(runtime: &Runtime) -> f64 {
    (runtime.display_bounds)((runtime.main_display)()).height
}

/// Windows 屏幕坐标里左上角 (`left`, `top`)、宽高 `width`×`height` 的一块，在 Mac 的屏幕坐标（AppKit 的，往上是正）里是哪一块。
/// Windows 的 (0, 0) 平常是主屏左上角，`KEAINIE_BASE_SHOW_ON` 时是另一块屏的（[`crate::display::shown_at`]，ADR 0295）
///
/// 安全：同 [`main_screen_height`]
unsafe fn mac_rect(runtime: &Runtime, left: f64, top: f64, width: f64, height: f64, s: f64) -> Rect {
    let (x, y) = crate::display::shown_at();
    bounded(Rect {
        x: x + left / s,
        y: main_screen_height(runtime) - (y + top / s) - height / s,
        width: width / s,
        height: height / s,
    })
}

/// 视图跟着父视图改大小：AppKit 文档「NSView」的 NSViewWidthSizable、NSViewHeightSizable
const FOLLOW_SIZE: u64 = 2 | 16;

/// 交给 AppKit 的窗口框最远到哪（点）：比任何屏幕都大得多，加上标题栏也远在 AppKit 要的 int 范围里
const MOST: f64 = (1u32 << 24) as f64;

/// 窗口框收进 ±[`MOST`]（ADR 0307）：AppKit 要求窗口框整个在 int 的范围里，不然抛 NSInternalInconsistencyException、
/// 穿过底座整个程序崩（7zFM 给了 CW_USEDEFAULT）。Windows 那边记的位置不动，只是 Mac 的窗口不会摆到那么远
fn bounded(rect: Rect) -> Rect {
    let size = |v: f64| if v.is_nan() { 1.0 } else { v.clamp(1.0, MOST) };
    let (width, height) = (size(rect.width), size(rect.height));
    let place = |v: f64, size: f64| if v.is_nan() { 0.0 } else { v.clamp(-MOST, MOST - size) };
    Rect { x: place(rect.x, width), y: place(rect.y, height), width, height }
}

/// Mac 的屏幕坐标（AppKit 的）里的一点在 Windows 屏幕坐标里是哪一点，[`mac_rect`] 反过来
///
/// 安全：同 [`main_screen_height`]
unsafe fn windows_point(runtime: &Runtime, at: Point) -> (f64, f64) {
    let (x, y) = crate::display::shown_at();
    let s = pixels_per_point();
    ((at.x - x) * s, (main_screen_height(runtime) - at.y - y) * s)
}

/// Windows 屏幕坐标的一点在 CoreGraphics 的全局坐标（主屏左上角是原点、往下是正）里是哪一点：造鼠标事件、摆光标用
fn global_point(x: f64, y: f64) -> Point {
    let (left, top) = crate::display::shown_at();
    let s = pixels_per_point();
    Point { x: left + x / s, y: top + y / s }
}

/// `NSWindowStyleMask` 的 Titled：有标题栏
pub const TITLED: u64 = 1;

/// Windows 的窗口样式换成 `NSWindowStyleMask`（ADR 0276；文档「Window Styles」，AppKit 文档「NSWindow.StyleMask」）：
/// 有标题栏（WS_CAPTION 两位都有）的 Titled；有窗口菜单（WS_SYSMENU）的有关闭按钮，再有 WS_MINIMIZEBOX 的有最小化按钮
/// （文档：最小化按钮要和 WS_SYSMENU 一起才有）；WS_THICKFRAME 的能拖大小。没标题栏的（弹出窗口、只有细边框、对话框边框的）
/// 不带 Mac 的边框（Borderless 是 0），客户区就是整个 Mac 窗口
pub fn style_mask(style: u32) -> u64 {
    use base_nt::window::*;
    const CLOSABLE: u64 = 2;
    const MINIATURIZABLE: u64 = 4;
    const RESIZABLE: u64 = 8;
    let mut mask = 0;
    if style & WS_CAPTION == WS_CAPTION {
        mask |= TITLED;
        if style & WS_SYSMENU != 0 {
            mask |= CLOSABLE;
            if style & WS_MINIMIZEBOX != 0 {
                mask |= MINIATURIZABLE;
            }
        }
    }
    if style & WS_THICKFRAME != 0 {
        mask |= RESIZABLE;
    }
    mask
}

/// 我们自己的 `NSWindow` 子类 `KeainieWindow`（ADR 0276），头一回要时建（在主线程上）：
/// - `canBecomeKeyWindow`、`canBecomeMainWindow` 答 YES：AppKit 默认没边框的窗口成不了 key 窗口，没边框的游戏窗口就收不到键盘；
/// - `windowShouldClose:`：点了关闭按钮。交给输入线程（[`crate::mac_input::MacInput::Close`]），由它给窗口的线程放一件
///   WM_SYSCOMMAND(SC_CLOSE)，关不关由程序定；这里一律答 NO，不等程序（程序卡住时 Mac 这边照样能点、能退）。
///   AppKit 文档「NSWindow performClose:」：窗口自己实现了 `windowShouldClose:` 也问它。
///
/// 建不了（运行时不给）答 NSWindow 本身
///
/// 安全：在主线程上
unsafe fn window_class(runtime: &Runtime) -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let base = class(runtime, c"NSWindow");
        let ours = (runtime.allocate_class)(base, c"KeainieWindow".as_ptr(), 0);
        if ours.is_null() {
            // 已经有同名的（不会：只建一次）或者建不了
            let existing = class(runtime, c"KeainieWindow");
            return if existing.is_null() { base as usize } else { existing as usize };
        }
        // 类型编码（`objc/runtime.h`、「Type Encodings」）：BOOL 在 x86_64 上是 signed char（c），arm64 上是 bool（B）
        let (yes, should_close) = if cfg!(target_arch = "x86_64") { (c"c@:", c"c@:@") } else { (c"B@:", c"B@:@") };
        let yes_fn: extern "C" fn(Id, Id) -> bool = answer_yes;
        let close_fn: extern "C" fn(Id, Id, Id) -> bool = should_close_window;
        (runtime.add_method)(ours, sel(runtime, c"canBecomeKeyWindow"), yes_fn as *const c_void, yes.as_ptr());
        (runtime.add_method)(ours, sel(runtime, c"canBecomeMainWindow"), yes_fn as *const c_void, yes.as_ptr());
        (runtime.add_method)(
            ours,
            sel(runtime, c"windowShouldClose:"),
            close_fn as *const c_void,
            should_close.as_ptr(),
        );
        (runtime.register_class)(ours);
        ours as usize
    }) as Id
}

/// `canBecomeKeyWindow`、`canBecomeMainWindow`：YES
extern "C" fn answer_yes(_window: Id, _selector: Id) -> bool {
    true
}

/// `windowShouldClose:`：交给 Windows 那边，答 NO（[`window_class`]）
extern "C" fn should_close_window(window: Id, _selector: Id, _sender: Id) -> bool {
    crate::mac_input::deliver(crate::mac_input::MacInput::Close { window: window as usize });
    false
}

/// 我们的应用委托 `KeainieApplicationDelegate`（ADR 0279），头一回要时建一个，一直留着（`setDelegate:` 不持有它）：
/// `applicationShouldTerminate:`：Cmd-Q（[`take_event`]）、Dock 的「退出」、注销、重启、关机都问它（AppKit 文档「NSApplicationDelegate」）。
/// 交给输入线程（[`crate::mac_input::MacInput::Quit`]），只退出这个程序先试关窗口（ADR 0324），注销、关机照结束会话的规矩问。
/// 只是退出这个程序的答 NSTerminateCancel，不让 AppKit 自己退；注销、重启、关机答 NSTerminateLater，Mac 等回话，
/// 程序不答应时 [`reply_terminate`] 说不（答应了进程就结束了，不用回话）。
/// 原因照 Wine 的 Mac 驱动看的那个：当前 Apple 事件的 `kAEQuitReason` 属性（`AERegistry.h`），没有就是只退出这个程序
///
/// 建不了答 None
///
/// 安全：在主线程上
unsafe fn application_delegate(runtime: &Runtime) -> Option<Id> {
    static DELEGATE: OnceLock<usize> = OnceLock::new();
    let delegate = *DELEGATE.get_or_init(|| {
        let ours = (runtime.allocate_class)(class(runtime, c"NSObject"), c"KeainieApplicationDelegate".as_ptr(), 0);
        if ours.is_null() {
            return 0;
        }
        (runtime.add_method)(ours, sel(runtime, c"keainieTray:"), tray::clicked as *const c_void, c"v@:@".as_ptr());
        (runtime.add_method)(ours, sel(runtime, c"paste:"), paste::paste as *const c_void, c"v@:@".as_ptr());
        dock::install(runtime, ours);
        // NSApplicationTerminateReply 是 NSUInteger（Q）
        let should_terminate: extern "C" fn(Id, Id, Id) -> u64 = should_terminate;
        (runtime.add_method)(
            ours,
            sel(runtime, c"applicationShouldTerminate:"),
            should_terminate as *const c_void,
            c"Q@:@".as_ptr(),
        );
        // 到前台、离开前台：置顶的窗口跟着浮起来、落回去（[`apply_levels`]，ADR 0280）
        let became_active: extern "C" fn(Id, Id, Id) = became_active;
        let resigned_active: extern "C" fn(Id, Id, Id) = resigned_active;
        (runtime.add_method)(
            ours,
            sel(runtime, c"applicationDidBecomeActive:"),
            became_active as *const c_void,
            c"v@:@".as_ptr(),
        );
        (runtime.add_method)(
            ours,
            sel(runtime, c"applicationDidResignActive:"),
            resigned_active as *const c_void,
            c"v@:@".as_ptr(),
        );
        (runtime.register_class)(ours);
        object(runtime, object(runtime, ours, c"alloc"), c"init") as usize
    });
    (delegate != 0).then_some(delegate as Id)
}

/// `applicationDidBecomeActive:`（[`application_delegate`]）
extern "C" fn became_active(_delegate: Id, _selector: Id, _notification: Id) {
    if let Some(runtime) = runtime() {
        // 安全：AppKit 在主线程上叫
        unsafe { apply_levels(runtime, true) }
    }
    let Some(runtime) = runtime() else { return };
    media::active(true);
    // 键盘只给前面那个程序：这个程序在后面时按下、松开的，问 AppKit 此刻的（文档「modifierFlags」「pressedMouseButtons」：不看事件）
    // 安全：NSEvent 的两个类属性，都是 NSUInteger
    let now = |name: &CStr| unsafe {
        send::<extern "C" fn(Id, Id) -> u64>(runtime)(class(runtime, c"NSEvent"), sel(runtime, name))
    };
    let (flags, buttons) = (now(c"modifierFlags"), now(c"pressedMouseButtons"));
    let held = command::keyboard(|k| k.align(flags, buttons));
    crate::mac_input::deliver(crate::mac_input::MacInput::Active { held });
}

use crate::mac_input::command;

/// `applicationDidResignActive:`（[`application_delegate`]）
extern "C" fn resigned_active(_delegate: Id, _selector: Id, _notification: Id) {
    media::active(false);
    crate::calls::clipboard::paste::forget();
    // Apple「applicationDidResignActive:」：不把组到一半的文字留给下一扇窗口。
    unsafe { edit::keainie_edit_leave() };
    command::send(command::keyboard(|k| k.leave()));
    if let Some(runtime) = runtime() {
        // 安全：同上
        unsafe {
            apply_levels(runtime, false);
            cursor::resigned();
        }
    }
}

/// 置顶的窗口（WS_EX_TOPMOST，NSWindow 的地址，ADR 0280）
static TOPMOST: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// AppKit 的窗口层级（`NSWindow.h` 的 NSNormalWindowLevel、NSFloatingWindowLevel）
const NORMAL_LEVEL: i64 = 0;
const FLOATING_LEVEL: i64 = 3;

/// 置顶的窗口在这个程序在前台时浮在别的窗口上面（NSFloatingWindowLevel，顾问的意见：不用盖住一切的 CGShieldingWindowLevel），
/// 离开前台落回普通层级：真 Windows 的置顶窗口切走以后还压在别的程序上面，Mac 上切到别的程序就该看得见那个程序（ADR 0280）
///
/// 安全：在主线程上
unsafe fn apply_levels(runtime: &Runtime, active: bool) {
    let level = if active { FLOATING_LEVEL } else { NORMAL_LEVEL };
    for &window in TOPMOST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter() {
        send::<extern "C" fn(Id, Id, i64)>(runtime)(window as Id, sel(runtime, c"setLevel:"), level);
    }
}

/// 有窗口盖满一块屏（没有标题栏、窗口矩形就是那块显示器，ADR 0280）时藏起菜单栏和 Dock，没有了再放回来。
/// 用 NSApplication 公开的 `presentationOptions`：NSApplicationPresentationHideDock | NSApplicationPresentationHideMenuBar
/// （藏菜单栏一定要连 Dock 一起藏，AppKit 文档）；只在这个程序在前台时起作用，切走了 Mac 自己放回来。
/// 用「藏」不用「自动藏」：真 Windows 上任务栏不会盖到全屏的窗口上，光标到了屏幕边上也不出来
pub fn hide_menu_bar_and_dock(hide: bool) {
    const HIDE_DOCK: u64 = 1 << 1;
    const HIDE_MENU_BAR: u64 = 1 << 3;
    if BARS_HIDDEN.swap(hide, std::sync::atomic::Ordering::AcqRel) == hide {
        return;
    }
    on_main(move |runtime| {
        // 安全：在主线程上
        unsafe {
            let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
            let options = if hide { HIDE_DOCK | HIDE_MENU_BAR } else { 0 };
            with_integer(runtime, application, c"setPresentationOptions:", options);
        }
    });
}

static BARS_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 菜单栏和程序坞是不是我们为盖满屏的窗口藏着
pub(crate) fn bars_hidden() -> bool {
    BARS_HIDDEN.load(std::sync::atomic::Ordering::Acquire)
}

/// 测试用：现在的 `presentationOptions`（脚本的 `frame`）
///
/// 安全：在主线程上
unsafe fn presentation_options(runtime: &Runtime) -> u64 {
    let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
    send::<extern "C" fn(Id, Id) -> u64>(runtime)(application, sel(runtime, c"presentationOptions"))
}

/// `applicationShouldTerminate:`（[`application_delegate`]）
extern "C" fn should_terminate(_delegate: Id, _selector: Id, _application: Id) -> u64 {
    use base_nt::session::Reason;
    // `NSApplication.h` 的 NSApplicationTerminateReply
    const CANCEL: u64 = 0;
    const LATER: u64 = 2;
    // 安全：AppKit 在主线程上叫
    let code = runtime().map_or(0, |runtime| unsafe { quit_reason(runtime) });
    let reason = Reason::from_code(code);
    crate::mac_input::deliver(crate::mac_input::MacInput::Quit { reason });
    if reason == Reason::Quit {
        CANCEL
    } else {
        LATER
    }
}

/// 为什么要退出：当前 Apple 事件（`NSAppleEventManager`）的 `kAEQuitReason`（'why?'）属性的值，没有答 0
///
/// 安全：在主线程上
unsafe fn quit_reason(runtime: &Runtime) -> u32 {
    const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");
    let manager = object(runtime, class(runtime, c"NSAppleEventManager"), c"sharedAppleEventManager");
    let event = if manager.is_null() { std::ptr::null_mut() } else { object(runtime, manager, c"currentAppleEvent") };
    if event.is_null() {
        return 0;
    }
    let reason = send::<extern "C" fn(Id, Id, u32) -> Id>(runtime)(
        event,
        sel(runtime, c"attributeDescriptorForKeyword:"),
        QUIT_REASON,
    );
    if reason.is_null() {
        return 0;
    }
    send::<extern "C" fn(Id, Id) -> u32>(runtime)(reason, sel(runtime, c"enumCodeValue"))
}

/// [`ask_attention`] 叫过几回：不开窗口时看这个（`KEAINIE_BASE_STAGE` 的 `attention`）
pub(crate) static ASKED_ATTENTION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 让人注意这个程序（FlashWindowEx、不许换前台的 SetForegroundWindow）：程序坞的图标跳一下（`requestUserAttention:`，程序在前台时系统自己不跳）
pub fn ask_attention() {
    /// `NSInformationalRequest`
    const INFORMATIONAL: usize = 10;
    ASKED_ATTENTION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if headless() {
        return;
    }
    on_main(|runtime| {
        // 安全：在主线程上；方法照 `NSApplication.h`
        unsafe {
            let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
            send::<extern "C" fn(Id, Id, usize) -> i64>(runtime)(
                application,
                sel(runtime, c"requestUserAttention:"),
                INFORMATIONAL,
            );
        }
    });
}

/// 响一声（文档「MessageBeep」）：AppKit 公开的 `NSBeep`，照「系统设置」里选的提示音和音量。不开 Mac 窗口时不出声
pub fn beep() {
    if headless() {
        return;
    }
    on_main(|_| {
        // 安全：找到的是 AppKit 公开的 `void NSBeep(void)`，在主线程上叫
        unsafe {
            let found = libc::dlsym(libc::RTLD_DEFAULT, c"NSBeep".as_ptr());
            if !found.is_null() {
                std::mem::transmute::<*mut libc::c_void, extern "C" fn()>(found)();
            }
        }
    });
}

/// 注销、重启、关机时程序不答应结束（ADR 0279，[`application_delegate`]）：告诉 AppKit 不退了
pub fn reply_terminate(agree: bool) {
    on_main(move |runtime| {
        // 安全：在主线程上；方法照 `NSApplication.h`
        unsafe {
            let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
            with_bool(runtime, application, c"replyToApplicationShouldTerminate:", agree);
        }
    });
}

/// 不开 Mac 窗口（环境变量 `KEAINIE_BASE_HEADLESS` 有值时，ADR 0275）：窗口照样建、照样收发消息，只是没有 Mac 那一半，
/// 和 Wine 的 null 显示驱动一个意思。跑答题程序时用：几十扇窗口不往屏幕上弹、不抢前台，答案也不跟着有没有人在用这台 Mac 变
pub fn headless() -> bool {
    static HEADLESS: OnceLock<bool> = OnceLock::new();
    *HEADLESS.get_or_init(|| std::env::var_os("KEAINIE_BASE_HEADLESS").is_some())
}

/// 一个顶层窗口在 Mac 上的那一半：`NSWindow`，和铺满它内容的客户区视图（Wine 的 winemac.drv 也是这两层，T-265）。
/// 两个都是我们持有的（+1），丢掉时在主线程上关窗口、放掉
pub struct Window {
    scale: std::sync::atomic::AtomicI32,
    window: usize,
    client: usize,
    /// 客户区最底下铺满的视图，自己托管一个 CALayer，程序画的画面放在它的 contents 上（ADR 0277）；Metal 视图在它上面
    picture: usize,
    /// 鼠标正点到底下去（[`Clear::passes`]）
    passes: std::sync::atomic::AtomicBool,
    /// 还没交给主线程摆上去的最新一张（[`Window::present`]）
    next: std::sync::Mutex<Option<Picture>>,
    /// 已经叫主线程来摆、它还没来拿
    posted: std::sync::atomic::AtomicBool,
    /// 放子窗口那几块的一层（[`panel`]），头一回要时才建；没有的是 0。只在主线程上改
    panels: std::sync::atomic::AtomicUsize,
    /// DirectComposition 的上层，和子窗口那层并列。
    above: std::sync::atomic::AtomicUsize,
    /// 挂在那一层上的几块，从下往上：套了几层、外面那个视图
    order: std::sync::Mutex<Vec<(usize, usize)>>,
    /// 客户区的 Metal 视图只露哪几块（[`Window::show_only`]）；没有就是整块
    only: std::sync::Mutex<panel::Only>,
}

/// 建着的窗口的画面视图（先建的在前）：脚本的 `picture` 读头一个（[`play_fake_input`]）。只在主线程上改、读
static PICTURES: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// 画面视图上客户区的左上角离画面左上角多远（Windows 像素；有菜单栏的往下挪一行）：脚本的 `click`、`picture` 用客户区坐标
static CLIENT_AT: std::sync::Mutex<Vec<(usize, (i32, i32))>> = std::sync::Mutex::new(Vec::new());

fn client_at(picture: usize) -> (i32, i32) {
    let all = CLIENT_AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    all.iter().find(|(p, _)| *p == picture).map_or((0, 0), |(_, at)| *at)
}

/// 客户区在画面里的位置：`(左, 上, 宽, 高)`，从画面左上角量、往下是正
pub type ClientIn = (i32, i32, i32, i32);

/// 客户区视图摆到画面的 `client` 那一块（视图不翻转：y 从下往上量）；`height` 是整个内容区多高
///
/// 安全：在主线程上；`view` 是还在的视图
unsafe fn put_client(runtime: &Runtime, view: Id, picture: usize, client: ClientIn, height: f64, s: f64) {
    let (x, y, w, h) = client;
    let frame = Rect {
        x: f64::from(x) / s,
        y: (height - f64::from(y) - f64::from(h.max(1))) / s,
        width: f64::from(w.max(1)) / s,
        height: f64::from(h.max(1)) / s,
    };
    send::<extern "C" fn(Id, Id, Rect)>(runtime)(view, sel(runtime, c"setFrame:"), frame);
    let mut all = CLIENT_AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    all.retain(|(p, _)| *p != picture);
    all.push((picture, (x, y)));
}

/// 一张画面：一行行从上往下，一个像素 4 个字节（B、G、R、不用），用完（被新的换下、窗口关了）交给 `done` 放回去
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
    /// 第四个字节是透明度，颜色已经乘过它（透明的窗口，[`Clear::pixels`]）
    pub clear: bool,
    pub done: Box<dyn FnOnce(Vec<u32>) + Send>,
}

/// 窗口怎么透明（[`Window::set_clear`]）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clear {
    /// 画面的像素自己带透明度（[`Picture::clear`]）
    pub pixels: bool,
    /// 整扇窗口的透明度，1 是不透明
    pub alpha: f64,
    /// 鼠标点到底下的窗口去
    pub passes: bool,
    /// 透明的地方也点得到（玻璃，[`base_nt::layered::Look::solid`]）
    pub solid: bool,
    /// OpenGL、老式交换链画的也照像素的透明度混（[`base_nt::layered::Look::sees_through`]）
    pub content: bool,
}

impl Default for Clear {
    fn default() -> Clear {
        Clear { pixels: false, alpha: 1.0, passes: false, solid: false, content: false }
    }
}

impl Picture {
    fn give_back(self) {
        (self.done)(self.pixels)
    }
}

/// 做 CGImage 要的几个 CoreGraphics 函数（文档「CGDataProviderCreateWithData」「CGImageCreate」「CGColorSpaceCreateWithName」）
struct Graphics {
    provider: unsafe extern "C" fn(*mut c_void, *const c_void, usize, Option<ReleaseData>) -> Id,
    image: unsafe extern "C" fn(usize, usize, usize, usize, usize, Id, u32, Id, *const f64, bool, i32) -> Id,
    release: unsafe extern "C" fn(Id),
    /// sRGB（Windows 程序的颜色按 sRGB 算）
    space: usize,
}

type ReleaseData = unsafe extern "C" fn(*mut c_void, *const c_void, usize);

fn graphics() -> Option<&'static Graphics> {
    static GRAPHICS: OnceLock<Option<Graphics>> = OnceLock::new();
    GRAPHICS
        .get_or_init(|| {
            runtime()?;
            // 安全：名字以 0 结尾；AppKit 装进来时 CoreGraphics 跟着进来了
            let find = |name: &CStr| unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            let (provider, image, release, named, srgb) = (
                find(c"CGDataProviderCreateWithData"),
                find(c"CGImageCreate"),
                find(c"CFRelease"),
                find(c"CGColorSpaceCreateWithName"),
                find(c"kCGColorSpaceSRGB"),
            );
            if [provider, image, release, named, srgb].iter().any(|f| f.is_null()) {
                return None;
            }
            // 安全：都是这几个公开函数和常量，类型照苹果的头文件；kCGColorSpaceSRGB 是一个 CFStringRef 变量
            unsafe {
                let named = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id) -> Id>(named);
                let space = named(*(srgb as *const Id));
                if space.is_null() {
                    return None;
                }
                Some(Graphics {
                    provider: std::mem::transmute::<
                        *mut c_void,
                        unsafe extern "C" fn(*mut c_void, *const c_void, usize, Option<ReleaseData>) -> Id,
                    >(provider),
                    image: std::mem::transmute::<
                        *mut c_void,
                        unsafe extern "C" fn(
                            usize,
                            usize,
                            usize,
                            usize,
                            usize,
                            Id,
                            u32,
                            Id,
                            *const f64,
                            bool,
                            i32,
                        ) -> Id,
                    >(image),
                    release: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id)>(release),
                    space: space as usize,
                })
            }
        })
        .as_ref()
}

/// CGImage 不要画面了（换下来、放掉）：CoreGraphics 在哪条线程上都可能叫，把像素交还
unsafe extern "C" fn picture_released(info: *mut c_void, _: *const c_void, _: usize) {
    // 安全：info 是 show_picture 里 Box::into_raw 的，只交还这一次
    let picture = unsafe { Box::from_raw(info.cast::<Picture>()) };
    picture.give_back();
}

/// 光标离开窗口的内容区也要知道（TrackMouseEvent 的 WM_MOUSELEAVE，[`base_nt::hover`]）：挂一块 `NSTrackingArea`，
/// 离开时 AppKit 放一个 NSEventTypeMouseExited，[`take_event`] 收
///
/// 安全：在主线程上，`content` 是窗口的内容视图；类、方法、常量照 `NSTrackingArea.h`、`NSView.h` 的声明
unsafe fn watch_leaving(runtime: &Runtime, content: Id) {
    // NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect（跟着视图改大小，矩形不看）
    const OPTIONS: u64 = 0x01 | 0x80 | 0x200;
    let area = object(runtime, class(runtime, c"NSTrackingArea"), c"alloc");
    let init = send::<extern "C" fn(Id, Id, Rect, u64, Id, Id) -> Id>(runtime);
    let area = init(
        area,
        sel(runtime, c"initWithRect:options:owner:userInfo:"),
        Rect::default(),
        OPTIONS,
        content,
        std::ptr::null_mut(),
    );
    if !area.is_null() {
        with_object(runtime, content, c"addTrackingArea:", area);
        object(runtime, area, c"release");
    }
}

/// 屏幕上 `at`（Mac 的屏幕坐标）最上面的窗口是不是这个程序的
///
/// 安全：在主线程上；方法照 `NSWindow.h`、`NSApplication.h` 的声明
unsafe fn ours_at(runtime: &Runtime, at: Point) -> bool {
    let number = send::<extern "C" fn(Id, Id, Point, i64) -> i64>(runtime)(
        class(runtime, c"NSWindow"),
        sel(runtime, c"windowNumberAtPoint:belowWindowWithWindowNumber:"),
        at,
        0,
    );
    let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
    let window = send::<extern "C" fn(Id, Id, i64) -> Id>(runtime)(
        application,
        sel(runtime, c"windowWithWindowNumber:"),
        number,
    );
    !window.is_null()
}

/// AppKit「NSApplication」：托盘也要转事件循环，但等到真有窗口才在程序坞占位置。
/// 先有托盘再开窗口只换 activationPolicy，不再 finishLaunching（ADR 0325）。
///
/// 安全：在主线程上
unsafe fn launch(runtime: &Runtime, regular: bool) -> Id {
    use std::cell::Cell;
    thread_local! {
        static STARTED: Cell<bool> = const { Cell::new(false) };
        static REGULAR: Cell<bool> = const { Cell::new(false) };
    }
    let app = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
    let first = !STARTED.replace(true);
    if regular && !REGULAR.replace(true) {
        with_integer(runtime, app, c"setActivationPolicy:", 0);
        crate::shells::shown();
    } else if first {
        // NSApplicationActivationPolicyAccessory
        with_integer(runtime, app, c"setActivationPolicy:", 1);
    }
    if first {
        object(runtime, app, c"finishLaunching");
        crate::main_thread::use_event_pump(pump, wake);
        if let Some(script) = std::env::var_os("KEAINIE_BASE_FAKE_INPUT") {
            play_fake_input(script.into());
        }
    }
    app
}

impl Window {
    fn scale(&self) -> f64 {
        f64::from(self.scale.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// 真 Windows HiDpi/4～6：晚声明时保留 NSWindow，下一次放置按新倍数算。
    pub(crate) fn set_scale(&self, scale: i32) {
        self.scale.store(scale, std::sync::atomic::Ordering::Relaxed);
        let client = self.client;
        let picture = self.picture;
        on_main(move |runtime| {
            // 安全：在主线程上，窗口持有画面视图。苹果「CALayer.contentsScale」。
            unsafe {
                webview::scale(client as Id, scale);
                let layer = object(runtime, picture as Id, c"layer");
                send::<extern "C" fn(Id, Id, f64)>(runtime)(
                    layer,
                    sel(runtime, c"setContentsScale:"),
                    f64::from(scale),
                );
            }
        });
    }

    /// 建一个还看不见的窗口：内容区（Windows 窗口去掉边框、标题栏的那块，菜单栏、客户区都在里面）在 Windows 的屏幕坐标
    /// (`left`, `top`)，宽 `width` 高 `height`（窗口像素），客户区在里面的 `client`。
    /// `style` 是 `NSWindowStyleMask`（[`style_mask`] 照 Windows 的样式换）。装不上 AppKit、主线程不在等活时答 None
    pub fn create(
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        client: ClientIn,
        title: &[u16],
        style: u64,
    ) -> Option<Arc<Window>> {
        Self::create_at(left, top, width, height, client, title, style, base_nt::metrics::process_scale())
    }

    /// 苹果「NSWindow」「CALayer.contentsScale」：传到主线程的是该窗口的倍数。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_at(
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        client: ClientIn,
        title: &[u16],
        style: u64,
        scale: i32,
    ) -> Option<Arc<Window>> {
        let s = f64::from(scale);
        if headless() {
            return None;
        }
        const BACKING_BUFFERED: u64 = 2;
        let title = title.to_vec();
        let (window, client, picture) = on_main(move |runtime| {
            // 安全：在主线程上，类和方法照 AppKit 文档，参数类型照方法的声明
            unsafe {
                let _application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
                sleep::watch();
                crate::calls::changes::watch();
                macfeel::watch();
                let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
                let frame = mac_rect(runtime, f64::from(left), f64::from(top), width, height, s);
                let window = object(runtime, window_class(runtime), c"alloc");
                let init = send::<extern "C" fn(Id, Id, Rect, u64, u64, bool) -> Id>(runtime);
                let window = init(
                    window,
                    sel(runtime, c"initWithContentRect:styleMask:backing:defer:"),
                    frame,
                    style,
                    BACKING_BUFFERED,
                    false,
                );
                if window.is_null() {
                    return (0, 0, 0);
                }
                if crate::display::shown_at() != (0.0, 0.0) {
                    // 挪到别的屏上时（ADR 0295）：不带屏幕的 init 把窗口按到主屏上，再照全局坐标摆一次
                    let whole = std::mem::transmute_copy::<*const c_void, extern "C" fn(Id, Id, Rect) -> Rect>(
                        &runtime.send_struct,
                    )(window, sel(runtime, c"frameRectForContentRect:"), frame);
                    send::<extern "C" fn(Id, Id, Rect, bool)>(runtime)(
                        window,
                        sel(runtime, c"setFrame:display:"),
                        whole,
                        false,
                    );
                }
                with_object(runtime, window, c"setAppearance:", std::ptr::null_mut());
                // 关窗口时不要自己放掉：我们持有它，丢掉时再放
                with_bool(runtime, window, c"setReleasedWhenClosed:", false);
                // 光标在窗口上挪也要事件（WM_MOUSEMOVE，ADR 0272）；AppKit 默认不给
                with_bool(runtime, window, c"setAcceptsMouseMovedEvents:", true);
                let text = object(runtime, class(runtime, c"NSString"), c"alloc");
                let init = send::<extern "C" fn(Id, Id, *const u16, u64) -> Id>(runtime);
                let text = init(text, sel(runtime, c"initWithCharacters:length:"), title.as_ptr(), title.len() as u64);
                with_object(runtime, window, c"setTitle:", text);
                object(runtime, text, c"release");
                let bounds = Rect { width: frame.width, height: frame.height, ..Rect::default() };
                let content = file_drop::install(runtime, window, bounds);
                watch_leaving(runtime, content);
                let client_view = object(runtime, class(runtime, c"NSView"), c"alloc");
                let init = send::<extern "C" fn(Id, Id, Rect) -> Id>(runtime);
                let client_view = init(client_view, sel(runtime, c"initWithFrame:"), bounds);
                with_integer(runtime, client_view, c"setAutoresizingMask:", FOLLOW_SIZE);
                // 画面的视图：先给图层再要图层，视图托管这个图层，AppKit 不往里画（AppKit 文档「wantsLayer」）；
                // 托管图层的视图不该有子视图，所以单独一个，盖住整个内容区（菜单栏、客户区）；客户区视图只占客户区那块、
                // 摆在它上面（自己不画，透明），Metal 视图挂在客户区视图上
                let picture = object(runtime, class(runtime, c"NSView"), c"alloc");
                let picture = init(picture, sel(runtime, c"initWithFrame:"), bounds);
                with_integer(runtime, picture, c"setAutoresizingMask:", FOLLOW_SIZE);
                let layer = object(runtime, class(runtime, c"CALayer"), c"new");
                // 苹果「CALayer.contentsScale」：CGImage 仍是一像素一个样本，视图的宽高已经换成点。
                send::<extern "C" fn(Id, Id, f64)>(runtime)(layer, sel(runtime, c"setContentsScale:"), s);
                with_bool(runtime, layer, c"setOpaque:", true);
                with_object(runtime, picture, c"setLayer:", layer);
                with_bool(runtime, picture, c"setWantsLayer:", true);
                object(runtime, layer, c"release");
                with_object(runtime, content, c"addSubview:", picture);
                with_object(runtime, content, c"addSubview:", client_view);
                put_client(runtime, client_view, picture as usize, client, height, s);
                let client = client_view;
                PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(picture as usize);
                (window as usize, client as usize, picture as usize)
            }
        })?;
        (window != 0).then(|| {
            Arc::new(Window {
                scale: std::sync::atomic::AtomicI32::new(scale),
                window,
                client,
                picture,
                passes: std::sync::atomic::AtomicBool::new(false),
                next: std::sync::Mutex::new(None),
                posted: std::sync::atomic::AtomicBool::new(false),
                panels: std::sync::atomic::AtomicUsize::new(0),
                above: std::sync::atomic::AtomicUsize::new(0),
                order: std::sync::Mutex::default(),
                only: std::sync::Mutex::default(),
            })
        })
    }

    /// 是不是这个 NSWindow（地址，[`crate::mac_input::MacInput::Close`] 带来的）
    pub fn is(&self, window: usize) -> bool {
        self.window == window
    }

    /// 摆到屏幕上（ShowWindow、SetWindowPos 带 SWP_SHOWWINDOW）：`activate` 的成为 key 窗口、请 Mac 让这个程序到前台
    /// （[`activate_app`]，协作式），不激活的（SW_SHOWNOACTIVATE、SWP_NOACTIVATE）只摆到这个程序的窗口最前（`orderFront:`）。
    /// 头一回时这个程序才算一个有 Dock 图标的普通程序
    pub fn show(&self, activate: bool) {
        self.show_as(activate, true);
    }

    pub(crate) fn show_as(&self, activate: bool, regular: bool) {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上，窗口我们持有
            unsafe {
                let application = launch(runtime, regular);
                if activate {
                    with_object(runtime, window as Id, c"makeKeyAndOrderFront:", std::ptr::null_mut());
                    activate_app(runtime, application);
                } else {
                    with_object(runtime, window as Id, c"orderFront:", std::ptr::null_mut());
                }
                if regular {
                    media::active(answer_bool(runtime, application, c"isActive"));
                    media::install();
                }
            }
        });
    }

    /// 从屏幕上拿下来（ShowWindow 的 SW_HIDE、SetWindowPos 带 SWP_HIDEWINDOW，AppKit 文档「NSWindow」的 `orderOut:`）：
    /// 窗口还在，再显示时照原样回来
    pub fn hide(&self) {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe {
                with_object(runtime, window as Id, c"orderOut:", std::ptr::null_mut());
            }
        });
    }

    /// 收进程序坞（`on`）、从程序坞放出来（ShowWindow 的 SW_MINIMIZE、SW_RESTORE；AppKit 文档「NSWindow」的 `miniaturize:`、
    /// `deminiaturize:`）。已经是那样的不动。没边框的窗口（Borderless）AppKit 不收，直接拿下来，放出来时摆回最前
    pub fn minimize(&self, on: bool) {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe {
                let mask = send::<extern "C" fn(Id, Id) -> u64>(runtime)(window as Id, sel(runtime, c"styleMask"));
                let inside = answer_bool(runtime, window as Id, c"isMiniaturized");
                let nil = std::ptr::null_mut();
                match (on, mask & TITLED != 0) {
                    (true, true) if !inside => with_object(runtime, window as Id, c"miniaturize:", nil),
                    (true, false) => with_object(runtime, window as Id, c"orderOut:", nil),
                    (false, _) if inside => with_object(runtime, window as Id, c"deminiaturize:", nil),
                    (false, false) => with_object(runtime, window as Id, c"orderFront:", nil),
                    _ => return,
                };
            }
        });
    }

    /// 摆到 `above` 后面，没给就摆到这个程序的窗口最前（Z 序变了，AppKit 文档「NSWindow」的 `orderWindow:relativeTo:`）。
    /// 不在屏幕上的不动：它会把窗口摆出来
    pub fn order_below(&self, above: Option<&Window>) {
        const NS_WINDOW_ABOVE: i64 = 1;
        const NS_WINDOW_BELOW: i64 = -1;
        let window = self.window;
        let above = above.map(|w| w.window);
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有，`above` 是它的窗口号（关掉了的号 AppKit 不认得，当没给）
            unsafe {
                if !answer_bool(runtime, window as Id, c"isVisible") {
                    return;
                }
                let number = above.map_or(0, |above| {
                    send::<extern "C" fn(Id, Id) -> i64>(runtime)(above as Id, sel(runtime, c"windowNumber"))
                });
                let place = if number > 0 { NS_WINDOW_BELOW } else { NS_WINDOW_ABOVE };
                send::<extern "C" fn(Id, Id, i64, i64)>(runtime)(
                    window as Id,
                    sel(runtime, c"orderWindow:relativeTo:"),
                    place,
                    number.max(0),
                );
            }
        });
    }

    /// 换样式（SetWindowLong 改了样式以后 SetWindowPos 带 SWP_FRAMECHANGED，ADR 0280）：`mask` 是 `NSWindowStyleMask`
    /// （[`style_mask`]）。AppKit 文档「styleMask」：换了以后窗口矩形不变、内容区跟着变，接着 [`Window::place`] 照客户区重摆
    pub fn restyle(&self, mask: u64) {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe {
                let now = send::<extern "C" fn(Id, Id) -> u64>(runtime)(window as Id, sel(runtime, c"styleMask"));
                if now != mask {
                    // Apple NSWindow.styleMask。改标题栏也会改变内容区，和 setFrame 一样不回送。
                    let previous = macfeel::PLACING.replace(true);
                    with_integer(runtime, window as Id, c"setStyleMask:", mask);
                    macfeel::PLACING.set(previous);
                }
            }
        });
    }

    /// 换透明的样子（分层窗口，[`base_nt::layered`]）。AppKit 文档「NSWindow」的 isOpaque、backgroundColor、alphaValue、hasShadow、
    /// ignoresMouseEvents：不透明的窗口要说自己不是不透明的、背景是透明色，底下才看得见；Windows 的透明窗口没有影子。
    /// 全透明的像素 AppKit 自己让点到底下去，可是 `setIgnoresMouseEvents:` 叫过以后就不让了，所以只在真要全点不到、或者透明的地方也要点得到时才叫
    pub fn set_clear(&self, clear: Clear) {
        use std::sync::atomic::Ordering;
        let (window, picture, client) = (self.window, self.picture, self.client);
        let passed = self.passes.swap(clear.passes, Ordering::AcqRel);
        on_main(move |runtime| {
            // 安全：在主线程上；窗口、画面视图我们持有，方法照 AppKit、QuartzCore 的头文件
            unsafe {
                let window = window as Id;
                with_bool(runtime, window, c"setOpaque:", !clear.pixels);
                let color = if clear.pixels { c"clearColor" } else { c"windowBackgroundColor" };
                let color = object(runtime, class(runtime, c"NSColor"), color);
                with_object(runtime, window, c"setBackgroundColor:", color);
                with_bool(runtime, window, c"setHasShadow:", !clear.pixels);
                let layer = object(runtime, picture as Id, c"layer");
                with_bool(runtime, layer, c"setOpaque:", !clear.pixels);
                behind::tell_all(runtime, client as Id, clear.content);
                send::<extern "C" fn(Id, Id, f64)>(runtime)(window, sel(runtime, c"setAlphaValue:"), clear.alpha);
                if clear.passes != passed || clear.solid {
                    with_bool(runtime, window, c"setIgnoresMouseEvents:", clear.passes);
                }
            }
        });
    }

    /// 标题栏用不用深色（DwmSetWindowAttribute 的 20 号）；没说过的跟着系统
    pub fn set_dark(&self, dark: Option<bool>) {
        let window = self.window;
        on_main(move |_| {
            // 安全：在主线程上；窗口我们持有
            unsafe { macfeel::keainie_window_dark(window as Id, dark.map_or(-1, i32::from)) }
        });
    }

    /// 让不让别的程序截到这扇窗口（SetWindowDisplayAffinity）。AppKit 文档「NSWindow」的 `sharingType`：NSWindowSharingNone 是 0、
    /// NSWindowSharingReadOnly 是 1（新窗口就是）。截图的程序认不认由系统定
    pub fn set_shared(&self, shared: bool) {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe { with_integer(runtime, window as Id, c"setSharingType:", shared.into()) }
        });
    }

    /// 换标题（WM_SETTEXT，ADR 0286）
    pub fn set_title(&self, title: &[u16]) {
        let window = self.window;
        let title = title.to_vec();
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有，字串用完就放
            unsafe {
                let text = object(runtime, class(runtime, c"NSString"), c"alloc");
                let init = send::<extern "C" fn(Id, Id, *const u16, u64) -> Id>(runtime);
                let text = init(text, sel(runtime, c"initWithCharacters:length:"), title.as_ptr(), title.len() as u64);
                with_object(runtime, window as Id, c"setTitle:", text);
                object(runtime, text, c"release");
            }
        });
    }

    /// 置顶、取消置顶（WS_EX_TOPMOST，ADR 0280）：记下来，这个程序在前台时马上浮起来（[`apply_levels`]）
    pub fn set_topmost(&self, on: bool) {
        let window = self.window;
        {
            let mut list = TOPMOST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            list.retain(|&w| w != window);
            if on {
                list.push(window);
            }
        }
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe {
                let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
                let active = answer_bool(runtime, application, c"isActive");
                let level = if on && active { FLOATING_LEVEL } else { NORMAL_LEVEL };
                send::<extern "C" fn(Id, Id, i64)>(runtime)(window as Id, sel(runtime, c"setLevel:"), level);
            }
        });
    }

    /// 在不在屏幕上（AppKit 文档「NSWindow」的 `isVisible`）
    pub fn is_on_screen(&self) -> bool {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe { answer_bool(runtime, window as Id, c"isVisible") }
        })
        .unwrap_or(false)
    }

    /// 摆到这个程序的窗口最前、成为 key 窗口（激活、SetForegroundWindow，ADR 0273）。程序不在前台时不硬抢：
    /// 请 Mac 协作式地让过来（[`activate_app`]），让不过来就让 Dock 图标跳一下（文档「SetForegroundWindow」：
    /// 后台的程序要前台时只让任务栏按钮闪；`requestUserAttention:` 的 NSInformationalRequest 跳一次，程序到前台时自己取消）
    pub fn bring_forward(&self) {
        /// AppKit 文档「NSRequestUserAttentionType」
        const NS_INFORMATIONAL_REQUEST: u64 = 10;
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有
            unsafe {
                let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
                with_object(runtime, window as Id, c"makeKeyAndOrderFront:", std::ptr::null_mut());
                if !answer_bool(runtime, application, c"isActive") {
                    activate_app(runtime, application);
                    send::<extern "C" fn(Id, Id, u64) -> i64>(runtime)(
                        application,
                        sel(runtime, c"requestUserAttention:"),
                        NS_INFORMATIONAL_REQUEST,
                    );
                }
            }
        });
    }

    /// 内容区挪到 Windows 的屏幕坐标 (`left`, `top`)、改成 `width`×`height`（SetWindowPos，ADR 0259），客户区在里面的 `client`：
    /// 照内容区算出整个 Mac 窗口（`frameRectForContentRect:`）再摆（`setFrame:display:`），客户区视图再摆到它那块
    pub fn place(&self, left: i32, top: i32, width: i32, height: i32, client: ClientIn) {
        let s = self.scale();
        let (window, client_view, picture) = (self.window, self.client, self.picture);
        let panels = self.panels.load(std::sync::atomic::Ordering::Relaxed);
        let above = self.above.load(std::sync::atomic::Ordering::Relaxed);
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有。两个方法照 AppKit 文档「NSWindow」，NSRect 按值传、按值答
            unsafe {
                let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
                let content = mac_rect(runtime, f64::from(left), f64::from(top), width, height, s);
                let frame = std::mem::transmute_copy::<*const c_void, extern "C" fn(Id, Id, Rect) -> Rect>(
                    &runtime.send_struct,
                )(window as Id, sel(runtime, c"frameRectForContentRect:"), content);
                let previous = macfeel::PLACING.replace(true);
                send::<extern "C" fn(Id, Id, Rect, bool)>(runtime)(
                    window as Id,
                    sel(runtime, c"setFrame:display:"),
                    frame,
                    true,
                );
                macfeel::PLACING.set(previous);
                put_client(runtime, client_view as Id, picture, client, height, s);
                for panels in [panels, above].into_iter().filter(|&v| v != 0) {
                    let frame = answer_rect(runtime, client_view as Id, c"frame");
                    send::<extern "C" fn(Id, Id, Rect)>(runtime)(panels as Id, sel(runtime, c"setFrame:"), frame);
                }
            }
        });
    }

    /// `NSWindow`（借给别人看，不加引用）
    pub fn window(&self) -> Id {
        self.window as Id
    }

    /// 客户区视图：Metal 视图挂在它下面
    pub fn client(&self) -> Id {
        self.client as Id
    }

    /// 把程序画的一张画面摆到客户区上（ADR 0277）：不等，交给主线程；主线程来拿以前又来了新的，旧的直接交还、只摆最新的。
    /// 摆上去的那张等被换下来才交还（CoreGraphics 放掉 CGImage 时）
    pub fn present(self: &Arc<Self>, picture: Picture) {
        use std::sync::atomic::Ordering;
        let old = self.next.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(picture);
        if let Some(old) = old {
            old.give_back();
        }
        if self.posted.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = Arc::clone(self);
        if !crate::main_thread::later(move || me.show_picture()) {
            self.posted.store(false, Ordering::Release);
            if let Some(picture) = self.next.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
                picture.give_back();
            }
        }
    }

    /// 画面图层上现在摆着的：宽、高、(`x`, `y`) 那个像素（0xRRGGBB）；还没摆的答 None。查上屏这条路用（mac_window 测试），
    /// 读法照 CoreGraphics 文档（`CGImageGetWidth`、`CGImageGetDataProvider`、`CGDataProviderCopyData`）
    pub fn picture_pixel(&self, x: usize, y: usize) -> Option<(usize, usize, u32)> {
        let picture = self.picture;
        // 安全：在主线程上；画面视图是这个窗口的，窗口还在
        on_main(move |runtime| unsafe { read_picture(runtime, picture, x, y) }).flatten()
    }

    /// 在主线程上：拿最新的一张做成 CGImage，放到画面图层的 contents 上
    fn show_picture(&self) {
        self.posted.store(false, std::sync::atomic::Ordering::Release);
        let Some(picture) = self.next.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() else { return };
        let (Some(runtime), Some(graphics)) = (runtime(), graphics()) else { return picture.give_back() };
        let (width, height) = (picture.width.max(0) as usize, picture.height.max(0) as usize);
        if width == 0 || height == 0 || picture.pixels.len() < width * height {
            return picture.give_back();
        }
        let (layer_of, clear) = (self.picture, picture.clear);
        let data = picture.pixels.as_ptr().cast::<c_void>();
        let info = Box::into_raw(Box::new(picture)).cast::<c_void>();
        // 安全：在主线程上（show_picture 只经 main_thread::later 来）；像素在 info 里，交还以前不动；
        // 参数照 CoreGraphics 的头文件：每个分量 8 位、每个像素 32 位、小端、最高字节不用（kCGImageAlphaNoneSkipFirst |
        // kCGBitmapByteOrder32Little），带透明度的是 kCGImageAlphaPremultipliedFirst；provider 建不成时自己交还
        unsafe {
            let pool = object(runtime, class(runtime, c"NSAutoreleasePool"), c"new");
            let provider = (graphics.provider)(info, data, width * height * 4, Some(picture_released));
            if provider.is_null() {
                picture_released(info, data, 0);
            } else {
                const SKIP_FIRST_LITTLE: u32 = 6 | 2 << 12;
                const PREMULTIPLIED_FIRST_LITTLE: u32 = 2 | 2 << 12;
                let image = (graphics.image)(
                    width,
                    height,
                    8,
                    32,
                    width * 4,
                    graphics.space as Id,
                    if clear { PREMULTIPLIED_FIRST_LITTLE } else { SKIP_FIRST_LITTLE },
                    provider,
                    std::ptr::null(),
                    false,
                    0,
                );
                (graphics.release)(provider);
                if !image.is_null() {
                    let layer = object(runtime, layer_of as Id, c"layer");
                    with_object(runtime, layer, c"setContents:", image);
                    (graphics.release)(image);
                }
            }
            object(runtime, pool, c"drain");
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let (window, client, picture) = (self.window, self.client, self.picture);
        let panels = *self.panels.get_mut();
        let above = *self.above.get_mut();
        if let Some(waiting) = self.next.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            waiting.give_back();
        }
        TOPMOST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|&w| w != window);
        // 主线程已经收工（程序在退出）时不碰 AppKit，留给进程退出收拾
        on_main(move |runtime| {
            PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|&p| p != picture);
            CLIENT_AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(p, _)| *p != picture);
            // 安全：在主线程上；几个都是我们持有的（没建过的那一层是空的，给空对象发消息什么也不做）
            unsafe {
                object(runtime, above as Id, c"removeFromSuperview");
                object(runtime, above as Id, c"release");
                object(runtime, panels as Id, c"removeFromSuperview");
                object(runtime, panels as Id, c"release");
                object(runtime, picture as Id, c"removeFromSuperview");
                object(runtime, picture as Id, c"release");
                object(runtime, client as Id, c"removeFromSuperview");
                object(runtime, client as Id, c"release");
                object(runtime, window as Id, c"close");
                object(runtime, window as Id, c"release");
            }
        });
    }
}

// 安全：只记着几个对象的地址，碰它们都经主线程
unsafe impl Send for Window {}
unsafe impl Sync for Window {}

/// NSView 给点，CAMetalLayer 要像素。留到最后才取整，半点还原成一像素（ADR 0331）。
fn drawable(bounds: Rect, scale: f64) -> Point {
    let pixels = |side: f64| (side * scale).round().max(1.0);
    Point { x: pixels(bounds.width), y: pixels(bounds.height) }
}

/// VK_KHR_swapchain 的 imageExtent 已经是像素。建交换链时才改，Present 不等主线程。
pub(crate) fn swap_size(view: Id, [w, h]: [u32; 2]) {
    let view = view as usize;
    // 安全：Surface 在销毁前持有视图，主线程上取它的图层。CGSize 和 CGPoint 都是两个 CGFloat。
    on_main(move |r| unsafe {
        let layer = object(r, view as Id, c"layer");
        let size = Point { x: w.max(1).into(), y: h.max(1).into() };
        send::<extern "C" fn(Id, Id, Point)>(r)(layer, sel(r, c"setDrawableSize:"), size);
    });
}

/// 在 `parent` 下面建一个铺满它、带 CAMetalLayer 的子视图，图层用 `device` 画（DXMT 的 `macdrv_view_create_metal_view`）。
/// 答的视图是调用方持有的（+1），用 [`release_metal_view`] 拆。建不了答空的
pub fn create_metal_view(parent: Id, device: Id) -> Id {
    create_view(parent, device, None, base_nt::metrics::process_scale(), false)
}

/// `clear`：所在的窗口是不是玻璃（[`behind`]）
pub(crate) fn create_view(parent: Id, device: Id, composition: Option<(u32, bool)>, scale: i32, clear: bool) -> Id {
    if parent.is_null() {
        return std::ptr::null_mut();
    }
    let (parent, device) = (parent as usize, device as usize);
    on_main(move |runtime| {
        // 安全：在主线程上；parent 是借出去的客户区视图，还活着；CAMetalLayer 的属性照 QuartzCore 文档
        unsafe {
            let parent = parent as Id;
            let bounds = answer_rect(runtime, parent, c"bounds");
            let view = object(runtime, class(runtime, c"NSView"), c"alloc");
            let init = send::<extern "C" fn(Id, Id, Rect) -> Id>(runtime);
            let view = init(view, sel(runtime, c"initWithFrame:"), bounds);
            with_integer(runtime, view, c"setAutoresizingMask:", FOLLOW_SIZE);
            let layer = if let Some((hwnd, top)) = composition {
                offscreen::create_for(hwnd, device as Id, Some(top), scale, false)
            } else {
                let layer = object(runtime, class(runtime, c"CAMetalLayer"), c"new");
                with_object(runtime, layer, c"setDevice:", device as Id);
                behind::tell(runtime, layer, clear);
                layer
            };
            if layer.is_null() {
                object(runtime, view, c"release");
                return 0;
            }
            // 苹果「CAMetalLayer.drawableSize」「CALayer.contentsScale」：第一次照客户区的点数乘窗口倍数。
            // DXMT 改成交换链大小后不再盖回去。拖动时 NSView 跟着父视图，旧帧让图层铺满。
            let scale = f64::from(scale);
            send::<extern "C" fn(Id, Id, f64)>(runtime)(layer, sel(runtime, c"setContentsScale:"), scale);
            let size = drawable(bounds, scale);
            send::<extern "C" fn(Id, Id, Point)>(runtime)(layer, sel(runtime, c"setDrawableSize:"), size);
            // 先给图层再要图层：视图托管这个图层（AppKit 文档「wantsLayer」）
            with_object(runtime, view, c"setLayer:", layer);
            with_bool(runtime, view, c"setWantsLayer:", true);
            if composition.is_none() {
                object(runtime, layer, c"release");
            }
            with_object(runtime, parent, c"addSubview:", view);
            view as usize
        }
    })
    .unwrap_or(0) as Id
}

/// Metal 视图的图层（不加引用，视图拿着它）
pub fn metal_layer(view: Id) -> Id {
    if view.is_null() {
        return std::ptr::null_mut();
    }
    let view = view as usize;
    // 安全：在主线程上；视图是 create_metal_view 给的，还没拆
    on_main(move |runtime| unsafe { object(runtime, view as Id, c"layer") as usize }).unwrap_or(0) as Id
}

/// 拆掉 Metal 视图、放掉它（DXMT 的 `macdrv_view_release_metal_view`）
pub fn release_metal_view(view: Id) {
    if view.is_null() {
        return;
    }
    let view = view as usize;
    on_main(move |runtime| {
        // 安全：在主线程上；视图是 create_metal_view 给的，这是那一份引用
        unsafe {
            offscreen::release(object(runtime, view as Id, c"layer"));
            object(runtime, view as Id, c"removeFromSuperview");
            object(runtime, view as Id, c"release");
        }
    });
}

// 下面几个是查东西用的（测试、诊断），在主线程上叫。

/// 视图有多大（点）
pub fn size(view: Id) -> (f64, f64) {
    let view = view as usize;
    // 安全：在主线程上；调用方保证视图活着
    on_main(move |runtime| unsafe {
        let bounds = answer_rect(runtime, view as Id, c"bounds");
        (bounds.width, bounds.height)
    })
    .unwrap_or_default()
}

/// 窗口在不在屏幕上
pub fn is_visible(window: Id) -> bool {
    let window = window as usize;
    // 安全：在主线程上；调用方保证窗口活着
    on_main(move |runtime| unsafe { answer_bool(runtime, window as Id, c"isVisible") }).unwrap_or(false)
}

/// 视图的父视图
pub fn superview(view: Id) -> Id {
    let view = view as usize;
    // 安全：同上
    on_main(move |runtime| unsafe { object(runtime, view as Id, c"superview") as usize }).unwrap_or(0) as Id
}

/// 子视图，从下往上
pub fn subviews(view: Id) -> Vec<Id> {
    let view = view as usize;
    // 安全：同上；subviews 答 NSArray，count 答 NSUInteger，objectAtIndex: 答里头的一个
    let all = on_main(move |runtime| unsafe {
        let subviews = object(runtime, view as Id, c"subviews");
        let count = send::<extern "C" fn(Id, Id) -> u64>(runtime)(subviews, sel(runtime, c"count"));
        let one = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime);
        (0..count).map(|i| one(subviews, sel(runtime, c"objectAtIndex:"), i) as usize).collect::<Vec<_>>()
    });
    all.unwrap_or_default().into_iter().map(|view| view as Id).collect()
}

/// 视图在父视图里的哪一块：左、下、宽、高
pub fn frame(view: Id) -> [f64; 4] {
    let view = view as usize;
    // 安全：同上
    let frame = on_main(move |runtime| unsafe { answer_rect(runtime, view as Id, c"frame") }).unwrap_or_default();
    [frame.x, frame.y, frame.width, frame.height]
}

/// 视图藏着没有；它的图层上的遮罩露几块，没有遮罩的答 None
pub fn covered(view: Id) -> (bool, Option<u64>) {
    let view = view as usize;
    // 安全：同上；sublayers 答 NSArray
    on_main(move |runtime| unsafe {
        let mask = object(runtime, object(runtime, view as Id, c"layer"), c"mask");
        let pieces = object(runtime, mask, c"sublayers");
        let count = send::<extern "C" fn(Id, Id) -> u64>(runtime)(pieces, sel(runtime, c"count"));
        (answer_bool(runtime, view as Id, c"isHidden"), (!mask.is_null()).then_some(count))
    })
    .unwrap_or_default()
}

/// 对象是不是这个类（或者它的子类）的
pub fn is_kind_of(target: Id, class_name: &'static CStr) -> bool {
    let target = target as usize;
    // 安全：同上
    on_main(move |runtime| unsafe {
        let wanted = class(runtime, class_name);
        !wanted.is_null()
            && send::<extern "C" fn(Id, Id, Id) -> u8>(runtime)(target as Id, sel(runtime, c"isKindOfClass:"), wanted)
                != 0
    })
    .unwrap_or(false)
}

/// CAMetalLayer 用的 Metal 设备
pub fn device_of(layer: Id) -> Id {
    let layer = layer as usize;
    // 安全：同上
    on_main(move |runtime| unsafe { object(runtime, layer as Id, c"device") as usize }).unwrap_or(0) as Id
}

/// `NSPoint` / `CGPoint`
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

/// `kVK_ANSI_Q`（`Events.h`）：和 Command 一起是退出
const QUIT_KEY: u16 = 0x0C;

mod behind;
#[cfg(target_arch = "x86_64")]
pub(crate) mod console;
pub mod cursor;
mod dock;
pub(crate) mod edit;
mod file_drop;
pub(crate) mod hotkey;
pub(crate) mod images;
mod incoming;
pub(crate) mod macfeel;
pub(crate) mod media;
pub mod offscreen;
pub(crate) mod outgoing;
pub mod panel;
pub(crate) mod panels;
mod paste;
pub mod pasteboard;
pub mod relay;
pub(crate) mod sleep;
pub(crate) mod speech;
pub(crate) mod spelling;
pub mod surfaces;
pub(crate) mod tray;
pub(crate) mod webview;
pub(crate) mod workspace;

/// `NSEvent.h` 的 NSEventType
mod event_type {
    pub const LEFT_DOWN: u64 = 1;
    pub const LEFT_UP: u64 = 2;
    pub const RIGHT_DOWN: u64 = 3;
    pub const RIGHT_UP: u64 = 4;
    pub const MOUSE_EXITED: u64 = 9;
    pub const KEY_DOWN: u64 = 10;
    pub const KEY_UP: u64 = 11;
    pub const FLAGS_CHANGED: u64 = 12;
    pub const APPLICATION_DEFINED: u64 = 15;
    pub const SCROLL_WHEEL: u64 = 22;
    pub const OTHER_DOWN: u64 = 25;
    pub const OTHER_UP: u64 = 26;
}

/// 主线程的事件循环（ADR 0272，[`crate::main_thread::use_event_pump`]）：一个个取 AppKit 的事件（`nextEventMatchingMask:…`），
/// 键盘、鼠标换好交给输入线程（[`take_event`]），要 AppKit 自己做的（拖标题栏、改大小、关窗口按钮、Mac 系统快捷键）再 `sendEvent:`。
/// 每个事件包在自己的 autorelease pool 里；开出去的线程做完了就回来
fn pump() {
    let Some(runtime) = runtime() else { return };
    // 安全：在主线程上；类、方法、常量照 AppKit、Foundation 的头文件，参数类型照方法的声明
    unsafe {
        let outer = object(runtime, class(runtime, c"NSAutoreleasePool"), c"new");
        let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
        if let Some(delegate) = application_delegate(runtime) {
            with_object(runtime, application, c"setDelegate:", delegate);
        }
        let until = object(runtime, class(runtime, c"NSDate"), c"distantFuture");
        // NSDefaultRunLoopMode（Foundation 导出的 NSString 常量）
        let mode = libc::dlsym(libc::RTLD_DEFAULT, c"NSDefaultRunLoopMode".as_ptr()).cast::<Id>();
        if mode.is_null() {
            object(runtime, outer, c"drain");
            return;
        }
        let mode = mode.read();
        let next = send::<extern "C" fn(Id, Id, u64, Id, Id, bool) -> Id>(runtime);
        let next_event = sel(runtime, c"nextEventMatchingMask:untilDate:inMode:dequeue:");
        while !crate::main_thread::finished() {
            let pool = object(runtime, class(runtime, c"NSAutoreleasePool"), c"new");
            // NSEventMaskAny 是 NSUIntegerMax
            let event = next(application, next_event, u64::MAX, cursor::until(runtime, until), mode, true);
            // Apple NSApplication.sendEvent。文件面板的键鼠、输入法和快捷键都交给 AppKit。
            if !event.is_null() && (panels::keainie_panel_active() || take_event(runtime, event)) {
                with_object(runtime, application, c"sendEvent:", event);
            }
            object(runtime, pool, c"drain");
        }
        object(runtime, outer, c"drain");
    }
}

/// 让 [`pump`] 马上从等事件里出来：放一个程序自己的事件（NSEventTypeApplicationDefined）到最前面。在主线程上叫
fn wake() {
    let Some(runtime) = runtime() else { return };
    // 安全：在主线程上；方法照 `NSEvent.h`、`NSApplication.h` 的声明
    unsafe {
        let make = send::<extern "C" fn(Id, Id, u64, Point, u64, f64, i64, Id, i16, i64, i64) -> Id>(runtime);
        let event = make(
            class(runtime, c"NSEvent"),
            sel(
                runtime,
                c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:",
            ),
            event_type::APPLICATION_DEFINED,
            Point::default(),
            0,
            0.0,
            0,
            std::ptr::null_mut(),
            0,
            0,
            0,
        );
        if !event.is_null() {
            let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
            send::<extern "C" fn(Id, Id, Id, bool)>(runtime)(
                application,
                sel(runtime, c"postEvent:atStart:"),
                event,
                true,
            );
        }
    }
}

/// 一个事件：键盘、鼠标、滚轮换成 [`crate::mac_input::MacInput`] 交给输入线程；答还要不要交给 AppKit。
/// 按键不交（没有哪个视图收，AppKit 会「嘟」一声），Mac 系统快捷键除外；鼠标照样交（标题栏、边框、按钮要它）
///
/// 安全：在主线程上，`event` 是取到的 NSEvent
unsafe fn take_event(runtime: &Runtime, event: Id) -> bool {
    use crate::mac_input::{deliver, MacInput, Modifiers, Scroll};
    use base_nt::input::Button;
    use event_type::*;
    let unsigned = |name: &CStr| send::<extern "C" fn(Id, Id) -> u64>(runtime)(event, sel(runtime, name));
    let key_code = || send::<extern "C" fn(Id, Id) -> u16>(runtime)(event, sel(runtime, c"keyCode"));
    let kind = unsigned(c"type");
    // Apple NSWindow.sheetParent：只有这张表单和它的父窗口由 AppKit 单独收键鼠。
    if matches!(kind, KEY_DOWN | KEY_UP | FLAGS_CHANGED | 1..=7 | 25..=27 | SCROLL_WHEEL) && macfeel::hung_event(event)
    {
        return true;
    }
    if matches!(kind, KEY_DOWN | LEFT_DOWN | RIGHT_DOWN | OTHER_DOWN | SCROLL_WHEEL) {
        sleep::activity();
    }
    // NSDraggingSession 要用发起拖放的真实事件。
    if matches!(kind, 1 | 2 | 6) {
        outgoing::event(event);
    }
    // NSView.hitTest、NSResponder：网页接住的点击和滚动不能同时交给下层程序。
    if matches!(kind, KEY_DOWN | KEY_UP | FLAGS_CHANGED | 1..=7 | 25..=27 | SCROLL_WHEEL) {
        if let Some(send) = webview::key(event) {
            return send;
        }
    }
    match kind {
        KEY_DOWN | KEY_UP => {
            let flags = unsigned(c"modifierFlags");
            let code = key_code();
            let up = kind == KEY_UP;
            // ADR 0328：只去掉 Carbon 也给过的物理组合。Command 换好以后由 Windows 侧认热键。
            if up && edit::keainie_edit_key(event, true) {
                crate::mac_input::deliver(crate::mac_input::MacInput::ImeRelease(code));
                return false;
            }
            if !Modifiers::command(flags) {
                if !up && hotkey::registered(code, flags) {
                    return false;
                }
                #[cfg(target_arch = "x86_64")]
                if console::key(event, up) {
                    return false;
                }
                if !up && edit::keainie_edit_key(event, false) {
                    return false;
                }
            }
            // Command 或 Control 加 Z、Y 撤销重做由文档处理，不让临时拼音占一步。
            if !up && matches!(code, 0x06 | 0x10) && (Modifiers::command(flags) || flags & (1 << 18) != 0) {
                edit::keainie_edit_cancel();
            }
            let (inputs, mac) = command::keyboard(|k| k.stroke(code, up, flags));
            // 先让 AppKit 处理原来的 Cmd-V，退出 paste: 后再让 Windows 程序取这一次的内容。
            if !up && code == 9 && Modifiers::only_command(flags) && command::keyboard(|k| k.pasting()) {
                paste::equivalent(runtime, event);
            }
            command::send(inputs);
            if !mac || up {
                return mac;
            }
            // 没有菜单。照 AppKit 的 NSApplication、NSWindow 标准动作做（退出仍问委托，ADR 0279）。
            let app = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
            match code {
                0x32 => {
                    dock::cycle(runtime, app, flags & (1 << 17) != 0);
                    return false;
                }
                QUIT_KEY => with_object(runtime, app, c"terminate:", std::ptr::null_mut()),
                0x04 => with_object(runtime, app, c"hide:", std::ptr::null_mut()),
                0x2e | 0x03 => {
                    let window = object(runtime, app, c"keyWindow");
                    let action = if code == 0x2e { c"performMiniaturize:" } else { c"toggleFullScreen:" };
                    with_object(runtime, window, action, std::ptr::null_mut())
                }
                _ => return true,
            };
            false
        }
        FLAGS_CHANGED => {
            let (code, flags) = (key_code(), unsigned(c"modifierFlags"));
            // Apple「NSEvent.flagsChanged」、kVK_CapsLock。清组字，不改输入源或按键状态。
            if code == 0x39 {
                edit::keainie_edit_cancel();
            }
            command::send(command::keyboard(|k| k.changed(code, flags)));
            false
        }
        1..=7 | 25..=27 => {
            // 菜单栏按钮交给 AppKit，只走一次 action，不再点穿到底下的 Windows 窗口。
            if tray::owns(object(runtime, event, c"window")) {
                return true;
            }
            let locked = cursor::locked();
            let (x, y) = screen_point(runtime, event);
            let button = match kind {
                LEFT_DOWN | LEFT_UP => Some(Button::Left),
                RIGHT_DOWN | RIGHT_UP => Some(Button::Right),
                // buttonNumber：0 左、1 右、2 中（`NSEvent.h`），再往上是侧键，照编号后退、前进
                OTHER_DOWN | OTHER_UP => match unsigned(c"buttonNumber") {
                    2 => Some(Button::Middle),
                    3 => Some(Button::X1),
                    4 => Some(Button::X2),
                    _ => None,
                },
                _ => None,
            };
            match (kind, button) {
                (LEFT_DOWN | RIGHT_DOWN | OTHER_DOWN, Some(button)) => {
                    let flags = unsigned(c"modifierFlags");
                    // NSTextInputContext.discardMarkedText：先撤旧标记，再让程序移动选区。
                    edit::keainie_edit_click(event);
                    command::send(command::keyboard(|k| k.click(flags)));
                    deliver(MacInput::Button { button, up: false, x, y })
                }
                (LEFT_UP | RIGHT_UP | OTHER_UP, Some(button)) => deliver(MacInput::Button { button, up: true, x, y }),
                (LEFT_DOWN | RIGHT_DOWN | OTHER_DOWN | LEFT_UP | RIGHT_UP | OTHER_UP, None) => {}
                // 挪、拖：光标关住时只交挪了多少（ADR 0287）
                _ if locked => {
                    let (dx, dy) = cursor::delta(runtime, event);
                    if (dx, dy) != (0, 0) {
                        deliver(MacInput::Delta { dx, dy });
                    }
                }
                _ => deliver(MacInput::Move { x, y }),
            }
            cursor::apply_here(runtime);
            true
        }
        // 离开了一个窗口的内容区：到了自己别的窗口、标题栏上的当挪；到了别的程序上面的，盯着的窗口都要知道离开了
        MOUSE_EXITED => {
            if !cursor::locked() {
                let (x, y) = screen_point(runtime, event);
                let at = send::<extern "C" fn(Id, Id) -> Point>(runtime)(
                    class(runtime, c"NSEvent"),
                    sel(runtime, c"mouseLocation"),
                );
                let ours = ours_at(runtime, at);
                deliver(if ours { MacInput::Move { x, y } } else { MacInput::Gone { x, y } });
            }
            true
        }
        SCROLL_WHEEL => {
            // NSEvent.scrollingDeltaX/Y 已按自然滚动开关换好方向，惯性和双轴整件交给输入线程。
            let delta = send::<extern "C" fn(Id, Id) -> f64>(runtime);
            deliver(MacInput::Scroll(Scroll {
                x: -delta(event, sel(runtime, c"scrollingDeltaX")),
                y: delta(event, sel(runtime, c"scrollingDeltaY")),
                precise: answer_bool(runtime, event, c"hasPreciseScrollingDeltas"),
                phase: unsigned(c"phase"),
                momentum: unsigned(c"momentumPhase"),
                pages: answer_bool(runtime, class(runtime, c"NSEvent"), c"isSwipeTrackingFromScrollEventsEnabled"),
            }));
            true
        }
        _ => true,
    }
}

/// 程序正拖着窗口走（[`crate::calls`] 的拖动循环）
static FOLLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 拖动开始、结束：这时鼠标事件的位置看光标此刻在屏幕哪（[`screen_point`]）
pub fn follow_cursor(on: bool) {
    FOLLOW.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// 鼠标事件在 Windows 屏幕坐标的哪一点：`locationInWindow` 在窗口里（没有窗口时就是屏幕上的），换到屏幕上，再上下翻过来
///
/// 窗口正跟着光标走时（[`follow_cursor`]），事件里的位置是照窗口挪以前算的、换算用的却是挪以后的，两头对不上会来回抖，
/// 看光标此刻在哪（`NSEvent.mouseLocation`，屏幕坐标）
///
/// 安全：在主线程上，`event` 是鼠标事件
unsafe fn screen_point(runtime: &Runtime, event: Id) -> (i32, i32) {
    if FOLLOW.load(std::sync::atomic::Ordering::Relaxed) {
        let at =
            send::<extern "C" fn(Id, Id) -> Point>(runtime)(class(runtime, c"NSEvent"), sel(runtime, c"mouseLocation"));
        let (x, y) = windows_point(runtime, at);
        return (x.floor() as i32, y.floor() as i32);
    }
    let at = send::<extern "C" fn(Id, Id) -> Point>(runtime)(event, sel(runtime, c"locationInWindow"));
    let window = object(runtime, event, c"window");
    let at = if window.is_null() {
        at
    } else {
        send::<extern "C" fn(Id, Id, Point) -> Point>(runtime)(window, sel(runtime, c"convertPointToScreen:"), at)
    };
    let (x, y) = windows_point(runtime, at);
    (x.floor() as i32, y.floor() as i32)
}

/// 画面视图 `picture` 的图层上摆着的：宽、高、客户区 (`x`, `y`) 那个像素（0xRRGGBB），出了画面的答 0；还没摆的答 None
///
/// 安全：同 [`picture_pixels`]
unsafe fn read_picture(runtime: &Runtime, picture: usize, x: usize, y: usize) -> Option<(usize, usize, u32)> {
    let (width, height, pixels) = picture_pixels(runtime, picture)?;
    // 给的是客户区坐标
    let (dx, dy) = client_at(picture);
    let (x, y) = (x + dx.max(0) as usize, y + dy.max(0) as usize);
    let pixel = if x < width && y < height { pixels.get(y * width + x).copied().unwrap_or(0) } else { 0 };
    Some((width, height, pixel))
}

/// 画面视图 `picture` 的图层上摆着的整张：宽、高、一行行从上往下的像素（0xRRGGBB）；还没摆的答 None
///
/// 安全：在主线程上；`picture` 是还在的画面视图。函数都是 CoreGraphics、CoreFoundation 公开的，类型照头文件；拷出来的数据用完放掉
unsafe fn picture_pixels(runtime: &Runtime, picture: usize) -> Option<(usize, usize, Vec<u32>)> {
    let find = |name: &CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
    let names = [
        c"CGImageGetWidth",
        c"CGImageGetHeight",
        c"CGImageGetBytesPerRow",
        c"CGImageGetDataProvider",
        c"CGDataProviderCopyData",
        c"CFDataGetBytePtr",
        c"CFDataGetLength",
        c"CFRelease",
    ];
    let found: Vec<*mut c_void> = names.iter().map(|n| find(n)).collect();
    if found.iter().any(|f| f.is_null()) {
        return None;
    }
    let size = |f: *mut c_void| std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id) -> usize>(f);
    let object_of = |f: *mut c_void| std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id) -> Id>(f);
    let bytes = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id) -> *const u8>(found[5]);
    let release = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id)>(found[7]);
    let layer = object(runtime, picture as Id, c"layer");
    let image = object(runtime, layer, c"contents");
    if image.is_null() {
        return None;
    }
    let (width, height, row) = (size(found[0])(image), size(found[1])(image), size(found[2])(image));
    let data = object_of(found[4])(object_of(found[3])(image));
    if data.is_null() {
        return None;
    }
    let length = size(found[6])(data);
    let all = std::slice::from_raw_parts(bytes(data), length);
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let at = y * row + x * 4;
            pixels.push(
                all.get(at..at + 4).map_or(0, |p| u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0])),
            );
        }
    }
    release(data);
    Some((width, height, pixels))
}

/// 最新建的那个窗口（出错框、对话框这些后弹出来的）：标题，画面上暗的像素有多少（有字就有一些），客户区左上角在 Windows 屏幕坐标的哪一点
///
/// 安全：在主线程上
unsafe fn newest_window(runtime: &Runtime) -> Option<(String, usize, (f64, f64))> {
    let picture = PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).last().copied()?;
    let view = picture as Id;
    let window = object(runtime, view, c"window");
    if window.is_null() {
        return None;
    }
    let title = object(runtime, window, c"title");
    let text = if title.is_null() {
        std::ptr::null()
    } else {
        send::<extern "C" fn(Id, Id) -> *const std::ffi::c_char>(runtime)(title, sel(runtime, c"UTF8String"))
    };
    let title = if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() };
    // 暗：红绿蓝加起来不到 0x180（字是黑的，背景、按钮面是浅的）
    let dark = picture_pixels(runtime, picture).map_or(0, |(_, _, pixels)| {
        pixels.iter().filter(|&&p| (p >> 16 & 0xff) + (p >> 8 & 0xff) + (p & 0xff) < 0x180).count()
    });
    // 视图不翻转，左上角是 (0, 高)；换到窗口、屏幕上，再上下翻过来
    let bounds = answer_rect(runtime, view, c"bounds");
    let corner = send::<extern "C" fn(Id, Id, Point, Id) -> Point>(runtime)(
        view,
        sel(runtime, c"convertPoint:toView:"),
        Point { x: 0.0, y: bounds.height },
        std::ptr::null_mut(),
    );
    let corner =
        send::<extern "C" fn(Id, Id, Point) -> Point>(runtime)(window, sel(runtime, c"convertPointToScreen:"), corner);
    let (left, top) = windows_point(runtime, corner);
    let (dx, dy) = client_at(picture);
    Some((title, dark, (left + f64::from(dx), top + f64::from(dy))))
}

/// 测试用（ADR 0272）：环境变量 `KEAINIE_BASE_FAKE_INPUT` 给一个文件，头一个窗口摆出来以后照它一行行造事件，放进 AppKit 的事件队列，
/// 和真的键盘鼠标走同一条路（[`pump`]、[`take_event`]、输入线程），不碰真的光标和别的程序。每行一件：
/// - `wait <毫秒>`
/// - `mark <文件>`：建这个空文件；`until <文件>`：等这个文件有了再往下（最多 30 秒，每 5 毫秒看一次）。外面的脚本拿它们对时（M4：截 Metal 画的画面）
/// - `zero`：从现在起算；`at <毫秒>`：等到 zero 以后这么多毫秒（M6：照谱面的时间点按键，一长串 `wait` 每次多睡一点会越积越多）
/// - `command left|right down|up`：和台子相同，后面的键和点击带上按着的 Command
/// - `key <Mac 键码，十六进制> down|up [修饰键位，十六进制]`；`flags <Mac 键码> <修饰键位，十六进制>`（修饰键变了，flagsChanged）
/// - `move <x> <y>`；`left|right|middle down|up <x> <y>`（Windows 屏幕坐标）
/// - `wheel <行数>`
/// - `picture <x> <y>`：头一个窗口的画面上（客户区坐标）那个像素是什么颜色，打一行 `MacInput/picture\t<x>,<y>=<RRGGBB>`（ADR 0277）
/// - `frame`：头一个窗口的 NSWindowStyleMask、盖没盖满它所在的屏、窗口层级，程序的 presentationOptions，打一行 `MacInput/frame`（ADR 0280）
/// - `dialog`：最新建的那个窗口的标题、画面上有没有字（暗的像素多于 30 个），打一行 `MacInput/dialog`（ADR 0290）
/// - `click <x> <y>`：在最新建的那个窗口的客户区 (x, y) 按下、松开左键（出错框的按钮摆在哪是借来的 user32 排的，屏幕多大都一样）
/// - `shot <文件> [第几个]`：一个窗口的整幅画面存成 24 位 BMP（里程碑 M2：看界面对不对、给人看截图），打一行 `MacInput/shot\t<宽>x<高>`；
///   第几个按建的先后从 0 数，不给是 0，`last` 是最后建的（弹出来的对话框）
///
/// 事件用 CoreGraphics 公开的 `CGEventCreateKeyboardEvent`、`CGEventCreateMouseEvent`、`CGEventCreateScrollWheelEvent` 造，
/// `+[NSEvent eventWithCGEvent:]` 换成 NSEvent，`-[NSApplication postEvent:atStart:]` 放进队列
fn play_fake_input(script: std::path::PathBuf) {
    let Ok(text) = std::fs::read_to_string(&script) else { return };
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let _ = std::thread::Builder::new().name("keainie-fake-input".into()).spawn(move || {
        let mut zero = std::time::Instant::now();
        let mut commands = 0;
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["wait", ms] => std::thread::sleep(std::time::Duration::from_millis(ms.parse().unwrap_or(0))),
                ["zero"] => zero = std::time::Instant::now(),
                ["at", ms] => {
                    let when = zero + std::time::Duration::from_millis(ms.parse().unwrap_or(0));
                    std::thread::sleep(when.saturating_duration_since(std::time::Instant::now()));
                }
                ["mark", path] => {
                    // 和外面的验收脚本对时：建一个空文件说「走到这儿了」
                    let _ = std::fs::write(path, b"");
                }
                ["until", path] => {
                    // 等外面的验收脚本建好这个文件再往下走（它截完图了），最多等 30 秒
                    let path = std::path::Path::new(path);
                    for _ in 0..6000 {
                        if path.exists() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
                ["frame"] => {
                    // 头一个窗口在 Mac 上的样式、盖没盖满主显示器，程序的 presentationOptions（ADR 0280）
                    let read = on_main(move |runtime| {
                        let first =
                            PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).first().copied()?;
                        // 安全：在主线程上；画面视图还在
                        unsafe {
                            let window = object(runtime, first as Id, c"window");
                            if window.is_null() {
                                return None;
                            }
                            let mask =
                                send::<extern "C" fn(Id, Id) -> u64>(runtime)(window, sel(runtime, c"styleMask"));
                            let frame = answer_rect(runtime, window, c"frame");
                            let screen = object(runtime, window, c"screen");
                            let covers = !screen.is_null() && {
                                let area = answer_rect(runtime, screen, c"frame");
                                (frame.x, frame.y, frame.width, frame.height)
                                    == (area.x, area.y, area.width, area.height)
                            };
                            let level = send::<extern "C" fn(Id, Id) -> i64>(runtime)(window, sel(runtime, c"level"));
                            Some((mask, covers, level, presentation_options(runtime)))
                        }
                    });
                    match read.flatten() {
                        Some((mask, covers, level, options)) => {
                            println!(
                                "MacInput/frame\tmask={mask:x} covers={} level={level} options={options:x}",
                                u8::from(covers)
                            );
                        }
                        None => println!("MacInput/frame\tnone"),
                    }
                }
                ["dialog"] => match on_main(|runtime| {
                    // 安全：在主线程上
                    unsafe { newest_window(runtime) }
                })
                .flatten()
                {
                    Some((title, dark, _)) => println!("MacInput/dialog\ttitle={title} text={}", u8::from(dark > 30)),
                    None => println!("MacInput/dialog\tnone"),
                },
                ["click", x, y] => {
                    let (x, y) = (x.parse::<f64>().unwrap_or(0.0), y.parse::<f64>().unwrap_or(0.0));
                    on_main(move |runtime| {
                        // 安全：在主线程上；造的事件和 `left down|up` 一样
                        unsafe {
                            if let Some((_, _, (left, top))) = newest_window(runtime) {
                                for state in ["down", "up"] {
                                    let words = ["left", state, &(left + x).to_string(), &(top + y).to_string()]
                                        .map(str::to_owned);
                                    post_fake_event(runtime, &words, commands);
                                }
                            }
                        }
                    });
                }
                ["picture", x, y] => {
                    let (x, y) = (x.parse().unwrap_or(0), y.parse().unwrap_or(0));
                    let read = on_main(move |runtime| {
                        let first =
                            PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).first().copied()?;
                        // 安全：在主线程上；表里的画面视图都还在（拆的时候也在主线程上先从表里去掉）
                        unsafe { read_picture(runtime, first, x, y) }
                    });
                    match read.flatten() {
                        Some((_, _, pixel)) => println!("MacInput/picture\t{x},{y}={pixel:06x}"),
                        None => println!("MacInput/picture\t{x},{y}=none"),
                    }
                }
                ["shot", path, which @ ..] => {
                    let which = which.first().copied().unwrap_or("0").to_owned();
                    let read = on_main(move |runtime| {
                        let pictures = PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        let first = if which == "last" {
                            pictures.last().copied()?
                        } else {
                            pictures.get(which.parse::<usize>().ok()?).copied()?
                        };
                        drop(pictures);
                        // 安全：在主线程上；表里的画面视图都还在
                        unsafe { picture_pixels(runtime, first) }
                    });
                    match read.flatten() {
                        Some((width, height, pixels)) if std::fs::write(path, bmp(width, height, &pixels)).is_ok() => {
                            println!("MacInput/shot\t{width}x{height}");
                        }
                        _ => println!("MacInput/shot\tnone"),
                    }
                }
                [] => {}
                _ => {
                    let mut words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
                    if let Some((code, flags)) = command::script(&words, &mut commands) {
                        words = vec!["flags".into(), format!("{code:x}"), format!("{flags:x}")];
                    }
                    on_main(move |runtime| {
                        // 安全：在主线程上；CoreGraphics、AppKit 公开的函数和方法
                        unsafe { post_fake_event(runtime, &words, commands) }
                    });
                }
            }
        }
    });
}

/// 一张从上往下、0xRRGGBB 的画面换成 24 位 BMP 文件（BITMAPFILEHEADER、BITMAPINFOHEADER，文档「Bitmap Storage」：
/// 一行行从下往上存，每行 BGR、补齐到 4 字节）
pub(crate) fn bmp(width: usize, height: usize, pixels: &[u32]) -> Vec<u8> {
    let row = (width * 3).div_ceil(4) * 4;
    let image = row * height;
    let mut out = Vec::with_capacity(54 + image);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + image) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(image as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for y in (0..height).rev() {
        let start = out.len();
        for x in 0..width {
            let p = pixels.get(y * width + x).copied().unwrap_or(0);
            out.extend_from_slice(&[p as u8, (p >> 8) as u8, (p >> 16) as u8]);
        }
        out.resize(start + row, 0);
    }
    out
}

/// 脚本的 `close`（ADR 0276）：有关闭按钮、看得见的我们的窗口，照点了关闭按钮那样问 `windowShouldClose:`（AppKit 点关闭按钮时问的就是它）。
/// 不用 `performClose:`：答 NO 时它要响一声（AppKit 文档）。没有关闭按钮的（样式换错了）不问，题里就收不到关窗口
///
/// 安全：在主线程上
unsafe fn press_close_buttons(runtime: &Runtime) {
    // NSWindowCloseButton（`NSWindow.h` 的 NSWindowButton）
    const CLOSE_BUTTON: u64 = 0;
    let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
    let windows = object(runtime, application, c"windows");
    let count = send::<extern "C" fn(Id, Id) -> u64>(runtime)(windows, sel(runtime, c"count"));
    let should_close = sel(runtime, c"windowShouldClose:");
    for index in 0..count {
        let window = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime)(windows, sel(runtime, c"objectAtIndex:"), index);
        let ours = send::<extern "C" fn(Id, Id, Id) -> bool>(runtime)(
            window,
            sel(runtime, c"respondsToSelector:"),
            should_close,
        );
        let visible = send::<extern "C" fn(Id, Id) -> bool>(runtime)(window, sel(runtime, c"isVisible"));
        let button = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime)(
            window,
            sel(runtime, c"standardWindowButton:"),
            CLOSE_BUTTON,
        );
        if ours && visible && !button.is_null() {
            send::<extern "C" fn(Id, Id, Id) -> bool>(runtime)(window, should_close, window);
        }
    }
}

/// 照一行造一个事件放进队列（[`play_fake_input`]）；看不懂的行不管
///
/// 安全：在主线程上
unsafe fn post_fake_event(runtime: &Runtime, words: &[String], commands: u64) {
    type KeyboardEvent = unsafe extern "C" fn(*const c_void, u16, bool) -> *mut c_void;
    type MouseEvent = unsafe extern "C" fn(*const c_void, u32, Point, u32) -> *mut c_void;
    // 只给一个轮子：后面可变的参数一个也不带，照不可变参数的样子叫
    type ScrollEvent = unsafe extern "C" fn(*const c_void, u32, u32, i32) -> *mut c_void;
    type SetType = unsafe extern "C" fn(*mut c_void, u32);
    type SetFlags = unsafe extern "C" fn(*mut c_void, u64);
    type SetField = unsafe extern "C" fn(*mut c_void, u32, i64);
    type Release = unsafe extern "C" fn(*const c_void);
    let find = |name: &CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
    let functions = [
        c"CGEventCreateKeyboardEvent",
        c"CGEventCreateMouseEvent",
        c"CGEventCreateScrollWheelEvent",
        c"CGEventSetType",
        c"CGEventSetFlags",
        c"CFRelease",
        c"CGEventSetIntegerValueField",
    ]
    .map(find);
    if functions.iter().any(|f| f.is_null()) {
        return;
    }
    let [keyboard, mouse, scroll, set_type, set_flags, release, set_field] = functions;
    if words.len() == 1 && words[0] == "close" {
        press_close_buttons(runtime);
        return;
    }
    let hex = |w: &str| u64::from_str_radix(w.trim_start_matches("0x"), 16).ok();
    let number = |w: &str| w.parse::<f64>().ok();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let event = match words.as_slice() {
        ["key", code, state] => {
            let Some(code) = hex(code) else { return };
            std::mem::transmute::<*mut c_void, KeyboardEvent>(keyboard)(std::ptr::null(), code as u16, *state == "down")
        }
        ["key", code, state, flags] => {
            // 带着修饰键按（Cmd-Q 这样的快捷键，ADR 0279）
            let (Some(code), Some(flags)) = (hex(code), hex(flags)) else { return };
            let event = std::mem::transmute::<*mut c_void, KeyboardEvent>(keyboard)(
                std::ptr::null(),
                code as u16,
                *state == "down",
            );
            if !event.is_null() {
                std::mem::transmute::<*mut c_void, SetFlags>(set_flags)(event, flags);
            }
            event
        }
        ["flags", code, flags] => {
            let (Some(code), Some(flags)) = (hex(code), hex(flags)) else { return };
            let event =
                std::mem::transmute::<*mut c_void, KeyboardEvent>(keyboard)(std::ptr::null(), code as u16, true);
            if !event.is_null() {
                // kCGEventFlagsChanged 是 12；修饰键位和 AppKit 的一样
                std::mem::transmute::<*mut c_void, SetType>(set_type)(event, 12);
                std::mem::transmute::<*mut c_void, SetFlags>(set_flags)(event, flags);
            }
            event
        }
        [button @ ("move" | "left" | "right" | "middle"), rest @ ..] => {
            // CGEventType、CGMouseButton（`CGEventTypes.h`）：挪 5；左 1、2；右 3、4；别的键 25、26，中键是 2 号
            let (kind, which, place) = match (*button, rest) {
                ("move", place) => (5, 0, place),
                ("left", ["down", place @ ..]) => (1, 0, place),
                ("left", ["up", place @ ..]) => (2, 0, place),
                ("right", ["down", place @ ..]) => (3, 1, place),
                ("right", ["up", place @ ..]) => (4, 1, place),
                ("middle", ["down", place @ ..]) => (25, 2, place),
                ("middle", ["up", place @ ..]) => (26, 2, place),
                _ => return,
            };
            let [Some(x), Some(y)] = [place.first(), place.get(1)].map(|w| w.and_then(|w| number(w))) else { return };
            // CoreGraphics 的屏幕坐标也从主屏左上角往下算，和 Windows 一样（`KEAINIE_BASE_SHOW_ON` 时挪到那块屏上）
            std::mem::transmute::<*mut c_void, MouseEvent>(mouse)(std::ptr::null(), kind, global_point(x, y), which)
        }
        ["delta", dx, dy] => {
            // 光标关住时的挪（ADR 0287）：挪 5，位置随便给，kCGMouseEventDeltaX 4、kCGMouseEventDeltaY 5（`CGEventTypes.h`）
            let (Some(dx), Some(dy)) = (number(dx), number(dy)) else { return };
            let event = std::mem::transmute::<*mut c_void, MouseEvent>(mouse)(std::ptr::null(), 5, Point::default(), 0);
            if !event.is_null() {
                std::mem::transmute::<*mut c_void, SetField>(set_field)(event, 4, dx as i64);
                std::mem::transmute::<*mut c_void, SetField>(set_field)(event, 5, dy as i64);
            }
            event
        }
        ["wheel", lines] => {
            let Some(lines) = number(lines) else { return };
            // kCGScrollEventUnitLine 是 1，一个轮子
            std::mem::transmute::<*mut c_void, ScrollEvent>(scroll)(std::ptr::null(), 1, 1, lines as i32)
        }
        _ => return,
    };
    if event.is_null() {
        return;
    }
    if commands != 0 {
        let extra = match words.as_slice() {
            ["key", _, _, value] | ["flags", _, value] => hex(value).unwrap_or(0),
            _ => 0,
        };
        std::mem::transmute::<*mut c_void, SetFlags>(set_flags)(event, commands | extra);
    }
    let ns_event = with_object(runtime, class(runtime, c"NSEvent"), c"eventWithCGEvent:", event);
    if !ns_event.is_null() {
        let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
        send::<extern "C" fn(Id, Id, Id, bool)>(runtime)(
            application,
            sel(runtime, c"postEvent:atStart:"),
            ns_event,
            false,
        );
    }
    std::mem::transmute::<*mut c_void, Release>(release)(event);
}

#[cfg(test)]
mod tests {
    use super::{bmp, bounded, drawable, style_mask, Rect, MOST};

    /// 3×2 的画面：文件头的大小、从下往上存、每行补齐到 4 字节、BGR 次序
    #[test]
    fn a_shot_is_a_bottom_up_bgr_bitmap() {
        let b = bmp(3, 2, &[0x112233, 0x445566, 0x778899, 0xaabbcc, 0xddeeff, 0x010203]);
        assert_eq!(&b[..2], b"BM");
        assert_eq!(b.len(), 54 + 12 * 2, "每行 9 字节补到 12");
        assert_eq!(u32::from_le_bytes(b[2..6].try_into().unwrap()) as usize, b.len());
        assert_eq!(&b[54..57], &[0xcc, 0xbb, 0xaa], "头一行存的是最下面那行");
        assert_eq!(&b[66..69], &[0x33, 0x22, 0x11]);
        assert_eq!(&b[63..66], &[0, 0, 0], "补齐的字节");
    }

    #[test]
    fn metal_drawables_use_window_pixels() {
        let area = Rect { width: 300.5, height: 199.5, ..Rect::default() };
        let size = drawable(area, 2.0);
        assert_eq!((size.x, size.y), (601.0, 399.0));
        let old = drawable(Rect { width: 1280.0, height: 720.0, ..area }, 1.0);
        assert_eq!((old.x, old.y), (1280.0, 720.0));
    }

    /// 7zFM 建窗口时给了 CW_USEDEFAULT，底座原样交过来，Mac 那边算出 x = -2147482360（ADR 0307）：AppKit 要求窗口框整个在
    /// `(INT_MIN, INT_MIN, INT_MAX - INT_MIN, INT_MAX - INT_MIN)` 里，不然抛 NSInternalInconsistencyException、整个程序崩。
    /// 交给 AppKit 以前收进 ±MOST，再加上标题栏也远在那个范围里；平常的坐标不动
    #[test]
    fn frames_stay_where_appkit_accepts_them() {
        let wild = bounded(Rect { x: -2147482360.0, y: 2147484689.0, width: 120.0, height: 33.0 });
        assert!(wild.x >= -MOST && wild.y <= MOST && wild.x + wild.width <= MOST && wild.y + wild.height <= MOST);
        assert_eq!((wild.width, wild.height), (120.0, 33.0));
        let huge = bounded(Rect { x: 0.0, y: 0.0, width: 1e12, height: f64::NAN });
        assert!(huge.width <= MOST && huge.height >= 1.0 && huge.height <= MOST);
        assert!(MOST * 4.0 < f64::from(i32::MAX));
        let usual = Rect { x: -1280.0, y: 33.5, width: 800.0, height: 450.0 };
        let kept = bounded(usual);
        assert_eq!((kept.x, kept.y, kept.width, kept.height), (usual.x, usual.y, usual.width, usual.height));
    }

    /// 文档「Window Styles」的几种常见组合换成 NSWindowStyleMask（Titled 1、Closable 2、Miniaturizable 4、Resizable 8）
    #[test]
    fn styles_to_mac() {
        // WS_OVERLAPPEDWINDOW：标题栏、窗口菜单、能拖大小、最小化最大化按钮
        assert_eq!(style_mask(0x00CF_0000), 1 | 2 | 4 | 8);
        // 对话框：WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME，不能拖大小、没有最小化
        assert_eq!(style_mask(0x80C8_0080), 1 | 2);
        // 有标题栏没窗口菜单：没有关闭按钮，WS_MINIMIZEBOX 也不算
        assert_eq!(style_mask(0x00C2_0000), 1);
        // 无边框的弹出窗口（全屏游戏常用）
        assert_eq!(style_mask(0x8000_0000), 0);
        // 只有 WS_BORDER（WS_CAPTION 两位里的一位）不算标题栏
        assert_eq!(style_mask(0x8080_0000), 0);
        // 没标题栏、能拖大小
        assert_eq!(style_mask(0x8004_0000), 8);
    }
}
