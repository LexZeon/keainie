// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0351。和 late! 一样按需装；独立的库可以用公开的 WebKit 委托和 block。
//! 装不上时让创建环境报告缺运行时。主线程上只收发副本，不进 Windows 代码。
use super::{on_main, Id};
use crate::macdrv::Half;
use std::ffi::CString;
use std::sync::OnceLock;

type Call = unsafe extern "C" fn(*const u8, usize, *mut u8, usize, Id, i32, u64) -> u32;
type Key = unsafe extern "C" fn(Id) -> i32;
type Scale = unsafe extern "C" fn(Id, i32);
type Reply = unsafe extern "C" fn(Id, *const u32, usize);
type Shot = unsafe extern "C" fn(u32, u32, u32, Id, Reply) -> i32;
type Said = unsafe extern "C" fn(Id, *const libc::c_char);
type Script = unsafe extern "C" fn(u32, *const libc::c_char, Id, Said) -> i32;
type Mouse = unsafe extern "C" fn(u32, i32, i32, i32, i32) -> i32;
struct Api {
    call: Call,
    key: Key,
    scale: Scale,
    shot: Shot,
    script: Option<Script>,
    mouse: Option<Mouse>,
}
static API: OnceLock<Option<Api>> = OnceLock::new();

type Wake = Box<dyn Fn(u32) + Send + Sync>;
static WAKE: OnceLock<Wake> = OnceLock::new();
/// ADR 0403：网页有了新事件，往那扇消息窗口投一条，不用等它下一次定时来问。
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_wake(call: Wake) {
    let _ = WAKE.set(call);
}
extern "C" fn wake(hwnd: u32) {
    if let Some(call) = WAKE.get() {
        call(hwnd);
    }
}

type Folder = Box<dyn Fn(u8) -> Option<std::path::PathBuf> + Send + Sync>;
static FOLDER: OnceLock<Folder> = OnceLock::new();
/// 网页的本地文件从哪个 Mac 文件夹找起：问盘符表（ADR 0157）
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_drives(call: Folder) {
    let _ = FOLDER.set(call);
}
static PROGRAM: OnceLock<CString> = OnceLock::new();
/// 程序自己的 exe 在哪（`C:\…`）：它自己那套东西，它开的本地页也能用
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_program(path: &str) {
    if let Ok(path) = CString::new(path.trim_start_matches(r"\??\")) {
        let _ = PROGRAM.set(path);
    }
}
extern "C" fn drive(letter: u8, out: *mut u8, room: usize) -> usize {
    use std::os::unix::ffi::OsStrExt as _;
    let Some(folder) = FOLDER.get().and_then(|ask| ask(letter)) else { return 0 };
    let bytes = folder.as_os_str().as_bytes();
    if bytes.len() >= room {
        return 0;
    }
    // 安全：webview.m 给的是自己栈上 room 个字节，上面核过放得下
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    bytes.len()
}

fn library() -> Option<std::path::PathBuf> {
    let path = std::env::current_exe().ok()?.with_file_name("webview.so");
    let path = if path.is_file() { path } else { std::path::Path::new(env!("OUT_DIR")).join("webview.so") };
    path.is_file().then_some(path)
}

// 两个入口都已经在主线程。装库、读取译文、调用独立库时不持有初始化锁。
fn on_main_api() -> &'static Option<Api> {
    if let Some(api) = API.get() {
        return api;
    }
    let loaded = load();
    API.get_or_init(|| loaded)
}

fn load() -> Option<Api> {
    let name = CString::new(library()?.as_os_str().as_encoded_bytes()).ok()?;
    // 安全：库一直不卸载，函数签名同 webview.m。
    unsafe {
        let lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if lib.is_null() {
            return None;
        }
        let call = libc::dlsym(lib, c"keainie_web".as_ptr());
        let key = libc::dlsym(lib, c"keainie_web_key".as_ptr());
        let scale = libc::dlsym(lib, c"keainie_web_scale".as_ptr());
        let shot = libc::dlsym(lib, c"keainie_web_shot".as_ptr());
        if call.is_null() || key.is_null() || scale.is_null() || shot.is_null() {
            return None;
        }
        // ADR 0374。旧的独立库没有此入口，仍按原协议工作。
        let language = libc::dlsym(lib, c"keainie_web_language".as_ptr());
        if !language.is_null() {
            let set: unsafe extern "C" fn(*const libc::c_char, *const libc::c_char, bool) =
                std::mem::transmute(language);
            let yes = CString::new(crate::texts::say!("base.ok")).ok()?;
            let no = CString::new(crate::texts::say!("base.open.cancel")).ok()?;
            set(yes.as_ptr(), no.as_ptr(), crate::texts::rtl());
        }
        let waker = libc::dlsym(lib, c"keainie_web_wake".as_ptr());
        if !waker.is_null() {
            let set: unsafe extern "C" fn(extern "C" fn(u32)) = std::mem::transmute(waker);
            set(wake);
        }
        let drives = libc::dlsym(lib, c"keainie_web_drives".as_ptr());
        if !drives.is_null() {
            let set: unsafe extern "C" fn(extern "C" fn(u8, *mut u8, usize) -> usize) = std::mem::transmute(drives);
            set(drive);
        }
        let program = libc::dlsym(lib, c"keainie_web_program".as_ptr());
        if let (false, Some(path)) = (program.is_null(), PROGRAM.get()) {
            let set: unsafe extern "C" fn(*const libc::c_char) = std::mem::transmute(program);
            set(path.as_ptr());
        }
        Some(Api {
            call: std::mem::transmute::<Id, Call>(call),
            key: std::mem::transmute::<Id, Key>(key),
            scale: std::mem::transmute::<Id, Scale>(scale),
            shot: std::mem::transmute::<Id, Shot>(shot),
            script: std::mem::transmute::<Id, Option<Script>>(libc::dlsym(lib, c"keainie_web_script".as_ptr())),
            mouse: std::mem::transmute::<Id, Option<Mouse>>(libc::dlsym(lib, c"keainie_web_mouse".as_ptr())),
        })
    }
}

pub(super) unsafe fn key(event: Id) -> Option<bool> {
    let dispatch = API.get()?.as_ref()?.key;
    match dispatch(event) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn enabled() -> bool {
    !super::headless() || crate::calls::stage::on() || std::env::var_os("KEAINIE_BASE_WEBVIEW_TEST").is_some()
}

// SDK GetAvailableCoreWebView2BrowserVersionString：只问版本不装 WebKit。
// CreateCoreWebView2EnvironmentWithOptions 要确实能装上，和创建视图共用同一份结果。
pub(crate) fn available(load_now: bool) -> bool {
    if !enabled() {
        return false;
    }
    if let Some(api) = API.get() {
        return api.is_some();
    }
    if !load_now {
        return library().is_some();
    }
    on_main(|_| on_main_api().is_some()).unwrap_or(false)
}

pub(crate) fn call(bytes: Vec<u8>, cap: usize, half: Option<Half>, scale: i32, tid: u64) -> Option<(u32, Vec<u8>)> {
    if !enabled() {
        return None;
    }
    on_main(move |_| {
        let send = on_main_api().as_ref()?.call;
        let parent = match &half {
            Some(Half::Top(top)) => top.client(),
            Some(Half::Child(child)) => child.client(),
            // ADR 0352：窗口挂在别的进程下面，网页视图没有地方放。答失败，程序会当控制器没建成。
            Some(Half::Far(_)) => return None,
            None => std::ptr::null_mut(),
        };
        let mut out = vec![0u8; cap];
        // 安全：输入输出活到返回，视图跟着 half。答 1 是命令成功，大于 1 是交回的字节数。
        let n = unsafe { send(bytes.as_ptr(), bytes.len(), out.as_mut_ptr(), cap, parent, scale.max(1), tid) };
        if n > 1 && n as usize > cap {
            return None;
        }
        out.truncate(if n > 1 { n as usize } else { 0 });
        Some((n, out))
    })?
}

// 安全：调用方在 Mac 主线程持有客户区视图。没有网页时不装库。
pub(super) unsafe fn scale(client: Id, scale: i32) {
    if let Some(Some(api)) = API.get() {
        (api.scale)(client, scale);
    }
}

type Sender = std::sync::mpsc::Sender<Vec<u32>>;
unsafe extern "C" fn receive(ctx: Id, pixels: *const u32, count: usize) {
    // 安全：keainie_web_shot 接单才接走这个 Box，恰好回答一次。主线程只抄图，不等收图线程。
    let sender = Box::from_raw(ctx.cast::<Sender>());
    if !pixels.is_null() && (1..=1 << 25).contains(&count) {
        let _ = sender.send(std::slice::from_raw_parts(pixels, count).to_vec());
    }
}

pub(crate) fn shot(hwnd: u32, w: usize, h: usize) -> Option<std::sync::mpsc::Receiver<Vec<u32>>> {
    let start = API.get()?.as_ref()?.shot;
    if !(1..=1 << 25).contains(&w.checked_mul(h)?) {
        return None;
    }
    on_main(move |_| {
        let (sender, receiver) = std::sync::mpsc::channel::<Vec<u32>>();
        let ctx = Box::into_raw(Box::new(sender));
        // 安全：签名见 webview.m。没有这扇窗口的网页时不接单，当场回收。
        unsafe {
            if start(hwnd, w as u32, h as u32, ctx.cast(), receive) == 0 {
                drop(Box::from_raw(ctx));
                return None;
            }
        }
        Some(receiver)
    })?
}

unsafe extern "C" fn said(ctx: Id, text: *const libc::c_char) {
    // 安全：keainie_web_script 接单才接走这个 Box，恰好回答一次
    let sender = Box::from_raw(ctx.cast::<std::sync::mpsc::Sender<String>>());
    let _ = sender.send(std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned());
}

/// 台子的鼠标落在这扇窗口的网页上没有，落上了就交给它。`x`、`y` 是客户区里的像素，`kind` 见 webview.m
pub(crate) fn mouse(hwnd: u32, x: i32, y: i32, kind: i32, n: i32) -> bool {
    let Some(send) = API.get().and_then(Option::as_ref).and_then(|api| api.mouse) else { return false };
    // 安全：签名见 webview.m，只带数
    on_main(move |_| unsafe { send(hwnd, x, y, kind, n) != 0 }).unwrap_or(false)
}

/// 台子的 `js`：在这扇窗口（0 是随便哪扇）的网页里跑一段。这个进程没有网页的答 None
pub(crate) fn script(hwnd: u32, code: &str) -> Option<String> {
    let start = API.get()?.as_ref()?.script?;
    let code = CString::new(code).ok()?;
    let answer = on_main(move |_| {
        let (sender, receiver) = std::sync::mpsc::channel::<String>();
        let ctx = Box::into_raw(Box::new(sender));
        // 安全：同 shot，没接单的当场回收
        unsafe {
            if start(hwnd, code.as_ptr(), ctx.cast(), said) == 0 {
                drop(Box::from_raw(ctx));
                return None;
            }
        }
        Some(receiver)
    })??;
    Some(answer.recv_timeout(std::time::Duration::from_secs(20)).unwrap_or_else(|_| "没有回答".into()))
}
