// SPDX-License-Identifier: LGPL-2.1-or-later
//! OpenGL 画好的一帧怎么放上屏幕：OpenGL 画进一块 IOSurface（[`Surface`]），Metal 从同一块内存拷进窗口的图层（[`Screen`]）。
//!
//! 苹果的办法（示例「Mixing Metal and OpenGL Rendering in a View」）：一块 IOSurface 两边各开一个贴图，OpenGL 画完 `glFlush`，
//! Metal 就读得到。图层和给 DXMT 的是同一条路（[`crate::macdrv`]）：有窗口的挂在客户区视图下面，不开窗口的是
//! [`super::offscreen`] 的，台子的 `shot` 一样读得到。

use super::*;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

const IO_SURFACE: &CStr = c"/System/Library/Frameworks/IOSurface.framework/IOSurface";
crate::late::late! { IO_SURFACE;
    fn IOSurfaceCreate(properties: Id) -> Id;
    fn IOSurfaceCreateMachPort(surface:Id)->u32;
    fn IOSurfaceLock(surface: Id, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(surface: Id, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(surface: Id) -> *const u8;
    fn IOSurfaceGetAllocSize(surface: Id) -> usize;
    fn IOSurfaceGetBytesPerRow(surface: Id) -> usize;
}
#[cfg(target_arch = "x86_64")]
crate::late::late! { IO_SURFACE;
   fn IOSurfaceLookupFromMachPort(right:u32)->Id;
   fn IOSurfaceGetWidth(surface:Id)->usize;
   fn IOSurfaceGetHeight(surface:Id)->usize;
   fn IOSurfaceGetPlaneCount(surface:Id)->usize;
   fn IOSurfaceGetPixelFormat(surface:Id)->u32;
   fn IOSurfaceGetBytesPerElement(surface:Id)->usize;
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
                Self::wrap(runtime, device, surface, width, height, pinned)
            }
        })
    }

    // 苹果 newTextureWithDescriptor:iosurface:plane:。接下 IOSurface 的一份引用，失败也归还。
    unsafe fn wrap(runtime: &Runtime, device: Id, surface: Id, width: u32, height: u32, pinned: bool) -> Option<Self> {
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
        let texture = make(device, sel(runtime, c"newTextureWithDescriptor:iosurface:plane:"), description, surface, 0);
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

    /// 苹果 IOSurfaceLock、IOSurfaceGetBytesPerRow：GDI 给的整张画面没有行尾填充，
    /// 写入时照这张 IOSurface 的实际行距走。交给接收者前解锁。
    pub(crate) fn from_pixels(width: i32, height: i32, pixels: &[u32]) -> Option<Self> {
        let frame = Self::new(width.try_into().ok()?, height.try_into().ok()?)?;
        let io = frame.io_surface();
        let (w, h) = (width as usize, height as usize);
        if pixels.len() != w.checked_mul(h)? {
            return None;
        }
        // 安全：刚分配的单平面 BGRA，只在锁内写，核对每行和末尾，CPU 不再访问后才发送。
        unsafe {
            let seed = std::ptr::null_mut();
            if IOSurfaceLock(io, 0, seed) != 0 {
                return None;
            }
            let dest = IOSurfaceGetBaseAddress(io).cast_mut();
            let row = IOSurfaceGetBytesPerRow(io);
            let ok =
                !dest.is_null() && row >= w * 4 && row.checked_mul(h).is_some_and(|n| n <= IOSurfaceGetAllocSize(io));
            if ok {
                for (y, line) in pixels.chunks_exact(w).enumerate() {
                    std::ptr::copy_nonoverlapping(line.as_ptr().cast::<u8>(), dest.add(row * y), w * 4);
                }
            }
            if IOSurfaceUnlock(io, 0, seed) != 0 || !ok {
                return None;
            }
        }
        Some(frame)
    }

    pub(super) fn export(&self) -> Option<u32> {
        // 安全：发送权另持有画面，交完不再写这一张。
        let port = unsafe { IOSurfaceCreateMachPort(self.io_surface()) };
        (port != 0).then_some(port)
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn import(right: u32) -> Option<Self> {
        extern "C" {
            fn keainie_frame_release(port: u32);
        }
        // 安全：收到的权利只用一次。只认自己发的单平面 BGRA，不相信来件的尺寸。
        let surface = unsafe {
            let s = IOSurfaceLookupFromMachPort(right);
            keainie_frame_release(right);
            s
        };
        if surface.is_null() {
            return None;
        }
        let Some((runtime, (device, _))) = runtime().zip(metal()) else {
            unsafe { CFRelease(surface) };
            return None;
        };
        offscreen::pooled(runtime, || unsafe {
            let (w, h, row) =
                (IOSurfaceGetWidth(surface), IOSurfaceGetHeight(surface), IOSurfaceGetBytesPerRow(surface));
            if !(1..=MOST as usize).contains(&w)
                || !(1..=MOST as usize).contains(&h)
                || IOSurfaceGetPlaneCount(surface) != 0
                || IOSurfaceGetPixelFormat(surface) != BGRA as u32
                || IOSurfaceGetBytesPerElement(surface) != 4
                || row != (w * 4).next_multiple_of(256)
                || row.checked_mul(h).is_none_or(|bytes| bytes > IOSurfaceGetAllocSize(surface))
            {
                CFRelease(surface);
                return None;
            }
            Self::wrap(runtime, device, surface, w as u32, h as u32, false)
        })
    }

    /// MTLDrawable.addPresentedHandler：等本次呈现以后，才把贴图拷进这次独有的 IOSurface。
    pub(super) unsafe fn copy_frame(texture: Id) -> Option<Self> {
        extern "C" {
            fn keainie_frame_copy(queue: Id, texture: Id, dest: Id) -> bool;
        }
        let runtime = runtime()?;
        let (_, queue) = metal()?;
        offscreen::pooled(runtime, || {
            let size = send::<extern "C" fn(Id, Id) -> u64>(runtime);
            let w = u32::try_from(size(texture, sel(runtime, c"width"))).ok()?;
            let h = u32::try_from(size(texture, sel(runtime, c"height"))).ok()?;
            let surface = Self::new(w, h)?;
            keainie_frame_copy(queue, texture, surface.texture as Id).then_some(surface)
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
        self.read_region(0, 0, self.width, self.height)
    }

    /// 同 [`Surface::read`]，像素带着自己的透明度（0xAARRGGBB）
    pub(crate) fn read_clear(&self) -> Option<Vec<u32>> {
        self.read_with(0, 0, self.width, self.height, 0)
    }

    /// IOSurfaceRef.h：按实际行距，只取 GetPixel、BitBlt 要的那块。
    pub(crate) fn read_region(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Vec<u32>> {
        self.read_with(x, y, width, height, 0xff00_0000)
    }

    /// 每个像素或上 `solid`
    fn read_with(&self, x: u32, y: u32, width: u32, height: u32, solid: u32) -> Option<Vec<u32>> {
        if x.checked_add(width)? > self.width || y.checked_add(height)? > self.height {
            return None;
        }
        /// `kIOSurfaceLockReadOnly`
        const READ_ONLY: u32 = 1;
        let (surface, seed) = (self.surface as Id, std::ptr::null_mut());
        // 安全：<IOSurface/IOSurfaceRef.h>：锁着的时候 CPU 读得到，一行 BytesPerRow 个字节，一个像素 4 个
        unsafe {
            if IOSurfaceLock(surface, READ_ONLY, seed) != 0 {
                return None;
            }
            let (base, row) = (IOSurfaceGetBaseAddress(surface), IOSurfaceGetBytesPerRow(surface));
            let mut pixels = Vec::with_capacity(width as usize * height as usize);
            for line in y..y + height {
                let start = base.add(line as usize * row).cast::<u32>().add(x as usize);
                let line = std::slice::from_raw_parts(start, width as usize);
                pixels.extend(line.iter().map(|p| p | solid));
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

/// CAMetalLayer.nextDrawable 可能等到有空位。交换间隔为零时只留最新一张，
/// 消费者等到 drawable 才取走它。等的过程中换了尺寸，就重新向图层要。
type Pending<T> = Option<((u32, u32), T)>;

struct Latest<T> {
    slot: Mutex<(Pending<T>, bool)>,
    ready: Condvar,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self { slot: Mutex::new((None, false)), ready: Condvar::new() }
    }
}

impl<T> Latest<T> {
    fn put(&self, size: (u32, u32), value: T) {
        let old = self.slot.lock().unwrap_or_else(PoisonError::into_inner).0.replace((size, value));
        self.ready.notify_one();
        drop(old);
    }

    fn close(&self) {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        self.ready.notify_one();
    }

    fn wait(&self) -> Option<(u32, u32)> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        while slot.0.is_none() && !slot.1 {
            slot = self.ready.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
        if slot.1 {
            None
        } else {
            slot.0.as_ref().map(|(size, _)| *size)
        }
    }

    fn take_size(&self, size: (u32, u32)) -> Option<T> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.1 {
            return None;
        }
        slot.0.take_if(|(s, _)| *s == size).map(|(_, value)| value)
    }
}

struct Worker {
    latest: Arc<Latest<Arc<Surface>>>,
    thread: std::thread::JoinHandle<()>,
}

impl Worker {
    fn start(layer: usize) -> Option<Self> {
        let latest = Arc::<Latest<Arc<Surface>>>::default();
        let frames = latest.clone();
        let thread = std::thread::Builder::new()
            .name("OpenGL 上屏".into())
            .spawn(move || {
                let mut output = Output::new(layer);
                while let Some(size) = frames.wait() {
                    output.show(size, false, || frames.take_size(size));
                }
            })
            .ok()?;
        Some(Self { latest, thread })
    }

    fn stop(self) {
        self.latest.close();
        let _ = self.thread.join();
    }
}

/// 一扇窗口客户区上的 Metal 图层。只有一条线程调用 nextDrawable。
pub struct Screen {
    view: usize,
    output: Output,
    worker: Option<Worker>,
    direct: bool,
    /// 最后放上来的那一张
    last: Option<Arc<Surface>>,
}

impl Screen {
    /// ADR 0352：接收方在自己的 Panel 里面上屏，和 OpenGL 共用最后一次 Metal 拷贝。
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn for_panel(panel: &panel::Panel, scale: i32) -> Option<Self> {
        let (device, _) = metal()?;
        let view = create_view(panel.client(), device, None, scale, false);
        if view.is_null() {
            return None;
        }
        let layer = metal_layer(view);
        if layer.is_null() {
            release_metal_view(view);
            return None;
        }
        // 安全：贴图要作 blit 的目标。
        unsafe {
            with_bool(runtime()?, layer, c"setFramebufferOnly:", false);
        }
        Some(Self { view: view as usize, output: Output::new(layer as usize), last: None, worker: None, direct: false })
    }

    /// 窗口在 Mac 上没有那一半的（子窗口）答 None。`keeps`：画的像素带着透明度（像素格式有 alpha 位，[`behind`]）
    pub fn new(hwnd: u32, keeps: bool) -> Option<Self> {
        let runtime = runtime()?;
        let (device, _) = metal()?;
        let (view, layer) = crate::macdrv::layer_on(hwnd, device)?;
        // 安全：图层刚建的，还没有别人用；属性照 QuartzCore 文档「CAMetalLayer」。拷进去的画面不能是 framebufferOnly
        unsafe {
            with_integer(runtime, layer, c"setPixelFormat:", BGRA8);
            with_bool(runtime, layer, c"setFramebufferOnly:", false);
            if keeps {
                offscreen::pooled(runtime, || behind::keep(runtime, layer));
            }
        }
        Some(Self {
            view: view as usize,
            output: Output::new(layer as usize),
            last: None,
            worker: None,
            direct: std::env::var_os("KEAINIE_BASE_GL_DIRECT").is_some(),
        })
    }

    /// 把一帧拷上去。`sync`：等屏幕刷新（交换间隔不是 0）。要不到画面（窗口全挡着）的这一帧不画
    pub fn present(&mut self, frame: &Arc<Surface>, sync: bool) {
        self.last = Some(frame.clone());
        if !sync && !self.direct {
            if self.worker.is_none() {
                self.worker = Worker::start(self.output.layer);
            }
            if let Some(worker) = &self.worker {
                worker.latest.put((frame.width, frame.height), frame.clone());
                return;
            }
            self.direct = true;
        }
        if let Some(worker) = self.worker.take() {
            worker.stop();
            // 工作线程可能改过图层的大小和同步开关。
            self.output.size = (0, 0);
            self.output.sync = None;
        }
        self.output.show((frame.width, frame.height), sync, || Some(frame.clone()));
    }

    /// 屏幕上现在是哪一张；还没放过的答 None
    pub fn last(&self) -> Option<Arc<Surface>> {
        self.last.clone()
    }
}

struct Output {
    layer: usize,
    size: (u32, u32),
    sync: Option<bool>,
    timing: bool,
    drawables: usize,
    wait: std::time::Duration,
}

impl Output {
    fn new(layer: usize) -> Self {
        Self {
            layer,
            size: (0, 0),
            sync: None,
            timing: std::env::var_os("KEAINIE_BASE_GL_TIME").is_some(),
            drawables: 0,
            wait: std::time::Duration::ZERO,
        }
    }

    fn show(&mut self, size: (u32, u32), sync: bool, latest: impl FnOnce() -> Option<Arc<Surface>>) {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Size(f64, f64);
        let (Some(runtime), Some((_, queue))) = (runtime(), metal()) else { return };
        let layer = self.layer as Id;
        offscreen::pooled(runtime, || {
            // 安全：图层、贴图、队列都是我们持有的；两张贴图一样大、一样的格式
            unsafe {
                let changed = self.size != size || self.sync != Some(sync);
                if self.size != size {
                    self.size = size;
                    let size = Size(size.0.into(), size.1.into());
                    send::<extern "C" fn(Id, Id, Size)>(runtime)(layer, sel(runtime, c"setDrawableSize:"), size);
                }
                if self.sync != Some(sync) {
                    self.sync = Some(sync);
                    with_bool(runtime, layer, c"setDisplaySyncEnabled:", sync);
                }
                if changed {
                    // CATransaction.flush：工作线程没有 run loop。图层改了属性，在这里提交。
                    object(runtime, class(runtime, c"CATransaction"), c"flush");
                }
                let start = self.timing.then(std::time::Instant::now);
                let drawable = object(runtime, layer, c"nextDrawable");
                if let Some(t) = start {
                    self.drawables += 1;
                    self.wait += t.elapsed();
                }
                // 可能超时。也取走待交的这一张，避免窗口被遮住时空转。
                let Some(frame) = latest() else { return };
                if drawable.is_null() || size != (frame.width, frame.height) {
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
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.drawables > 0 {
            diagnostic!(
                "底座的 OpenGL：无窗口={} nextDrawable {} 次共 {:.3} 毫秒",
                headless(),
                self.drawables,
                self.wait.as_secs_f64() * 1000.
            );
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // 线程只借用图层，退出以后才能拆视图。
        if let Some(worker) = self.worker.take() {
            worker.stop();
        }
        crate::macdrv::remove_layer(self.view as Id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsynced_frames_replace_the_pending_one() {
        let latest = Latest::default();
        latest.put((80, 60), 1);
        assert_eq!(latest.wait(), Some((80, 60)));
        for n in 2..=1000 {
            latest.put((197, 151), n);
        }
        assert_eq!(latest.take_size((80, 60)), None);
        assert_eq!(latest.wait(), Some((197, 151)));
        assert_eq!(latest.take_size((197, 151)), Some(1000));
        assert_eq!(latest.take_size((197, 151)), None);
        latest.close();
        assert_eq!(latest.wait(), None);
    }

    /// 太大、是 0 的不去问 Metal：它拿断言把整个进程结束掉，不是答一个空的
    #[test]
    fn a_surface_no_texture_can_hold_is_refused() {
        for (width, height) in [(0, 8), (8, 0), (MOST + 1, 8), (8, MOST + 1)] {
            assert!(Surface::new(width, height).is_none(), "{width}×{height}");
        }
    }
}
