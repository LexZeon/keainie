//! Mac 的窗口（ADR 0238，接 ADR 0234、ADR 0237）。
//!
//! - Cocoa 的东西只在 Mac 的主线程上碰：经 [`crate::main_thread::on_main`] 交过去，每件事包在自己的 autorelease pool 里。
//! - 头一回要窗口时才装 AppKit（不开窗口的程序不付那 17～56 毫秒，ADR 0234 量的）。
//! - 只用苹果公开的接口：Objective-C 运行时的 `objc_getClass`、`sel_registerName`、`objc_msgSend`（x86_64 上返回大结构的用
//!   `objc_msgSend_stret`），AppKit、QuartzCore 文档里的类和方法，CoreGraphics 的 `CGMainDisplayID`、`CGDisplayBounds`。
//! - 一个 Windows 像素当一个 Mac 点（Retina、DPI 换算以后做）；Windows 的屏幕坐标从主屏左上角往下算，Mac 的从左下角往上算。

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
}

// 安全：只放函数的地址
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

/// 头一回要时装 AppKit（带上 Foundation、QuartzCore、CoreGraphics 和 Objective-C 运行时）。装不上答 None
fn runtime() -> Option<&'static Runtime> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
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
            if [get_class, selector, send, send_struct, main_display, display_bounds].iter().any(|f| f.is_null()) {
                return None;
            }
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
                })
            }
        })
        .as_ref()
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

/// 主屏多高（Mac 的点）：Windows 的 y 往下长，换成 Mac 的往上长要它
///
/// 安全：在主线程上（CoreGraphics 的这两个哪条线程都行）
unsafe fn main_screen_height(runtime: &Runtime) -> f64 {
    (runtime.display_bounds)((runtime.main_display)()).height
}

/// 一个顶层窗口在 Mac 上的那一半：`NSWindow`，和铺满它内容的客户区视图（Wine 的 winemac.drv 也是这两层，T-265）。
/// 两个都是我们持有的（+1），丢掉时在主线程上关窗口、放掉
pub struct Window {
    window: usize,
    client: usize,
}

impl Window {
    /// 建一个还看不见的窗口：客户区在 Windows 的屏幕坐标 (`left`, `top`)，宽 `width` 高 `height`（像素当点）。
    /// `resizable` 照 WS_THICKFRAME。装不上 AppKit、主线程不在等活时答 None
    pub fn create(left: i32, top: i32, width: i32, height: i32, title: &[u16], resizable: bool) -> Option<Arc<Window>> {
        // NSWindowStyleMaskTitled、Closable、Miniaturizable、Resizable（AppKit 文档「NSWindow.StyleMask」）
        const TITLED_CLOSABLE_MINIATURIZABLE: u64 = 1 | 2 | 4;
        const RESIZABLE: u64 = 8;
        const BACKING_BUFFERED: u64 = 2;
        // NSViewWidthSizable | NSViewHeightSizable：跟着窗口改大小
        const FOLLOW_SIZE: u64 = 2 | 16;
        let title = title.to_vec();
        let (window, client) = on_main(move |runtime| {
            // 安全：在主线程上，类和方法照 AppKit 文档，参数类型照方法的声明
            unsafe {
                let _application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
                let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
                let frame = Rect {
                    x: f64::from(left),
                    y: main_screen_height(runtime) - f64::from(top) - height,
                    width,
                    height,
                };
                let style = TITLED_CLOSABLE_MINIATURIZABLE | if resizable { RESIZABLE } else { 0 };
                let window = object(runtime, class(runtime, c"NSWindow"), c"alloc");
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
                    return (0, 0);
                }
                // 关窗口时不要自己放掉：我们持有它，丢掉时再放
                with_bool(runtime, window, c"setReleasedWhenClosed:", false);
                let text = object(runtime, class(runtime, c"NSString"), c"alloc");
                let init = send::<extern "C" fn(Id, Id, *const u16, u64) -> Id>(runtime);
                let text = init(text, sel(runtime, c"initWithCharacters:length:"), title.as_ptr(), title.len() as u64);
                with_object(runtime, window, c"setTitle:", text);
                object(runtime, text, c"release");
                let content = object(runtime, window, c"contentView");
                let client = object(runtime, class(runtime, c"NSView"), c"alloc");
                let init = send::<extern "C" fn(Id, Id, Rect) -> Id>(runtime);
                let client = init(client, sel(runtime, c"initWithFrame:"), Rect { width, height, ..Rect::default() });
                with_integer(runtime, client, c"setAutoresizingMask:", FOLLOW_SIZE);
                with_object(runtime, content, c"addSubview:", client);
                (window as usize, client as usize)
            }
        })?;
        (window != 0).then(|| Arc::new(Window { window, client }))
    }

    /// 摆到屏幕上、成为前台（ShowWindow）。头一回时这个程序才算一个有 Dock 图标的普通程序
    pub fn show(&self) {
        static LAUNCHED: OnceLock<()> = OnceLock::new();
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有。NSApplicationActivationPolicyRegular 是 0
            unsafe {
                let application = object(runtime, class(runtime, c"NSApplication"), c"sharedApplication");
                LAUNCHED.get_or_init(|| {
                    with_integer(runtime, application, c"setActivationPolicy:", 0);
                    object(runtime, application, c"finishLaunching");
                });
                with_object(runtime, window as Id, c"makeKeyAndOrderFront:", std::ptr::null_mut());
                with_bool(runtime, application, c"activateIgnoringOtherApps:", true);
            }
        });
    }

    /// 客户区挪到 Windows 的屏幕坐标 (`left`, `top`)、改成 `width`×`height`（SetWindowPos，ADR 0259）：
    /// 照内容区算出整个 Mac 窗口（`frameRectForContentRect:`）再摆（`setFrame:display:`），客户区视图跟着改大小
    pub fn place(&self, left: i32, top: i32, width: i32, height: i32) {
        let window = self.window;
        on_main(move |runtime| {
            // 安全：在主线程上；窗口我们持有。两个方法照 AppKit 文档「NSWindow」，NSRect 按值传、按值答
            unsafe {
                let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
                let content = Rect {
                    x: f64::from(left),
                    y: main_screen_height(runtime) - f64::from(top) - height,
                    width,
                    height,
                };
                let frame = std::mem::transmute_copy::<*const c_void, extern "C" fn(Id, Id, Rect) -> Rect>(
                    &runtime.send_struct,
                )(window as Id, sel(runtime, c"frameRectForContentRect:"), content);
                send::<extern "C" fn(Id, Id, Rect, bool)>(runtime)(
                    window as Id,
                    sel(runtime, c"setFrame:display:"),
                    frame,
                    true,
                );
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
}

impl Drop for Window {
    fn drop(&mut self) {
        let (window, client) = (self.window, self.client);
        // 主线程已经收工（程序在退出）时不碰 AppKit，留给进程退出收拾
        on_main(move |runtime| {
            // 安全：在主线程上；两个都是我们持有的
            unsafe {
                object(runtime, client as Id, c"removeFromSuperview");
                object(runtime, client as Id, c"release");
                object(runtime, window as Id, c"close");
                object(runtime, window as Id, c"release");
            }
        });
    }
}

// 安全：只记着两个对象的地址，碰它们都经主线程
unsafe impl Send for Window {}
unsafe impl Sync for Window {}

/// 在 `parent` 下面建一个铺满它、带 CAMetalLayer 的子视图，图层用 `device` 画（DXMT 的 `macdrv_view_create_metal_view`）。
/// 答的视图是调用方持有的（+1），用 [`release_metal_view`] 拆。建不了答空的
pub fn create_metal_view(parent: Id, device: Id) -> Id {
    if parent.is_null() {
        return std::ptr::null_mut();
    }
    const FOLLOW_SIZE: u64 = 2 | 16;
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
            let layer = object(runtime, class(runtime, c"CAMetalLayer"), c"new");
            with_object(runtime, layer, c"setDevice:", device as Id);
            // 图层的像素密度跟窗口所在的屏幕（Retina 是 2）
            let window = object(runtime, parent, c"window");
            let scale = if window.is_null() {
                1.0
            } else {
                send::<extern "C" fn(Id, Id) -> f64>(runtime)(window, sel(runtime, c"backingScaleFactor"))
            };
            send::<extern "C" fn(Id, Id, f64)>(runtime)(layer, sel(runtime, c"setContentsScale:"), scale);
            // 先给图层再要图层：视图托管这个图层（AppKit 文档「wantsLayer」）
            with_object(runtime, view, c"setLayer:", layer);
            with_bool(runtime, view, c"setWantsLayer:", true);
            object(runtime, layer, c"release");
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

/// 子视图有几个
pub fn subview_count(view: Id) -> u64 {
    let view = view as usize;
    // 安全：同上；subviews 答 NSArray，count 答 NSUInteger
    on_main(move |runtime| unsafe {
        let subviews = object(runtime, view as Id, c"subviews");
        send::<extern "C" fn(Id, Id) -> u64>(runtime)(subviews, sel(runtime, c"count"))
    })
    .unwrap_or(0)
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
