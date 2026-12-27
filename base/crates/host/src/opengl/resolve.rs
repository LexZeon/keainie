// SPDX-License-Identifier: LGPL-2.1-or-later
//! GL_ARB_framebuffer_object 的 ReadPixels、BlitFramebuffer：非零多样本 FBO 不能直接读像素，
//! 解析要同尺寸。先解析到同格式单样本附件，再按调用者的裁剪、缩放和颜色转换来读。
use super::*;

#[derive(Default)]
pub(super) struct Single {
    fbo: u32,
    names: [u32; 2],
}

impl Single {
    /// 安全：拥有这些名字的上下文是当前的。由窗口改大小、拆掉或旁路换图时调用。
    pub(super) unsafe fn clear(&mut self) {
        if self.fbo != 0 {
            glDeleteFramebuffers(1, &self.fbo);
            glDeleteRenderbuffers(2, self.names.as_ptr());
            *self = Self::default();
        }
    }

    /// 安全：同上。from 的读缓冲就是要读的那一面。不改它的读选择，也不动程序的绘制列表。
    pub(super) unsafe fn copy(
        &mut self,
        from: u32,
        size: (u32, u32),
        color: u32,
        depth: bool,
        mask: u32,
    ) -> Option<u32> {
        let kept = Kept::now();
        if self.fbo == 0 {
            glGenFramebuffers(1, &mut self.fbo);
            glBindFramebuffer(DRAW_FRAMEBUFFER, self.fbo);
            glGenRenderbuffers(if depth { 2 } else { 1 }, self.names.as_mut_ptr());
            for (name, place, inside) in
                [(self.names[0], COLOR_ATTACHMENT0, color), (self.names[1], DEPTH_STENCIL_ATTACHMENT, DEPTH24_STENCIL8)]
            {
                if name == 0 {
                    continue;
                }
                glBindRenderbuffer(RENDERBUFFER, name);
                formats::storage(inside, 0, size);
                glFramebufferRenderbuffer(DRAW_FRAMEBUFFER, place, RENDERBUFFER, name);
            }
            if self.fbo == 0 || glCheckFramebufferStatus(DRAW_FRAMEBUFFER) != FRAMEBUFFER_COMPLETE {
                kept.back();
                self.clear();
                return None;
            }
        }
        glBindFramebuffer(READ_FRAMEBUFFER, from);
        glBindFramebuffer(DRAW_FRAMEBUFFER, self.fbo);
        // ARB_framebuffer_sRGB：这一步搬存储值。上屏也关转换，避免把已编码的灰再编码一次。
        let on = [SCISSOR_TEST, FRAMEBUFFER_SRGB].map(|what| (what, glIsEnabled(what) != 0));
        for (what, enabled) in on {
            if enabled {
                glDisable(what);
            }
        }
        let (w, h) = (size.0 as i32, size.1 as i32);
        glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, mask, NEAREST);
        for (what, enabled) in on {
            if enabled {
                glEnable(what);
            }
        }
        kept.back();
        Some(self.fbo)
    }
}

const DEPTH_BIT: u32 = 0x100;
const STENCIL_BIT: u32 = 0x400;

unsafe fn default(target: u32) -> Option<*mut Drawable> {
    let ctx = CURRENT.get().as_ref()?;
    let (ptr, binding) = match target {
        READ_FRAMEBUFFER => (ctx.read, READ_FRAMEBUFFER_BINDING),
        DRAW_FRAMEBUFFER | 0x8d40 => (ctx.draw, DRAW_FRAMEBUFFER_BINDING),
        _ => return None,
    };
    if ptr.is_null() {
        return None;
    }
    let mut bound = 0;
    glGetIntegerv(binding, &mut bound);
    (bound as u32 == (*ptr).draw_fbo).then_some(ptr)
}

/// 只在多样本表上。用户自己的 FBO 照原样交给驱动，包括它的错误检查。
unsafe fn read(mask: u32, call: impl FnOnce()) {
    let Some(ptr) = default(READ_FRAMEBUFFER) else { return call() };
    let from = (*ptr).read_fbo;
    let own = &mut (*ptr).own;
    let f = own.format;
    if f.samples == 0 {
        return call();
    }
    let mut mask = mask & (COLOR_BUFFER_BIT | DEPTH_BIT | STENCIL_BIT);
    if f.depth == 0 {
        mask &= COLOR_BUFFER_BIT;
    }
    if mask & COLOR_BUFFER_BIT != 0 {
        let mut which = 0;
        glGetIntegerv(0x0c02, &mut which);
        if which == 0 {
            return call();
        }
    }
    if mask == 0 {
        return call();
    }
    let Some(single) = own.single.copy(from, own.size, f.color(), f.depth != 0, mask) else { return call() };
    glBindFramebuffer(READ_FRAMEBUFFER, single);
    call();
    glBindFramebuffer(READ_FRAMEBUFFER, from);
}

pub(super) unsafe extern "C" fn pixels(x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, ptr: *mut c_void) {
    let mask = match format {
        0x1901 => STENCIL_BIT,
        0x1902 => DEPTH_BIT,
        0x84f9 => DEPTH_BIT | STENCIL_BIT,
        _ => COLOR_BUFFER_BIT,
    };
    read(mask, || glReadPixels(x, y, w, h, format, kind, ptr));
}

unsafe extern "C" fn blit(x: i32, y: i32, r: i32, t: i32, a: i32, b: i32, c: i32, d: i32, mask: u32, filter: u32) {
    read(mask, || glBlitFramebuffer(x, y, r, t, a, b, c, d, mask, filter));
}

/// GL 4.1 §6.1「Framebuffer Object Queries」：默认附件用 FRONT_LEFT、DEPTH 这些名字，不能原样交给对象帧缓冲。
/// opengl32 问之前把默认的那张换成 0（push_default_fbo），所以看见 0 也是它；问完绑回原来的。
unsafe extern "C" fn attachment(target: u32, place: u32, pname: u32, out: *mut i32) {
    let plain = || glGetFramebufferAttachmentParameteriv(target, place, pname, out);
    let Some(ctx) = CURRENT.get().as_ref() else { return plain() };
    let (drawable, binding) = match target {
        READ_FRAMEBUFFER => (ctx.read, READ_FRAMEBUFFER_BINDING),
        DRAW_FRAMEBUFFER | 0x8d40 => (ctx.draw, DRAW_FRAMEBUFFER_BINDING),
        _ => return plain(),
    };
    let Some(own) = drawable.as_ref() else { return plain() };
    let mut bound = 0;
    glGetIntegerv(binding, &mut bound);
    if bound != 0 && bound as u32 != own.draw_fbo {
        return plain();
    }
    let mapped = match place {
        0x400..=0x408 => own.buffer_map[(place - 0x400) as usize],
        0x1801 => 0x8d00,
        0x1802 => 0x8d20,
        _ => 0,
    };
    if mapped == 0 {
        return plain();
    }
    let which = if target == READ_FRAMEBUFFER { target } else { DRAW_FRAMEBUFFER };
    glBindFramebuffer(which, own.draw_fbo);
    glGetFramebufferAttachmentParameteriv(which, mapped, pname, out);
    glBindFramebuffer(which, bound as u32);
    // OBJECT_TYPE：有这一面就是 GL_FRAMEBUFFER_DEFAULT
    if pname == 0x8cd0 && !out.is_null() && *out != 0 {
        *out = 0x8218;
    }
}

// 0071、0140：查地址和补齐别的表时用同一条路，不让宿主地址覆盖解析入口。
pub(super) unsafe extern "C" fn lookup<const APPLE: bool, const MS: bool>(name: *const c_char) -> Cgl {
    let raw = if APPLE { get_proc_address(name) } else { mesa::lookup(name) };
    if raw.is_null() {
        return raw;
    }
    match CStr::from_ptr(name).to_bytes() {
        b"glBlitFramebuffer" | b"glBlitFramebufferEXT" if MS => blit as *mut c_void,
        b"glGetFramebufferAttachmentParameteriv" | b"glGetFramebufferAttachmentParameterivEXT" => {
            attachment as *mut c_void
        }
        _ => raw,
    }
}

pub(super) fn table(apple: bool) -> *const c_void {
    static APPLE: Table = [const { AtomicUsize::new(0) }; ENTRIES];
    static MESA_MS: Table = [const { AtomicUsize::new(0) }; ENTRIES];
    static A: std::sync::Once = std::sync::Once::new();
    static M: std::sync::Once = std::sync::Once::new();
    let (table, once) = if apple { (&APPLE, &A) } else { (&MESA_MS, &M) };
    once.call_once(|| fill(table, apple, true));
    table.as_ptr().cast()
}
