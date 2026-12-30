// SPDX-License-Identifier: LGPL-2.1-or-later
//! 替身 `ntdll.so`（ADR 0235、0263）。Wine 的 unix 库链接时写着要 `@rpath/ntdll.so`（Wine 的 ntdll 在 Mac 那一侧的那一半），
//! 底座没有那一半，先装上这个同名的替身，装 unix 库时 macOS 就用它，不会去找 Wine 自己的。
//!
//! 两种函数：
//! - `unix/ntdll_calls.rs` 列的那些（系统调用和 NtCurrentTeb）：成批过桥，每个都只是把参数照真类型收下、放宽成 u64 排成一列，
//!   带上在名单里的编号交给底座的同一个入口（底座装上替身时填进 `KEAINIE_BASE_CALL`），底座按编号找自己的实现。
//!   可能在任何一条 Mac 线程上调（DXMT 从 Metal 的线程上、声音驱动从 CoreAudio 的线程上）；
//! - Wine 打日志的四个函数（`include/wine/debug.h`）：不过桥，就在这里做。默认什么都不打；`KEAINIE_BASE_VERBOSE` 打开时
//!   打 err、fixme，`WINEDEBUG` 照 Wine 的写法（`+all`、`warn+频道`、`-频道`，逗号隔开）再开关。
//!
//! 函数名、参数照 Wine 的接口（CrossOver 26.3.0 的 `include/winternl.h`、`include/wine/debug.h`，unix 库里 WINAPI 是普通的
//! C 调用约定，见 `include/minwindef.h` 的 WINE_UNIX_LIB），没有抄实现。build.rs 单独编成一个 dylib。
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{c_char, CStr, CString};
use std::io::Write;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::OnceLock;

/// 底座的入口：名单里的编号、排成一列的参数，答 u64（NTSTATUS 放在低 32 位；NtCurrentTeb 是地址）。
/// 底座装上替身以后、装任何 unix 库以前填上
#[no_mangle]
pub static KEAINIE_BASE_CALL: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

type Call = extern "C" fn(u32, *const u64) -> u64;

fn forward(index: u32, arguments: &[u64]) -> u64 {
    let base = KEAINIE_BASE_CALL.load(Ordering::Acquire);
    if base.is_null() {
        // 不会走到这里：底座先填上才装别的库。NtCurrentTeb 答没有，别的答 STATUS_NOT_IMPLEMENTED
        return if index == Index::NtCurrentTeb as u32 { 0 } else { 0xC000_0002 };
    }
    // 安全：底座填进来的就是这种函数
    let base: Call = unsafe { std::mem::transmute(base) };
    base(index, arguments.as_ptr())
}

macro_rules! ntdll_calls {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $answer:ty;)*) => {
        /// 在名单里的编号
        #[allow(dead_code)]
        #[repr(u32)]
        enum Index { $($name),* }
        $(
            #[no_mangle]
            pub extern "C" fn $name($($argument: $kind),*) -> $answer {
                let arguments: &[u64] = &[$($argument as u64),*];
                forward(Index::$name as u32, arguments) as $answer
            }
        )*
    };
}

include!("ntdll_calls.rs");

/// Wine 的 `struct __wine_debug_channel`：开关、名字
#[repr(C)]
pub struct Channel {
    flags: u8,
    name: [u8; 15],
}

/// `enum __wine_debug_class` 的次序
const CLASSES: [&str; 4] = ["fixme", "err", "warn", "trace"];
/// 频道的开关还没算过（`__WINE_DBCL_INIT`）
const NOT_YET: u8 = 1 << 7;

/// 没点名的频道开哪几类，点了名的频道各自开、关哪几类
struct Settings {
    all: u8,
    named: Vec<(String, bool, u8)>,
}

fn settings() -> &'static Settings {
    static SETTINGS: OnceLock<Settings> = OnceLock::new();
    SETTINGS.get_or_init(|| {
        let mut all = if std::env::var_os("KEAINIE_BASE_VERBOSE").is_some() { 0b11 } else { 0 };
        let mut named = Vec::new();
        let text = std::env::var("WINEDEBUG").unwrap_or_default();
        for item in text.split(',') {
            let Some(at) = item.find(['+', '-']) else { continue };
            let (class, rest) = item.split_at(at);
            let bits = match CLASSES.iter().position(|c| *c == class) {
                Some(which) => 1 << which,
                None if class.is_empty() => 0b1111,
                None => continue,
            };
            let (on, name) = (rest.starts_with('+'), &rest[1..]);
            match name {
                "all" if on => all |= bits,
                "all" => all &= !bits,
                _ => named.push((name.to_owned(), on, bits)),
            }
        }
        Settings { all, named }
    })
}

/// 文档里没有，Wine 的接口：频道开了哪几类。第一次问时照设置算好记进频道（之后宏直接看频道，不再问）
///
/// # Safety
/// `channel` 是 unix 库自己的频道
#[no_mangle]
pub unsafe extern "C" fn __wine_dbg_get_channel_flags(channel: *mut Channel) -> u8 {
    // 安全：见上
    let channel = unsafe { &mut *channel };
    if channel.flags & NOT_YET != 0 {
        let end = channel.name.iter().position(|&b| b == 0).unwrap_or(channel.name.len());
        let name = std::str::from_utf8(&channel.name[..end]).unwrap_or("");
        let settings = settings();
        let mut flags = settings.all;
        for (_, on, bits) in settings.named.iter().filter(|(n, _, _)| n == name) {
            flags = if *on { flags | bits } else { flags & !bits };
        }
        channel.flags = flags;
    }
    channel.flags
}

thread_local! {
    /// 这条线程还没打完的一行
    static LINE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// `__wine_dbg_strdup` 给出去的，留最近的几个（Wine 也是放在每条线程一小块地方里轮着用）
    static COPIES: RefCell<VecDeque<CString>> = const { RefCell::new(VecDeque::new()) };
}

/// 一行的开头：这一类没开答 -1，后面的不用排版了
///
/// # Safety
/// `channel` 同上，`function` 是空的或者以 0 结尾
#[no_mangle]
pub unsafe extern "C" fn __wine_dbg_header(class: u32, channel: *mut Channel, function: *const c_char) -> i32 {
    // 安全：见上
    if class as usize >= CLASSES.len() || unsafe { __wine_dbg_get_channel_flags(channel) } & 1 << class == 0 {
        return -1;
    }
    // 安全：同上
    let channel = unsafe { &*channel };
    let end = channel.name.iter().position(|&b| b == 0).unwrap_or(channel.name.len());
    let mut text = format!("{}:{}:", CLASSES[class as usize], String::from_utf8_lossy(&channel.name[..end]));
    if !function.is_null() {
        // 安全：见上
        text.push_str(&unsafe { CStr::from_ptr(function) }.to_string_lossy());
        text.push(' ');
    }
    LINE.with_borrow_mut(|line| line.extend_from_slice(text.as_bytes()));
    text.len() as i32
}

/// 接着打：攒到换行再一起写到 stderr，几条线程的不会搅在一行里
///
/// # Safety
/// `text` 以 0 结尾
#[no_mangle]
pub unsafe extern "C" fn __wine_dbg_output(text: *const c_char) -> i32 {
    // 安全：见上
    let bytes = unsafe { CStr::from_ptr(text) }.to_bytes();
    LINE.with_borrow_mut(|line| {
        line.extend_from_slice(bytes);
        if let Some(end) = line.iter().rposition(|&b| b == b'\n') {
            let _ = std::io::stderr().write_all(&line[..=end]);
            line.drain(..=end);
        }
    });
    bytes.len() as i32
}

/// 留一份：`debugstr_w` 这些排好的字放在这里，用到这一行打完
///
/// # Safety
/// `text` 以 0 结尾
#[no_mangle]
pub unsafe extern "C" fn __wine_dbg_strdup(text: *const c_char) -> *const c_char {
    // 安全：见上
    let copy = unsafe { CStr::from_ptr(text) }.to_owned();
    let at = copy.as_ptr();
    COPIES.with_borrow_mut(|copies| {
        copies.push_back(copy);
        if copies.len() > 64 {
            copies.pop_front();
        }
    });
    at
}

/// 字符串小函数（ADR 0266）：Mac 的字（UTF-8）和 Windows 的字（UTF-16）互换、不分大小写比。都在替身里做，不过桥
mod strings {
    include!("strings.rs");
}

/// CoreFoundation（Apple 公开的 C 接口，`CFString.h`）：把分解的字合成 NFC 用
#[allow(non_snake_case)]
mod core_foundation {
    use std::ffi::c_void;

    pub type CFIndex = isize;
    #[repr(C)]
    pub struct CFRange {
        pub location: CFIndex,
        pub length: CFIndex,
    }
    /// `kCFStringNormalizationFormC`（`CFStringNormalizationForm`：D、KD、C、KC 依次是 0～3）
    pub const NORMALIZATION_FORM_C: CFIndex = 2;

    // ADR 0235、0266。替身也给不换字的 unix 库用，到第一次合成再装框架。
    // 独立编的替身只用标准库。照苹果 dlfcn.h 的 RTLD_LAZY、RTLD_LOCAL 和 CFString.h。
    extern "C" {
        fn dlopen(path: *const std::ffi::c_char, mode: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
    }

    pub struct Api {
        pub create: unsafe extern "C" fn(*const c_void, CFIndex) -> *mut c_void,
        pub append: unsafe extern "C" fn(*mut c_void, *const u16, CFIndex),
        pub normalize: unsafe extern "C" fn(*mut c_void, CFIndex),
        pub length: unsafe extern "C" fn(*const c_void) -> CFIndex,
        pub characters: unsafe extern "C" fn(*const c_void, CFRange, *mut u16),
        pub release: unsafe extern "C" fn(*const c_void),
    }

    pub fn api() -> Option<&'static Api> {
        static API: std::sync::OnceLock<Option<Api>> = std::sync::OnceLock::new();
        API.get_or_init(|| {
            const RTLD_LAZY: i32 = 1;
            const RTLD_LOCAL: i32 = 4;
            let path = c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
            // 安全：路径和符号都有结尾 0，框架不卸。函数签名照公开声明，缺一个就不调。
            unsafe {
                let lib = std::ptr::NonNull::new(dlopen(path.as_ptr(), RTLD_LAZY | RTLD_LOCAL))?;
                let find = |name: &std::ffi::CStr| std::ptr::NonNull::new(dlsym(lib.as_ptr(), name.as_ptr()));
                Some(Api {
                    create: std::mem::transmute(find(c"CFStringCreateMutable")?.as_ptr()),
                    append: std::mem::transmute(find(c"CFStringAppendCharacters")?.as_ptr()),
                    normalize: std::mem::transmute(find(c"CFStringNormalize")?.as_ptr()),
                    length: std::mem::transmute(find(c"CFStringGetLength")?.as_ptr()),
                    characters: std::mem::transmute(find(c"CFStringGetCharacters")?.as_ptr()),
                    release: std::mem::transmute(find(c"CFRelease")?.as_ptr()),
                })
            }
        })
        .as_ref()
    }
}

/// 合成 NFC：Mac 的文件系统给的名字是分解的（é 是 e 加上面的一撇），Windows 程序比名字时要合起来的
/// （Wine 在 Mac 上也这样做，`ntdll_umbstowcs` 的 `compose_string`）。合不了（CoreFoundation 答空）就原样
fn composed(units: &[u16]) -> Vec<u16> {
    use core_foundation::*;
    let Some(cf) = api() else { return units.to_vec() };
    // 安全：CFStringCreateMutable 给的串用完就放掉；字数、缓冲区大小都照 CFStringGetLength
    unsafe {
        let string = (cf.create)(std::ptr::null(), 0);
        if string.is_null() {
            return units.to_vec();
        }
        (cf.append)(string, units.as_ptr(), units.len() as CFIndex);
        (cf.normalize)(string, NORMALIZATION_FORM_C);
        let length = (cf.length)(string);
        let mut out = vec![0u16; length.max(0) as usize];
        (cf.characters)(string, CFRange { location: 0, length }, out.as_mut_ptr());
        (cf.release)(string);
        out
    }
}

/// 给的指针和长度当成一段：长度是 0 或者指针是空的当空的
///
/// # Safety
/// 不是空的时 `at` 后面有 `count` 个读得到的
unsafe fn units<'a, T>(at: *const T, count: u32) -> &'a [T] {
    if at.is_null() || count == 0 {
        return &[];
    }
    // 安全：见上
    unsafe { std::slice::from_raw_parts(at, count as usize) }
}

/// 同上，写的
///
/// # Safety
/// 不是空的时 `at` 后面有 `count` 个写得了的
unsafe fn units_mut<'a, T>(at: *mut T, count: u32) -> &'a mut [T] {
    if at.is_null() || count == 0 {
        return &mut [];
    }
    // 安全：见上
    unsafe { std::slice::from_raw_parts_mut(at, count as usize) }
}

/// Mac 的字（UTF-8）换成 Windows 的字，最多写 `dst_length` 个，返回写了几个；有不是 ASCII 的字时先合成 NFC
///
/// # Safety
/// `src` 有 `src_length` 个字节读得到，`dst` 有 `dst_length` 个写得了
#[no_mangle]
pub unsafe extern "C" fn ntdll_umbstowcs(src: *const u8, src_length: u32, dst: *mut u16, dst_length: u32) -> u32 {
    // 安全：见上
    let (src, dst) = unsafe { (units(src, src_length), units_mut(dst, dst_length)) };
    if src.is_ascii() {
        let n = src.len().min(dst.len());
        for (to, &from) in dst.iter_mut().zip(&src[..n]) {
            *to = u16::from(from);
        }
        return n as u32;
    }
    let mut wide = vec![0u16; src.len()];
    let n = strings::utf8_to_utf16(src, &mut wide);
    let wide = composed(&wide[..n]);
    let mut n = wide.len().min(dst.len());
    // 代理对不拆开
    if n < wide.len() && n > 0 && (0xd800..0xdc00).contains(&wide[n - 1]) {
        n -= 1;
    }
    dst[..n].copy_from_slice(&wide[..n]);
    n as u32
}

/// Windows 的字换成 Mac 的字（UTF-8），最多写 `dst_length` 个字节，返回写了几个；`strict` 时有落单的代理项答 -1
///
/// # Safety
/// `src` 有 `src_length` 个 16 位单位读得到，`dst` 有 `dst_length` 个字节写得了
#[no_mangle]
pub unsafe extern "C" fn ntdll_wcstoumbs(
    src: *const u16,
    src_length: u32,
    dst: *mut u8,
    dst_length: u32,
    strict: i32,
) -> i32 {
    // 安全：见上
    let (src, dst) = unsafe { (units(src, src_length), units_mut(dst, dst_length)) };
    match strings::utf16_to_utf8(src, dst) {
        (_, false) if strict != 0 => -1,
        (n, _) => n as i32,
    }
}

/// 不分大小写比两串以 0 结尾的 Windows 的字
///
/// # Safety
/// 两个都以 0 结尾
#[no_mangle]
pub unsafe extern "C" fn ntdll_wcsicmp(a: *const u16, b: *const u16) -> i32 {
    // 安全：比到不一样或者 a 的结尾就停，两串都读不过结尾
    strings::compare_ignoring_case(|i| unsafe { *a.add(i) }, |i| unsafe { *b.add(i) }, None)
}

/// 同上，最多比 `most` 个
///
/// # Safety
/// 两个都以 0 结尾，或者都有 `most` 个读得到
#[no_mangle]
pub unsafe extern "C" fn ntdll_wcsnicmp(a: *const u16, b: *const u16, most: i32) -> i32 {
    // 安全：见上
    strings::compare_ignoring_case(|i| unsafe { *a.add(i) }, |i| unsafe { *b.add(i) }, Some(most.max(0) as usize))
}

/// 一个 UTF-16 单位的小写（winternl.h）：和 [`strings::upper`] 一样，只认小写以后还是一个单位的
#[no_mangle]
pub extern "C" fn RtlDowncaseUnicodeChar(unit: u16) -> u16 {
    let mut lower = char::from_u32(u32::from(unit)).into_iter().flat_map(char::to_lowercase);
    match (lower.next(), lower.next()) {
        (Some(one), None) if (one as u32) <= 0xffff => one as u16,
        _ => unit,
    }
}

/// 从 Mac 那一侧叫程序的函数（include/ntuser.h）。opengl32.so 只在 OpenGL 出调试消息时用它：苹果的 OpenGL 没有那个扩展，
/// 走不到。答 STATUS_NOT_IMPLEMENTED，说一次
#[no_mangle]
pub extern "C" fn KeUserModeCallback(id: u32, _: u64, _: u32, _: u64, _: u64) -> u32 {
    static TOLD: std::sync::Once = std::sync::Once::new();
    TOLD.call_once(|| eprintln!("底座还没做：unix 库叫程序的函数（KeUserModeCallback，{id} 号）"));
    0xC000_0002
}
