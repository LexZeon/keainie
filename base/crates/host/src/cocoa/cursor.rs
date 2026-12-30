// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 上的光标（ADR 0287）：程序换的光标显示成什么样、藏起来，光标关在一块里时只收移动量。
//!
//! - 样子：系统光标里 Mac 自带有的（箭头、I 形、十字、手、禁止、调整大小）用 Mac 自带的 `NSCursor`（清楚、跟着系统的光标大小设置），
//!   别的把程序的位图做成 `NSCursor`（`initWithImage:hotSpot:`，热点从左上角算，和 Windows 一样）；藏起来是一张透明的。
//!   只在光标在我们窗口的内容上时显示（每次鼠标事件看一次，出去了换回箭头），不改别的程序上的光标。
//! - 关住（ClipCursor）：`CGAssociateMouseAndMouseCursorPosition(false)` 让鼠标不再直接挪 Mac 的光标，事件里的 `deltaX`、`deltaY`
//!   交给底座（[`crate::mac_input::MacInput::Delta`]），底座夹到那块里以后 `CGWarpMouseCursorPosition` 把 Mac 的光标摆过去。
//!   这个程序离开前台（Cmd-Tab）马上接回去，底座放开（真 Windows：前台换到别的进程就放开）。
//!
//! 都是 AppKit、CoreGraphics 公开的（`NSCursor.h`、`CGRemoteOperation.h`、`CGDirectDisplay.h`）。不开窗口（[`headless`]）、
//! 造假输入（`KEAINIE_BASE_FAKE_INPUT`）时不碰真的光标：答题、测试不挪用户的鼠标。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use super::*;

/// 一张光标图：宽、高、热点（从左上角算）、预乘了 alpha 的 0xAARRGGBB，一行行（[`base_nt::cursor::to_rgba`]）
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub hot: (i32, i32),
    pub pixels: Vec<u32>,
}

/// 光标的样子：藏起来；不然先试 macOS 15 起的调整大小光标（`NSCursorFrameResizePosition`，0 是不用）、再试 NSCursor 的类方法，
/// 都没有用程序的图
pub struct Look {
    pub scale: i32,
    pub hidden: bool,
    pub resize: u64,
    pub native: Option<&'static CStr>,
    pub picture: Option<Picture>,
    pub animation: Option<Animation>,
}

/// ANI 的第 0 张图在 Look.picture。步序里每项是图号和时长（借来的 user32 用 1/60 秒）。
pub struct Animation {
    pub extra: Vec<Picture>,
    pub sequence: Vec<(usize, u32)>,
}

/// 每一步结束的时刻和 NSCursor。按经过的时间找当前步，忙过几帧不补放、不累积取整误差。
struct Playback {
    start: std::time::Instant,
    ends: Vec<(u64, usize)>,
}

impl Playback {
    fn at(&self, elapsed: std::time::Duration) -> Option<(usize, f64)> {
        const BILLION: u128 = 1_000_000_000;
        let cycle = u128::from(self.ends.last()?.0) * BILLION;
        let now = (elapsed.as_nanos() * 60).checked_rem(cycle)?;
        let index = self.ends.partition_point(|&(end, _)| u128::from(end) * BILLION <= now);
        let &(end, cursor) = self.ends.get(index)?;
        Some((cursor, (u128::from(end) * BILLION - now) as f64 / 60e9))
    }
}

struct Shown {
    key: u64,
    cursor: usize,
    owned: Vec<usize>,
    playback: Option<Playback>,
    applied: bool,
}

static SHOWN: Mutex<Shown> =
    Mutex::new(Shown { key: u64::MAX, cursor: 0, owned: Vec::new(), playback: None, applied: false });
static ANIMATED: AtomicBool = AtomicBool::new(false);

fn shown() -> std::sync::MutexGuard<'static, Shown> {
    SHOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 关住了：鼠标事件只交移动量
static LOCKED: AtomicBool = AtomicBool::new(false);
/// 移动量的零头（Mac 给的是小数）
static REMAINDER: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

/// 碰不碰真的光标：开了窗口、不是造的假输入
fn touches_real_cursor() -> bool {
    !headless() && std::env::var_os("KEAINIE_BASE_FAKE_INPUT").is_none()
}

/// 换光标的样子；`key` 和现在的一样就不换
pub fn set_look(key: u64, look: Look) {
    if headless() {
        return;
    }
    on_main(move |runtime| {
        // 安全：在主线程上；建的 NSCursor 我们持有，换下来时放掉
        unsafe {
            if shown().key == key {
                return;
            }
            let Look { scale, animation, .. } = &look;
            let Some((cursor, owned)) = make(runtime, &look) else { return };
            let mut frames = if owned { vec![cursor as usize] } else { Vec::new() };
            let playback = animation.as_ref().filter(|_| owned).and_then(|ani| {
                for p in &ani.extra {
                    frames.push(picture(runtime, p, *scale)? as usize);
                }
                let mut end = 0u64;
                let mut ends = Vec::new();
                for &(index, delay) in &ani.sequence {
                    end += u64::from(delay);
                    ends.push((end, *frames.get(index)?));
                }
                (end != 0).then(|| Playback { start: std::time::Instant::now(), ends })
            });
            let animated = playback.is_some();
            let previous = {
                let mut state = shown();
                let applied = state.applied;
                std::mem::replace(&mut *state, Shown { key, cursor: cursor as usize, owned: frames, playback, applied })
            };
            ANIMATED.store(animated, Ordering::Relaxed);
            for old in previous.owned {
                object(runtime, old as Id, c"release");
            }
            // 主线程可能正在 nextEvent 里无限等。开始播放时只唤醒一次，以后等到下一步。
            if animated {
                super::wake();
            }
            apply_here(runtime);
        }
    });
}

/// 建 NSCursor：答它和是不是我们建的
///
/// 安全：在主线程上
unsafe fn make(runtime: &Runtime, look: &Look) -> Option<(Id, bool)> {
    let ns_cursor = class(runtime, c"NSCursor");
    let responds = |name: &CStr| {
        send::<extern "C" fn(Id, Id, Id) -> u8>(runtime)(
            ns_cursor,
            sel(runtime, c"respondsToSelector:"),
            sel(runtime, name),
        ) != 0
    };
    if look.hidden {
        let clear = Picture { width: 1, height: 1, hot: (0, 0), pixels: vec![0] };
        return picture(runtime, &clear, look.scale).map(|c| (c, true));
    }
    if look.resize != 0 && responds(c"frameResizeCursorFromPosition:inDirections:") {
        // NSCursorFrameResizeDirectionsAll：两头都有箭头，和 Windows 的一样
        const BOTH_WAYS: u64 = 3;
        let cursor = send::<extern "C" fn(Id, Id, u64, u64) -> Id>(runtime)(
            ns_cursor,
            sel(runtime, c"frameResizeCursorFromPosition:inDirections:"),
            look.resize,
            BOTH_WAYS,
        );
        if !cursor.is_null() {
            return Some((cursor, false));
        }
    }
    if let Some(name) = look.native.filter(|&name| responds(name)) {
        let cursor = object(runtime, ns_cursor, name);
        if !cursor.is_null() {
            return Some((cursor, false));
        }
    }
    look.picture.as_ref().and_then(|p| picture(runtime, p, look.scale)).map(|c| (c, true))
}

/// 程序的图做成 NSCursor（+1）
///
/// 安全：在主线程上
unsafe fn picture(runtime: &Runtime, p: &Picture, scale: i32) -> Option<Id> {
    // 苹果「NSCursor.init(image:hotSpot:)」：热点和 NSImage 的大小都是点，CGImage 仍用原图。
    let s = f64::from(scale);
    let ns_image = image(runtime, p, Point { x: p.width as f64 / s, y: p.height as f64 / s })?;
    let hot = Point { x: f64::from(p.hot.0) / s, y: f64::from(p.hot.1) / s };
    let cursor = object(runtime, class(runtime, c"NSCursor"), c"alloc");
    let cursor = send::<extern "C" fn(Id, Id, Id, Point) -> Id>(runtime)(
        cursor,
        sel(runtime, c"initWithImage:hotSpot:"),
        ns_image,
        hot,
    );
    object(runtime, ns_image, c"release");
    (!cursor.is_null()).then_some(cursor)
}

/// AppKit 的 initWithCGImage:size:：像素数和点数分开给，托盘图用两倍像素。调用者释放。
///
/// 安全：在主线程上
pub(super) unsafe fn image(runtime: &Runtime, p: &Picture, points: Point) -> Option<Id> {
    // kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little（`CGImage.h`）：内存里 B、G、R、A
    const PREMULTIPLIED_FIRST_LITTLE: u32 = 2 | 2 << 12;
    let graphics = graphics()?;
    if p.width == 0 || p.height == 0 || p.pixels.len() < p.width * p.height {
        return None;
    }
    let pixels = Box::new(p.pixels[..p.width * p.height].to_vec());
    let (data, size) = (pixels.as_ptr().cast::<c_void>(), pixels.len() * 4);
    let info = Box::into_raw(pixels).cast::<c_void>();
    let provider = (graphics.provider)(info, data, size, Some(pixels_released));
    if provider.is_null() {
        pixels_released(info, data, 0);
        return None;
    }
    let image = (graphics.image)(
        p.width,
        p.height,
        8,
        32,
        p.width * 4,
        graphics.space as Id,
        PREMULTIPLIED_FIRST_LITTLE,
        provider,
        std::ptr::null(),
        false,
        0,
    );
    (graphics.release)(provider);
    if image.is_null() {
        return None;
    }
    let ns_image = object(runtime, class(runtime, c"NSImage"), c"alloc");
    let ns_image = send::<extern "C" fn(Id, Id, Id, Point) -> Id>(runtime)(
        ns_image,
        sel(runtime, c"initWithCGImage:size:"),
        image,
        points,
    );
    (graphics.release)(image);
    if ns_image.is_null() {
        return None;
    }
    Some(ns_image)
}

/// CGImage 不要光标图的像素了
unsafe extern "C" fn pixels_released(info: *mut c_void, _: *const c_void, _: usize) {
    // 安全：info 是 [`image`] 里 Box::into_raw 的，只放这一次
    drop(unsafe { Box::from_raw(info.cast::<Vec<u32>>()) });
}

/// 光标在我们窗口的内容上：显示我们的光标；刚出去：换回箭头（只换一次，不改别的程序的）
///
/// 安全：在主线程上
pub(super) unsafe fn apply_here(runtime: &Runtime) {
    if !touches_real_cursor() || shown().cursor == 0 {
        return;
    }
    let inside = over_content(runtime);
    let (cursor, applied) = {
        let mut state = shown();
        (state.cursor, std::mem::replace(&mut state.applied, inside))
    };
    if inside {
        object(runtime, cursor as Id, c"set");
    } else if applied {
        object(runtime, object(runtime, class(runtime, c"NSCursor"), c"arrowCursor"), c"set");
    }
}

/// 苹果「nextEvent(matching:until:inMode:dequeue:)」「NSDate.dateWithTimeIntervalSinceNow:」。
/// 静态光标照旧等事件。动画只在内容上定时换，不用鼠标移动来推进。
///
/// 安全：在 AppKit 主线程上调用，NSDate 留在这一轮的自动释放池里。
pub(super) unsafe fn until(runtime: &Runtime, forever: Id) -> Id {
    if !ANIMATED.load(Ordering::Relaxed) {
        return forever;
    }
    let (changed, seconds) = {
        let mut state = shown();
        if !state.applied {
            return forever;
        }
        let Some(playback) = &state.playback else { return forever };
        let Some((cursor, seconds)) = playback.at(playback.start.elapsed()) else { return forever };
        (std::mem::replace(&mut state.cursor, cursor) != cursor, seconds)
    };
    if changed {
        apply_here(runtime);
    }
    send::<extern "C" fn(Id, Id, f64) -> Id>(runtime)(
        class(runtime, c"NSDate"),
        sel(runtime, c"dateWithTimeIntervalSinceNow:"),
        seconds,
    )
}

/// Mac 的光标此刻在我们哪个窗口的内容视图上（`NSEvent.mouseLocation`、`windowNumberAtPoint:belowWindowWithWindowNumber:`）
///
/// 安全：在主线程上
unsafe fn over_content(runtime: &Runtime) -> bool {
    let at =
        send::<extern "C" fn(Id, Id) -> Point>(runtime)(class(runtime, c"NSEvent"), sel(runtime, c"mouseLocation"));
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
    if window.is_null() {
        return false;
    }
    let content = object(runtime, window, c"contentView");
    if content.is_null() {
        return false;
    }
    let inside =
        send::<extern "C" fn(Id, Id, Point) -> Point>(runtime)(window, sel(runtime, c"convertPointFromScreen:"), at);
    let frame = answer_rect(runtime, content, c"frame");
    inside.x >= frame.x && inside.y >= frame.y && inside.x < frame.x + frame.width && inside.y < frame.y + frame.height
}

/// 关住了没有（鼠标事件只交移动量）
pub(super) fn locked() -> bool {
    LOCKED.load(Ordering::Relaxed)
}

/// 关住、放开
pub fn lock(on: bool) {
    if LOCKED.swap(on, Ordering::Relaxed) == on {
        return;
    }
    *REMAINDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (0.0, 0.0);
    if !touches_real_cursor() {
        return;
    }
    on_main(move |runtime| {
        // 安全：在主线程上；接不接回去只在这个程序在前台时改
        unsafe {
            if !on || app_active(runtime) {
                associate(!on);
            }
        }
    });
}

/// 把 Mac 的光标摆到 Windows 屏幕坐标 (`x`, `y`)（CoreGraphics 的屏幕坐标也从主屏左上角往下算；`KEAINIE_BASE_SHOW_ON` 时挪到那块屏上，
/// [`global_point`]）：这个程序在前台时才摆
pub fn warp(x: i32, y: i32) {
    if !touches_real_cursor() {
        return;
    }
    on_main(move |runtime| {
        // 安全：在主线程上；CGWarpMouseCursorPosition 是公开的
        unsafe {
            if !app_active(runtime) {
                return;
            }
            let find = |name: &CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
            let warp = find(c"CGWarpMouseCursorPosition");
            if warp.is_null() {
                return;
            }
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Point) -> i32>(warp)(global_point(
                f64::from(x),
                f64::from(y),
            ));
            // 摆过以后马上接回去（没关住时），不然鼠标要停一会儿才跟手（CGRemoteOperation.h 说摆过以后压着一小段时间的事件）
            associate(!locked());
        }
    });
}

/// 这个程序离开前台：关住的马上接回去（底座随后放开，[`crate::mac_input::MacInput::Inactive`]）
///
/// 安全：在主线程上
pub(super) unsafe fn resigned() {
    if LOCKED.swap(false, Ordering::Relaxed) && touches_real_cursor() {
        associate(true);
    }
    crate::mac_input::deliver(crate::mac_input::MacInput::Inactive);
}

/// 关住时一个鼠标事件挪了多少（整数；零头留到下一次）
///
/// 安全：在主线程上，`event` 是鼠标事件
pub(super) unsafe fn delta(runtime: &Runtime, event: Id) -> (i32, i32) {
    let get = |name: &CStr| send::<extern "C" fn(Id, Id) -> f64>(runtime)(event, sel(runtime, name));
    let (dx, dy) = (get(c"deltaX"), get(c"deltaY"));
    let mut rest = REMAINDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (x, y) = (rest.0 + dx, rest.1 + dy);
    let whole = (x.trunc(), y.trunc());
    *rest = (x - whole.0, y - whole.1);
    (whole.0 as i32, whole.1 as i32)
}

/// 这个程序在前台
///
/// 安全：在主线程上
unsafe fn app_active(runtime: &Runtime) -> bool {
    answer_bool(runtime, object(runtime, class(runtime, c"NSApplication"), c"sharedApplication"), c"isActive")
}

/// `CGAssociateMouseAndMouseCursorPosition`：鼠标挪不挪 Mac 的光标
///
/// 安全：CoreGraphics 公开的函数，参数是 boolean_t
unsafe fn associate(connected: bool) {
    let found = libc::dlsym(libc::RTLD_DEFAULT, c"CGAssociateMouseAndMouseCursorPosition".as_ptr());
    if !found.is_null() {
        std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> i32>(found)(u32::from(connected));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// cursoredges.c 的红蓝红。第三步的时长和第一步不同，正好到边界换帧。
    #[test]
    fn animation_uses_elapsed_time() {
        let p = Playback { start: Instant::now(), ends: vec![(6, 1), (18, 2), (36, 1)] };
        let at = |ms| p.at(Duration::from_millis(ms));
        assert_eq!(at(0), Some((1, 0.1)));
        assert_eq!(at(99), Some((1, 0.001)));
        assert_eq!(at(100), Some((2, 0.2)));
        assert_eq!(at(300), Some((1, 0.3)));
        assert_eq!(at(600), at(0));
        assert_eq!(at(60_101), at(101));
    }
}
