// SPDX-License-Identifier: LGPL-2.1-or-later
//! 测试用的 unix 库（ADR 0235、0263，tests/unix_libraries.rs）：和 Wine 的 unix 库一样导出 `__wine_unix_call_funcs`，
//! 链接替身 `ntdll.so`。0 号把两个数加起来，1 号空着（DXMT 的表里也有空着的），2 号调 NtSetEvent，
//! 3 号经替身调一圈底座（窄参数、6 个参数、第 7 个参数在栈上的、NtCurrentTeb），4 号试 Wine 打日志的那几个函数。
//! build.rs 单独编成一个 dylib。
#![allow(non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, c_void};

// 和 unix/ntdll_calls.rs 里写的一样（照 Wine 的 include/winternl.h）
extern "C" {
    fn NtSetEvent(handle: u64, previous: *mut i32) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtCurrentTeb() -> u64;
    fn NtAllocateVirtualMemory(process: u64, address: *mut u64, zero_bits: u64, size: *mut u64, kind: u32, protect: u32)
        -> u32;
    fn NtFreeVirtualMemory(process: u64, address: *mut u64, size: *mut u64, kind: u32) -> u32;
    fn NtDelayExecution(alertable: u8, timeout: *const i64) -> u32;
    fn NtWaitForSingleObject(handle: u64, alertable: u8, timeout: *const i64) -> u32;
    fn NtQueryPerformanceCounter(counter: *mut i64, frequency: *mut i64) -> u32;
    fn NtCreateKey(
        key: *mut u64,
        access: u32,
        attributes: *const Attributes,
        index: u32,
        class: *const Text,
        options: u32,
        disposition: *mut u32,
    ) -> u32;
    fn NtSetValueKey(key: u64, name: *const Text, index: u32, kind: u32, data: *const c_void, size: u32) -> u32;
    fn NtQueryValueKey(key: u64, name: *const Text, class: u32, info: *mut c_void, size: u32, returned: *mut u32) -> u32;
    // Wine 的 include/wine/debug.h
    fn __wine_dbg_get_channel_flags(channel: *mut Channel) -> u8;
    fn __wine_dbg_header(class: u32, channel: *mut Channel, function: *const c_char) -> i32;
    fn __wine_dbg_output(text: *const c_char) -> i32;
    fn __wine_dbg_strdup(text: *const c_char) -> *const c_char;
}

/// 文档「UNICODE_STRING」
#[repr(C)]
struct Text {
    length: u16,
    maximum: u16,
    buffer: *const u16,
}

/// 文档「OBJECT_ATTRIBUTES」
#[repr(C)]
struct Attributes {
    length: u32,
    root: u64,
    name: *const Text,
    attributes: u32,
    security: u64,
    quality: u64,
}

/// Wine 的 `struct __wine_debug_channel`
#[repr(C)]
struct Channel {
    flags: u8,
    name: [u8; 15],
}

/// 参数块：两个数，和放在哪
#[repr(C)]
struct Add {
    a: u64,
    b: u64,
    sum: u64,
}

extern "C" fn add(args: *mut c_void) -> u32 {
    // 安全：测试给的就是这种参数块
    let add = unsafe { &mut *args.cast::<Add>() };
    add.sum = add.a + add.b;
    0
}

/// 参数块是一个事件句柄
extern "C" fn set_event(args: *mut c_void) -> u32 {
    // 安全：同上
    unsafe { NtSetEvent(*args.cast::<u64>(), std::ptr::null_mut()) }
}

/// 3 号的参数块：给一个事件，其余是答案
#[repr(C)]
#[derive(Default)]
pub struct Bridge {
    event: u64,
    wait: u32,
    delay: u32,
    counter: i64,
    frequency: i64,
    allocate: u32,
    free: u32,
    allocated: u64,
    teb: u64,
    create: u32,
    disposition: u32,
    set: u32,
    query: u32,
    value: u32,
    close: u32,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

extern "C" fn bridge(args: *mut c_void) -> u32 {
    // 安全：测试给的就是这种参数块；下面的指针都指向这里的局部变量
    let out = unsafe { &mut *args.cast::<Bridge>() };
    unsafe {
        out.wait = NtWaitForSingleObject(out.event, 0, &0);
        out.delay = NtDelayExecution(0, &-1);
        out.teb = NtCurrentTeb();
        let _ = NtQueryPerformanceCounter(&mut out.counter, &mut out.frequency);
        let (mut at, mut size) = (0u64, 0x1000u64);
        out.allocate = NtAllocateVirtualMemory(u64::MAX, &mut at, 0, &mut size, 0x3000, 4);
        if out.allocate == 0 {
            out.allocated = at;
            (at as *mut u8).write(1);
            let mut whole = 0u64;
            out.free = NtFreeVirtualMemory(u64::MAX, &mut at, &mut whole, 0x8000);
        }
        // 7 个参数：x86_64 上第 7 个在栈上
        let path = wide("\\Registry\\Machine\\Software\\KeainieStandIn");
        let name = Text { length: path.len() as u16 * 2, maximum: path.len() as u16 * 2, buffer: path.as_ptr() };
        let attributes =
            Attributes { length: 48, root: 0, name: &name, attributes: 0x40, security: 0, quality: 0 };
        let mut key = 0u64;
        out.disposition = 0xdead;
        out.create = NtCreateKey(&mut key, 0xf003f, &attributes, 0, std::ptr::null(), 1, &mut out.disposition);
        let value = wide("v");
        let value = Text { length: 2, maximum: 2, buffer: value.as_ptr() };
        let data = 0x1234_5678u32;
        out.set = NtSetValueKey(key, &value, 0, 4, (&raw const data).cast(), 4);
        // KeyValuePartialInformation：序号、类型、长度、数据
        let mut info = [0u32; 4];
        let mut returned = 0u32;
        out.query = NtQueryValueKey(key, &value, 2, info.as_mut_ptr().cast(), 16, &mut returned);
        out.value = info[3];
        out.close = NtClose(key);
    }
    0
}

/// 4 号的参数块：都是答案
#[repr(C)]
#[derive(Default)]
pub struct Debug {
    header: i32,
    flags: u8,
    copied: u8,
    output: i32,
}

extern "C" fn debug(args: *mut c_void) -> u32 {
    // 安全：同上
    let out = unsafe { &mut *args.cast::<Debug>() };
    let mut channel = Channel { flags: 0xff, name: *b"fixture\0\0\0\0\0\0\0\0" };
    unsafe {
        // 1 是 __WINE_DBCL_ERR
        out.header = __wine_dbg_header(1, &mut channel, c"debug".as_ptr());
        out.flags = __wine_dbg_get_channel_flags(&mut channel);
        let copy = __wine_dbg_strdup(c"L\"abc\"".as_ptr());
        out.copied = u8::from(!copy.is_null() && std::ffi::CStr::from_ptr(copy) == c"L\"abc\"");
        out.output = __wine_dbg_output(c"".as_ptr());
    }
    0
}

/// 空着的那一项是空指针（`Option` 包着的函数指针和 C 的一样大，None 就是 0）
#[no_mangle]
pub static __wine_unix_call_funcs: [Option<extern "C" fn(*mut c_void) -> u32>; 5] =
    [Some(add), None, Some(set_event), Some(bridge), Some(debug)];
