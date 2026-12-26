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
        notice::show();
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
    let code = entry();
    // 开起来了的不回来：到这里就是没开成
    notice::show();
    std::process::ExitCode::from(code as u8)
}

/// 用户直接点开壳（程序坞里留着的图标，ADR 0320）却没开成：没人看得见终端上写的，弹一句话。
/// 写在这里不写在 dylib 里：要说的多半就是 dylib 打不开
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
mod notice {
    use std::ffi::{c_char, c_void, CStr};

    type Ref = *const c_void;

    pub fn show() {
        // 壳的 Contents/Resources 里有 `home`（shells.rs）；带着参数的是 Keainie 开的，它自己会说
        let Ok(me) = std::env::current_exe() else { return };
        let Some(contents) = me.parent().and_then(|programs| programs.parent()) else { return };
        let resources = contents.join("Resources");
        if std::env::args_os().len() > 1 || std::fs::read_link(resources.join("home")).is_err() {
            return;
        }
        let key = if resources.join("program").exists() { c"shell.open_again" } else { c"shell.program_gone" };
        let name = std::ffi::CString::new(me.file_name().unwrap_or_default().as_encoded_bytes()).unwrap_or_default();
        if tell(&name, key).is_none() {
            eprintln!("没能把这句话显示出来");
        }
    }

    /// 文字在壳的语言文件里，系统照用户的语言挑（文档「CFBundleCopyLocalizedString」）；CFUserNotificationDisplayNotice
    /// 交给系统显示，马上回来，这个进程没了它也还在。不开窗口的（测试）只写到终端
    fn tell(name: &CStr, key: &CStr) -> Option<()> {
        const UTF8: u32 = 0x0800_0100;
        let framework = c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
        // 安全：路径、名字都以 0 结尾；几个函数的签名照 CoreFoundation 的头文件；拿到的几个对象到进程结束都不放，不会先没了
        unsafe {
            let library = libc::dlopen(framework.as_ptr(), libc::RTLD_NOW);
            let find = |name: &CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|found| !found.is_null());
            let string: extern "C" fn(Ref, *const c_char, u32) -> Ref =
                std::mem::transmute(find(c"CFStringCreateWithCString")?);
            let bundle: extern "C" fn() -> Ref = std::mem::transmute(find(c"CFBundleGetMainBundle")?);
            let words: extern "C" fn(Ref, Ref, Ref, Ref) -> Ref =
                std::mem::transmute(find(c"CFBundleCopyLocalizedString")?);
            let bytes: extern "C" fn(Ref, *mut c_char, isize, u32) -> u8 =
                std::mem::transmute(find(c"CFStringGetCString")?);
            let notice: extern "C" fn(f64, u64, Ref, Ref, Ref, Ref, Ref, Ref) -> i32 =
                std::mem::transmute(find(c"CFUserNotificationDisplayNotice")?);
            let none = std::ptr::null();
            let (title, key) = (string(none, name.as_ptr(), UTF8), string(none, key.as_ptr(), UTF8));
            let text =
                Some(words(Some(bundle()).filter(|b| !b.is_null())?, key, key, none)).filter(|t| !t.is_null())?;
            let mut said = [0; 1024];
            if bytes(text, said.as_mut_ptr(), said.len() as isize, UTF8) != 0 {
                eprintln!("{}", CStr::from_ptr(said.as_ptr()).to_string_lossy());
            }
            if std::env::var_os("KEAINIE_BASE_HEADLESS").is_none() {
                // 1 是 kCFUserNotificationNoteAlertLevel；0 秒是一直等用户点
                notice(0.0, 1, none, none, none, title, text, none);
            }
        }
        Some(())
    }
}

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() -> std::process::ExitCode {
    eprintln!("只能编译成 Mac 的 x86_64 程序：Windows 程序是 x86_64 的，底座和它在同一个进程里");
    126.into()
}
