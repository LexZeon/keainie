// SPDX-License-Identifier: LGPL-2.1-or-later
//! 替身 `win32u.so`：借来的 opengl32.so、winevulkan.so 链接时写着要 `@rpath/win32u.so`（Wine 的窗口和 GDI 在 Mac 那一侧的那一半）。
//! 底座没有那一半，先装上这个同名的替身，每个函数只把参数排成一列、带上编号交给底座（和替身 `ntdll.so` 一样，见 ntdll_so.rs）。
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicPtr, Ordering};

/// 底座的入口，装上替身以后填
#[no_mangle]
pub static KEAINIE_BASE_CALL: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

type Call = extern "C" fn(u32, *const u64) -> u64;

fn forward(index: u32, arguments: &[u64]) -> u64 {
    let base = KEAINIE_BASE_CALL.load(Ordering::Acquire);
    if base.is_null() {
        // 不会走到这里：底座先填上才装别的库
        return 0;
    }
    // 安全：底座填进来的就是这种函数
    let base: Call = unsafe { std::mem::transmute(base) };
    base(index, arguments.as_ptr())
}

macro_rules! win32u_calls {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $answer:ty;)*) => {
        /// 在名单里的编号
        #[allow(non_camel_case_types)]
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

include!("win32u_calls.rs");
