// SPDX-License-Identifier: LGPL-2.1-or-later
//! 替身 `ntdll.so`（ADR 0235）。Wine 的 unix 库链接时写着要 `@rpath/ntdll.so`（Wine 的 ntdll 在 Mac 那一侧的那一半），
//! 底座没有那一半，先装上这个同名的替身，装 unix 库时 macOS 就用它，不会去找 Wine 自己的。
//!
//! 里面的函数是 unix 库调得到的那几个，原样转给底座：底座装上替身以后把自己的函数填进 `KEAINIE_BASE_*`。
//! 函数名、参数照 Wine 的接口（CrossOver 26.3.0 的 `include/winternl.h`，unix 库里 WINAPI 是普通的 C 调用约定，
//! 见 `include/minwindef.h` 的 WINE_UNIX_LIB），没有抄实现。build.rs 单独编成一个 dylib。
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicPtr, Ordering};

/// 底座的 NtSetEvent：句柄、放原来触发了没有的地方（可以是空的）。还没填的时候答 STATUS_INVALID_HANDLE
#[no_mangle]
pub static KEAINIE_BASE_SET_EVENT: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

type SetEvent = extern "C" fn(u64, *mut i32) -> u32;

/// 文档「ZwSetEvent」。DXMT 的 Metal 线程用它告诉 Windows 那边的事件：可能在任何一条 Mac 线程上调
#[no_mangle]
pub extern "C" fn NtSetEvent(handle: u64, previous: *mut i32) -> u32 {
    let base = KEAINIE_BASE_SET_EVENT.load(Ordering::Acquire);
    if base.is_null() {
        return 0xC000_0008;
    }
    // 安全：底座填进来的就是这种函数
    let base: SetEvent = unsafe { std::mem::transmute(base) };
    base(handle, previous)
}
