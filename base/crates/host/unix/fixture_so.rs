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
    // Wine 的 include/wine/unixlib.h（ADR 0266）
    fn ntdll_umbstowcs(src: *const u8, src_length: u32, dst: *mut u16, dst_length: u32) -> u32;
    fn ntdll_wcstoumbs(src: *const u16, src_length: u32, dst: *mut u8, dst_length: u32, strict: i32) -> i32;
    fn ntdll_wcsicmp(a: *const u16, b: *const u16) -> i32;
    fn ntdll_wcsnicmp(a: *const u16, b: *const u16, most: i32) -> i32;
    // 换路径（ADR 0270）：答的名字是 malloc 的，用完 free
    fn ntdll_get_unix_file_name(dos: *const u16, unix_name: *mut *mut c_char, disposition: u32) -> u32;
}

extern "C" {
    fn free(pointer: *mut c_void);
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

/// 字符串小函数各调一次（ADR 0266）：Mac 给的分解的「Café」（e 加一撇）换成 Windows 的字、合成 4 个；
/// 落单的代理项严格换答 -1、不严格换成 4 个字节；不分大小写比、只比前 3 个
#[repr(C)]
pub struct Strings {
    wide: [u16; 8],
    wide_count: u32,
    strict: i32,
    loose: i32,
    narrow: [u8; 8],
    same: i32,
    first_three: i32,
}

extern "C" fn strings(args: *mut c_void) -> u32 {
    // 安全：同上
    let out = unsafe { &mut *args.cast::<Strings>() };
    let lone = [0x41u16, 0xd800];
    let (hello, shout) = ([0x48u16, 0x65, 0x6c, 0x6c, 0x6f, 0], [0x68u16, 0x45, 0x4c, 0x4c, 0x4f, 0]);
    let (abcx, abcy) = ([0x61u16, 0x62, 0x63, 0x58, 0], [0x41u16, 0x42, 0x43, 0x79, 0]);
    let cafe = "Cafe\u{301}".as_bytes();
    unsafe {
        out.wide_count = ntdll_umbstowcs(cafe.as_ptr(), cafe.len() as u32, out.wide.as_mut_ptr(), 8);
        out.strict = ntdll_wcstoumbs(lone.as_ptr(), 2, out.narrow.as_mut_ptr(), 8, 1);
        out.loose = ntdll_wcstoumbs(lone.as_ptr(), 2, out.narrow.as_mut_ptr(), 8, 0);
        out.same = ntdll_wcsicmp(hello.as_ptr(), shout.as_ptr());
        out.first_three = ntdll_wcsnicmp(abcx.as_ptr(), abcy.as_ptr(), 3);
    }
    0
}

/// 6 号：经替身问 Windows 路径在 Mac 上是哪儿（ADR 0270），名字抄回来、free 掉
#[repr(C)]
pub struct UnixName {
    dos: *const u16,
    disposition: u32,
    status: u32,
    length: u32,
    path: [u8; 512],
}

extern "C" fn unix_name(args: *mut c_void) -> u32 {
    // 安全：同上
    let out = unsafe { &mut *args.cast::<UnixName>() };
    let mut name: *mut c_char = std::ptr::null_mut();
    // 安全：dos 是测试给的以 0 结尾的 UTF-16
    out.status = unsafe { ntdll_get_unix_file_name(out.dos, &mut name, out.disposition) };
    if !name.is_null() {
        // 安全：底座给的是以 0 结尾、malloc 来的
        let bytes = unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes();
        let length = bytes.len().min(out.path.len());
        out.path[..length].copy_from_slice(&bytes[..length]);
        out.length = length as u32;
        unsafe { free(name.cast()) };
    }
    0
}

/// 空着的那一项是空指针（`Option` 包着的函数指针和 C 的一样大，None 就是 0）
#[no_mangle]
pub static __wine_unix_call_funcs: [Option<extern "C" fn(*mut c_void) -> u32>; 7] =
    [Some(add), None, Some(set_event), Some(bridge), Some(debug), Some(strings), Some(unix_name)];
