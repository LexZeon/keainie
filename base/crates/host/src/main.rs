// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给它一个 exe 就跑：`keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]`。开发底座用的，不是给用户的命令。
//!
//! `--ntdll-start`：走 ntdll.dll 自己的启动流程（ADR 0162），还在做；不带就走第 ① 关的近路。
//!
//! 这个程序只占住低地址（build.rs 给的目标文件和链接参数），打开旁边的 `libbase_host.dylib`，叫它的 `keainie_base_main`；
//! 做事的都在那里（`base_host::cli`）。Rosetta 不预先翻译带着那个 8 GB 空段的可执行文件，dylib 是预先翻译的（ADR 0246）。

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn main() -> std::process::ExitCode {
    use std::ffi::CStr;
    let failed = |what: &str| {
        // 安全：dlopen、dlsym 刚失败，dlerror 给的是以 0 结尾的说明（没有说明时是空指针）
        let why = unsafe { libc::dlerror() };
        let why = if why.is_null() { "".into() } else { unsafe { CStr::from_ptr(why) }.to_string_lossy() };
        eprintln!("没能运行：{what}（libbase_host.dylib 要和 keainie-base 放在同一个文件夹）：{why}");
        // 和 shell 的习惯一样：126 是找到了但不能执行
        std::process::ExitCode::from(126)
    };
    // RTLD_GLOBAL：DXMT 用 dlsym(RTLD_DEFAULT, "macdrv_functions") 找底座导出的表（macdrv.rs）
    // 安全：路径以 0 结尾
    let library =
        unsafe { libc::dlopen(c"@executable_path/libbase_host.dylib".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if library.is_null() {
        return failed("打不开底座");
    }
    // 安全：名字以 0 结尾
    let entry = unsafe { libc::dlsym(library, c"keainie_base_main".as_ptr()) };
    if entry.is_null() {
        return failed("底座里没有 keainie_base_main");
    }
    // 安全：找到的是 base_host::cli::keainie_base_main，签名一样
    let entry: extern "C" fn() -> i32 = unsafe { std::mem::transmute(entry) };
    std::process::ExitCode::from(entry() as u8)
}

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() -> std::process::ExitCode {
    eprintln!("只能编译成 Mac 的 x86_64 程序：Windows 程序是 x86_64 的，底座和它在同一个进程里");
    126.into()
}
