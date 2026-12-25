// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座的 OpenGL 驱动：借来的 opengl32.so（程序调的每个 gl、wgl 函数都到它那里，32 位的指针、映射的缓冲也是它换的）经替身
//! win32u.so 的 `__wine_get_opengl_driver` 要一张函数表，这里给它。wined3d（D3D1～9）画在 OpenGL 上，走的也是这一条。
//!
//! 表的布局、`wgl_context`、`opengl_drawable` 照 CrossOver 26.3.0 的 include/wine/opengl_driver.h（LGPL，只当接口）；
//! 版本号 [`VERSION`] 对不上就不给。wgl 函数答什么照微软文档「WGL Functions」和 Khronos 的 WGL_ARB_create_context、
//! WGL_ARB_create_context_profile、WGL_EXT_swap_control。
//!
//! 在 Mac 上怎么画：
//! - 上下文是 CGL 的（OpenGL.framework，公开、已弃用）：要 2.1 以下的给 2.1，要 3.1～4.1 的给核心版（苹果只有这两种）；
//! - CGL 上下文不挂窗口。窗口的「默认帧缓冲」是一个帧缓冲对象（正面、背面两张颜色，一张深度模板），opengl32.so 本来就认得这种
//!   （程序绑 0 时它换成 `draw_fbo`，GL_BACK 换成 `buffer_map` 里的）；
//! - SwapBuffers 把背面倒过来（OpenGL 的第一行在下面）拷进一块 IOSurface，Metal 再放上窗口（[`crate::cocoa::surfaces`]）。
//!   背面自己不动，和 PFD_SWAP_COPY 说的一样。
//!
//! 还没做的：多重采样的像素格式、pbuffer、往位图上画（PFD_DRAW_TO_BITMAP）、两个上下文画同一扇窗口时共用一份背面、
//! 画在整个屏幕的 DC 上的放上屏幕（画得了、读得回，看不见）。

mod names;

use crate::cocoa::surfaces::{Screen, Surface, MOST};
use names::CORE;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

/// `WINE_OPENGL_DRIVER_VERSION`
pub const VERSION: u32 = 37;

/// 窗口的事问底座：装上底座时给（[`serve`]）
pub trait Windows: Send + Sync {
    /// DC 是哪个窗口的：不是 DC、窗口已经没了的答 None，内存 DC 答 Some(None)，整个屏幕的答桌面窗口
    fn window_of(&self, hdc: u64) -> Option<Option<u32>>;
    /// 客户区多大；没有这扇窗口答 None
    fn client_size(&self, hwnd: u32) -> Option<(u32, u32)>;
    fn set_last_error(&self, code: u32);
    /// 图层要拆了：上面那一张（宽、高，一行行从上往下的像素）写进窗口自己的画面，从客户区左上角起
    fn keep_picture(&self, hwnd: u32, size: (u32, u32), pixels: &[u32]);
}
static WINDOWS: RwLock<Option<Box<dyn Windows>>> = RwLock::new(None);

pub fn serve(windows: Box<dyn Windows>) {
    *WINDOWS.write().unwrap_or_else(PoisonError::into_inner) = Some(windows);
}

fn ask<R>(f: impl FnOnce(&dyn Windows) -> R) -> Option<R> {
    WINDOWS.read().unwrap_or_else(PoisonError::into_inner).as_deref().map(f)
}

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PIXEL_FORMAT: u32 = 2000;
const ERROR_INVALID_VERSION_ARB: u32 = 0x2095;
const ERROR_INVALID_PROFILE_ARB: u32 = 0x2096;

fn fail(code: u32) -> i32 {
    ask(|w| w.set_last_error(code));
    0
}

/// 没做的用法说一次
fn not_done(told: &'static std::sync::Once, what: &str) {
    told.call_once(|| eprintln!("底座的 OpenGL 还没做：{what}"));
}

// ---------------------------------------------------------------- 像素格式

/// 一种像素格式：都是 RGBA 各 8 位、有显卡加速、能画到窗口上
#[derive(Clone, Copy, PartialEq, Debug)]
struct Format {
    alpha: u8,
    depth: u8,
    stencil: u8,
    double: bool,
}

/// 从 1 数。常用的排前面：选不出区别时取前面的（文档「ChoosePixelFormat」只说取最接近的）
const FORMATS: [Format; 16] = {
    let mut all = [Format { alpha: 8, depth: 24, stencil: 8, double: true }; 16];
    let depths = [(24, 8), (24, 0), (16, 0), (0, 0)];
    let mut i = 0;
    while i < 16 {
        let (depth, stencil) = depths[i % 4];
        all[i] = Format { alpha: if i / 4 % 2 == 0 { 8 } else { 0 }, depth, stencil, double: i < 8 };
        i += 1;
    }
    all
};

fn format(number: i32) -> Option<Format> {
    FORMATS.get(usize::try_from(number).ok()?.checked_sub(1)?).copied()
}

/// `struct wgl_pixel_format`：PIXELFORMATDESCRIPTOR（40 个字节，文档「PIXELFORMATDESCRIPTOR」）后面 25 个 int
const DESCRIPTION: usize = 40 + 25 * 4;

fn describe(f: Format) -> [u8; DESCRIPTION] {
    // wingdi.h：PFD_DRAW_TO_WINDOW、PFD_SUPPORT_OPENGL、PFD_SWAP_COPY、PFD_SUPPORT_COMPOSITION、PFD_DOUBLEBUFFER
    let flags = 0x4u32 | 0x20 | 0x8000 | if f.double { 0x1 | 0x400 } else { 0 };
    let mut out = [0u8; DESCRIPTION];
    out[0..2].copy_from_slice(&40u16.to_le_bytes());
    out[2..4].copy_from_slice(&1u16.to_le_bytes());
    out[4..8].copy_from_slice(&flags.to_le_bytes());
    // iPixelType 是 0（PFD_TYPE_RGBA）；cColorBits，红绿蓝各几位、从第几位起，透明度的
    out[9..18].copy_from_slice(&[32, 8, 16, 8, 8, 8, 0, f.alpha, if f.alpha > 0 { 24 } else { 0 }]);
    out[23] = f.depth;
    out[24] = f.stencil;
    // 后面的 int：swap_method（WGL_SWAP_COPY_ARB、WGL_SWAP_UNDEFINED_ARB）、transparent、pixel_type（WGL_TYPE_RGBA_ARB）
    let swap = if f.double { 0x2029u32 } else { 0x202A };
    out[40..44].copy_from_slice(&swap.to_le_bytes());
    out[48..52].copy_from_slice(&0x202Bu32.to_le_bytes());
    out
}

// ---------------------------------------------------------------- 上下文是哪一版

#[derive(Clone, Copy, PartialEq, Debug)]
enum Profile {
    /// 2.1，带老的固定功能
    Legacy,
    /// 核心版：苹果给这台机器上最高的（4.1）
    Core,
}

/// 照 WGL_ARB_create_context：名字、值成对，0 结尾。没有的版本、没有的种类答规格里的错误码。
/// 3.0 带着固定功能，苹果没有；程序说了只要向前兼容的部分就给核心版
fn profile(attributes: &[i32]) -> Result<Profile, u32> {
    let (mut major, mut minor, mut flags, mut mask) = (1, 0, 0, 1);
    for pair in attributes.as_chunks::<2>().0 {
        match pair[0] {
            0x2091 => major = pair[1],
            0x2092 => minor = pair[1],
            0x2094 => flags = pair[1],
            0x9126 => mask = pair[1],
            _ => {}
        }
    }
    let forward = flags & 2 != 0;
    match (major, minor) {
        (1, 0..=5) | (2, 0..=1) => Ok(Profile::Legacy),
        (3, 0) if !forward => Err(ERROR_INVALID_VERSION_ARB),
        (3, 0..=1) => Ok(Profile::Core),
        (3, 2..=3) | (4, 0..=1) if mask & 1 != 0 => Ok(Profile::Core),
        (3, 2..=3) | (4, 0..=1) => Err(ERROR_INVALID_PROFILE_ARB),
        _ => Err(ERROR_INVALID_VERSION_ARB),
    }
}

// ---------------------------------------------------------------- CGL 和自己要用的 OpenGL 函数

type Cgl = *mut c_void;
const FRAMEWORK: &CStr = c"/System/Library/Frameworks/OpenGL.framework/OpenGL";
crate::late::late! { FRAMEWORK;
    fn CGLChoosePixelFormat(attributes: *const i32, format: *mut Cgl, count: *mut i32) -> i32;
    fn CGLDestroyPixelFormat(format: Cgl) -> i32;
    fn CGLCreateContext(format: Cgl, share: Cgl, context: *mut Cgl) -> i32;
    fn CGLDestroyContext(context: Cgl) -> i32;
    fn CGLSetCurrentContext(context: Cgl) -> i32;
    fn CGLGetCurrentContext() -> Cgl;
    fn CGLGetPixelFormat(context: Cgl) -> Cgl;
    fn CGLTexImageIOSurface2D(
        context: Cgl,
        target: u32,
        inside: u32,
        width: i32,
        height: i32,
        format: u32,
        kind: u32,
        surface: *mut c_void,
        plane: u32,
    ) -> i32;
    fn glGetIntegerv(name: u32, value: *mut i32);
    fn glIsEnabled(what: u32) -> u8;
    fn glEnable(what: u32);
    fn glDisable(what: u32);
    fn glFinish();
    fn glFlush();
    fn glDrawBuffer(buffer: u32);
    fn glReadBuffer(buffer: u32);
    fn glGenTextures(count: i32, names: *mut u32);
    fn glDeleteTextures(count: i32, names: *const u32);
    fn glBindTexture(target: u32, name: u32);
    fn glGenFramebuffers(count: i32, names: *mut u32);
    fn glDeleteFramebuffers(count: i32, names: *const u32);
    fn glBindFramebuffer(target: u32, name: u32);
    fn glGenRenderbuffers(count: i32, names: *mut u32);
    fn glDeleteRenderbuffers(count: i32, names: *const u32);
    fn glBindRenderbuffer(target: u32, name: u32);
    fn glGetRenderbufferParameteriv(target: u32, name: u32, value: *mut i32);
    fn glRenderbufferStorage(target: u32, inside: u32, width: i32, height: i32);
    fn glFramebufferRenderbuffer(target: u32, place: u32, kind: u32, name: u32);
    fn glFramebufferTexture2D(target: u32, place: u32, kind: u32, name: u32, level: i32);
    fn glCheckFramebufferStatus(target: u32) -> u32;
    fn glBlitFramebuffer(
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        a0: i32,
        b0: i32,
        a1: i32,
        b1: i32,
        mask: u32,
        filter: u32,
    );
}

// <OpenGL/gl.h>、<OpenGL/gl3.h>
const SCISSOR_TEST: u32 = 0x0C11;
const COLOR_BUFFER_BIT: u32 = 0x4000;
const NEAREST: u32 = 0x2600;
const RGBA8: u32 = 0x8058;
const BGRA: u32 = 0x80E1;
const UNSIGNED_INT_8_8_8_8_REV: u32 = 0x8367;
const TEXTURE_RECTANGLE: u32 = 0x84F5;
const TEXTURE_BINDING_RECTANGLE: u32 = 0x84F6;
const DEPTH24_STENCIL8: u32 = 0x88F0;
const READ_FRAMEBUFFER: u32 = 0x8CA8;
const DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const DRAW_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
const RENDERBUFFER_BINDING: u32 = 0x8CA7;
const READ_FRAMEBUFFER_BINDING: u32 = 0x8CAA;
const FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const COLOR_ATTACHMENT0: u32 = 0x8CE0;
const COLOR_ATTACHMENT1: u32 = 0x8CE1;
const DEPTH_STENCIL_ATTACHMENT: u32 = 0x821A;
const RENDERBUFFER: u32 = 0x8D41;
const RENDERBUFFER_WIDTH: u32 = 0x8D42;
const RENDERBUFFER_HEIGHT: u32 = 0x8D43;
const FRAMEBUFFER_SRGB: u32 = 0x8DB9;

/// 程序正用着的绑定。底座在程序的上下文里做自己的事，做完放回去
struct Kept {
    draw: i32,
    read: i32,
    buffer: i32,
    texture: i32,
}

impl Kept {
    /// 安全：有当前的上下文
    unsafe fn now() -> Self {
        let get = |name| {
            let mut value = 0;
            glGetIntegerv(name, &mut value);
            value
        };
        Self {
            draw: get(DRAW_FRAMEBUFFER_BINDING),
            read: get(READ_FRAMEBUFFER_BINDING),
            buffer: get(RENDERBUFFER_BINDING),
            texture: get(TEXTURE_BINDING_RECTANGLE),
        }
    }
    /// 安全：同上，还是那个上下文
    unsafe fn back(&self) {
        glBindFramebuffer(DRAW_FRAMEBUFFER, self.draw as u32);
        glBindFramebuffer(READ_FRAMEBUFFER, self.read as u32);
        glBindRenderbuffer(RENDERBUFFER, self.buffer as u32);
        glBindTexture(TEXTURE_RECTANGLE, self.texture as u32);
    }
}

// ---------------------------------------------------------------- 窗口的默认帧缓冲

/// `struct wgl_context`：opengl32.so 分配的，放在它自己的上下文开头
#[repr(C)]
pub struct Context {
    /// CGL 上下文
    private: Cgl,
    internal: *mut c_void,
    format: i32,
    draw: *mut Drawable,
    read: *mut Drawable,
    error: u32,
}

/// `struct client_surface`：opengl32.so 只从里面读窗口句柄
#[repr(C)]
struct Client {
    funcs: *const c_void,
    entry: [usize; 2],
    references: i32,
    hwnd: u64,
    updated: i32,
    offscreen: i32,
}

/// `struct opengl_drawable`，后面接着底座自己的。一扇窗口在一个上下文里一份（帧缓冲对象不能跨上下文用）
#[repr(C)]
struct Drawable {
    funcs: *const c_void,
    references: i32,
    entry: [usize; 2],
    client: *const Client,
    format: i32,
    interval: i32,
    double: i32,
    stereo: i32,
    surface: usize,
    read_fbo: u32,
    draw_fbo: u32,
    /// GL_FRONT_LEFT 到 GL_AUX3 各是帧缓冲对象的哪一张
    buffer_map: [u32; 13],
    own: Own,
}

struct Own {
    client: Box<Client>,
    format: Format,
    size: (u32, u32),
    /// 颜色（正面、背面）、深度模板
    buffers: [u32; 3],
    /// 只挂着要上屏的那一张颜色的帧缓冲对象：拷的时候读它，不动程序在默认帧缓冲上设的 glReadBuffer
    sources: [u32; 2],
    frames: Frames,
    /// 建过图层、没建成：不每一帧再试
    no_screen: bool,
}

/// 轮着上屏的几张，都在一个上下文里
#[derive(Default)]
struct Frames {
    size: (u32, u32),
    all: Vec<Frame>,
    next: usize,
}

struct Frame {
    surface: Arc<Surface>,
    texture: u32,
    fbo: u32,
}

const FRAMES: usize = 3;

impl Frames {
    /// 安全：上下文是当前的
    unsafe fn clear(&mut self) {
        for frame in self.all.drain(..) {
            glDeleteFramebuffers(1, &frame.fbo);
            glDeleteTextures(1, &frame.texture);
        }
        self.next = 0;
    }

    /// 帧缓冲对象 `from`（`size` 那么大）倒过来拷进下一张。建不了的答 None
    ///
    /// 安全：上下文是当前的
    unsafe fn copy(&mut self, from: u32, size: (u32, u32)) -> Option<Arc<Surface>> {
        if self.size != size {
            self.clear();
            self.size = size;
        }
        let kept = Kept::now();
        while self.all.len() < FRAMES {
            let Some(frame) = self.new_frame() else { break };
            self.all.push(frame);
        }
        let count = self.all.len();
        if count > 0 {
            let at = self.next % count;
            self.next = at + 1;
            let (width, height) = (size.0 as i32, size.1 as i32);
            let on = [SCISSOR_TEST, FRAMEBUFFER_SRGB].map(|what| (what, glIsEnabled(what) != 0));
            for (what, _) in on.iter().filter(|(_, on)| *on) {
                glDisable(*what);
            }
            glBindFramebuffer(READ_FRAMEBUFFER, from);
            glBindFramebuffer(DRAW_FRAMEBUFFER, self.all[at].fbo);
            glBlitFramebuffer(0, 0, width, height, 0, height, width, 0, COLOR_BUFFER_BIT, NEAREST);
            for (what, _) in on.iter().filter(|(_, on)| *on) {
                glEnable(*what);
            }
        }
        kept.back();
        (count > 0).then(|| self.all[self.next - 1].surface.clone())
    }

    /// 安全：上下文是当前的，绑定由来叫的存着
    unsafe fn new_frame(&self) -> Option<Frame> {
        let (width, height) = self.size;
        let surface = Arc::new(Surface::new(width, height)?);
        let (mut texture, mut fbo) = (0, 0);
        glGenTextures(1, &mut texture);
        glGenFramebuffers(1, &mut fbo);
        glBindTexture(TEXTURE_RECTANGLE, texture);
        let status = CGLTexImageIOSurface2D(
            CGLGetCurrentContext(),
            TEXTURE_RECTANGLE,
            RGBA8,
            width as i32,
            height as i32,
            BGRA,
            UNSIGNED_INT_8_8_8_8_REV,
            surface.io_surface(),
            0,
        );
        glBindFramebuffer(DRAW_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(DRAW_FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_RECTANGLE, texture, 0);
        if status != 0 || glCheckFramebufferStatus(DRAW_FRAMEBUFFER) != FRAMEBUFFER_COMPLETE {
            eprintln!("底座的 OpenGL：上屏用的画面（{width}x{height}）建不了：{status}");
            glDeleteFramebuffers(1, &fbo);
            glDeleteTextures(1, &texture);
            return None;
        }
        Some(Frame { surface, texture, fbo })
    }
}

fn buffer_map(double: bool) -> [u32; 13] {
    let (front, back) = (COLOR_ATTACHMENT0, if double { COLOR_ATTACHMENT1 } else { 0 });
    // FRONT_LEFT、FRONT_RIGHT、BACK_LEFT、BACK_RIGHT、FRONT、BACK、LEFT、RIGHT、FRONT_AND_BACK、AUX0～3
    [front, 0, back, 0, front, back, front, 0, front, 0, 0, 0, 0]
}

impl Drawable {
    /// 安全：上下文是当前的
    unsafe fn new(hwnd: u32, number: i32, format: Format) -> Box<Self> {
        let client = Box::new(Client {
            funcs: std::ptr::null(),
            entry: [0; 2],
            references: 1,
            hwnd: hwnd.into(),
            updated: 0,
            offscreen: 0,
        });
        let kept = Kept::now();
        let (mut fbos, mut buffers) = ([0u32; 3], [0u32; 3]);
        glGenFramebuffers(3, fbos.as_mut_ptr());
        glGenRenderbuffers(3, buffers.as_mut_ptr());
        glBindFramebuffer(DRAW_FRAMEBUFFER, fbos[0]);
        glBindFramebuffer(READ_FRAMEBUFFER, fbos[0]);
        let place = if format.double { COLOR_ATTACHMENT1 } else { COLOR_ATTACHMENT0 };
        glDrawBuffer(place);
        glReadBuffer(place);
        kept.back();
        Box::new(Self {
            funcs: std::ptr::null(),
            references: 1,
            entry: [0; 2],
            client: &raw const *client,
            format: number,
            interval: 1,
            double: format.double.into(),
            stereo: 0,
            surface: 0,
            read_fbo: fbos[0],
            draw_fbo: fbos[0],
            buffer_map: buffer_map(format.double),
            own: Own {
                client,
                format,
                size: (0, 0),
                buffers,
                sources: [fbos[1], fbos[2]],
                frames: Frames::default(),
                no_screen: false,
            },
        })
    }

    fn hwnd(&self) -> u32 {
        self.own.client.hwnd as u32
    }

    /// 客户区变了大小就换成一样大的。里面原来画的不留（文档没说改大小以后留着什么）
    ///
    /// 安全：上下文是当前的
    unsafe fn fit(&mut self) {
        let Some((width, height)) = ask(|w| w.client_size(self.hwnd())).flatten() else { return };
        // 最小化的窗口客户区是 0：帧缓冲对象至少要 1 个像素才算齐。比一张贴图能有的还大的，超出的那一截不画
        let size = (width.clamp(1, MOST), height.clamp(1, MOST));
        if size == self.own.size {
            return;
        }
        // 别的线程可能正从旁边拷这一份（[`swap_aside`]）
        let turn = Turn::take(CGLGetCurrentContext() as usize);
        self.own.size = size;
        let kept = Kept::now();
        let [front, back, depth] = self.own.buffers;
        for (name, inside) in [(front, RGBA8), (back, RGBA8), (depth, DEPTH24_STENCIL8)] {
            glBindRenderbuffer(RENDERBUFFER, name);
            glRenderbufferStorage(RENDERBUFFER, inside, size.0 as i32, size.1 as i32);
        }
        let attach = |fbo: u32, place: u32, name: u32| {
            glBindFramebuffer(DRAW_FRAMEBUFFER, fbo);
            glFramebufferRenderbuffer(DRAW_FRAMEBUFFER, place, RENDERBUFFER, name);
        };
        attach(self.draw_fbo, COLOR_ATTACHMENT0, front);
        if self.own.format.double {
            attach(self.draw_fbo, COLOR_ATTACHMENT1, back);
        }
        if self.own.format.depth > 0 {
            attach(self.draw_fbo, DEPTH_STENCIL_ATTACHMENT, depth);
        }
        let status = glCheckFramebufferStatus(DRAW_FRAMEBUFFER);
        if status != FRAMEBUFFER_COMPLETE {
            eprintln!("底座的 OpenGL：窗口的帧缓冲（{}x{}）没拼成：{status:#x}", size.0, size.1);
        }
        attach(self.own.sources[0], COLOR_ATTACHMENT0, front);
        attach(self.own.sources[1], COLOR_ATTACHMENT0, back);
        kept.back();
        glFlush();
        drop(turn);
    }

    /// 程序现在画的就是屏幕上看得见的：格式没有背面，又没绑自己的帧缓冲
    ///
    /// 安全：上下文是当前的
    unsafe fn on_screen(&self) -> bool {
        let mut bound = 0;
        if self.double == 0 {
            glGetIntegerv(DRAW_FRAMEBUFFER_BINDING, &mut bound);
        }
        self.double == 0 && bound as u32 == self.draw_fbo
    }

    /// 正面（`back` 假）或者背面放上屏幕
    ///
    /// 安全：上下文是当前的
    unsafe fn present(&mut self, back: bool, sync: bool) {
        let screen = if self.own.no_screen { None } else { screen_of(self.hwnd()) };
        self.own.no_screen = screen.is_none();
        let frame = if screen.is_some() { self.copy(back) } else { None };
        glFlush();
        if let (Some(screen), Some(frame)) = (screen, frame) {
            screen.lock().unwrap_or_else(PoisonError::into_inner).present(&frame, sync);
        }
    }

    /// 正面或者背面拷进下一张要上屏的
    ///
    /// 安全：上下文是当前的
    unsafe fn copy(&mut self, back: bool) -> Option<Arc<Surface>> {
        self.own.frames.copy(self.own.sources[usize::from(back)], self.own.size)
    }

    /// SwapBuffers：背面换上来。没有背面的没有可换的（文档「SwapBuffers」），可画了的该看得见（wgl.c 的 single）
    ///
    /// 安全：上下文是当前的
    unsafe fn swap(&mut self) {
        if self.double == 0 {
            return self.present(false, false);
        }
        let interval = state().intervals.get(&self.hwnd()).copied().unwrap_or(1);
        self.present(true, interval != 0);
        self.fit();
    }

    /// 安全：上下文是当前的
    unsafe fn delete(mut self: Box<Self>) {
        self.own.frames.clear();
        glDeleteFramebuffers(1, &self.draw_fbo);
        glDeleteFramebuffers(2, self.own.sources.as_ptr());
        glDeleteRenderbuffers(3, self.own.buffers.as_ptr());
    }
}

// ---------------------------------------------------------------- 记着的

#[derive(Default)]
struct State {
    /// 窗口设了哪种像素格式（文档「SetPixelFormat」：一扇窗口只能设一次）
    formats: HashMap<u32, i32>,
    /// 窗口的交换间隔（WGL_EXT_swap_control：默认 1）
    intervals: HashMap<u32, i32>,
    /// （窗口，CGL 上下文）→ 默认帧缓冲
    drawables: HashMap<(u32, usize), Known>,
    /// 窗口已经没了的，等 [`sweep`] 收：CGL 上下文 → 它名下的几份
    orphans: HashMap<usize, Vec<usize>>,
    /// 窗口在 Mac 上的图层（[`screen_of`]）。归窗口拿着：窗口没了、它的最后一份帧缓冲没了（[`take_apart`]）才拆。
    /// 拆要等 Mac 的主线程：先从这里拿出来，放了锁再丢
    screens: HashMap<u32, Arc<Mutex<Screen>>>,
    /// 最后在这扇窗口上画的是哪个 CGL 上下文
    painted: HashMap<u32, usize>,
    /// 画它的上下文已经删了的窗口，背面留下的那一张；格式没有背面的是 None
    left: HashMap<u32, Option<Arc<Surface>>>,
    /// 哪些 CGL 上下文正有线程用着
    used: HashMap<usize, Use>,
    /// 哪些 CGL 上下文名下的画面正有人占着（[`Turn`]）
    taken: HashSet<usize>,
    /// CGL 上下文 → 替它换画面用的
    sides: HashMap<usize, Side>,
}

/// 一份默认帧缓冲
#[derive(Clone, Copy)]
struct Known {
    /// [`Drawable`] 的 Box 拆成的指针，只有上下文在用的那条线程碰里面
    at: usize,
    /// SwapBuffers 换上来的是哪个渲染缓冲：背面，没有背面的是正面。建好以后不变，别的线程照它拷
    color: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum Use {
    /// 哪条线程的当前上下文
    Current,
    /// [`swap_elsewhere`]、[`take_apart`] 临时拿去用，马上还
    Borrowed,
}

/// 借去的还回来了
static RETURNED: Condvar = Condvar::new();

/// 占着一个 CGL 上下文名下的画面：别的线程从旁边拷、它自己换大小或者删，同一时间只有一个。放手时放回去、叫醒等着的
struct Turn {
    by: usize,
    side: Option<Side>,
}

impl Turn {
    fn try_take(state: &mut State, by: usize) -> Option<Self> {
        state.taken.insert(by).then(|| Self { by, side: state.sides.remove(&by) })
    }

    fn take(by: usize) -> Self {
        let mut state = state();
        loop {
            if let Some(turn) = Self::try_take(&mut state, by) {
                return turn;
            }
            state = RETURNED.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        {
            let mut state = state();
            state.taken.remove(&self.by);
            if let Some(side) = self.side.take() {
                state.sides.insert(self.by, side);
            }
        }
        RETURNED.notify_all();
    }
}

/// 替正在别的线程手里的上下文换画面用的另一个 CGL 上下文，和它共用对象（文档「CGLCreateContext」的 share）：
/// 渲染缓冲共用得了，帧缓冲对象不能，所以在这边自己挂
struct Side {
    cgl: usize,
    fbo: u32,
    frames: Frames,
}

impl Side {
    /// 安全：`with` 还在
    unsafe fn new(with: Cgl) -> Option<Self> {
        let mut cgl = std::ptr::null_mut();
        let status = CGLCreateContext(CGLGetPixelFormat(with), with, &mut cgl);
        if status != 0 || cgl.is_null() {
            return None;
        }
        Some(Self { cgl: cgl as usize, fbo: 0, frames: Frames::default() })
    }

    /// 渲染缓冲 `color` 里现在的样子
    ///
    /// 安全：自己的上下文是当前的，占着 `color` 的主人（[`Turn`]）
    unsafe fn copy(&mut self, color: u32) -> Option<Arc<Surface>> {
        if self.fbo == 0 {
            glGenFramebuffers(1, &mut self.fbo);
        }
        // 别的上下文改过的对象，重新绑、重新挂才看得见（OpenGL 规格的附录「Shared Objects and Multiple Contexts」）
        glBindRenderbuffer(RENDERBUFFER, color);
        glBindFramebuffer(READ_FRAMEBUFFER, self.fbo);
        glFramebufferRenderbuffer(READ_FRAMEBUFFER, COLOR_ATTACHMENT0, RENDERBUFFER, color);
        let size = [RENDERBUFFER_WIDTH, RENDERBUFFER_HEIGHT].map(|name| {
            let mut value = 0;
            glGetRenderbufferParameteriv(RENDERBUFFER, name, &mut value);
            value as u32
        });
        let ready = glCheckFramebufferStatus(READ_FRAMEBUFFER) == FRAMEBUFFER_COMPLETE;
        let frame = if ready { self.frames.copy(self.fbo, (size[0], size[1])) } else { None };
        // 不一直挂着：主人删它、换大小时才真的还回去
        glFramebufferRenderbuffer(READ_FRAMEBUFFER, COLOR_ATTACHMENT0, RENDERBUFFER, 0);
        glBindRenderbuffer(RENDERBUFFER, 0);
        frame
    }

    /// 安全：没有线程正用着它；当前的上下文由来叫的放回去
    unsafe fn delete(mut self) {
        CGLSetCurrentContext(self.cgl as Cgl);
        self.frames.clear();
        glDeleteFramebuffers(1, &self.fbo);
        CGLSetCurrentContext(std::ptr::null_mut());
        CGLDestroyContext(self.cgl as Cgl);
    }
}

/// 等到没有人借着 `cgl`
fn state_without_borrower(cgl: usize) -> MutexGuard<'static, State> {
    let mut state = state();
    while state.used.get(&cgl) == Some(&Use::Borrowed) {
        state = RETURNED.wait(state).unwrap_or_else(PoisonError::into_inner);
    }
    state
}

/// 有窗口没了、又有给它建的帧缓冲时加一：在画的那条线程看见变了才去收，平常只多读一个数
static GONE: AtomicUsize = AtomicUsize::new(0);

/// 窗口没了（窗口表里拿掉以后叫）：记着的都去掉，同一个号再开出来的是新的窗口。帧缓冲只能在它的上下文当着当前的线程上删，先挪到一边
pub fn window_gone(hwnd: u32) {
    let gone = {
        let mut state = state();
        if state.formats.remove(&hwnd).is_none() {
            return;
        }
        state.intervals.remove(&hwnd);
        state.painted.remove(&hwnd);
        let keys: Vec<_> = state.drawables.keys().filter(|(window, _)| *window == hwnd).copied().collect();
        for key in &keys {
            let gone = state.drawables.remove(key);
            state.orphans.entry(key.1).or_default().extend(gone.map(|known| known.at));
        }
        if !keys.is_empty() {
            GONE.fetch_add(1, Ordering::Release);
        }
        (state.screens.remove(&hwnd), state.left.remove(&hwnd))
    };
    drop(gone);
}

/// 收掉窗口没了的那些帧缓冲。正当着画到哪、从哪读的留着：opengl32.so 手里还拿着指针，等换到别的窗口再收
///
/// 安全：`context` 是这条线程当前的
unsafe fn sweep(context: &Context) {
    let count = GONE.load(Ordering::Acquire);
    if SWEPT.get() == count {
        return;
    }
    let cgl = context.private as usize;
    let (kept, gone): (Vec<_>, Vec<_>) = {
        let mut state = state();
        let held = [context.draw as usize, context.read as usize];
        let (kept, gone) = state.orphans.remove(&cgl).unwrap_or_default().into_iter().partition(|at| held.contains(at));
        if !Vec::is_empty(&kept) {
            state.orphans.insert(cgl, Vec::clone(&kept));
        }
        (kept, gone)
    };
    if !gone.is_empty() {
        let _turn = Turn::take(cgl);
        for at in gone {
            Box::from_raw(at as *mut Drawable).delete();
        }
    }
    if kept.is_empty() {
        SWEPT.set(count);
    }
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner)
}

/// 窗口在 Mac 上的图层，没有就建。几个上下文画同一扇窗口时共用一份：各建各的会叠着，
/// 看得见的总是最后建的那一份（真 Windows 2025 是谁刚换上来就看见谁，wgl.c 的 two）
fn screen_of(hwnd: u32) -> Option<Arc<Mutex<Screen>>> {
    {
        let state = state();
        let found = state.screens.get(&hwnd).cloned();
        if found.is_some() || !state.formats.contains_key(&hwnd) {
            return found;
        }
    }
    // 建图层要 Mac 的主线程来做，不能拿着锁等它
    let Some(new) = Screen::new(hwnd) else {
        static TOLD: std::sync::Once = std::sync::Once::new();
        not_done(&TOLD, "画在子窗口、整个屏幕上（没有自己的 Mac 视图），画面看不见");
        return None;
    };
    let new = Arc::new(Mutex::new(new));
    let mut state = state();
    // 建的时候窗口没了
    if !state.formats.contains_key(&hwnd) {
        drop(state);
        return None;
    }
    // 别的线程抢先建好了就用它的
    let used = state.screens.entry(hwnd).or_insert_with(|| new.clone()).clone();
    drop(state);
    Some(used)
}

/// 图层要拆了，上面的那一张写进窗口自己的画面：删了上下文以后画面还在，GDI 也画得上去
/// （真 Windows 2025，wgl.c 的 deleted）。图层留着不拆的话，盖着 GDI 画的
fn keep(hwnd: u32, picture: &Surface) {
    if let Some(pixels) = picture.read() {
        ask(|w| w.keep_picture(hwnd, (picture.width, picture.height), &pixels));
    }
}

thread_local! {
    /// 这条线程当前的上下文
    static CURRENT: Cell<*mut Context> = const { Cell::new(std::ptr::null_mut()) };
    /// 这条线程当前的上下文收拾到 [`GONE`] 的哪个数了
    static SWEPT: Cell<usize> = const { Cell::new(usize::MAX) };
}

/// DC 的窗口和它的像素格式。内存 DC、不是 DC 的写好错误码答 None
fn target(hdc: u64) -> Option<(u32, i32)> {
    let Some(Some(hwnd)) = ask(|w| w.window_of(hdc)).flatten() else {
        fail(ERROR_INVALID_HANDLE);
        return None;
    };
    let number = state().formats.get(&hwnd).copied();
    if number.is_none() {
        fail(ERROR_INVALID_PIXEL_FORMAT);
    }
    Some((hwnd, number?))
}

/// 窗口在这个上下文里的默认帧缓冲，没有就建，大小跟上客户区
///
/// 安全：`cgl` 是当前的
unsafe fn drawable(hwnd: u32, number: i32, cgl: Cgl) -> Option<*mut Drawable> {
    let key = (hwnd, cgl as usize);
    let found = state().drawables.get(&key).copied();
    let at = match found {
        Some(known) => known.at as *mut Drawable,
        None => {
            let new = Drawable::new(hwnd, number, format(number)?);
            let color = new.own.buffers[usize::from(new.own.format.double)];
            let new = Box::into_raw(new);
            state().drawables.insert(key, Known { at: new as usize, color });
            new
        }
    };
    (*at).fit();
    Some(at)
}

// ---------------------------------------------------------------- 给 opengl32.so 的函数

/// 拆掉 CGL 上下文和它名下的帧缓冲，`context` 里不再有它。窗口还开着的，屏幕上的那一张和背面都留下来
///
/// 安全：没有别的线程正用着它
unsafe fn take_apart(context: &mut Context) {
    let cgl = std::mem::replace(&mut context.private, std::ptr::null_mut());
    (context.draw, context.read) = (std::ptr::null_mut(), std::ptr::null_mut());
    if cgl.is_null() {
        return;
    }
    let by = cgl as usize;
    // 拆完以前占着：别的线程这时来换画面的等着，等到的是留下的那一张
    let painted: Vec<(u32, usize)> = {
        let mut state = state_without_borrower(by);
        state.used.insert(by, Use::Borrowed);
        let mine = state.painted.iter().filter(|(_, last)| **last == by);
        mine.filter_map(|(hwnd, _)| Some((*hwnd, state.drawables.get(&(*hwnd, by))?.at))).collect()
    };
    let mut turn = Turn::take(by);
    let before = CGLGetCurrentContext();
    CGLSetCurrentContext(cgl);
    let backs: Vec<_> = painted
        .into_iter()
        .map(|(hwnd, at)| {
            let draw = &mut *(at as *mut Drawable);
            (hwnd, if draw.double != 0 { draw.copy(true) } else { None })
        })
        .collect();
    if !backs.is_empty() {
        // 下面要由处理器来读
        glFinish();
    }
    let (own, screens) = {
        let mut state = state();
        for (hwnd, back) in backs {
            // 这中间窗口没了、换别的上下文画了的不留
            if state.painted.get(&hwnd) == Some(&by) {
                state.painted.remove(&hwnd);
                state.left.insert(hwnd, back);
            }
        }
        let keys: Vec<_> = state.drawables.keys().filter(|(_, c)| *c == by).copied().collect();
        let mut own = state.orphans.remove(&by).unwrap_or_default();
        own.extend(keys.iter().filter_map(|key| state.drawables.remove(key)).map(|known| known.at));
        // 下一个 CGL 上下文可能正好在同一处
        state.used.remove(&by);
        let mut screens = Vec::new();
        for (hwnd, _) in keys {
            if !state.drawables.keys().any(|(window, _)| *window == hwnd) {
                screens.extend(state.screens.remove(&hwnd).map(|screen| (hwnd, screen)));
            }
        }
        (own, screens)
    };
    RETURNED.notify_all();
    for (hwnd, screen) in screens {
        let last = screen.lock().unwrap_or_else(PoisonError::into_inner).last();
        if let Some(last) = last {
            keep(hwnd, &last);
        }
    }
    for at in own {
        Box::from_raw(at as *mut Drawable).delete();
    }
    if let Some(side) = turn.side.take() {
        side.delete();
    }
    // 先放手再拆：拆了以后，下一个上下文可能正好在同一处
    drop(turn);
    CGLSetCurrentContext(if before == cgl { std::ptr::null_mut() } else { before });
    CGLDestroyContext(cgl);
}

/// 建（`hdc` 不是 0）、重建、拆（`hdc` 是 0）上下文。重建的先建好新的才拆旧的：wglShareLists 以后 opengl32.so 拿它把上下文
/// 换成共用的，共用不了时不看答案接着用，旧的得还在
unsafe extern "C" fn context_reset(
    context: *mut Context,
    hdc: u64,
    share: *mut Context,
    attributes: *const i32,
) -> i32 {
    let context = &mut *context;
    if hdc == 0 {
        take_apart(context);
        return 1;
    }
    let Some((_, number)) = target(hdc) else { return 0 };
    let mut length = 0;
    // 安全：以 0 结尾（WGL_ARB_create_context）；最多数 64 个，坏的不一直读下去
    while !attributes.is_null() && length < 64 && *attributes.add(length) != 0 {
        length += 2;
    }
    let attributes = if length == 0 { &[][..] } else { std::slice::from_raw_parts(attributes, length) };
    let profile = match profile(attributes) {
        Ok(profile) => profile,
        Err(code) => return fail(code),
    };
    // <OpenGL/CGLTypes.h>：kCGLPFAOpenGLProfile（99）、kCGLOGLPVersion_Legacy、kCGLOGLPVersion_GL4_Core、
    // kCGLPFAAccelerated（73）、kCGLPFANoRecovery（72）
    let version = if profile == Profile::Legacy { 0x1000 } else { 0x4100 };
    let (mut format, mut count, mut cgl) = (std::ptr::null_mut(), 0, std::ptr::null_mut());
    let mut status = CGLChoosePixelFormat([99, version, 73, 72, 0].as_ptr(), &mut format, &mut count);
    if status == 0 && !format.is_null() {
        let share = if share.is_null() { std::ptr::null_mut() } else { (*share).private };
        status = CGLCreateContext(format, share, &mut cgl);
        CGLDestroyPixelFormat(format);
    }
    if cgl.is_null() {
        // 共用不了的每回用到上下文都要再试一遍，只说一次
        static TOLD: std::sync::Once = std::sync::Once::new();
        TOLD.call_once(|| eprintln!("底座的 OpenGL：建不了 {profile:?} 的上下文：CGL 错误 {status}"));
        return fail(ERROR_INVALID_VERSION_ARB);
    }
    take_apart(context);
    context.private = cgl;
    context.format = number;
    1
}

/// 当前的上下文换走、放下、换一扇窗口画以前冲出去（文档「wglMakeCurrent」），画在屏幕上的到这里也该看得见了
///
/// 安全：`context` 是这条线程当前的
unsafe fn leave(context: *const Context) {
    let draw = (*context).draw;
    if !draw.is_null() && (*draw).on_screen() {
        (*draw).present(false, false);
    } else {
        glFlush();
    }
}

unsafe extern "C" fn make_context_current(draw: u64, read: u64, context: *mut Context) -> i32 {
    let before = CURRENT.get();
    if context.is_null() {
        if !before.is_null() {
            leave(before);
            CGLSetCurrentContext(std::ptr::null_mut());
            state().used.remove(&((*before).private as usize));
            ((*before).draw, (*before).read) = (std::ptr::null_mut(), std::ptr::null_mut());
            CURRENT.set(std::ptr::null_mut());
        }
        return 1;
    }
    if (*context).private.is_null() {
        return fail(ERROR_INVALID_HANDLE);
    }
    let Some((hwnd, number)) = target(draw) else { return 0 };
    if number != (*context).format {
        return fail(ERROR_INVALID_PIXEL_FORMAT);
    }
    let from = if read == draw { Some((hwnd, number)) } else { target(read) };
    let Some((from, from_number)) = from else { return 0 };
    let cgl = (*context).private;
    if before != context {
        if !before.is_null() {
            leave(before);
        }
        state_without_borrower(cgl as usize).used.insert(cgl as usize, Use::Current);
        if CGLSetCurrentContext(cgl) != 0 {
            state().used.remove(&(cgl as usize));
            return fail(ERROR_INVALID_HANDLE);
        }
        if !before.is_null() {
            ((*before).draw, (*before).read) = (std::ptr::null_mut(), std::ptr::null_mut());
            state().used.remove(&((*before).private as usize));
        }
        CURRENT.set(context);
        SWEPT.set(usize::MAX);
    } else if !(*context).draw.is_null() && (*(*context).draw).hwnd() != hwnd {
        leave(context);
    }
    let Some(draw) = drawable(hwnd, number, cgl) else { return fail(ERROR_INVALID_PIXEL_FORMAT) };
    let read = if from == hwnd { draw } else { drawable(from, from_number, cgl).unwrap_or(draw) };
    ((*context).draw, (*context).read) = (draw, read);
    let left = {
        let mut state = state();
        state.painted.insert(hwnd, cgl as usize);
        state.left.remove(&hwnd)
    };
    drop(left);
    sweep(&*context);
    1
}

unsafe extern "C" fn make_current(hdc: u64, context: *mut Context) -> i32 {
    make_context_current(hdc, hdc, context)
}

/// 程序调 glFlush、glFinish（`flush` 是它们）、glClear、glViewport（`flush` 是空的）时：大小跟上窗口；画在屏幕上看得见的那一张上的，
/// 冲的时候上屏。opengl32.so 的 PRESENT 只管自己叫过 glDrawBuffer(GL_FRONT) 的；没有背面的格式不用叫，画的就是正面
/// （真 Windows 2025，wgl.c 的 single）
unsafe extern "C" fn context_flush(context: *mut Context, flush: Option<unsafe extern "C" fn()>, flags: u32) -> i32 {
    const PRESENT: u32 = 8;
    let draw = (*context).draw;
    if draw.is_null() || CURRENT.get() != context {
        return 0;
    }
    sweep(&*context);
    (*draw).fit();
    if let Some(flush) = flush {
        flush();
    }
    if flags & PRESENT != 0 || (flush.is_some() && (*draw).on_screen()) {
        (*draw).present(false, false);
    }
    1
}

/// 内存 DC 答 1、什么也不做；不是 DC 的、窗口没了的、没设过像素格式的答 0、ERROR_INVALID_HANDLE（真 Windows 2025，wgl.c 的 nocontext）
unsafe extern "C" fn swap_buffers(hdc: u64) -> i32 {
    let hwnd = match ask(|w| w.window_of(hdc)).flatten() {
        Some(None) => return 1,
        Some(Some(hwnd)) if state().formats.contains_key(&hwnd) => hwnd,
        _ => return fail(ERROR_INVALID_HANDLE),
    };
    let context = CURRENT.get();
    let draw = if context.is_null() { std::ptr::null_mut() } else { (*context).draw };
    if draw.is_null() || (*draw).hwnd() != hwnd {
        return swap_elsewhere(hwnd);
    }
    (*draw).swap();
    sweep(&*context);
    1
}

/// 换一扇不是这条线程手里的上下文正在画的窗口：最后在上面画的那个上下文可能切去画别的窗口了、放下了，或者在别的线程手里
/// （真 Windows 2025 都换得上来，wgl.c 的 elsewhere、held）。帧缓冲对象不能跨上下文用，所以借那个上下文来换，换完放回去；
/// 在别的线程手里的借不来，从旁边拷（[`swap_aside`]）。已经删了的换留下的背面，从来没画过的答 0
unsafe fn swap_elsewhere(hwnd: u32) -> i32 {
    let mine = CGLGetCurrentContext();
    let (cgl, draw) = {
        let mut state = state();
        loop {
            let Some(&cgl) = state.painted.get(&hwnd) else {
                drop(state);
                return swap_left(hwnd);
            };
            let Some(&Known { at, color }) = state.drawables.get(&(hwnd, cgl)) else { return 0 };
            if cgl == mine as usize {
                break (cgl, at as *mut Drawable);
            }
            match state.used.get(&cgl) {
                Some(Use::Borrowed) => {}
                Some(Use::Current) => {
                    if let Some(turn) = Turn::try_take(&mut state, cgl) {
                        drop(state);
                        return swap_aside(turn, hwnd, color);
                    }
                }
                None => {
                    state.used.insert(cgl, Use::Borrowed);
                    break (cgl, at as *mut Drawable);
                }
            }
            // 醒来重新看：可能正在拆
            state = RETURNED.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    };
    if cgl == mine as usize {
        (*draw).swap();
        return 1;
    }
    let done = CGLSetCurrentContext(cgl as Cgl) == 0;
    if done {
        (*draw).swap();
        CGLSetCurrentContext(mine);
    }
    state().used.remove(&cgl);
    RETURNED.notify_all();
    if done {
        1
    } else {
        fail(ERROR_INVALID_HANDLE)
    }
}

/// 画它的上下文正在别的线程手里：不碰那个上下文，在另一个共用对象的上下文里把 `color` 拷出来上屏。那条线程画的要自己冲过
/// （glFlush、glFinish）才看得见，和别的共用对象一样
///
/// 安全：`turn` 占着的上下文还在
unsafe fn swap_aside(mut turn: Turn, hwnd: u32, color: u32) -> i32 {
    let mine = CGLGetCurrentContext();
    if turn.side.is_none() {
        turn.side = Side::new(turn.by as Cgl);
    }
    let mut frame = None;
    if let Some(side) = &mut turn.side {
        if CGLSetCurrentContext(side.cgl as Cgl) == 0 {
            frame = side.copy(color);
            glFlush();
        }
        CGLSetCurrentContext(mine);
    }
    // 占着直到上了屏：中间让那条线程把上下文删了，图层刚拆又会建一个，盖着窗口自己的画面
    match (frame, screen_of(hwnd)) {
        (Some(frame), Some(screen)) => {
            let interval = state().intervals.get(&hwnd).copied().unwrap_or(1);
            screen.lock().unwrap_or_else(PoisonError::into_inner).present(&frame, interval != 0);
        }
        (None, _) => {
            // 真 Windows 答成功；答失败的话，拿返回值当「窗口没了」的程序会停下来
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| eprintln!("底座的 OpenGL：替别的线程换画面时拷不出来，这一帧没上屏"));
        }
        (_, None) => {}
    }
    drop(turn);
    1
}

/// 画它的上下文已经删了的窗口：留下的背面放上去，没有背面的已经在屏幕上了。没画过的答 0
fn swap_left(hwnd: u32) -> i32 {
    let (left, screen) = {
        let state = state();
        (state.left.get(&hwnd).cloned(), state.screens.get(&hwnd).cloned())
    };
    match (left, screen) {
        (None, _) => return 0,
        (Some(None), _) => {}
        // 还有别的上下文画过它，图层在
        (Some(Some(back)), Some(screen)) => {
            screen.lock().unwrap_or_else(PoisonError::into_inner).present(&back, false);
        }
        (Some(Some(back)), None) => keep(hwnd, &back),
    }
    1
}

/// 没设过、窗口没了的答 0、ERROR_INVALID_PIXEL_FORMAT（真 Windows 2025，wgl.c 的 gone）
extern "C" fn get_pixel_format(hdc: u64) -> i32 {
    let hwnd = ask(|w| w.window_of(hdc)).flatten().flatten();
    let number = hwnd.and_then(|hwnd| state().formats.get(&hwnd).copied());
    number.unwrap_or_else(|| fail(ERROR_INVALID_PIXEL_FORMAT))
}

/// 文档「SetPixelFormat」：设过的窗口再设一样的答成功，换一种失败。`again`：wined3d 自己用的那个，准换
fn set(hdc: u64, number: i32, again: bool) -> i32 {
    if format(number).is_none() {
        return fail(ERROR_INVALID_PIXEL_FORMAT);
    }
    let hwnd = match ask(|w| w.window_of(hdc)).flatten() {
        Some(Some(hwnd)) => hwnd,
        Some(None) => {
            static TOLD: std::sync::Once = std::sync::Once::new();
            not_done(&TOLD, "往位图上画（内存 DC 的 SetPixelFormat）");
            return fail(ERROR_INVALID_PIXEL_FORMAT);
        }
        None => return fail(ERROR_INVALID_HANDLE),
    };
    let mut state = state();
    match state.formats.get(&hwnd) {
        Some(old) if *old != number && !again => {
            drop(state);
            fail(ERROR_INVALID_PIXEL_FORMAT)
        }
        _ => {
            state.formats.insert(hwnd, number);
            1
        }
    }
}

extern "C" fn set_pixel_format(hdc: u64, number: i32, _: *const c_void) -> i32 {
    set(hdc, number, false)
}

extern "C" fn set_pixel_format_again(hdc: u64, number: i32) -> i32 {
    set(hdc, number, true)
}

unsafe extern "C" fn get_pixel_formats(to: *mut [u8; DESCRIPTION], room: u32, count: *mut u32, onscreen: *mut u32) {
    if !to.is_null() {
        for (i, f) in FORMATS.iter().enumerate().take(room as usize) {
            to.add(i).write(describe(*f));
        }
    }
    count.write(FORMATS.len() as u32);
    onscreen.write(FORMATS.len() as u32);
}

/// 当前上下文画的那扇窗口的交换间隔
fn current_window() -> Option<u32> {
    let context = CURRENT.get();
    // 安全：当前的上下文、它的帧缓冲都还在
    unsafe { (!context.is_null() && !(*context).draw.is_null()).then(|| (*(*context).draw).hwnd()) }
}

extern "C" fn swap_interval(interval: i32) -> i32 {
    // WGL_EXT_swap_control：没有当前的上下文答失败，负数是 ERROR_INVALID_DATA（13）
    let Some(hwnd) = current_window() else { return fail(ERROR_INVALID_HANDLE) };
    if interval < 0 {
        return fail(13);
    }
    state().intervals.insert(hwnd, interval);
    1
}

extern "C" fn get_swap_interval() -> i32 {
    current_window().map_or(0, |hwnd| state().intervals.get(&hwnd).copied().unwrap_or(1))
}

/// `wglQueryCurrentRendererIntegerWINE`（照公开的 GLX_MESA_query_renderer，名字换成 wgl 的）：wined3d 拿它认显卡、问显存，
/// 名字它自己从 GL_RENDERER 拿（补丁 0022）。没做的几样答 0，照规格就是「问不到」
extern "C" fn query_renderer(attribute: u32, value: *mut u32) -> i32 {
    let answer = match attribute {
        0x8183 => crate::gpu::VENDOR,
        // 设备号：Mac 的显卡没有
        0x8184 => 0,
        // 有没有加速
        0x8186 => 1,
        // 显存，多少 MB
        0x8187 => u32::try_from(crate::gpu::gpu().memory >> 20).unwrap_or(u32::MAX),
        _ => return 0,
    };
    if value.is_null() || CURRENT.get().is_null() {
        return 0;
    }
    // 安全：opengl32.so 给的，放得下一个数
    unsafe { value.write(answer) };
    1
}

const EXTENSIONS: &CStr = c"WGL_ARB_create_context WGL_ARB_create_context_profile WGL_ARB_extensions_string \
WGL_ARB_make_current_read WGL_ARB_pixel_format WGL_EXT_extensions_string WGL_EXT_swap_control \
WGL_WINE_pixel_format_passthrough WGL_WINE_query_renderer";

extern "C" fn extensions(_: u64) -> *const c_char {
    EXTENSIONS.as_ptr()
}

extern "C" fn extensions_ext() -> *const c_char {
    EXTENSIONS.as_ptr()
}

/// OpenGL.framework 里有的。opengl32.so 自己先看上下文报没报这个扩展
unsafe extern "C" fn get_proc_address(name: *const c_char) -> *mut c_void {
    libc::dlsym(framework(), name)
}

/// 表里的 glFlush、glFinish：没有当前的上下文就什么也不做（真 Windows 2025，wgl.c 的 nocontext：答 0，程序好好的）
unsafe extern "C" fn flush() {
    if !CGLGetCurrentContext().is_null() {
        glFlush();
    }
}

unsafe extern "C" fn finish() {
    if !CGLGetCurrentContext().is_null() {
        glFinish();
    }
}

fn framework() -> *mut c_void {
    static OPENED: OnceLock<usize> = OnceLock::new();
    // 安全：路径以 0 结尾；装进来的一直不关
    *OPENED.get_or_init(|| unsafe { libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY | libc::RTLD_GLOBAL) } as usize)
        as *mut c_void
}

// ---------------------------------------------------------------- 那张表

/// wgl 的 37 项、EGL 的 44 + 99 项（Mac 上没有，空着）、OpenGL 1.1 的 336 项、扩展的 2729 项、EGL 的库句柄
const FIRST_CORE: usize = 37 + 44 + 99;
const FIRST_EXTENSION: usize = FIRST_CORE + CORE.len();
const ENTRIES: usize = FIRST_EXTENSION + 2729 + 1;

/// 扩展函数 opengl32.so 头一回用时自己问 [`get_proc_address`]、填进表里；它不问就用的这几个先填上
const EXPECTED: [(usize, &CStr); 14] = [
    (42, c"glBindBuffer"),
    (58, c"glBindFramebuffer"),
    (126, c"glBlitFramebuffer"),
    (133, c"glBufferData"),
    (182, c"glClientWaitSync"),
    (359, c"glDeleteBuffers"),
    (389, c"glDeleteSync"),
    (431, c"glDrawBuffers"),
    (507, c"glFenceSync"),
    (514, c"glFlushMappedBufferRange"),
    (645, c"glGetBufferParameteriv"),
    (909, c"glGetStringi"),
    (1191, c"glMapBuffer"),
    (2290, c"glUnmapBuffer"),
];

/// `struct opengl_funcs`。opengl32.so 会往里填，所以是能写的
static TABLE: [AtomicUsize; ENTRIES] = [const { AtomicUsize::new(0) }; ENTRIES];

/// `__wine_get_opengl_driver(版本)`
pub fn driver(version: u32) -> *const c_void {
    if version != VERSION {
        eprintln!("底座的 OpenGL：opengl32.so 要第 {version} 版的表，底座照第 {VERSION} 版做的，不给");
        return std::ptr::null();
    }
    static FILLED: std::sync::Once = std::sync::Once::new();
    FILLED.call_once(|| {
        let put = |at: usize, function: usize| TABLE[at].store(function, Ordering::Release);
        put(0, context_reset as *const () as usize);
        put(1, context_flush as *const () as usize);
        put(5, get_pixel_format as *const () as usize);
        put(6, get_proc_address as *const () as usize);
        put(7, make_current as *const () as usize);
        put(8, set_pixel_format as *const () as usize);
        put(10, swap_buffers as *const () as usize);
        put(11, get_pixel_formats as *const () as usize);
        put(20, extensions as *const () as usize);
        put(21, extensions_ext as *const () as usize);
        put(25, get_swap_interval as *const () as usize);
        put(26, make_context_current as *const () as usize);
        put(27, query_renderer as *const () as usize);
        put(35, set_pixel_format_again as *const () as usize);
        put(36, swap_interval as *const () as usize);
        // opengl32.so 自己做的，不调过来，只看有没有：CopyContext、CreateContext、DeleteContext、ShareLists、ChoosePixelFormatARB、
        // CreateContextAttribsARB、GetCurrentReadDCARB、GetPixelFormatAttribfvARB、GetPixelFormatAttribivARB
        for at in [2, 3, 4, 9, 14, 15, 19, 23, 24] {
            put(at, 1);
        }
        for (i, name) in CORE.iter().enumerate() {
            let name = std::ffi::CString::new(*name).unwrap_or_default();
            // 安全：名字以 0 结尾
            put(FIRST_CORE + i, unsafe { get_proc_address(name.as_ptr()) } as usize);
        }
        // 从没有过上下文的线程叫 SwapBuffers、这边又答 0 时，opengl32.so 不看有没有上下文就调这张表里的 glFlush，
        // 而 OpenGL.framework 的没有当前上下文时跳到 0 去，整个进程就没了
        for (name, ours) in [("glFlush", flush as *const () as usize), ("glFinish", finish as *const () as usize)] {
            if let Ok(i) = CORE.binary_search(&name) {
                put(FIRST_CORE + i, ours);
            }
        }
        for (i, name) in EXPECTED {
            // 安全：同上
            put(FIRST_EXTENSION + i, unsafe { get_proc_address(name.as_ptr()) } as usize);
        }
    });
    TABLE.as_ptr().cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_macos_has_not_are_refused_with_the_codes_of_the_extension() {
        assert_eq!(profile(&[]), Ok(Profile::Legacy));
        assert_eq!(profile(&[0x2091, 2, 0x2092, 1]), Ok(Profile::Legacy));
        assert_eq!(profile(&[0x2091, 4, 0x2092, 4]), Err(ERROR_INVALID_VERSION_ARB));
        assert_eq!(profile(&[0x2091, 3, 0x2092, 0]), Err(ERROR_INVALID_VERSION_ARB));
        assert_eq!(profile(&[0x2091, 3, 0x2092, 0, 0x2094, 2]), Ok(Profile::Core));
        assert_eq!(profile(&[0x2091, 4, 0x2092, 1]), Ok(Profile::Core));
        assert_eq!(profile(&[0x2091, 3, 0x2092, 2, 0x9126, 2]), Err(ERROR_INVALID_PROFILE_ARB));
        assert_eq!(profile(&[0x2091, 9, 0x2092, 9]), Err(ERROR_INVALID_VERSION_ARB));
    }

    #[test]
    fn pixel_formats_describe_themselves_the_way_windows_lays_them_out() {
        assert_eq!(FORMATS[0], Format { alpha: 8, depth: 24, stencil: 8, double: true });
        assert_eq!(FORMATS[15], Format { alpha: 0, depth: 0, stencil: 0, double: false });
        assert!((1..FORMATS.len()).all(|i| !FORMATS[..i].contains(&FORMATS[i])));
        let d = describe(FORMATS[0]);
        assert_eq!((d[0], d[2], d[8], d[9], d[16], d[17], d[23], d[24]), (40, 1, 0, 32, 8, 24, 24, 8));
        assert_eq!(u32::from_le_bytes([d[4], d[5], d[6], d[7]]) & 0x25, 0x25);
        assert_eq!((format(0), format(17), format(-1)), (None, None, None));
    }

    /// 一个上下文名下的画面同一时间只有一个人占着，放手了等着的才轮到；别的上下文的不用等
    #[test]
    fn frames_of_a_context_are_taken_by_one_at_a_time() {
        // 不会是哪个 CGL 上下文的地址
        let first = Turn::take(1);
        let second = Turn::try_take(&mut state(), 1);
        assert!(second.is_none());
        drop(Turn::take(2));
        let (told, after) = std::sync::mpsc::channel();
        let waiting = std::thread::spawn(move || {
            let _turn = Turn::take(1);
            told.send(()).unwrap();
        });
        assert!(after.recv_timeout(std::time::Duration::from_millis(50)).is_err(), "还占着就轮到了");
        drop(first);
        after.recv_timeout(std::time::Duration::from_secs(10)).expect("放手了没叫醒");
        waiting.join().unwrap();
        assert!(!state().taken.contains(&1));
    }

    #[test]
    fn structures_are_laid_out_as_opengl32_reads_them() {
        use std::mem::offset_of;
        assert_eq!((offset_of!(Context, format), offset_of!(Context, draw), offset_of!(Context, error)), (16, 24, 40));
        assert_eq!(offset_of!(Client, hwnd), 32);
        assert_eq!((offset_of!(Drawable, client), offset_of!(Drawable, format)), (32, 40));
        assert_eq!((offset_of!(Drawable, read_fbo), offset_of!(Drawable, buffer_map)), (64, 72));
        assert_eq!((FIRST_CORE, FIRST_EXTENSION, ENTRIES), (180, 516, 3246));
        assert!(CORE.is_sorted());
    }
}
