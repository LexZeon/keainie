// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座的 OpenGL 驱动真的画几帧，从放上屏幕的那张画面里数像素（不开窗口，离屏的图层）。
//! 扮 opengl32.so 从 `__wine_get_opengl_driver` 那张表里调；程序的 gl 函数直接用 OpenGL.framework 的，
//! 和 opengl32.so 换好指针以后调的是同一个。没有显卡加速的机器（有的 CI）跳过、说一声。

#![cfg(target_os = "macos")]

use base_host::cocoa::offscreen::picture;
use base_host::opengl::{driver, serve, window_gone, Windows, VERSION};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(attributes: *const i32, format: *mut *mut c_void, count: *mut i32) -> i32;
    fn CGLDestroyPixelFormat(format: *mut c_void) -> i32;
    fn glBegin(mode: u32);
    fn glBindFramebuffer(target: u32, name: u32);
    fn glClear(mask: u32);
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glColor3ub(r: u8, g: u8, b: u8);
    fn glDisable(what: u32);
    fn glDrawBuffer(buffer: u32);
    fn glEnable(what: u32);
    fn glEnd();
    fn glFinish();
    fn glFlush();
    fn glGenFramebuffers(count: i32, names: *mut u32);
    fn glGetError() -> u32;
    fn glGetIntegerv(name: u32, value: *mut i32);
    fn glIsEnabled(what: u32) -> u8;
    fn glIsFramebuffer(name: u32) -> u8;
    fn glReadPixels(x: i32, y: i32, width: i32, height: i32, format: u32, kind: u32, to: *mut c_void);
    fn glRectf(x1: f32, y1: f32, x2: f32, y2: f32);
    fn glScissor(x: i32, y: i32, width: i32, height: i32);
    fn glVertex3f(x: f32, y: f32, z: f32);
    fn glViewport(x: i32, y: i32, width: i32, height: i32);
}
// <OpenGL/gl.h>、<OpenGL/glext.h>
const COLOR: u32 = 0x4000;
const DEPTH: u32 = 0x100;
const DEPTH_TEST: u32 = 0x0B71;
const SCISSOR_TEST: u32 = 0x0C11;
const FRAMEBUFFER: u32 = 0x8D40;
const FRAMEBUFFER_BINDING: u32 = 0x8CA6;

/// 假的窗口：DC 的号就是窗口句柄；多大写在表里，没有的就是没有这扇窗口
struct Fake;
static SIZES: Mutex<Option<HashMap<u32, (u32, u32)>>> = Mutex::new(None);
static ERROR: AtomicU32 = AtomicU32::new(0);
/// 这个号的 DC 是内存 DC
const MEMORY_DC: u64 = 0x9999;

fn sizes<R>(f: impl FnOnce(&mut HashMap<u32, (u32, u32)>) -> R) -> R {
    f(SIZES.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
}

impl Windows for Fake {
    fn window_of(&self, hdc: u64) -> Option<Option<u32>> {
        if hdc == MEMORY_DC {
            return Some(None);
        }
        let hwnd = hdc as u32;
        sizes(|all| all.contains_key(&hwnd)).then_some(Some(hwnd))
    }
    fn client_size(&self, hwnd: u32) -> Option<(u32, u32)> {
        sizes(|all| all.get(&hwnd).copied())
    }
    fn set_last_error(&self, code: u32) {
        ERROR.store(code, Ordering::Relaxed);
    }
    fn keep_picture(&self, hwnd: u32, (width, height): (u32, u32), pixels: &[u32]) {
        assert_eq!(pixels.len(), width as usize * height as usize);
        assert!(pixels.iter().all(|p| p >> 24 == 0xff));
        let pixels = pixels.iter().map(|p| p & 0xff_ffff).collect();
        kept(|all| all.insert(hwnd, (width as usize, height as usize, pixels)));
    }
}

/// 图层拆了以后，窗口自己的画面里有什么
type Picture = (usize, usize, Vec<u32>);
static KEPT: Mutex<Option<HashMap<u32, Picture>>> = Mutex::new(None);

fn kept<R>(f: impl FnOnce(&mut HashMap<u32, Picture>) -> R) -> R {
    f(KEPT.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
}

/// 屏幕上看得见的：图层盖着窗口自己的画面。图层不透明，读出来的个个是 0xFFRRGGBB；比的时候只比颜色
fn seen(hwnd: u32) -> Option<Picture> {
    let drawn = picture(hwnd).map(|(width, height, pixels)| {
        assert!(pixels.iter().all(|p| p >> 24 == 0xff), "图层是不透明的");
        (width, height, pixels.iter().map(|p| p & 0x00ff_ffff).collect())
    });
    drawn.or_else(|| kept(|all| all.get(&hwnd).cloned()))
}

/// 窗口关了
fn close(hwnd: u32) {
    sizes(|all| all.remove(&hwnd));
    window_gone(hwnd);
    kept(|all| all.remove(&hwnd));
}

/// SwapBuffers，不管手里有没有上下文
fn swap(hwnd: u32) -> i32 {
    // 安全：p_wglSwapBuffers
    let swap: extern "C" fn(u64) -> i32 = unsafe { std::mem::transmute(entry(10)) };
    swap(hwnd.into())
}

/// 表里的第几项，照 [`driver`] 填的次序
fn entry(at: usize) -> usize {
    let table = driver(VERSION).cast::<usize>();
    assert!(!table.is_null());
    // 安全：表有三千多项，一直在
    unsafe { table.add(at).read() }
}

/// 一次只跑一条：上下文、错误码都是一个进程一份。没有加速的 OpenGL 答 None
fn turn() -> Option<MutexGuard<'static, ()>> {
    static ONE: Mutex<()> = Mutex::new(());
    static READY: Once = Once::new();
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    READY.call_once(|| {
        // 安全：这个测试程序里头一件事，别的测试都在等锁，没有人同时在读环境变量
        unsafe { std::env::set_var("KEAINIE_BASE_HEADLESS", "1") };
        serve(Box::new(Fake));
    });
    let (mut format, mut count) = (std::ptr::null_mut(), 0);
    // 安全：和驱动要的一样（2.1、有加速）；拿到的还回去
    let status = unsafe { CGLChoosePixelFormat([99, 0x1000, 73, 72, 0].as_ptr(), &mut format, &mut count) };
    if status != 0 || format.is_null() {
        eprintln!("这台机器没有带加速的 OpenGL（{status}），跳过");
        return None;
    }
    // 安全：上面刚拿的
    unsafe { CGLDestroyPixelFormat(format) };
    Some(one)
}

/// 一扇假窗口，和在它上面画的一个上下文（`struct wgl_context`，opengl32.so 分配的那块）
struct Painter {
    hwnd: u32,
    context: Box<[u64; 16]>,
}

impl Painter {
    fn new(hwnd: u32, size: (u32, u32), format: i32) -> Self {
        sizes(|all| all.insert(hwnd, size));
        Self::again(hwnd, size, format)
    }
    /// 同一扇窗口上再来一个上下文
    fn again(hwnd: u32, size: (u32, u32), format: i32) -> Self {
        let mut painter = Self { hwnd, context: Box::new([0; 16]) };
        assert_eq!(painter.set_format(format), 1);
        assert_eq!(painter.reset(hwnd, None, &[0]), 1);
        assert_eq!(painter.make_current(hwnd), 1);
        painter.bind_default();
        // 安全：上下文是当前的
        unsafe {
            glViewport(0, 0, size.0 as i32, size.1 as i32);
        }
        painter
    }
    /// `struct opengl_drawable` 里的一格：上下文的第 24 字节是画到哪（次序在 opengl.rs 的单元测试里核过）
    fn drawable(&self, at: usize) -> u32 {
        // 安全：设成当前的以后 draw 一直指着驱动的那一份
        unsafe { (self.context[3] as *const u32).add(at).read() }
    }
    /// 程序绑 0 号帧缓冲时 opengl32.so 换成窗口的那一个（第 68 字节的 draw_fbo）
    fn bind_default(&self) {
        // 安全：上下文是当前的
        unsafe { glBindFramebuffer(FRAMEBUFFER, self.drawable(17)) }
    }
    /// 程序调 glDrawBuffer 时 opengl32.so 换成的那一张：GL_FRONT_LEFT（0x400）起，第 72 字节的 buffer_map
    fn draw_buffer(&self, buffer: u32) {
        // 安全：同上
        unsafe { glDrawBuffer(self.drawable(18 + (buffer - 0x400) as usize)) }
    }
    fn set_format(&self, number: i32) -> i32 {
        // 安全：p_wglSetPixelFormat
        let set: extern "C" fn(u64, i32, usize) -> i32 = unsafe { std::mem::transmute(entry(8)) };
        set(self.hwnd.into(), number, 0)
    }
    /// opengl32.so 上屏以前把窗口的帧缓冲解绑，上完再绑回去；程序绑着自己的就不动
    fn swap(&self) {
        let mut bound = 0;
        // 安全：p_wglSwapBuffers；上下文是当前的
        unsafe {
            glGetIntegerv(FRAMEBUFFER_BINDING, &mut bound);
            let own = bound as u32 != self.drawable(17);
            if !own {
                glBindFramebuffer(FRAMEBUFFER, 0);
            }
            let swap: extern "C" fn(u64) -> i32 = std::mem::transmute(entry(10));
            assert_eq!(swap(self.hwnd.into()), 1);
            if !own {
                self.bind_default();
            }
        }
    }
    /// 程序调 glFlush 时 opengl32.so 调的：真的 glFlush 交给驱动冲；自己叫过 glDrawBuffer(GL_FRONT) 的 flags 带 8
    fn flush(&mut self, present: bool) {
        // 安全：p_wgl_context_flush
        unsafe {
            let flush: extern "C" fn(*mut u64, Option<unsafe extern "C" fn()>, u32) -> i32 =
                std::mem::transmute(entry(1));
            assert_eq!(flush(self.context.as_mut_ptr(), Some(glFlush), if present { 8 } else { 0 }), 1);
        }
    }
    fn resize(&mut self, size: (u32, u32)) {
        sizes(|all| all.insert(self.hwnd, size));
        self.before();
    }
    /// 程序调 glClear、glViewport 以前 opengl32.so 先调的：没有要冲的
    fn before(&mut self) {
        // 安全：同上
        unsafe {
            let flush: extern "C" fn(*mut u64, usize, u32) -> i32 = std::mem::transmute(entry(1));
            assert_eq!(flush(self.context.as_mut_ptr(), 0, 0), 1);
        }
    }
    /// wglMakeCurrent(窗口, 上下文)
    fn make_current(&mut self, hwnd: u32) -> i32 {
        // 安全：p_wglMakeCurrent
        let current: extern "C" fn(u64, *mut u64) -> i32 = unsafe { std::mem::transmute(entry(7)) };
        current(hwnd.into(), self.context.as_mut_ptr())
    }
    /// p_wgl_context_reset：建（已经有的重建）、`hwnd` 是 0 的拆。`attributes` 以 0 结尾
    fn reset(&mut self, hwnd: u32, share: Option<&mut Painter>, attributes: &[i32]) -> i32 {
        // 安全：参数照 `struct opengl_funcs`
        let reset: extern "C" fn(*mut u64, u64, *mut u64, *const i32) -> i32 = unsafe { std::mem::transmute(entry(0)) };
        let share = share.map_or(std::ptr::null_mut(), |other| other.context.as_mut_ptr());
        reset(self.context.as_mut_ptr(), hwnd.into(), share, attributes.as_ptr())
    }
    /// wglDeleteContext
    fn delete(&mut self) {
        assert_eq!(self.reset(0, None, &[0]), 1);
    }
    /// wglMakeCurrent(0, 0)
    fn release(&self) {
        // 安全：同上
        let current: extern "C" fn(u64, *mut u64) -> i32 = unsafe { std::mem::transmute(entry(7)) };
        assert_eq!(current(0, std::ptr::null_mut()), 1);
    }
    /// 屏幕上那一张数出来每种颜色几个像素。交给显卡的画完要一小会儿：等到 `want`（宽、高、颜色和个数），
    /// 两秒还不对的，照最后看到的报
    fn shows(&self, want: (usize, usize, &[(u32, usize)]), at: &[(usize, usize, u32)]) {
        let end = Instant::now() + Duration::from_secs(2);
        let mut found;
        loop {
            found = seen(self.hwnd).map(|(width, height, pixels)| {
                let mut colors = HashMap::<u32, usize>::new();
                pixels.iter().for_each(|&p| *colors.entry(p).or_default() += 1);
                let mut colors: Vec<_> = colors.into_iter().collect();
                colors.sort_unstable();
                let points = at.iter().filter(|(x, y, _)| *x < width && *y < height);
                (width, height, colors, points.map(|&(x, y, _)| (x, y, pixels[y * width + x])).collect::<Vec<_>>())
            });
            let mut colors = want.2.to_vec();
            colors.sort_unstable();
            if found == Some((want.0, want.1, colors, at.to_vec())) {
                return;
            }
            if Instant::now() > end {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("要 {want:x?} {at:x?}，屏幕上是 {found:x?}");
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        self.release();
        self.delete();
        close(self.hwnd);
    }
}

/// 0x00RRGGBB 清屏。安全：有当前的上下文
unsafe fn clear(color: u32) {
    let part = |shift: u32| (color >> shift & 0xff) as f32 / 255.0;
    glClearColor(part(16), part(8), part(0), 1.0);
    glClear(COLOR | DEPTH);
}

/// OpenGL 的第一行在下面，屏幕的在上面；红和蓝不对调；程序的剪裁只管它自己画，不管上屏
#[test]
fn a_frame_is_shown_the_right_way_up_with_its_colors() {
    let Some(_one) = turn() else { return };
    let painter = Painter::new(0x101, (64, 48), 1);
    // 安全：上下文是当前的
    unsafe {
        clear(0x33_66_99);
        glEnable(SCISSOR_TEST);
        glScissor(0, 0, 16, 12);
        clear(0xff_80_00);
        painter.swap();
        assert_eq!(glIsEnabled(SCISSOR_TEST), 1, "程序开着的剪裁还开着");
        glDisable(SCISSOR_TEST);
        assert_eq!(glGetError(), 0);
    }
    let corners = [(0, 0, 0x33_66_99), (0, 47, 0xff_80_00), (15, 36, 0xff_80_00), (16, 36, 0x33_66_99)];
    painter.shows((64, 48, &[(0x33_66_99, 64 * 48 - 16 * 12), (0xff_80_00, 16 * 12)]), &corners);
}

/// 固定功能的三角形；远的后画、开着深度比较，盖不住近的（窗口的帧缓冲真有深度）
#[test]
fn nearer_shapes_stay_in_front() {
    let Some(_one) = turn() else { return };
    let painter = Painter::new(0x102, (64, 64), 1);
    // 安全：同上
    unsafe {
        clear(0);
        glEnable(DEPTH_TEST);
        glColor3ub(0, 255, 0);
        glBegin(4);
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            glVertex3f(x * 0.5, y * 0.5, -0.5);
        }
        glEnd();
        // glRectf 画在 z = 0：比上面的远
        glColor3ub(255, 0, 255);
        glRectf(-1.0, -1.0, 1.0, 1.0);
        painter.swap();
        assert_eq!(glGetError(), 0);
    }
    let green = 32 * 32;
    painter.shows((64, 64, &[(0x00_ff_00, green), (0xff_00_ff, 64 * 64 - green)]), &[(32, 32, 0x00_ff_00)]);
}

/// 上屏以后背面还是原来那样（PFD_SWAP_COPY），程序绑着的帧缓冲对象还绑着
#[test]
fn a_swap_leaves_the_back_buffer_and_the_bindings_alone() {
    let Some(_one) = turn() else { return };
    let painter = Painter::new(0x103, (32, 32), 1);
    // 安全：同上
    unsafe {
        clear(0x10_20_30);
        painter.swap();
        let mut pixel = 0u32;
        glReadPixels(5, 5, 1, 1, 0x80E1, 0x8367, (&raw mut pixel).cast());
        assert_eq!(pixel & 0xff_ffff, 0x10_20_30);
        let (mut own, mut bound) = (0, 0);
        glGenFramebuffers(1, &mut own);
        glBindFramebuffer(FRAMEBUFFER, own);
        painter.swap();
        glGetIntegerv(FRAMEBUFFER_BINDING, &mut bound);
        assert_eq!(bound as u32, own);
    }
    painter.shows((32, 32, &[(0x10_20_30, 32 * 32)]), &[]);
}

/// 窗口改了大小，下一帧就是新的大小、画得满；最小化（客户区 0×0）时照样画、不出错，还原以后画面是对的
#[test]
fn frames_follow_the_size_of_the_window() {
    let Some(_one) = turn() else { return };
    let mut painter = Painter::new(0x104, (40, 30), 1);
    let frame = |painter: &Painter, color: u32| {
        // 安全：同上
        unsafe {
            clear(color);
            assert_eq!(glGetError(), 0);
        }
        painter.swap();
    };
    frame(&painter, 0x11_22_33);
    painter.shows((40, 30, &[(0x11_22_33, 1200)]), &[]);
    painter.resize((100, 20));
    frame(&painter, 0x44_55_66);
    painter.shows((100, 20, &[(0x44_55_66, 2000)]), &[(99, 19, 0x44_55_66)]);
    painter.resize((0, 0));
    frame(&painter, 0x77_77_77);
    painter.resize((40, 30));
    for _ in 0..5 {
        frame(&painter, 0x99_aa_bb);
    }
    painter.shows((40, 30, &[(0x99_aa_bb, 1200)]), &[(39, 29, 0x99_aa_bb)]);
}

/// 比显卡一张贴图最大的一边（Metal 的功能表：16384）还宽的窗口：照样画、照样换，超出的那一截不管。
/// 真 Windows 2025：17000×50 的窗口建得了上下文，清成绿的读得回来，SwapBuffers 答成功
#[test]
fn a_window_wider_than_a_texture_is_still_drawn() {
    let Some(_one) = turn() else { return };
    let painter = Painter::new(0x109, (17000, 50), 1);
    // 安全：同上
    unsafe {
        clear(0x00_ff_00);
        let mut pixel = 0u32;
        glReadPixels(100, 25, 1, 1, 0x80E1, 0x8367, (&raw mut pixel).cast());
        assert_eq!((pixel & 0xff_ffff, glGetError()), (0x00_ff_00, 0));
    }
    painter.swap();
    painter.shows((16384, 50, &[(0x00_ff_00, 16384 * 50)]), &[]);
}

/// 没有背面的格式：画的就是屏幕，冲出去就该看得见。真 Windows 2025（wgl.c 的 single）：只 glFlush、只 glFinish、只 SwapBuffers、
/// 只放下上下文，四种都看得见。opengl32.so 的 PRESENT 只管自己叫过 glDrawBuffer(GL_FRONT) 的，这里不带
#[test]
fn a_single_buffer_is_shown_when_it_is_flushed() {
    let Some(_one) = turn() else { return };
    let mut painter = Painter::new(0x105, (24, 24), 9);
    // 安全：同上
    unsafe { clear(0xaa_bb_cc) };
    assert_eq!(picture(0x105), None);
    painter.flush(false);
    painter.shows((24, 24, &[(0xaa_bb_cc, 576)]), &[]);
    // 安全：同上
    unsafe { clear(0x12_34_56) };
    painter.swap();
    painter.shows((24, 24, &[(0x12_34_56, 576)]), &[]);
    // 安全：同上
    unsafe { clear(0x65_43_21) };
    painter.release();
    painter.shows((24, 24, &[(0x65_43_21, 576)]), &[]);
}

/// 没有背面的格式，程序画在自己的帧缓冲里时冲出去，屏幕上还是原来的：窗口没动过。glClear、glViewport 以前叫的那一下也不上屏
#[test]
fn flushing_work_on_another_framebuffer_shows_nothing() {
    let Some(_one) = turn() else { return };
    let mut painter = Painter::new(0x10a, (24, 24), 9);
    // 安全：同上
    unsafe {
        clear(0xaa_bb_cc);
        painter.resize((24, 24));
        let mut own = 0;
        glGenFramebuffers(1, &mut own);
        glBindFramebuffer(FRAMEBUFFER, own);
        painter.flush(false);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(picture(0x10a), None);
        painter.bind_default();
    }
    painter.flush(false);
    painter.shows((24, 24, &[(0xaa_bb_cc, 576)]), &[]);
}

/// 有背面的程序也能直接画正面（GL_FRONT）：冲的时候上屏，背面那张不受影响，换上来还是它自己的颜色
#[test]
fn drawing_on_the_front_does_not_touch_the_back() {
    const FRONT: u32 = 0x404;
    const BACK: u32 = 0x405;
    let Some(_one) = turn() else { return };
    let mut painter = Painter::new(0x108, (20, 10), 1);
    // 安全：同上
    unsafe {
        clear(0x00_00_ff);
        painter.draw_buffer(FRONT);
        clear(0xff_00_00);
        painter.flush(true);
    }
    painter.shows((20, 10, &[(0xff_00_00, 200)]), &[]);
    painter.draw_buffer(BACK);
    painter.swap();
    painter.shows((20, 10, &[(0x00_00_ff, 200)]), &[]);
}

/// 一扇窗口只能设一次像素格式；内存 DC、不是 DC 的、没有的格式照文档的错误码
#[test]
fn pixel_formats_are_set_once() {
    let Some(_one) = turn() else { return };
    let painter = Painter::new(0x106, (8, 8), 2);
    assert_eq!((painter.set_format(2), painter.set_format(3)), (1, 0));
    assert_eq!(ERROR.swap(0, Ordering::Relaxed), 2000);
    // 安全：p_wglSetPixelFormat
    let set: extern "C" fn(u64, i32, usize) -> i32 = unsafe { std::mem::transmute(entry(8)) };
    let try_one = |hdc: u64, number: i32| (set(hdc, number, 0), ERROR.swap(0, Ordering::Relaxed));
    assert_eq!(try_one(MEMORY_DC, 1), (0, 2000));
    assert_eq!(try_one(0x7777, 1), (0, 6));
    assert_eq!(try_one(0x106, 99), (0, 2000));
}

/// 窗口关掉以后，它的 DC 上什么都答失败：靠 SwapBuffers 失败来收尾的画图线程才停得下来（真 Windows 2025，wgl.c 的 gone）
#[test]
fn a_window_that_is_gone_answers_failure() {
    let Some(_one) = turn() else { return };
    let mut painter = Painter::new(0x10b, (16, 16), 1);
    let last_error = || ERROR.swap(0, Ordering::Relaxed);
    // 安全：p_wglGetPixelFormat、p_wglSwapBuffers、p_wgl_context_reset
    let (format, swap, reset) = unsafe {
        (
            std::mem::transmute::<usize, extern "C" fn(u64) -> i32>(entry(5)),
            std::mem::transmute::<usize, extern "C" fn(u64) -> i32>(entry(10)),
            std::mem::transmute::<usize, extern "C" fn(*mut u64, u64, *mut u64, *const i32) -> i32>(entry(0)),
        )
    };
    painter.swap();
    assert_eq!(format(0x10b), 1);
    sizes(|all| all.remove(&0x10b));
    last_error();
    assert_eq!((format(0x10b), last_error()), (0, 2000));
    assert_eq!((swap(0x10b), last_error()), (0, 6));
    assert_eq!((painter.make_current(0x10b), last_error()), (0, 6));
    let mut other = [0u64; 16];
    assert_eq!((reset(other.as_mut_ptr(), 0x10b, std::ptr::null_mut(), std::ptr::null()), last_error()), (0, 6));
    // 没设过格式的窗口
    sizes(|all| all.insert(0x10c, (8, 8)));
    assert_eq!((format(0x10c), last_error()), (0, 2000));
    sizes(|all| all.remove(&0x10c));
}

/// 一扇窗口上轮着用两个上下文，屏幕上总是刚换上来的那一张；删掉其中一个，另一个照样看得见（真 Windows 2025，wgl.c 的 two）
#[test]
fn two_contexts_take_turns_on_one_window() {
    let Some(_one) = turn() else { return };
    let mut first = Painter::new(0x10d, (16, 16), 1);
    let show = |painter: &mut Painter, color: u32| {
        assert_eq!(painter.make_current(0x10d), 1);
        painter.bind_default();
        // 安全：上下文是当前的
        unsafe { clear(color) };
        painter.swap();
        painter.shows((16, 16, &[(color, 256)]), &[]);
    };
    show(&mut first, 0xff_00_00);
    let mut second = Painter::again(0x10d, (16, 16), 1);
    show(&mut second, 0x00_00_ff);
    show(&mut first, 0x00_ff_00);
    show(&mut second, 0xff_00_ff);
    show(&mut first, 0x00_ff_ff);
    second.delete();
    assert!(picture(0x10d).is_some(), "另一个上下文还画着它，图层不拆");
    show(&mut first, 0xff_ff_00);
}

/// wglShareLists 以后 opengl32.so 下一次用上下文时重建它，带上要共用的那个。共用不了的（2.1 的和核心版的，苹果不让）照实答失败，
/// 原来的留着接着用：不能拆了再说建不成。没有 CGL 上下文的不许当成当前的
#[test]
fn a_context_that_cannot_share_stays_usable() {
    let Some(_one) = turn() else { return };
    // WGL_CONTEXT_MAJOR_VERSION_ARB、MINOR、PROFILE_MASK（核心版）
    const CORE: [i32; 7] = [0x2091, 4, 0x2092, 1, 0x9126, 1, 0];
    let mut old = Painter::new(0x10e, (16, 16), 1);
    old.release();
    let mut core = Painter::again(0x10e, (16, 16), 1);
    core.release();
    let last_error = || ERROR.swap(0, Ordering::Relaxed);
    assert_eq!(core.reset(0x10e, None, &CORE), 1);
    last_error();
    assert_eq!(core.reset(0x10e, Some(&mut old), &CORE), 0);
    assert_ne!(last_error(), 0);
    assert_eq!(core.make_current(0x10e), 1);
    // 安全：上下文是当前的
    unsafe {
        core.bind_default();
        clear(0x20_40_60);
        assert_eq!(glGetError(), 0);
    }
    core.swap();
    core.shows((16, 16, &[(0x20_40_60, 256)]), &[]);
    // 共用得了的重建成功，还当着当前的也换得过去
    old.release();
    assert_eq!(core.reset(0x10e, None, &CORE), 1);
    let mut nothing = [0u64; 16];
    nothing[2] = 1;
    // 安全：p_wglMakeCurrent
    let current: extern "C" fn(u64, *mut u64) -> i32 = unsafe { std::mem::transmute(entry(7)) };
    last_error();
    assert_eq!((current(0x10e, nothing.as_mut_ptr()), last_error()), (0, 6));
}

/// SwapBuffers 的窗口不是这条线程正在画的：手里的上下文早先画过它的、画它的上下文已经放下的，都换上来，
/// 手里那个上下文还是原来的。从来没画过的答 0（真 Windows 2025，wgl.c 的 elsewhere）
#[test]
fn a_window_drawn_earlier_can_still_be_swapped() {
    let Some(_one) = turn() else { return };
    let mut first = Painter::new(0x10f, (16, 16), 1);
    sizes(|all| all.insert(0x110, (12, 12)));
    let draw = |painter: &mut Painter, hwnd: u32, color: u32| {
        assert_eq!(painter.make_current(hwnd), 1);
        painter.bind_default();
        // 安全：上下文是当前的
        unsafe { clear(color) };
    };
    let shows = |hwnd: u32, size: usize, color: u32| {
        let seen = Painter { hwnd, context: Box::new([0; 16]) };
        seen.shows((size, size, &[(color, size * size)]), &[]);
        std::mem::forget(seen);
    };
    // 同一个上下文画了一扇、又切去画另一扇
    draw(&mut first, 0x10f, 0xc0_00_00);
    first.hwnd = 0x110;
    assert_eq!(first.set_format(1), 1);
    draw(&mut first, 0x110, 0x00_c0_00);
    assert_eq!(swap(0x10f), 1);
    shows(0x10f, 16, 0xc0_00_00);
    assert_eq!(swap(0x110), 1);
    shows(0x110, 12, 0x00_c0_00);
    // 画完放下，再换；换完手里还是没有上下文
    // 安全：上下文是当前的
    unsafe { clear(0x00_00_c0) };
    first.release();
    assert_eq!(swap(0x110), 1);
    shows(0x110, 12, 0x00_00_c0);
    // 手里是别的上下文：换完还是它，接着画得了
    draw(&mut first, 0x10f, 0x40_40_40);
    first.release();
    let mut second = Painter::again(0x110, (12, 12), 1);
    draw(&mut second, 0x110, 0x80_80_80);
    assert_eq!(swap(0x10f), 1);
    shows(0x10f, 16, 0x40_40_40);
    let mut pixel = 0u32;
    // 安全：同上
    unsafe { glReadPixels(5, 5, 1, 1, 0x80E1, 0x8367, (&raw mut pixel).cast()) };
    assert_eq!(pixel & 0xff_ffff, 0x80_80_80);
    // 画它的上下文在别的线程手里：照样换得上来，错误码不动；那条线程手里的上下文还是原来的
    // 安全：上下文是当前的
    unsafe { glFinish() };
    ERROR.store(0, Ordering::Relaxed);
    let elsewhere = std::thread::spawn(move || swap(0x110)).join().unwrap();
    assert_eq!((elsewhere, ERROR.load(Ordering::Relaxed)), (1, 0));
    shows(0x110, 12, 0x80_80_80);
    // 安全：同上
    unsafe { glReadPixels(5, 5, 1, 1, 0x80E1, 0x8367, (&raw mut pixel).cast()) };
    // 安全：同上
    assert_eq!((pixel & 0xff_ffff, unsafe { glGetError() }), (0x80_80_80, 0));
    second.release();
    // 放下以后别的线程换得了，换完这条线程照样拿得起来
    assert_eq!(std::thread::spawn(move || swap(0x110)).join().unwrap(), 1);
    draw(&mut second, 0x110, 0x90_90_90);
    second.swap();
    shows(0x110, 12, 0x90_90_90);
    // 从来没画过的
    sizes(|all| all.insert(0x111, (8, 8)));
    let never = Painter { hwnd: 0x111, context: Box::new([0; 16]) };
    assert_eq!((never.set_format(1), swap(0x111)), (1, 0));
    std::mem::forget(never);
    [0x10f, 0x111].into_iter().for_each(close);
}

/// 关掉的窗口，给它建的帧缓冲在上下文下一次用时就收掉，不等上下文删掉；正当着画的那一扇等换到别的窗口再收
#[test]
fn frames_of_closed_windows_are_given_back() {
    let Some(_one) = turn() else { return };
    let mut painter = Painter::new(0x112, (16, 16), 1);
    let first = painter.drawable(17);
    sizes(|all| all.insert(0x113, (16, 16)));
    painter.hwnd = 0x113;
    assert_eq!((painter.set_format(1), painter.make_current(0x113)), (1, 1));
    let second = painter.drawable(17);
    assert_ne!(first, second);
    // 安全：上下文是当前的
    let there = || unsafe { (glIsFramebuffer(first), glIsFramebuffer(second)) };
    assert_eq!(there(), (1, 1));
    close(0x112);
    painter.before();
    assert_eq!(there(), (0, 1));
    close(0x113);
    painter.before();
    assert_eq!(there(), (0, 1), "opengl32.so 手里还拿着它");
    // 同一个号再开出来的是新的窗口：能设别的格式，大小、画面都是它自己的
    sizes(|all| all.insert(0x113, (20, 20)));
    assert_eq!((painter.set_format(2), painter.set_format(1)), (1, 0));
    ERROR.store(0, Ordering::Relaxed);
    sizes(|all| all.insert(0x112, (16, 16)));
    painter.hwnd = 0x112;
    assert_eq!((painter.set_format(1), painter.make_current(0x112)), (1, 1));
    painter.bind_default();
    // 安全：同上
    unsafe {
        assert_eq!(glIsFramebuffer(second), 0);
        clear(0x01_02_03);
    }
    painter.swap();
    painter.shows((16, 16, &[(0x01_02_03, 256)]), &[]);
    close(0x113);
}

/// 上下文放下、删掉以后，换上来的还在，背面也还在（再换照样成功）；图层拆了，GDI 画得上去（真 Windows 2025，wgl.c 的 deleted）
#[test]
fn a_picture_outlives_the_context_that_drew_it() {
    let Some(_one) = turn() else { return };
    let paint = |painter: &Painter, color: u32| {
        painter.bind_default();
        // 安全：上下文是当前的
        unsafe { clear(color) };
    };
    let all = |color: u32| [(color, 16 * 16)];
    // 换过一张，又画了没换就删
    let mut painter = Painter::new(0x115, (16, 16), 1);
    paint(&painter, 0xc0_10_20);
    painter.swap();
    paint(&painter, 0x20_40_80);
    painter.release();
    painter.delete();
    assert!(picture(0x115).is_none(), "图层还盖着窗口");
    painter.shows((16, 16, &all(0xc0_10_20)), &[]);
    assert_eq!(std::thread::spawn(|| swap(0x115)).join().unwrap(), 1);
    painter.shows((16, 16, &all(0x20_40_80)), &[]);
    assert_eq!(swap(0x115), 1);
    // 新的上下文画的盖住它
    let mut again = Painter::again(0x115, (16, 16), 1);
    paint(&again, 0x30_a0_40);
    again.swap();
    again.shows((16, 16, &all(0x30_a0_40)), &[]);
    // 当着当前就删：opengl32.so 先放下
    again.release();
    again.delete();
    again.shows((16, 16, &all(0x30_a0_40)), &[]);
    drop(again);
    ERROR.store(0, Ordering::Relaxed);
    assert_eq!((swap(0x115), ERROR.load(Ordering::Relaxed)), (0, 6), "窗口关了");
    // 别的线程画好、放下、删掉，一次没换过
    sizes(|all| all.insert(0x116, (16, 16)));
    std::thread::spawn(move || {
        let mut painter = Painter::again(0x116, (16, 16), 1);
        paint(&painter, 0x01_80_ff);
        painter.release();
        painter.delete();
        std::mem::forget(painter);
    })
    .join()
    .unwrap();
    assert!(seen(0x116).is_none(), "没换过，看不见");
    assert_eq!(swap(0x116), 1);
    let window = Painter { hwnd: 0x116, context: Box::new([0; 16]) };
    window.shows((16, 16, &all(0x01_80_ff)), &[]);
    // 同一个号再开出来的是新的窗口，没画过
    close(0x116);
    sizes(|all| all.insert(0x116, (16, 16)));
    assert_eq!((window.set_format(1), swap(0x116)), (1, 0));
    drop(window);
    // 没有背面的：冲过的看得见，再换答成功、什么也不变
    let mut single = Painter::new(0x117, (16, 16), 16);
    paint(&single, 0x55_66_77);
    single.flush(false);
    single.release();
    single.delete();
    single.shows((16, 16, &all(0x55_66_77)), &[]);
    assert_eq!(swap(0x117), 1);
    single.shows((16, 16, &all(0x55_66_77)), &[]);
}

/// 一条线程一直拿着上下文画，另一条一直替它换，窗口同时在改大小，上下文隔一阵删了重建：每次都答成功，不崩、不互相等死。
/// 然后一张一张地对：画好一张、换一张、看一张（真 Windows 2025，wgl.c 的 held）
#[test]
fn one_thread_draws_while_another_swaps() {
    let Some(_one) = turn() else { return };
    for (hwnd, number) in [(0x119, 1), (0x11a, 16)] {
        let stop = AtomicBool::new(false);
        let swaps = AtomicU32::new(0);
        sizes(|all| all.insert(hwnd, (64, 64)));
        let (drawn, begun) = std::sync::mpsc::channel();
        let (order, orders) = std::sync::mpsc::channel::<u32>();
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let stop = &stop;
            let swaps = &swaps;
            scope.spawn(move || {
                let mut painter = Painter::again(hwnd, (64, 64), number);
                let paint = |painter: &mut Painter, color: u32| {
                    painter.before();
                    painter.bind_default();
                    // 安全：上下文是当前的
                    unsafe {
                        clear(color);
                        glFinish();
                        assert_eq!(glGetError(), 0);
                    }
                };
                paint(&mut painter, 1);
                drawn.send(()).unwrap();
                let mut n = 0u32;
                while !stop.load(Ordering::Relaxed) {
                    n += 1;
                    paint(&mut painter, n);
                    if n.is_multiple_of(40) {
                        painter.release();
                        painter.delete();
                        assert_eq!((painter.reset(hwnd, None, &[0]), painter.make_current(hwnd)), (1, 1));
                    }
                }
                done.send(()).unwrap();
                for color in orders {
                    paint(&mut painter, color);
                    done.send(()).unwrap();
                }
                painter.release();
                painter.delete();
                std::mem::forget(painter);
            });
            begun.recv().unwrap();
            scope.spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    assert_eq!(swap(hwnd), 1);
                    swaps.fetch_add(1, Ordering::Relaxed);
                }
            });
            let end = Instant::now() + Duration::from_secs(20);
            let mut n = 0u32;
            while swaps.load(Ordering::Relaxed) < 400 && Instant::now() < end {
                n += 1;
                sizes(|all| all.insert(hwnd, (16 + n * 7 % 90, 16 + n * 13 % 70)));
                std::thread::sleep(Duration::from_micros(300));
            }
            stop.store(true, Ordering::Relaxed);
            finished.recv().unwrap();
            assert!(swaps.load(Ordering::Relaxed) >= 400, "只换了 {swaps:?} 次");
            let window = Painter { hwnd, context: Box::new([0; 16]) };
            for n in 0..60u32 {
                let (width, height) = (20 + n % 5, 30 - n % 7);
                sizes(|all| all.insert(hwnd, (width, height)));
                let color = 0x10_20_30 + n * 0x1_02_04;
                order.send(color).unwrap();
                finished.recv().unwrap();
                assert_eq!(swap(hwnd), 1);
                let all = (width * height) as usize;
                window.shows((width as usize, height as usize, &[(color, all)]), &[]);
            }
            std::mem::forget(window);
            drop(order);
        });
        // 那条线程放下、删掉以后也换得了
        assert_eq!(swap(hwnd), 1);
        assert!(seen(hwnd).is_some_and(|(width, height, _)| (width, height) == (24, 27)));
        close(hwnd);
    }
}

/// 开了又关的窗口，图层和画面都还回去：先删上下文的、先关窗口的、关窗口时上下文在画别的窗口的
#[test]
fn layers_of_closed_windows_are_given_back() {
    let Some(_one) = turn() else { return };
    let memory = || {
        // 安全：<libproc.h> 的 proc_pid_rusage 填这个结构
        unsafe {
            let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
            let to = (&raw mut usage).cast::<libc::rusage_info_t>();
            assert_eq!(libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, to), 0);
            usage.ri_phys_footprint >> 20
        }
    };
    let mut before = 0;
    let mut long = Painter::new(0x118, (16, 16), 1);
    for n in 0..210u32 {
        // 先开几扇，常驻的都摆好了再量
        if n == 10 {
            before = memory();
        }
        let (hwnd, size) = (0x1000 + n, (512, 512));
        sizes(|all| all.insert(hwnd, size));
        if n % 3 == 2 {
            let window = Painter { hwnd, context: Box::new([0; 16]) };
            assert_eq!(window.set_format(1), 1);
            std::mem::forget(window);
            assert_eq!(long.make_current(hwnd), 1);
            assert_eq!((swap(hwnd), long.make_current(0x118)), (1, 1));
            assert!(picture(hwnd).is_some());
            close(hwnd);
            assert!(picture(hwnd).is_none(), "窗口关了，图层还在");
            long.before();
            continue;
        }
        let one = Painter::again(hwnd, size, 1);
        // 安全：上下文是当前的
        unsafe {
            clear(n);
            glFinish();
        }
        one.swap();
        // 别的线程替它换过的，那边另建的上下文和画面也要还
        assert_eq!(std::thread::spawn(move || swap(hwnd)).join().unwrap(), 1);
        if n % 3 == 1 {
            close(hwnd);
            assert!(picture(hwnd).is_none(), "窗口关了，图层还在");
        }
        drop(one);
        assert!(picture(hwnd).is_none());
        assert_eq!(long.make_current(0x118), 1);
    }
    let after = memory();
    // 一扇 512×512 的有正面、背面、深度、三张轮着上屏的，一张 1 MB
    assert!(after < before + 150, "开关两百扇窗口，内存从 {before} MB 变 {after} MB");
}

/// 从没有过上下文的线程：opengl32.so 见 SwapBuffers 答 0 就自己调表里的 glFlush，那时没有当前的上下文，不能崩。
/// 答什么照真 Windows 2025（wgl.c 的 nocontext）
#[test]
fn a_thread_without_a_context_can_flush() {
    let Some(_one) = turn() else { return };
    sizes(|all| all.insert(0x114, (8, 8)));
    // 安全：p_wglSwapBuffers；glFlush、glFinish 在 1.1 那一段的第 89、90 个（从 0 数）（表从第 180 项起）
    let (swap, finish, flush) = unsafe {
        (
            std::mem::transmute::<usize, extern "C" fn(u64) -> i32>(entry(10)),
            std::mem::transmute::<usize, unsafe extern "C" fn()>(entry(180 + 89)),
            std::mem::transmute::<usize, unsafe extern "C" fn()>(entry(180 + 90)),
        )
    };
    let answers = std::thread::spawn(move || {
        [0x114, MEMORY_DC, 0x7778].map(|hdc| {
            ERROR.store(0, Ordering::Relaxed);
            let answer = swap(hdc);
            // 安全：没有当前的上下文，正要看它们挡不挡得住
            unsafe {
                flush();
                finish();
            }
            (answer, ERROR.swap(0, Ordering::Relaxed))
        })
    });
    assert_eq!(answers.join().unwrap(), [(0, 6), (1, 0), (0, 6)]);
    sizes(|all| all.remove(&0x114));
}

/// 显卡是哪家的、显存多少照 Metal 说的答，没做的几样答「问不到」（WGL_WINE_query_renderer）
#[test]
fn the_renderer_is_the_real_one() {
    let Some(_one) = turn() else { return };
    let _painter = Painter::new(0x107, (8, 8), 1);
    // 安全：p_wglQueryCurrentRendererIntegerWINE
    let query: extern "C" fn(u32, *mut u32) -> i32 = unsafe { std::mem::transmute(entry(27)) };
    let ask = |what: u32| {
        let mut value = 0xdead_beef;
        (query(what, &mut value) != 0).then_some(value)
    };
    let megabytes = (base_host::gpu::gpu().memory >> 20) as u32;
    assert!(megabytes > 0);
    assert_eq!((ask(0x8183), ask(0x8184), ask(0x8187)), (Some(0x106B), Some(0), Some(megabytes)));
    assert_eq!((ask(0x8185), ask(0x1234)), (None, None));
}
