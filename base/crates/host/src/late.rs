// SPDX-License-Identifier: LGPL-2.1-or-later
//! 头一次叫的时候才装的框架。
//!
//! 写成 `#[link(kind = "framework")]` 的，`libbase_host.dylib` 一装就跟着装进来，每开一个 Windows 进程都要付，不画东西的也一样。
//! [`late!`] 里的声明照头文件写、叫法不变，只是头一次叫时才 dlopen、dlsym，找到的地址记下来。
//! 测试 `main_thread` 查着：还没要主线程做事时 CoreFoundation 不在。

use std::ffi::{c_void, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};

/// 框架里叫 `name` 的在哪，记在 `at` 里。框架、名字都是每一版 macOS 都有的：没有就和链接时缺了一样，说清楚再停下
pub fn find(at: &AtomicUsize, framework: &CStr, name: &CStr) -> *mut c_void {
    let known = at.load(Ordering::Acquire);
    if known != 0 {
        return known as *mut c_void;
    }
    let found = look(framework, name);
    assert!(!found.is_null(), "{framework:?} 里没有 {name:?}");
    at.store(found as usize, Ordering::Release);
    found
}

#[cold]
fn look(framework: &CStr, name: &CStr) -> *mut c_void {
    // 安全：两个都以 0 结尾；装进来的一直不关，几条线程同时装的是同一份
    unsafe {
        let library = libc::dlopen(framework.as_ptr(), libc::RTLD_LAZY | libc::RTLD_GLOBAL);
        if library.is_null() {
            return library;
        }
        libc::dlsym(library, name.as_ptr())
    }
}

/// `late! { c"框架的路径"; fn 名字(参数: 类型) -> 类型; … }`
macro_rules! late {
    ($framework:expr; $(fn $name:ident($($argument:ident: $kind:ty),* $(,)?) $(-> $answer:ty)?;)*) => {$(
        /// 安全：照头文件叫
        #[allow(non_snake_case, clippy::too_many_arguments)]
        unsafe fn $name($($argument: $kind),*) $(-> $answer)? {
            static AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            const NAME: &std::ffi::CStr =
                match std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) {
                    Ok(name) => name,
                    Err(_) => unreachable!(),
                };
            let found = $crate::late::find(&AT, $framework, NAME);
            std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn($($kind),*) $(-> $answer)?>(found)(
                $($argument),*
            )
        }
    )*};
}
pub(crate) use late;
