//! 给 DXMT 的窗口表 `macdrv_functions`（ADR 0238，接 ADR 0234、ADR 0235）。
//!
//! DXMT 的 winemetal.so 要在客户区上挂 Metal 视图时，用 `dlsym(RTLD_DEFAULT, "macdrv_functions")` 找 Wine 的 Mac 驱动导出的这张表，
//! 只用里面的 5 项（winemetal_unix.c:1671–1738；Wine 11.0 的 winemac.drv/d3dmetal.c:37–66、397–423，Codex T-265，LGPL，只当对接线索）：
//!
//! | 从 1 数 | 偏移 | 做什么 |
//! |---|---|---|
//! | 2 | 8 | `get_win_data(hwnd)`：借窗口记录（前 4 项：hwnd、NSWindow、留空、客户区视图） |
//! | 3 | 16 | `release_win_data(记录)`：还 |
//! | 7 | 48 | `macdrv_view_create_metal_view(客户区视图, 设备)` |
//! | 8 | 56 | `macdrv_view_get_metal_layer(Metal 视图)` |
//! | 9 | 64 | `macdrv_view_release_metal_view(Metal 视图)` |
//!
//! 这张表的布局是 DXMT 和 Wine 的 Mac 驱动之间私下的约定，不是公开接口：哪天 DXMT 的表多一项、挪一格，拿错函数就直接崩，还很难查。
//! 所以底座先认布局，对过的才填表：我们编的 winemetal.so 导出一个记号 [`MARK`]（patches/dxmt/0018，旁边有断言看着布局）；
//! 没有记号的老版认 Mach-O 的 LC_UUID，每次编出来都不一样，只认 [`KNOWN`] 那几份。
//! 不认得的表一直空着，DXMT 见了空的就说建不了 Metal 视图（不崩），底座在标准错误里说这版还没对过。

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use crate::cocoa;

/// Wine 的表有 24 项（x86_64 上 192 字节），DXMT 只读前 9 项。别的空着
#[repr(C)]
pub struct Functions([AtomicPtr<c_void>; 24]);

/// DXMT 找的那张表。可执行文件导出它（`no_mangle`），`used` 让链接器的 dead_strip 留着它
#[allow(non_upper_case_globals)]
#[no_mangle]
#[used]
pub static macdrv_functions: Functions = Functions([const { AtomicPtr::new(std::ptr::null_mut()) }; 24]);

/// winemetal.so 导出的记号：一个 32 位的数，窗口表和窗口记录是第几种布局
pub const MARK: &std::ffi::CStr = c"keainie_window_table";
/// 上面那张表和 [`Record`] 的布局
const LAYOUT: u32 = 1;

/// 没有记号、对过表的布局的 DXMT：winemetal.so 的 LC_UUID 和说明。都是 v0.81（winemetal_unix.c:1671–1682 的表，用前 9 项）
const KNOWN: [([u8; 16], &str); 3] = [
    (
        [0xC2, 0x13, 0xE1, 0x42, 0x92, 0xEF, 0x36, 0x2A, 0xAF, 0x54, 0xA1, 0x71, 0xCD, 0xC1, 0xA5, 0x64],
        "DXMT v0.81 官方",
    ),
    (
        [0x56, 0x97, 0x10, 0x66, 0x4F, 0xE6, 0x3A, 0x2D, 0xB3, 0x4C, 0x31, 0xD2, 0x83, 0xAA, 0xBF, 0x61],
        "Keainie DXMT v0.81-k1、k3（两版的 winemetal 一样）",
    ),
    (
        [0xBF, 0xEF, 0xCA, 0x93, 0x19, 0xDB, 0x3C, 0x87, 0xBE, 0x8E, 0xB3, 0xFA, 0x5A, 0x5D, 0x29, 0x20],
        "Keainie DXMT v0.81-k4 的测试包（带 0009，表没动）",
    ),
];

/// 认得这个 UUID 的 winemetal.so 就答它是哪一版
pub fn recognised(uuid: &[u8; 16]) -> Option<&'static str> {
    KNOWN.iter().find(|(known, _)| known == uuid).map(|(_, name)| *name)
}

/// 这份 winemetal.so 要的表是不是底座给的这一种：有记号的只看记号，没有的看 UUID
pub fn fits(mark: Option<u32>, uuid: Option<&[u8; 16]>) -> bool {
    mark.map_or_else(|| uuid.and_then(recognised).is_some(), |mark| mark == LAYOUT)
}

/// 装上了一个 unix 库：是对过的 DXMT 就填表；叫 winemetal.so 却不认得的，说一声（ADR 0238）
pub fn library_loaded(file_name: &str, mark: Option<u32>, uuid: Option<[u8; 16]>) {
    if fits(mark, uuid.as_ref()) {
        offer();
    } else if file_name == "winemetal.so" {
        let uuid = uuid.map_or_else(|| "没有".into(), |u| u.iter().map(|b| format!("{b:02X}")).collect::<String>());
        diagnostic!(
            "底座：这版 DXMT（winemetal.so，UUID {uuid}）底座还没对过窗口表的布局，不给表：它建不了 Metal 视图"
        );
    }
}

/// 填上 DXMT 用的 5 项
pub fn offer() {
    type Get = extern "C" fn(u64) -> *mut Record;
    type Release = extern "C" fn(*mut Record);
    type Create = extern "C" fn(cocoa::Id, cocoa::Id) -> cocoa::Id;
    type Layer = extern "C" fn(cocoa::Id) -> cocoa::Id;
    type Remove = extern "C" fn(cocoa::Id);
    let entries: [(usize, *mut c_void); 5] = [
        (1, get_win_data as Get as *mut c_void),
        (2, release_win_data as Release as *mut c_void),
        (6, create_metal_view as Create as *mut c_void),
        (7, get_metal_layer as Layer as *mut c_void),
        (8, release_metal_view as Remove as *mut c_void),
    ];
    for (index, function) in entries {
        macdrv_functions.0[index].store(function, Ordering::Release);
    }
}

/// 窗口在 Mac 上的那一半，借着的时候不会没了：顶层窗口是一个 NSWindow，子窗口是顶层窗口里的一块（[`cocoa::panel`]）
#[derive(Clone)]
pub enum Half {
    Top(Arc<cocoa::Window>),
    Child(Arc<cocoa::panel::Panel>),
    /// ADR 0352：顶层窗口的进程收画面。此处只留连接，不把 NSView 地址交过去。
    Far(Arc<cocoa::relay::Sender>),
}

/// 按窗口句柄找它在 Mac 上的那一半（没有就建）：[`serve`] 装上的。不认得的（别的进程的也是）答 None
type Provider = dyn Fn(u32) -> Option<Half> + Send + Sync;
static PROVIDER: RwLock<Option<Arc<Provider>>> = RwLock::new(None);

/// 一个进程一份：DXMT 从它自己的线程上调进来，找不到 `Calls`，经这里找
pub fn serve(provider: Box<Provider>) {
    let old = PROVIDER.write().unwrap_or_else(PoisonError::into_inner).replace(provider.into());
    drop(old);
}

/// 合成的是哪一边、窗口的倍数、是不是玻璃
type Side = dyn Fn(u32) -> Option<(Option<bool>, i32, bool)> + Send + Sync;
static SIDE: RwLock<Option<Arc<Side>>> = RwLock::new(None);

pub(crate) fn serve_composition(find: Box<Side>) {
    let old = SIDE.write().unwrap_or_else(PoisonError::into_inner).replace(find.into());
    drop(old);
}

/// 马上要建的图层：合成的（窗口，在不在上面）、倍数、窗口是不是玻璃
type Creating = (Option<(u32, bool)>, i32, bool);

thread_local! {
    // DXMT 的 CreateMetalViewFromHWND 同一线程先借记录，紧接着用记录里的客户区建图层。
    static RELAY:std::cell::RefCell<Option<(u32,Arc<cocoa::relay::Sender>)>>=const{std::cell::RefCell::new(None)};
    static CREATING: std::cell::Cell<Creating> = const { std::cell::Cell::new((None, 1, false)) };
}

/// 借出去的窗口记录。前 4 项照 Wine 给 D3DMetal 的兼容记录（d3dmetal.c:69–90），DXMT 只读第 4 项；
/// 后面是底座自己的：借着的时候窗口在 Mac 上的那一半不会没了（窗口销毁了也等还了才放）
#[repr(C)]
struct Record {
    hwnd: u64,
    window: cocoa::Id,
    /// 兼容记录里留空的旧视图位置
    view: cocoa::Id,
    client: cocoa::Id,
    keep: Option<Half>,
}

/// 第 2 项。Wine 对不认得的窗口答空指针，DXMT 不查就读第 4 项会崩：这里给一份视图都空着的记录，DXMT 接着说建不了视图
extern "C" fn get_win_data(hwnd: u64) -> *mut Record {
    let find = SIDE.read().unwrap_or_else(PoisonError::into_inner).clone();
    let (side, scale, clear) = find.and_then(|find| find(hwnd as u32)).unwrap_or((None, 1, false));
    CREATING.set((side.map(|top| (hwnd as u32, top)), scale, clear));
    if cocoa::headless() {
        // 没有 Mac 窗口：客户区视图那一格放窗口句柄，建图层时（[`create_metal_view`]）拿它记住是谁的
        let client = hwnd as u32 as usize as cocoa::Id;
        let none = std::ptr::null_mut();
        return Box::into_raw(Box::new(Record { hwnd, window: none, view: none, client, keep: None }));
    }
    let find = PROVIDER.read().unwrap_or_else(PoisonError::into_inner).clone();
    let keep = find.and_then(|find| find(hwnd as u32));
    RELAY.take();
    let (window, client) = match &keep {
        Some(Half::Far(sender)) => {
            RELAY.replace(Some((hwnd as u32, sender.clone())));
            (std::ptr::null_mut(), hwnd as usize as cocoa::Id)
        }
        Some(Half::Top(window)) if side == Some(true) => (window.window(), window.above_panels()),
        Some(Half::Top(window)) => (window.window(), window.client()),
        // 第 2 项没人读（T-265）
        Some(Half::Child(panel)) => (std::ptr::null_mut(), panel.client()),
        None => (std::ptr::null_mut(), std::ptr::null_mut()),
    };
    Box::into_raw(Box::new(Record { hwnd, window, view: std::ptr::null_mut(), client, keep }))
}

/// 第 3 项：还记录（不拆 Metal 视图，那是第 9 项的事）
extern "C" fn release_win_data(record: *mut Record) {
    if !record.is_null() {
        // 安全：get_win_data 给的，每份只还一次
        drop(unsafe { Box::from_raw(record) });
    }
}

/// 第 7 项。不开窗口时答的「视图」就是图层自己（[`cocoa::offscreen`]），DXMT 只拿它换图层、拆的时候还回来
extern "C" fn create_metal_view(parent: cocoa::Id, device: cocoa::Id) -> cocoa::Id {
    let (composition, scale, clear) = CREATING.replace((None, 1, false));
    if cocoa::headless() {
        // 安全：device 是调用方（DXMT、OpenGL 的上屏）手里还活着的 Metal 设备
        return unsafe {
            cocoa::offscreen::create_for(parent as usize as u32, device, composition.map(|(_, top)| top), scale, clear)
        };
    }
    // ADR 0352：工厂验过句柄后窗口仍可能关掉。没有视图就让交换链创建失败。
    if parent.is_null() {
        RELAY.take();
        return std::ptr::null_mut();
    }
    if let Some((hwnd, sender)) = RELAY.take() {
        if parent as usize != hwnd as usize {
            return std::ptr::null_mut();
        }
        // 安全：设备由调用方持有，离屏图层不借用别的进程的视图。
        return unsafe { cocoa::offscreen::for_peer(hwnd, device, scale, sender) };
    }
    cocoa::create_view(parent, device, composition, scale, clear)
}

/// 第 8 项
extern "C" fn get_metal_layer(view: cocoa::Id) -> cocoa::Id {
    if cocoa::headless() || cocoa::offscreen::relayed(view) {
        return view;
    }
    cocoa::metal_layer(view)
}

/// 第 9 项
extern "C" fn release_metal_view(view: cocoa::Id) {
    if cocoa::headless() || cocoa::offscreen::relayed(view) {
        return cocoa::offscreen::release(view);
    }
    cocoa::release_metal_view(view);
}

/// 给底座自己的 OpenGL（[`crate::opengl`]）在窗口的客户区上建图层，和给 DXMT 的是同一条路。答（视图，图层），视图用
/// [`remove_layer`] 拆。只在顶层窗口上建，子窗口的答 None：OpenGL 画在子窗口里的照旧贴进顶层窗口的画面（[`crate::opengl`]）
pub fn layer_on(hwnd: u32, device: cocoa::Id) -> Option<(cocoa::Id, cocoa::Id)> {
    make_layer(hwnd, device, false)
}

/// Vulkan 和 DXMT 一样，也给子窗口建图层，裁剪交给 Panel（childview.c）。
pub(crate) fn make_layer(hwnd: u32, device: cocoa::Id, children: bool) -> Option<(cocoa::Id, cocoa::Id)> {
    let record = get_win_data(hwnd.into());
    // 安全：刚借的记录
    if !children && matches!(unsafe { &(*record).keep }, Some(Half::Child(_))) {
        release_win_data(record);
        return None;
    }
    // 安全：刚借的记录，下面才还
    let view = create_metal_view(unsafe { (*record).client }, device);
    release_win_data(record);
    if view.is_null() {
        return None;
    }
    Some((view, get_metal_layer(view)))
}

/// 拆掉 [`layer_on`] 建的
pub fn remove_layer(view: cocoa::Id) {
    release_metal_view(view);
}
