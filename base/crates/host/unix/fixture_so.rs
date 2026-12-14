// SPDX-License-Identifier: LGPL-2.1-or-later
//! 测试用的 unix 库（ADR 0235，tests/unix_libraries.rs）：和 Wine 的 unix 库一样导出 `__wine_unix_call_funcs`，
//! 链接替身 `ntdll.so`。0 号把两个数加起来，1 号空着（DXMT 的表里也有空着的），2 号调 NtSetEvent。build.rs 单独编成一个 dylib。
#![allow(non_upper_case_globals)]

use std::ffi::c_void;

extern "C" {
    fn NtSetEvent(handle: u64, previous: *mut i32) -> u32;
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

/// 空着的那一项是空指针（`Option` 包着的函数指针和 C 的一样大，None 就是 0）
#[no_mangle]
pub static __wine_unix_call_funcs: [Option<extern "C" fn(*mut c_void) -> u32>; 3] = [Some(add), None, Some(set_event)];
