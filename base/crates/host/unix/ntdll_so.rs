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
