// SPDX-License-Identifier: LGPL-2.1-or-later
//! 不开 Mac 窗口时（[`super::headless`]）给 DXMT 的 Metal 图层：不挂在任何窗口上，D3D 程序照样建交换链、照样一帧帧画，
//! 台子的 `shot` 读得到它最后画的那一张。
//!
//! 图层是 `CAMetalLayer` 的子类，只多记一件事：`nextDrawable` 给出去的是哪一张（QuartzCore 文档「CAMetalLayer」：图层自己管着
//! 几张轮着用的画面，没挂到屏幕上的也照给）。DXMT 每上屏一次要一张，画进去、交回来，所以最后给出去的就是最新的一帧。
//! 读它走 Metal 文档里的办法：从贴图拷进共享的缓冲，等做完再读。台子单独登记取图方法，等 MTLDrawable 回报呈现后才记。

use super::*;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// 建着的图层
struct Layer {
    layer: usize,
    hwnd: u32,
    /// None 是普通画面，Some 是子窗口下面或上面的合成层。
    above: Option<bool>,
    drawn: Option<Arc<Texture>>,
    relay: Option<Arc<relay::Sender>>,
    /// 每张是什么时候给出去的（台子的 `frames`），只留最近 [`KEPT_FRAMES`] 张
    times: VecDeque<Instant>,
}

struct Texture(usize);

impl Drop for Texture {
    fn drop(&mut self) {
        if let Some(runtime) = runtime() {
            // 安全：next_drawable 多留的一份。读者和图层都放手后在锁外还。
            unsafe { object(runtime, self.0 as Id, c"release") };
        }
    }
}

/// 每秒 120 张也够看半分钟
const KEPT_FRAMES: usize = 4096;

/// 一个窗口这一段画得多快
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    pub frames: usize,
    pub per_second: f64,
    /// 隔得最久的两张差几毫秒，和一百次里最慢的那一次
    pub longest: f64,
    pub slow: f64,
}

/// 照给出去的时刻算；不到三张算不出
fn pace(times: &[Instant]) -> Option<Pace> {
    let mut gaps: Vec<f64> = times.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect();
    if gaps.len() < 2 {
        return None;
    }
    let per_second = gaps.len() as f64 * 1000.0 / gaps.iter().sum::<f64>().max(0.001);
    gaps.sort_by(f64::total_cmp);
    let (longest, slow) = (gaps[gaps.len() - 1], gaps[(gaps.len() * 99 / 100).min(gaps.len() - 1)]);
    Some(Pace { frames: times.len(), per_second, longest, slow })
}

/// 有 Metal 图层的窗口在最近 `last` 里画得多快
pub fn paces(last: Duration) -> Vec<(u32, Pace)> {
    let now = Instant::now();
    let all = layers();
    let recent = |l: &Layer| -> Vec<Instant> { l.times.iter().copied().filter(|t| now - *t <= last).collect() };
    all.iter().filter_map(|l| Some((l.hwnd, pace(&recent(l))?))).collect()
}

static LAYERS: Mutex<Vec<Layer>> = Mutex::new(Vec::new());

fn layers() -> std::sync::MutexGuard<'static, Vec<Layer>> {
    LAYERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 包在一个 autorelease pool 里做：来叫的可能是 Windows 程序自己的线程，没有人替它们开
pub(super) fn pooled<R>(runtime: &'static Runtime, f: impl FnOnce() -> R) -> R {
    // 安全：NSAutoreleasePool 是 Foundation 公开的类，new 和 drain 配对，都在这条线程上
    unsafe {
        let pool = object(runtime, class(runtime, c"NSAutoreleasePool"), c"new");
        let answer = f();
        object(runtime, pool, c"drain");
        answer
    }
}

/// `CAMetalLayer` 自己的 `nextDrawable`
type Next = extern "C" fn(Id, Id) -> Id;
static ORIGINAL: OnceLock<Next> = OnceLock::new();

/// 子类的 `nextDrawable`：要到以后记下它的贴图
extern "C" fn next_drawable(layer: Id, selector: Id) -> Id {
    let (Some(original), Some(runtime)) = (ORIGINAL.get(), runtime()) else { return std::ptr::null_mut() };
    if relayed(layer) {
        return stage_drawable(layer, selector);
    }
    let drawable = original(layer, selector);
    if drawable.is_null() {
        return drawable;
    }
    // 安全：CAMetalDrawable 的 texture 答它的贴图；多留一份引用，换下一张、拆图层时放掉
    let texture = unsafe { object(runtime, object(runtime, drawable, c"texture"), c"retain") } as usize;
    let texture = Arc::new(Texture(texture));
    let mut all = layers();
    if let Some(entry) = all.iter_mut().find(|l| l.layer == layer as usize) {
        let transparent = entry.above.is_some();
        if entry.times.len() == KEPT_FRAMES {
            entry.times.pop_front();
        }
        entry.times.push_back(Instant::now());
        let old = entry.drawn.replace(texture);
        drop(all);
        drop(old);
        if transparent {
            // 安全：DXMT 的呈现器设过 opaque，取到 drawable 时按 CALayer 文档恢复透明。
            unsafe { with_bool(runtime, layer, c"setOpaque:", false) };
        }
    }
    drawable
}

/// 台子走苹果的 MTLDrawable.addPresentedHandler:，不把刚借走还没画的贴图交出去。
/// 读取线程持有 Arc，归还和装回调都在图层表锁外。
extern "C" fn presented(layer: Id, texture: Id) {
    let Some(runtime) = runtime() else { return };
    // 安全：shot.m 在回调期间强持有图层和贴图。
    let texture = Arc::new(Texture(unsafe { object(runtime, texture, c"retain") } as usize));
    let mut all = layers();
    if let Some(entry) = all.iter_mut().find(|l| l.layer == layer as usize) {
        // farswap 的 GetPixel 在画图的一边问。与台子一样，留住已经呈现的那一帧。
        let relay = entry.relay.clone();
        let old = entry.drawn.replace(texture.clone());
        drop(all);
        drop(old);
        if let Some(sender) = relay {
            // 安全：在呈现回调期间持有贴图，等 GPU 拷完才交发送权，不拿图层锁。
            if let Some(frame) = unsafe { surfaces::Surface::copy_frame(texture.0 as Id) } {
                sender.submit(&frame);
            }
        }
    }
}

extern "C" fn stage_drawable(layer: Id, selector: Id) -> Id {
    extern "C" {
        fn keainie_after_present(drawable: Id, done: extern "C" fn(Id, Id));
    }
    let (Some(original), Some(runtime)) = (ORIGINAL.get(), runtime()) else { return std::ptr::null_mut() };
    // 安全：读回用 blit，必须在借 drawable 前关掉 framebufferOnly。
    unsafe { with_bool(runtime, layer, c"setFramebufferOnly:", false) };
    let drawable = original(layer, selector);
    if drawable.is_null() {
        return drawable;
    }
    // 安全：nextDrawable 返回的对象在交给调用者前仍有效。
    let texture = unsafe { object(runtime, drawable, c"texture") };
    let mut all = layers();
    if let Some(entry) = all.iter_mut().find(|l| l.layer == layer as usize) {
        let transparent = entry.above.is_some();
        if entry.times.len() == KEPT_FRAMES {
            entry.times.pop_front();
        }
        entry.times.push_back(Instant::now());
        // 轮到重画的正好是上一张：不能再拿它当已经交完的。
        let old = if entry.drawn.as_ref().is_some_and(|t| t.0 == texture as usize) { entry.drawn.take() } else { None };
        drop(all);
        drop(old);
        // 安全：同 next_drawable，回调不持表锁。
        unsafe {
            if transparent {
                with_bool(runtime, layer, c"setOpaque:", false);
            }
            keainie_after_present(drawable, presented);
        }
    }
    drawable
}

static CLASS: OnceLock<usize> = OnceLock::new();

/// 只在台子启动、程序还没开始建交换链时登记。平常的 nextDrawable 不查开关。
pub(crate) fn prepare_stage() {
    if let Some(runtime) = runtime() {
        CLASS.get_or_init(|| register(runtime, stage_drawable));
    }
}

fn layer_class(runtime: &'static Runtime) -> Id {
    *CLASS.get_or_init(|| register(runtime, next_drawable)) as Id
}

fn register(runtime: &'static Runtime, method: Next) -> usize {
    let parent = class(runtime, c"CAMetalLayer");
    let next = sel(runtime, c"nextDrawable");
    // 安全：<objc/runtime.h> 的 class_getMethodImplementation，名字以 0 结尾
    let find = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"class_getMethodImplementation".as_ptr()) };
    if parent.is_null() || find.is_null() {
        return 0;
    }
    // 安全：类型照头文件；答的是父类那个方法的实现，照它的声明不带参数、答一个对象
    unsafe {
        let find = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> *const c_void>(find);
        let original = std::mem::transmute::<*const c_void, Next>(find(parent, next));
        let _ = ORIGINAL.set(original);
        let ours = (runtime.allocate_class)(parent, c"KeainieOffscreenLayer".as_ptr(), 0);
        if ours.is_null() {
            return 0;
        }
        (runtime.add_method)(ours, next, method as *const c_void, c"@@:".as_ptr());
        (runtime.register_class)(ours);
        ours as usize
    }
}

/// 改过的图层交上去（QuartzCore 文档「CATransaction」的 flush）。改图层会自动开一笔事务，有 run loop 的线程转一圈就提交；
/// 来叫的是 Windows 程序自己的线程，没有 run loop，不提交图层就一直被那笔事务拿着，放了引用也不还它的几张画面
///
/// 安全：在改图层的那条线程上
unsafe fn commit(runtime: &'static Runtime) {
    object(runtime, class(runtime, c"CATransaction"), c"flush");
}

/// 给窗口 `hwnd` 建一个用 `device` 画的图层，调用方持有（+1），用 [`release`] 拆。建不了答空的
///
/// # Safety
/// `device` 是还活着的 Metal 设备（`id<MTLDevice>`）
pub unsafe fn create(hwnd: u32, device: Id) -> Id {
    create_for(hwnd, device, None, base_nt::metrics::process_scale(), false)
}

/// 同 create。DirectComposition 两个图层显示时也留最后的纹理，读屏幕、打印时才拷。
pub(crate) unsafe fn create_for(hwnd: u32, device: Id, above: Option<bool>, scale: i32, clear: bool) -> Id {
    let Some(runtime) = runtime() else { return std::ptr::null_mut() };
    let ours = layer_class(runtime);
    if ours.is_null() || hwnd == 0 {
        return std::ptr::null_mut();
    }
    pooled(runtime, || {
        // 安全：new 答一个新的；device 是 DXMT 的 Metal 设备，还活着
        let layer = unsafe {
            let layer = object(runtime, ours, c"new");
            with_object(runtime, layer, c"setDevice:", device);
            if above.is_some() {
                with_bool(runtime, layer, c"setOpaque:", false);
                with_bool(runtime, layer, c"setFramebufferOnly:", false);
            } else if !layer.is_null() {
                behind::tell(runtime, layer, clear);
            }
            // 和窗口上的 CALayer 一致（ADR 0331）。drawableSize 仍由各自的交换链按像素给。
            send::<extern "C" fn(Id, Id, f64)>(runtime)(layer, sel(runtime, c"setContentsScale:"), f64::from(scale));
            commit(runtime);
            layer
        };
        if !layer.is_null() {
            layers().push(Layer {
                layer: layer as usize,
                hwnd,
                above,
                relay: None,
                drawn: None,
                times: VecDeque::new(),
            });
        }
        layer
    })
}

pub(crate) fn relayed(layer: Id) -> bool {
    layers().iter().any(|l| l.layer == layer as usize && l.relay.is_some())
}

/// ADR 0352：画图的进程只建离屏图层。设备仍由 DXMT 持有。
pub(crate) unsafe fn for_peer(hwnd: u32, device: Id, scale: i32, sender: Arc<relay::Sender>) -> Id {
    let layer = create_for(hwnd, device, None, scale, false);
    if let Some(entry) = layers().iter_mut().find(|l| l.layer == layer as usize) {
        entry.relay = Some(sender);
    }
    layer
}

/// QuartzCore 的 CAMetalLayer.drawableSize：离屏图层没有视图替它设大小。
/// 安全：layer 是 create 给的，调用者还持有；开始画之前设，台子要拷出来读。
pub(crate) unsafe fn size_for_vulkan(layer: Id, [w, h]: [u32; 2]) {
    #[repr(C)]
    struct Size(f64, f64);
    let Some(runtime) = runtime() else { return };
    pooled(runtime, || {
        let size = Size(w.max(1).into(), h.max(1).into());
        send::<extern "C" fn(Id, Id, Size)>(runtime)(layer, sel(runtime, c"setDrawableSize:"), size);
        with_bool(runtime, layer, c"setFramebufferOnly:", false);
        commit(runtime);
    });
}

/// 窗口 `hwnd` 是玻璃了，或者不是了（[`behind`]）
pub(crate) fn tell_clear(hwnd: u32, clear: bool) {
    let Some(runtime) = runtime() else { return };
    let all = layers();
    pooled(runtime, || {
        for l in all.iter().filter(|l| l.hwnd == hwnd && l.above.is_none()) {
            // 安全：拿着图层表的锁，图层不会没了
            unsafe { behind::tell(runtime, l.layer as Id, clear) };
        }
    });
}

/// 图层这会儿透不透：合成的一直透，普通画面看 [`behind`] 合出来的。安全：`layer` 是还在的图层
unsafe fn transparent(runtime: &Runtime, layer: Id, above: Option<bool>) -> bool {
    above.is_some() || !answer_bool(runtime, layer, c"isOpaque")
}

/// 拆掉 [`create`] 给的
pub fn release(layer: Id) {
    let Some(runtime) = runtime() else { return };
    let mut all = layers();
    let Some(at) = all.iter().position(|l| l.layer == layer as usize) else { return };
    let gone = all.remove(at);
    drop(all);
    drop(gone.drawn);
    // 安全：create_for 给的那一份。
    unsafe {
        object(runtime, gone.layer as Id, c"release");
        // 建和拆可能不在一条线程上，上屏时改过大小的又是一条
        commit(runtime);
    }
}

/// 窗口 `hwnd` 最后画出来的那一张：宽、高、一行行从上往下的 0xFFRRGGBB（图层不透明，DXMT 就这么设，
/// 存的透明度不算数）。没有 Metal 图层的、还没画过的、格式不认得的答 None
pub fn picture(hwnd: u32) -> Option<(usize, usize, Vec<u32>)> {
    picture_of(hwnd, None)
}

/// 台子问所有进程，包括没有自己窗口、只给别人的 HWND 画图的。
/// Metal 的 CAMetalDrawable 只在本进程读，答的是窗口和层次，不交对象地址。
/// 最后一样是说最新那条链交过画面没有
pub(crate) fn stage_layers() -> Vec<(u32, Option<bool>, bool)> {
    let mut keys: Vec<(u32, Option<bool>, bool)> = Vec::new();
    for l in layers().iter().rev() {
        if !keys.iter().any(|&(hwnd, above, _)| (hwnd, above) == (l.hwnd, l.above)) {
            keys.push((l.hwnd, l.above, l.drawn.is_some()));
        }
    }
    keys
}

/// 新交换链还没交过图时不能退回同 HWND 的旧链。读回期间已经拆掉、换了链的也不算。
pub(crate) fn stage_picture(hwnd: u32, above: Option<bool>) -> Option<(usize, usize, Vec<u32>)> {
    let current = || {
        let all = layers();
        let l = all.iter().rev().find(|l| l.hwnd == hwnd && l.above == above)?;
        // 安全：拿着图层表的锁
        Some((l.layer, l.drawn.clone()?, unsafe { transparent(runtime()?, l.layer as Id, above) }))
    };
    let (layer, texture, clear) = current()?;
    let runtime = runtime()?;
    // 安全：锁外读；贴图由 Arc 持有，MTLTexture.framebufferOnly 不允许用 blit 读。
    let picture = pooled(runtime, || unsafe {
        let texture = texture.0 as Id;
        extern "C" {
            fn keainie_can_read(texture: Id) -> bool;
        }
        if !keainie_can_read(texture) {
            return None;
        }
        read(runtime, texture, clear)
    })?;
    (current()?.0 == layer).then_some(picture)
}

pub(crate) fn has_picture() -> bool {
    layers().iter().any(|l| l.drawn.is_some())
}

pub(crate) fn picture_of(hwnd: u32, above: Option<bool>) -> Option<(usize, usize, Vec<u32>)> {
    let runtime = runtime()?;
    let (texture, clear) = {
        let all = layers();
        let l = all.iter().rev().find(|l| l.hwnd == hwnd && l.above == above && l.drawn.is_some())?;
        // 安全：拿着图层表的锁
        (l.drawn.clone()?, unsafe { transparent(runtime, l.layer as Id, above) })
    };
    pooled(runtime, || {
        // 安全：Arc 在读回完成前持有纹理，不拿图层表的锁等 GPU。
        unsafe { read(runtime, texture.0 as Id, clear) }
    })
}

/// Metal 的 `MTLOrigin`、`MTLSize`：三个 NSUInteger
#[repr(C)]
#[derive(Clone, Copy)]
struct Three(u64, u64, u64);

/// 从贴图拷进共享的缓冲，等显卡做完，换成 0xFFRRGGBB
///
/// 安全：`texture` 是还在的二维 Metal 贴图
unsafe fn read(runtime: &'static Runtime, texture: Id, transparent: bool) -> Option<(usize, usize, Vec<u32>)> {
    /// 图层最大能有多大一边（Metal 的功能表：贴图最大 16384）
    const MOST: u64 = 16384;
    let number = |target: Id, name: &CStr| send::<extern "C" fn(Id, Id) -> u64>(runtime)(target, sel(runtime, name));
    let (width, height) = (number(texture, c"width"), number(texture, c"height"));
    let format = number(texture, c"pixelFormat");
    let size = pixel_size(format)? as u64;
    if !(1..=MOST).contains(&width) || !(1..=MOST).contains(&height) {
        return None;
    }
    let row = width * size;
    let device = object(runtime, texture, c"device");
    // MTLResourceStorageModeShared 是 0
    let new_buffer = send::<extern "C" fn(Id, Id, u64, u64) -> Id>(runtime);
    let buffer = new_buffer(device, sel(runtime, c"newBufferWithLength:options:"), row * height, 0);
    let queue = object(runtime, device, c"newCommandQueue");
    let mut answer = None;
    if !buffer.is_null() && !queue.is_null() {
        let commands = object(runtime, queue, c"commandBuffer");
        let blit = object(runtime, commands, c"blitCommandEncoder");
        let copy = send::<extern "C" fn(Id, Id, Id, u64, u64, Three, Three, Id, u64, u64, u64)>(runtime);
        copy(
            blit,
            sel(
                runtime,
                c"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:",
            ),
            texture,
            0,
            0,
            Three(0, 0, 0),
            Three(width, height, 1),
            buffer,
            0,
            row,
            row * height,
        );
        object(runtime, blit, c"endEncoding");
        object(runtime, commands, c"commit");
        object(runtime, commands, c"waitUntilCompleted");
        let contents = object(runtime, buffer, c"contents") as *const u8;
        if !contents.is_null() && number(commands, c"status") == 4 {
            let bytes = std::slice::from_raw_parts(contents, (row * height) as usize);
            let pixels = bytes.chunks_exact(size as usize).map(|p| pixel(format, p, transparent)).collect();
            answer = Some((width as usize, height as usize, pixels));
        }
    }
    object(runtime, buffer, c"release");
    object(runtime, queue, c"release");
    answer
}

// `<Metal/MTLPixelFormat.h>`：图层文档列着能用的里，DXMT 会给的几种
const RGBA8: u64 = 70;
const BGRA8: u64 = 80;
const RGB10A2: u64 = 90;
const BGR10A2: u64 = 94;
const RGBA16_FLOAT: u64 = 115;

/// 一个像素几个字节。带 _sRGB 的（编号大 1）存着的字节一样读
fn pixel_size(format: u64) -> Option<usize> {
    match format {
        RGBA8 | 71 | BGRA8 | 81 | RGB10A2 | BGR10A2 => Some(4),
        RGBA16_FLOAT => Some(8),
        _ => None,
    }
}

/// dcomp 的窗口交换链用预乘 BGRA8，普通链的高字节仍然忽略。
fn pixel(format: u64, p: &[u8], transparent: bool) -> u32 {
    let color = rgb(format, p);
    if transparent && matches!(format, BGRA8 | 81 | RGBA8 | 71) {
        (color & 0x00ff_ffff) | (u32::from(p[3]) << 24)
    } else {
        color
    }
}

/// 一个像素换成 0xFFRRGGBB，存的透明度不管。`p` 有 [`pixel_size`] 那么长
fn rgb(format: u64, p: &[u8]) -> u32 {
    let put = |r: u32, g: u32, b: u32| 0xff00_0000 | r << 16 | g << 8 | b;
    let word = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
    let ten = |shift: u32| ((word >> shift & 0x3ff) * 255 + 511) / 1023;
    match format {
        RGBA8 | 71 => put(p[0].into(), p[1].into(), p[2].into()),
        RGB10A2 => put(ten(0), ten(10), ten(20)),
        BGR10A2 => put(ten(20), ten(10), ten(0)),
        // 线性的 scRGB：1.0 是白，照 sRGB 的曲线压成 8 位
        RGBA16_FLOAT => {
            let half = |at: usize| to_srgb(half(u16::from_le_bytes([p[at], p[at + 1]])));
            put(half(0), half(2), half(4))
        }
        _ => word | 0xff00_0000,
    }
}

/// 16 位的浮点数（IEEE 754 binary16）
fn half(bits: u16) -> f32 {
    let (sign, exponent, fraction) = (bits >> 15, i32::from(bits >> 10 & 31), f32::from(bits & 1023));
    let size = match exponent {
        0 => fraction * (-24f32).exp2(),
        31 => return if fraction == 0.0 && sign == 0 { f32::INFINITY } else { 0.0 },
        e => (1.0 + fraction / 1024.0) * ((e - 15) as f32).exp2(),
    };
    if sign == 1 {
        -size
    } else {
        size
    }
}

fn to_srgb(linear: f32) -> u32 {
    let v = linear.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + 0.5) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pace_of_a_window_counts_gaps() {
        let start = Instant::now();
        // 每 10 毫秒一张，第 50 张以后停了 200 毫秒
        let at = |i: u64| start + Duration::from_millis(i * 10 + if i > 50 { 200 } else { 0 });
        let times: Vec<Instant> = (0..=200).map(at).collect();
        let p = pace(&times).unwrap();
        assert_eq!((p.frames, p.longest.round(), p.slow.round()), (201, 210.0, 10.0));
        assert!((p.per_second - 200.0 / 2.2).abs() < 0.1, "{p:?}");
        assert_eq!(pace(&times[..2]), None);
    }

    #[test]
    fn composition_keeps_premultiplied_alpha() {
        assert_eq!(pixel(BGRA8, &[0, 0, 128, 128], true), 0x8080_0000);
        assert_eq!(pixel(BGRA8, &[0, 0, 128, 128], false), 0xff80_0000);
        assert_eq!(pixel(RGBA8, &[0, 0, 0, 0], true), 0);
    }

    #[test]
    fn pixels_of_every_layer_format_become_solid_rgb() {
        // 存着透明的也当不透明的：图层就是这样上屏的
        assert_eq!(rgb(BGRA8, &[0x10, 0x20, 0x30, 0]), 0xff30_2010);
        assert_eq!(rgb(RGBA8, &[0x10, 0x20, 0x30, 0x7f]), 0xff10_2030);
        let word = (1023u32 | 512 << 10 | 3 << 30).to_le_bytes();
        assert_eq!((rgb(RGB10A2, &word), rgb(BGR10A2, &word)), (0xffff_8000, 0xff00_80ff));
        // 1.0、0.5、-1.0（binary16 的 3C00、3800、BC00）
        assert_eq!(rgb(RGBA16_FLOAT, &[0, 0x3c, 0, 0x38, 0, 0xbc, 0, 0x3c]), 0xffff_bc00);
        assert_eq!((half(0x0001), half(0x7bff), half(0x7e00)), ((-24f32).exp2(), 65504.0, 0.0));
        assert_eq!((pixel_size(BGRA8), pixel_size(RGBA16_FLOAT), pixel_size(252)), (Some(4), Some(8), None));
    }

    /// 要一张画面，填满一种颜色（红的是 `red`，绿 0.2、蓝 0.4），上屏，等显卡做完
    ///
    /// 安全：队列、图层都还在
    unsafe fn fill(runtime: &'static Runtime, queue: Id, layer: Id, size: (f64, f64), red: f64) {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Size(f64, f64);
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Color(f64, f64, f64, f64);
        pooled(runtime, || {
            let resize = send::<extern "C" fn(Id, Id, Size)>(runtime);
            resize(layer, sel(runtime, c"setDrawableSize:"), Size(size.0, size.1));
            let drawable = object(runtime, layer, c"nextDrawable");
            assert!(!drawable.is_null(), "没给画面");
            let pass = object(runtime, class(runtime, c"MTLRenderPassDescriptor"), c"renderPassDescriptor");
            let colors = object(runtime, pass, c"colorAttachments");
            let at = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime);
            let first = at(colors, sel(runtime, c"objectAtIndexedSubscript:"), 0);
            with_object(runtime, first, c"setTexture:", object(runtime, drawable, c"texture"));
            // MTLLoadActionClear 是 2，MTLStoreActionStore 是 1
            with_integer(runtime, first, c"setLoadAction:", 2);
            with_integer(runtime, first, c"setStoreAction:", 1);
            let color = send::<extern "C" fn(Id, Id, Color)>(runtime);
            color(first, sel(runtime, c"setClearColor:"), Color(red, 0.2, 0.4, 1.0));
            let commands = object(runtime, queue, c"commandBuffer");
            let encoder = with_object(runtime, commands, c"renderCommandEncoderWithDescriptor:", pass);
            object(runtime, encoder, c"endEncoding");
            with_object(runtime, commands, c"presentDrawable:", drawable);
            object(runtime, commands, c"commit");
            object(runtime, commands, c"waitUntilCompleted");
        });
    }

    /// 拆了的图层真的没了，画过的那几张跟着还回来：来叫的线程没有 run loop，改过图层的那笔事务没人提交，图层就一直被它拿着。
    /// 拿弱引用看它还在不在（clang 文档「Objective-C Automatic Reference Counting」的 objc_initWeak、objc_loadWeakRetained），
    /// 不数内存：同一个进程里别的测试也在用
    #[test]
    fn a_layer_that_is_torn_down_is_gone() {
        let Some(runtime) = runtime() else { panic!("AppKit 装不上") };
        #[link(name = "Metal", kind = "framework")]
        unsafe extern "C" {
            fn MTLCreateSystemDefaultDevice() -> Id;
        }
        #[link(name = "objc")]
        unsafe extern "C" {
            fn objc_initWeak(slot: *mut Id, object: Id) -> Id;
            fn objc_loadWeakRetained(slot: *mut Id) -> Id;
            fn objc_destroyWeak(slot: *mut Id);
        }
        // 安全：Metal 公开的函数
        let device = unsafe { MTLCreateSystemDefaultDevice() };
        if device.is_null() {
            eprintln!("没有显卡，跳过");
            return;
        }
        for round in 0..4 {
            let mut slot: Id = std::ptr::null_mut();
            // 安全：设备、队列、图层都是这里建的；slot 到 objc_destroyWeak 以前不挪地方
            let there = unsafe {
                let queue = object(runtime, device, c"newCommandQueue");
                let layer = create(0x5a5b, device);
                objc_initWeak(&raw mut slot, layer);
                (0..2).for_each(|_| fill(runtime, queue, layer, (80.0, 60.0), 1.0));
                object(runtime, queue, c"release");
                release(layer);
                // 还的那一头在系统自己的线程上做，给它一会儿
                let gone = (0..200).any(|_| {
                    let still = objc_loadWeakRetained(&raw mut slot);
                    object(runtime, still, c"release");
                    std::thread::sleep(std::time::Duration::from_millis(if still.is_null() { 0 } else { 10 }));
                    still.is_null()
                });
                objc_destroyWeak(&raw mut slot);
                !gone
            };
            assert!(!there, "第 {round} 个图层拆了还在");
        }
    }

    /// 没挂在窗口上的图层照样给得出画面，读回来的就是画进去的
    #[test]
    fn a_layer_without_a_window_is_drawn_and_read_back() {
        let Some(runtime) = runtime() else { panic!("AppKit 装不上") };
        #[link(name = "Metal", kind = "framework")]
        unsafe extern "C" {
            fn MTLCreateSystemDefaultDevice() -> Id;
        }
        // 安全：Metal 公开的函数
        let device = unsafe { MTLCreateSystemDefaultDevice() };
        if device.is_null() {
            eprintln!("没有显卡，跳过");
            return;
        }
        assert_eq!(picture(0x5a5a), None);
        // 安全：device 是上面刚建的，还活着
        let layer = unsafe { create(0x5a5a, device) };
        assert!(!layer.is_null());
        // 比图层自己那几张多转几圈：没挂到屏幕上的也要轮得回来
        for round in 0..8u32 {
            // 安全：图层、设备都是上面建的
            unsafe {
                let queue = object(runtime, device, c"newCommandQueue");
                fill(runtime, queue, layer, (64.0, 32.0), f64::from(round) / 255.0);
                object(runtime, queue, c"release");
            }
            let (width, height, pixels) = picture(0x5a5a).expect("有画面");
            assert_eq!((width, height, pixels.len()), (64, 32, 64 * 32));
            assert!(
                pixels.iter().all(|&p| p == 0xff00_0000 | round << 16 | 51 << 8 | 102),
                "第 {round} 张 {:x}",
                pixels[0]
            );
        }
        release(layer);
        assert_eq!(picture(0x5a5a), None);
    }
}
