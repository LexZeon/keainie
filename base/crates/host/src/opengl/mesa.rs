// SPDX-License-Identifier: LGPL-2.1-or-later
//! EGL 1.5、EGL_MESA_platform_surfaceless、EGL_KHR_no_config_context。
//! 只在第一次选中这条路时打开运行时里的库，整个进程共用 display，每条线程自己绑 API。
use super::*;
use std::mem::transmute;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
static EGL: OnceLock<Option<Egl>> = OnceLock::new();

#[cfg(target_arch = "x86_64")]
pub(crate) fn prepare(system: &Path) {
    if let Some(lib) = system.parent().and_then(Path::parent) {
        let _ = LIBRARY.set(lib.join("keainie/mesa/libEGL.1.dylib"));
    }
}

// ADR 0329：没带这两个库时连探测也走原路。已经试过 EGL 则无须再等。
pub(super) fn cold() -> bool {
    EGL.get().is_none()
        && LIBRARY.get().is_some_and(|path| {
            path.is_file()
                && path
                    .parent()
                    .and_then(Path::parent)
                    .is_some_and(|dir| dir.join("libvulkan_kosmickrisp.dylib").is_file())
        })
}

pub(super) type Lookup = unsafe extern "C" fn(*const c_char) -> Cgl;
type Bind = unsafe extern "C" fn(u32) -> u32;
type Create = unsafe extern "C" fn(usize, usize, Cgl, *const i32) -> Cgl;
type Set = unsafe extern "C" fn(usize, usize, usize, Cgl) -> u32;
type Destroy = unsafe extern "C" fn(usize, Cgl) -> u32;

pub(super) struct Egl {
    display: usize,
    api: Bind,
    create: Create,
    set: Set,
    destroy: Destroy,
    get: Lookup,
    pub(super) gl: InternalGl,
}

pub(super) unsafe extern "C" fn lookup(name: *const c_char) -> Cgl {
    EGL.get().and_then(Option::as_ref).map_or(null_mut(), |e| (e.get)(name))
}

// 只在显式计时的冷启动和创建路径上读钟，不在每笔绘图里计时。
struct Clock(Option<std::time::Instant>);
impl Clock {
    fn start() -> Self {
        Self(std::env::var_os("KEAINIE_BASE_GL_TIME").map(|_| std::time::Instant::now()))
    }
    fn mark(&self, step: &str) {
        if let Some(start) = self.0 {
            diagnostic!("底座的 OpenGL：{step} 累计 {:.3} 毫秒", start.elapsed().as_secs_f64() * 1000.);
        }
    }
}

impl Egl {
    unsafe fn open(path: &Path) -> Option<Self> {
        let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        let clock = Clock::start();
        let lib = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_FIRST);
        clock.mark("载库");
        if lib.is_null() {
            return None;
        }
        macro_rules! load {
            ($name:expr,$ty:ty) => {{
                let at = libc::dlsym(lib, $name.as_ptr());
                if at.is_null() {
                    return None;
                }
                transmute::<Cgl, $ty>(at)
            }};
        }
        let platform = load!(c"eglGetPlatformDisplay", unsafe extern "C" fn(u32, usize, usize) -> usize);
        let init = load!(c"eglInitialize", unsafe extern "C" fn(usize, usize, usize) -> u32);
        let get = load!(c"eglGetProcAddress", Lookup);
        let display = platform(0x31dd, 0, 0);
        clock.mark("取 display");
        let ready = display != 0 && init(display, 0, 0) != 0;
        clock.mark("eglInitialize");
        if !ready {
            return None;
        }
        Some(Self {
            display,
            api: load!(c"eglBindAPI", Bind),
            create: load!(c"eglCreateContext", Create),
            set: load!(c"eglMakeCurrent", Set),
            destroy: load!(c"eglDestroyContext", Destroy),
            get,
            gl: InternalGl::load(get)?,
        })
    }

    unsafe fn make(&self, at: Cgl) -> bool {
        (self.api)(0x30a2) != 0 && (self.set)(self.display, 0, 0, at) != 0
    }
}

pub(super) unsafe fn create(core: bool, with: Cgl) -> Option<*mut Native> {
    let egl = EGL.get_or_init(|| Egl::open(LIBRARY.get()?)).as_ref()?;
    if (egl.api)(0x30a2) == 0 {
        return None;
    }
    // EGL_CONTEXT_MAJOR_VERSION、MINOR_VERSION、OPENGL_PROFILE_MASK。补丁上限 4.5。
    let want = [0x3098, 4, 0x30fb, 5, 0x30fd, if core { 1 } else { 2 }, 0x3038];
    let clock = Clock::start();
    let raw = (egl.create)(egl.display, 0, with, want.as_ptr());
    clock.mark("eglCreateContext");
    if raw.is_null() {
        return None;
    }
    static READY: std::sync::Once = std::sync::Once::new();
    READY.call_once(|| fill(&MESA, false, false));
    clock.mark("建表");
    let profile = if core { Profile::Core } else { Profile::Legacy };
    Some(Box::into_raw(Box::new(Native { raw, egl: Some(egl), profile })))
}

pub(super) struct Native {
    pub(super) raw: Cgl,
    pub(super) egl: Option<&'static Egl>,
    pub(super) profile: Profile,
}

fn table(mesa: bool) -> *const c_void {
    if mesa {
        MESA.as_ptr().cast()
    } else {
        TABLE.as_ptr().cast()
    }
}

impl Native {
    pub(super) fn table(&self) -> *const c_void {
        table(self.egl.is_some())
    }

    pub(super) unsafe fn apple(profile: Profile, with: Cgl) -> Option<*mut Self> {
        // CGLTypes.h：OpenGLProfile、Accelerated、NoRecovery。
        let version = if profile == Profile::Legacy { 0x1000 } else { 0x4100 };
        let (mut format, mut count, mut raw) = (null_mut(), 0, null_mut());
        let mut status = CGLChoosePixelFormat([99, version, 73, 72, 0].as_ptr(), &mut format, &mut count);
        if status == 0 && !format.is_null() {
            status = CGLCreateContext(format, with, &mut raw);
            CGLDestroyPixelFormat(format);
        }
        if raw.is_null() {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| diagnostic!("底座的 OpenGL：建不了 {profile:?} 的上下文：CGL 错误 {status}"));
            return None;
        }
        Some(Box::into_raw(Box::new(Self { raw, egl: None, profile })))
    }
    pub(super) unsafe fn shared(&self) -> Option<*mut Self> {
        if self.egl.is_some() {
            create(self.profile == Profile::Core, self.raw)
        } else {
            Self::apple(self.profile, self.raw)
        }
    }
    pub(super) unsafe fn destroy(ptr: *mut Self) {
        // 恢复原上下文失败时，不让线程留下指向已释放盒子的指针。
        if active() == ptr {
            ACTIVE.set(null_mut());
        }
        let native = Box::from_raw(ptr);
        if let Some(e) = native.egl {
            (e.destroy)(e.display, native.raw);
        } else {
            CGLDestroyContext(native.raw);
        }
    }
    unsafe fn make(&self, raw: Cgl) -> bool {
        match self.egl {
            None => CGLSetCurrentContext(raw) == 0,
            Some(e) => e.make(raw),
        }
    }
}

thread_local! {
    // 和 CURRENT 分开：替别的线程换画面、销毁时会临时换宿主上下文。
    static ACTIVE: Cell<*mut Native> = const { Cell::new(null_mut()) };
}
pub(super) fn active() -> *mut Native {
    ACTIVE.get()
}

pub(super) unsafe fn current() -> Option<&'static Egl> {
    active().as_ref()?.egl
}

/// CGLSetCurrentContext 和 eglMakeCurrent 各管各的。跨驱动先绑新，再放旧；失败不丢旧的。
pub(super) unsafe fn bind(next: *mut Native) -> bool {
    let prev = active();
    if prev == next {
        return true;
    }
    if let Some(new) = next.as_ref() {
        if !new.make(new.raw) {
            return false;
        }
    }
    if let Some(old) = prev.as_ref() {
        if next.as_ref().is_none_or(|new| new.table() != old.table()) && !old.make(null_mut()) {
            if let Some(new) = next.as_ref() {
                new.make(null_mut());
            }
            return false;
        }
    }
    ACTIVE.set(next);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_tables() {
        assert_ne!(table(false), table(true));
        assert_eq!(table(false), TABLE.as_ptr().cast());
        assert_eq!(table(true), MESA.as_ptr().cast());
    }
    #[test]
    fn missing_egl() {
        assert!(unsafe { Egl::open(Path::new("absent-b149/egl")) }.is_none());
    }
}
