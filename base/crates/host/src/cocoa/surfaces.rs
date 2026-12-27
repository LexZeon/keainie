// SPDX-License-Identifier: LGPL-2.1-or-later
//! OpenGL 画好的一帧怎么放上屏幕：OpenGL 画进一块 IOSurface（[`Surface`]），Metal 从同一块内存拷进窗口的图层（[`Screen`]）。
//!
//! 苹果的办法（示例「Mixing Metal and OpenGL Rendering in a View」）：一块 IOSurface 两边各开一个贴图，OpenGL 画完 `glFlush`，
//! Metal 就读得到。图层和给 DXMT 的是同一条路（[`crate::macdrv`]）：有窗口的挂在客户区视图下面，不开窗口的是
//! [`super::offscreen`] 的，台子的 `shot` 一样读得到。

use super::*;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

const IO_SURFACE: &CStr = c"/System/Library/Frameworks/IOSurface.framework/IOSurface";
crate::late::late! { IO_SURFACE;
    fn IOSurfaceCreate(properties: Id) -> Id;
    fn IOSurfaceLock(surface: Id, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(surface: Id, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(surface: Id) -> *const u8;
    fn IOSurfaceGetAllocSize(surface: Id) -> usize;
    fn IOSurfaceGetBytesPerRow(surface: Id) -> usize;
}
crate::late::late! { c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
    fn CFRelease(object: Id);
}
crate::late::late! { c"/System/Library/Frameworks/Metal.framework/Metal";
    fn MTLCreateSystemDefaultDevice() -> Id;
}

/// IOSurface 的一个键（`<IOSurface/IOSurfaceRef.h>` 的 `kIOSurface…`，都是 CFStringRef）
fn key(at: &AtomicUsize, name: &CStr) -> Id {
    // 安全：找到的是框架里那个常量，一直在
    unsafe { crate::late::find(at, IO_SURFACE, name).cast::<Id>().read() }
}

/// `MTLPixelFormatBGRA8Unorm`，和 IOSurface 的 'BGRA'（CoreVideo 的 kCVPixelFormatType_32BGRA）是同一种摆法
const BGRA8: u64 = 80;
const BGRA: u64 = 0x4247_5241;

/// Metal 的设备和命令队列，一个进程一份
fn metal() -> Option<(Id, Id)> {
    static METAL: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let (device, queue) = (*METAL.get_or_init(|| {
        let runtime = runtime()?;
        // 安全：Metal 公开的函数；newCommandQueue 答一个我们持有的
        unsafe {
            let device = MTLCreateSystemDefaultDevice();
            if device.is_null() {
                return None;
            }
            let queue = object(runtime, device, c"newCommandQueue");
            (!queue.is_null()).then_some((device as usize, queue as usize))
        }
    }))?;
    Some((device as Id, queue as Id))
}

/// CAMetalLayer.device 用和 OpenGL 上屏相同的默认设备。
pub(crate) fn default_device() -> Option<Id> {
    metal().map(|(device, _)| device)
}

/// 一边最多几个像素（Metal 的功能表：Mac 的显卡二维贴图最大 16384；OpenGL 的 GL_MAX_TEXTURE_SIZE 也是它）
pub const MOST: u32 = 16384;

/// 一块两边都看得见的画面，BGRA 各 8 位。放掉时两份引用都还
pub struct Surface {
    surface: usize,
    texture: usize,
    // GL_AMD_pinned_memory 的写入不经过 Metal 资源跟踪。复用前等最后一次读取。
    reader: Option<AtomicUsize>,
    pub width: u32,
    pub height: u32,
}

impl Surface {
    /// 是 0 的、比 [`MOST`] 大的答 None：Metal 拿断言查这个，不答空的，直接把进程结束掉
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Self::allocate(width, height, false)
    }

    pub fn pinned(width: u32, height: u32) -> Option<Self> {
        Self::allocate(width, height, true)
    }

    fn allocate(width: u32, height: u32, pinned: bool) -> Option<Self> {
        if !(1..=MOST).contains(&width) || !(1..=MOST).contains(&height) {
            return None;
        }
        let runtime = runtime()?;
        let (device, _) = metal()?;
        offscreen::pooled(runtime, || {
            // 安全：字典、数、IOSurface 都照头文件；贴图的说明是 autorelease 的，池子里用完
            unsafe {
                let dictionary = object(runtime, class(runtime, c"NSMutableDictionary"), c"dictionary");
                let number = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime);
                let put = send::<extern "C" fn(Id, Id, Id, Id)>(runtime);
                static KEYS: [AtomicUsize; 6] = [const { AtomicUsize::new(0) }; 6];
                let row = (u64::from(width) * 4).next_multiple_of(256);
                for (at, (name, value)) in KEYS
                    .iter()
                    .zip([
                        (c"kIOSurfaceWidth", u64::from(width)),
                        (c"kIOSurfaceHeight", u64::from(height)),
                        (c"kIOSurfaceBytesPerElement", 4),
                        (c"kIOSurfacePixelFormat", BGRA),
                        (c"kIOSurfaceBytesPerRow", row),
                        (c"kIOSurfaceAllocSize", (row * u64::from(height)).next_multiple_of(16384)),
                    ])
                    .take(if pinned { 6 } else { 4 })
                {
                    let of = class(runtime, c"NSNumber");
                    let value = number(of, sel(runtime, c"numberWithUnsignedLongLong:"), value);
                    put(dictionary, sel(runtime, c"setObject:forKey:"), value, key(at, name));
                }
                let surface = IOSurfaceCreate(dictionary);
                if surface.is_null() {
                    return None;
                }
                let describe = send::<extern "C" fn(Id, Id, u64, u64, u64, bool) -> Id>(runtime);
                let description = describe(
                    class(runtime, c"MTLTextureDescriptor"),
                    sel(runtime, c"texture2DDescriptorWithPixelFormat:width:height:mipmapped:"),
                    BGRA8,
                    width.into(),
                    height.into(),
                    false,
                );
                let make = send::<extern "C" fn(Id, Id, Id, Id, u64) -> Id>(runtime);
                let texture =
                    make(device, sel(runtime, c"newTextureWithDescriptor:iosurface:plane:"), description, surface, 0);
                if texture.is_null() {
                    CFRelease(surface);
                    return None;
                }
                Some(Self {
                    surface: surface as usize,
                    texture: texture as usize,
                    width,
                    height,
                    reader: pinned.then(AtomicUsize::default),
                })
            }
        })
    }

    /// IOSurfaceRef.h：以实际行距和分配大小为准。GPU 借用这几页期间由 Frame 持有。
    pub fn pages(&self) -> Option<(*mut c_void, isize, i32)> {
        self.reader.as_ref()?;
        let io = self.io_surface();
        unsafe {
            let addr = IOSurfaceGetBaseAddress(io);
            let bytes = IOSurfaceGetAllocSize(io);
            let row = IOSurfaceGetBytesPerRow(io);
            (!addr.is_null()
                && (addr as usize | bytes) & 16383 == 0
                && row.is_multiple_of(4)
                && row >= self.width as usize * 4
                && bytes >= row.checked_mul(self.height as usize)?)
            .then_some((addr.cast_mut().cast(), isize::try_from(bytes).ok()?, i32::try_from(row / 4).ok()?))
        }
    }

    /// MTLCommandBuffer.waitUntilCompleted：只在轮到覆盖这一张时等，前两张可以同时在路上。
    pub fn wait_reader(&self) {
        if let (Some(reader), Some(runtime)) = (&self.reader, runtime()) {
            let old = reader.swap(0, std::sync::atomic::Ordering::AcqRel) as Id;
            if !old.is_null() {
                unsafe {
                    object(runtime, old, c"waitUntilCompleted");
                    object(runtime, old, c"release");
                }
            }
        }
    }

    /// 给 `CGLTexImageIOSurface2D` 的
    pub fn io_surface(&self) -> *mut c_void {
        self.surface as *mut c_void
    }

    /// 里面的画面，一行行从上往下，0xFFRRGGBB（窗口的图层不看透明度）。OpenGL 画进去的要先 `glFinish`。锁不上的答 None
    pub fn read(&self) -> Option<Vec<u32>> {
        /// `kIOSurfaceLockReadOnly`
        const READ_ONLY: u32 = 1;
        let (surface, seed) = (self.surface as Id, std::ptr::null_mut());
        // 安全：<IOSurface/IOSurfaceRef.h>：锁着的时候 CPU 读得到，一行 BytesPerRow 个字节，一个像素 4 个
        unsafe {
            if IOSurfaceLock(surface, READ_ONLY, seed) != 0 {
                return None;
            }
            let (base, row) = (IOSurfaceGetBaseAddress(surface), IOSurfaceGetBytesPerRow(surface));
            let mut pixels = Vec::with_capacity(self.width as usize * self.height as usize);
            for y in 0..self.height as usize {
                let line = std::slice::from_raw_parts(base.add(y * row).cast::<u32>(), self.width as usize);
                pixels.extend(line.iter().map(|p| p | 0xff00_0000));
            }
            IOSurfaceUnlock(surface, READ_ONLY, seed);
            Some(pixels)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let Some(runtime) = runtime() else { return };
        // 安全：建的时候拿的两份引用
        unsafe {
            self.wait_reader();
            object(runtime, self.texture as Id, c"release");
            CFRelease(self.surface as Id);
        }
    }
}

/// 一扇窗口客户区上的 Metal 图层
pub struct Screen {
    view: usize,
    layer: usize,
    size: (u32, u32),
    sync: Option<bool>,
    /// 最后放上来的那一张
    last: Option<Arc<Surface>>,
}

impl Screen {
    /// 窗口在 Mac 上没有那一半的（子窗口）答 None
    pub fn new(hwnd: u32) -> Option<Self> {
        let runtime = runtime()?;
        let (device, _) = metal()?;
        let (view, layer) = crate::macdrv::layer_on(hwnd, device)?;
        // 安全：图层刚建的，还没有别人用；属性照 QuartzCore 文档「CAMetalLayer」。拷进去的画面不能是 framebufferOnly
        unsafe {
            with_integer(runtime, layer, c"setPixelFormat:", BGRA8);
            with_bool(runtime, layer, c"setFramebufferOnly:", false);
        }
        Some(Self { view: view as usize, layer: layer as usize, size: (0, 0), sync: None, last: None })
    }

    /// 把一帧拷上去。`sync`：等屏幕刷新（交换间隔不是 0）。要不到画面（窗口全挡着）的这一帧不画
    pub fn present(&mut self, frame: &Arc<Surface>, sync: bool) {
        self.last = Some(frame.clone());
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Size(f64, f64);
        let (Some(runtime), Some((_, queue))) = (runtime(), metal()) else { return };
        let layer = self.layer as Id;
        offscreen::pooled(runtime, || {
            // 安全：图层、贴图、队列都是我们持有的；两张贴图一样大、一样的格式
            unsafe {
                if self.size != (frame.width, frame.height) {
                    self.size = (frame.width, frame.height);
                    let size = Size(frame.width.into(), frame.height.into());
                    send::<extern "C" fn(Id, Id, Size)>(runtime)(layer, sel(runtime, c"setDrawableSize:"), size);
                }
                if self.sync != Some(sync) {
                    self.sync = Some(sync);
                    with_bool(runtime, layer, c"setDisplaySyncEnabled:", sync);
                }
                let drawable = object(runtime, layer, c"nextDrawable");
                if drawable.is_null() {
                    return;
                }
                let commands = object(runtime, queue, c"commandBuffer");
                let blit = object(runtime, commands, c"blitCommandEncoder");
                let copy = send::<extern "C" fn(Id, Id, Id, Id)>(runtime);
                let to = object(runtime, drawable, c"texture");
                copy(blit, sel(runtime, c"copyFromTexture:toTexture:"), frame.texture as Id, to);
                object(runtime, blit, c"endEncoding");
                with_object(runtime, commands, c"presentDrawable:", drawable);
                object(runtime, commands, c"commit");
                if let Some(reader) = &frame.reader {
                    // 同一条 Metal 队列，等最后提交的就包含前面的。
                    let held = object(runtime, commands, c"retain");
                    let old = reader.swap(held as usize, std::sync::atomic::Ordering::AcqRel) as Id;
                    if !old.is_null() {
                        object(runtime, old, c"release");
                    }
                }
            }
        });
    }

    /// 屏幕上现在是哪一张；还没放过的答 None
    pub fn last(&self) -> Option<Arc<Surface>> {
        self.last.clone()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        crate::macdrv::remove_layer(self.view as Id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 太大、是 0 的不去问 Metal：它拿断言把整个进程结束掉，不是答一个空的
    #[test]
    fn a_surface_no_texture_can_hold_is_refused() {
        for (width, height) in [(0, 8), (8, 0), (MOST + 1, 8), (8, MOST + 1)] {
            assert!(Surface::new(width, height).is_none(), "{width}×{height}");
        }
    }
}
