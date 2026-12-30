// SPDX-License-Identifier: LGPL-2.1-or-later
//! VK_KHR_win32_surface 的 currentExtent 是窗口客户区。VK_EXT_metal_surface 要的是
//! CAMetalLayer，和 DXMT 走同一个顶层窗口、Panel 或台子的离屏图层，活到 vkDestroySurfaceKHR。

use super::*;
use crate::{cocoa, macdrv};

const LOST: i32 = -1000000000;
#[repr(C)]
pub(super) struct Win32 {
    header: Header,
    flags: u32,
    module: usize,
    hwnd: usize,
}
#[repr(C)]
struct Metal {
    header: Header,
    flags: u32,
    layer: cocoa::Id,
}
#[repr(C)]
struct Surface {
    obj: Object,
    instance: *const Instance,
    hwnd: u32,
    view: cocoa::Id,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct SurfaceInfo {
    header: Header,
    surface: usize,
}
#[repr(C)]
pub(super) struct Caps {
    min: u32,
    max: u32,
    current: [u32; 2],
    small: [u32; 2],
    large: [u32; 2],
    rest: [u32; 5],
}
#[repr(C)]
pub(super) struct Caps2 {
    header: Header,
    caps: Caps,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Swap {
    header: Header,
    flags: u32,
    surface: usize,
    count: u32,
    format: u32,
    color: u32,
    extent: [u32; 2],
    layers: u32,
    usage: u32,
    sharing: u32,
    families: u32,
    indices: usize,
    transform: u32,
    alpha: u32,
    mode: u32,
    clip: u32,
    old: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Acquire {
    header: Header,
    swap: usize,
    timeout: u64,
    semaphore: usize,
    fence: usize,
    mask: u32,
}

fn size(hwnd: u32) -> Option<[u32; 2]> {
    (RUNTIME.get()?.size)(hwnd)
}

// 和 Wine 的 Mac 接口一样，Metal 没有按队列族查窗口支持的入口。
// 实际的 surface 再由 vkGetPhysicalDeviceSurfaceSupportKHR 问驱动。
pub(super) extern "C" fn presentation(_: usize, _: u32) -> u32 {
    1
}

pub(super) unsafe extern "C" fn create_surface(client: usize, info: &Win32, _: usize, out: *mut usize) -> i32 {
    let i = &*from_client::<Instance>(client);
    let create = proc_at!(i.f.vkCreateMetalSurfaceEXT, (usize, &Metal, usize, &mut usize) -> i32, ABSENT);
    let hwnd = info.hwnd as u32;
    let Some(extent) = size(hwnd) else { return LOST };
    let Some(device) = cocoa::surfaces::default_device() else { return INIT };
    let Some((view, layer)) = macdrv::make_layer(hwnd, device, true) else { return INIT };
    if layer.is_null() {
        macdrv::remove_layer(view);
        return INIT;
    }
    if cocoa::headless() {
        cocoa::offscreen::size_for_vulkan(layer, extent)
    }
    let metal = Metal { header: Header { kind: 1000217000, next: null() }, flags: 0, layer };
    let mut raw = 0;
    let status = create(i.obj.host, &metal, 0, &mut raw);
    if status != 0 {
        macdrv::remove_layer(view);
        return status;
    }
    let p = Box::into_raw(Box::new(Surface { obj: Object::new(raw, 0), instance: i, hwnd, view }));
    (*p).obj.client = p as usize;
    // 32 位程序的 64 位句柄只对齐到 4 字节（微软「x86 stack usage」），直接照八字节对齐的写，调试版当场中止
    out.write_unaligned(p as usize);
    0
}
pub(super) unsafe extern "C" fn destroy_surface(client: usize, handle: usize, _: usize) {
    if handle == 0 {
        return;
    }
    let i = &*from_client::<Instance>(client);
    let s = Box::from_raw(handle as *mut Surface);
    if i.f.vkDestroySurfaceKHR != 0 {
        proc_at!(i.f.vkDestroySurfaceKHR, (usize, usize, usize) -> (), ())(i.obj.host, s.obj.host, 0)
    }
    macdrv::remove_layer(s.view);
}

unsafe fn adjust(status: i32, surface: usize, out: *mut Caps) -> i32 {
    if status != 0 {
        return status;
    }
    let Some(extent) = size((*(surface as *const Surface)).hwnd) else { return LOST };
    (*out).current = extent;
    (*out).small = extent;
    (*out).large = extent;
    0
}
pub(super) unsafe extern "C" fn capabilities(client: usize, s: usize, out: *mut Caps) -> i32 {
    let p = &*from_client::<Physical>(client);
    let call =
        proc_at!((*p.instance).f.vkGetPhysicalDeviceSurfaceCapabilitiesKHR, (usize, usize, *mut Caps) -> i32, ABSENT);
    adjust(call(p.obj.host, host(s), out), s, out)
}
pub(super) unsafe extern "C" fn capabilities2(client: usize, info: &SurfaceInfo, out: *mut Caps2) -> i32 {
    let p = &*from_client::<Physical>(client);
    let call = proc_at!((*p.instance).f.vkGetPhysicalDeviceSurfaceCapabilities2KHR, (usize, &SurfaceInfo, *mut Caps2) -> i32, ABSENT);
    let arg = SurfaceInfo { surface: host(info.surface), ..*info };
    adjust(call(p.obj.host, &arg, out), info.surface, &raw mut (*out).caps)
}
macro_rules! list {
    ($name:ident, $function:ident) => {
        pub(super) unsafe extern "C" fn $name(client: usize,s:usize,count:usize,out: usize) -> i32 {
            let p = &*from_client::<Physical>(client);
            proc_at!((*p.instance).f.$function, (usize, usize, usize, usize) -> i32, ABSENT)(p.obj.host,host(s),count,out)
        }
    }
}
list!(formats, vkGetPhysicalDeviceSurfaceFormatsKHR);
list!(rectangles, vkGetPhysicalDevicePresentRectanglesKHR);
pub(super) unsafe extern "C" fn formats2(client: usize, info: &SurfaceInfo, count: usize, out: usize) -> i32 {
    let p = &*from_client::<Physical>(client);
    let call = proc_at!((*p.instance).f.vkGetPhysicalDeviceSurfaceFormats2KHR, (usize, &SurfaceInfo, usize, usize) -> i32, ABSENT);
    call(p.obj.host, &SurfaceInfo { surface: host(info.surface), ..*info }, count, out)
}

pub(super) unsafe extern "C" fn create_swapchain(client: usize, info: &Swap, _: usize, out: *mut usize) -> i32 {
    let d = &*from_client::<Device>(client);
    let s = &*(info.surface as *const Surface);
    if size(s.hwnd).is_none() {
        return LOST;
    }
    // 客户区高 0 的窗口（只为问 OpenGL 有什么而开的那种，1×1 连标题栏）也拿来建：Vulkan 规范里不许是 0，
    // KosmicKrisp 照着去造 0 高的 Metal 贴图，整个进程就没了。撑到 1，画的本来就看不见。
    let extent = info.extent.map(|side| side.max(1));
    if cocoa::headless() {
        cocoa::offscreen::size_for_vulkan(s.view, extent)
    } else {
        cocoa::swap_size(s.view, extent);
    }
    let arg = Swap { surface: s.obj.host, old: host(info.old), extent, ..*info };
    let mut raw = 0;
    let status = proc_at!(d.f.vkCreateSwapchainKHR, (usize, &Swap, usize, &mut usize) -> i32, ABSENT)(
        d.obj.host, &arg, 0, &mut raw,
    );
    if status == 0 {
        out.write_unaligned(wrap(raw))
    }
    status
}

pub(super) unsafe extern "C" fn acquire(
    client: usize,
    swap: usize,
    timeout: u64,
    semaphore: usize,
    fence: usize,
    out: usize,
) -> i32 {
    let d = &*from_client::<Device>(client);
    let call = proc_at!(d.f.vkAcquireNextImageKHR, (usize, usize, u64, usize, usize, usize) -> i32, ABSENT);
    call(d.obj.host, host(swap), timeout, host(semaphore), host(fence), out)
}
pub(super) unsafe extern "C" fn acquire2(client: usize, info: &Acquire, out: usize) -> i32 {
    let d = &*from_client::<Device>(client);
    let arg = Acquire { swap: host(info.swap), semaphore: host(info.semaphore), fence: host(info.fence), ..*info };
    proc_at!(d.f.vkAcquireNextImage2KHR, (usize, &Acquire, usize) -> i32, ABSENT)(d.obj.host, &arg, out)
}
