// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给它一个 exe 就跑：`keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]`。开发底座用的，不是给用户的命令。
//!
//! `--ntdll-start`：走 ntdll.dll 自己的启动流程（ADR 0162），还在做；不带就走第 ① 关的近路。
//!
//! 这个程序只占住低地址（build.rs 给的目标文件和链接参数），打开旁边的 `libbase_host.dylib`，叫它的 `keainie_base_main`；
//! 做事的都在那里（`base_host::cli`）。Rosetta 不预先翻译带着那个 8 GB 空段的可执行文件，dylib 是预先翻译的（ADR 0246）。

// 壳不打印库里的映像错误。
#[allow(dead_code)]
mod texts;

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn main() -> std::process::ExitCode {
    use std::ffi::CStr;
    let kept = again::unless_the_place_is_free();
    let failed = |what: &str| {
        // 安全：dlopen、dlsym 刚失败，dlerror 给的是以 0 结尾的说明（没有说明时是空指针）
        let why = unsafe { libc::dlerror() };
        let why = if why.is_null() { "".into() } else { unsafe { CStr::from_ptr(why) }.to_string_lossy() };
        eprintln!("{}", texts::say!("base.failed", texts::say!("base.library", texts::say!(what), why)));
        notice::show();
        // 和 shell 的习惯一样：126 是找到了但不能执行
        std::process::ExitCode::from(126)
    };
    // RTLD_GLOBAL：DXMT 用 dlsym(RTLD_DEFAULT, "macdrv_functions") 找底座导出的表（macdrv.rs）
    // 安全：路径以 0 结尾
    let library =
        unsafe { libc::dlopen(c"@executable_path/libbase_host.dylib".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if library.is_null() {
        return failed("base.library_open");
    }
    // 占着的地方交给底座的内存表（pages.rs）
    // 安全：名字以 0 结尾；找到的是 base_host::pages::keainie_base_keeps，签名一样
    let keeps = unsafe { libc::dlsym(library, c"keainie_base_keeps".as_ptr()) };
    if let Some((at, size)) = kept.filter(|_| !keeps.is_null()) {
        let keeps: extern "C" fn(usize, usize) = unsafe { std::mem::transmute(keeps) };
        keeps(at, size);
    }
    // 安全：名字以 0 结尾
    let entry = unsafe { libc::dlsym(library, c"keainie_base_main".as_ptr()) };
    if entry.is_null() {
        return failed("base.library_entry");
    }
    // 安全：找到的是 base_host::cli::keainie_base_main，签名一样
    let entry: extern "C" fn() -> i32 = unsafe { std::mem::transmute(entry) };
    let code = entry();
    // 开起来了的不回来：到这里就是没开成
    notice::show();
    std::process::ExitCode::from(code as u8)
}

/// 真 Windows 上系统库在每个进程里都装在一处，程序靠这个：拿自己的 ntdll 函数地址去改子进程（浏览器的沙盒），在别的进程里
/// 从 LoadLibraryW 起一条线程，调试器中断别的程序。底座也是（homes.rs），可 Mac 的 `malloc` 在程序的 main 以前就随机挑好了地方，
/// 大约六百个进程里有一个正好压在 ntdll 那里（BACKLOG B136）。那时这个进程还什么都没做：原地重开自己一次，换一回随机。
/// 进程号、打开的文件、环境都不变（`man 2 execve`）
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
mod again {
    use std::os::unix::process::CommandExt as _;

    /// homes.rs 的 `HIGH` 从这里起；头一次开程序就排在最前面的那些系统库都在这么大一段里
    const PLACE: std::ops::Range<u64> = 0x7ff0_0000_0000..0x7ff0_0400_0000;
    /// 重开过几回。占着的要是每回都在，几回以后照旧跑
    const TRIED: &str = "KEAINIE_BASE_MOVED";
    const ENOUGH: u32 = 4;
    /// <mach/vm_region.h>
    const VM_REGION_BASIC_INFO_64: libc::c_int = 9;
    const VM_REGION_BASIC_INFO_COUNT_64: usize = 9;

    unsafe extern "C" {
        /// <mach/mach_init.h>
        static mach_task_self_: libc::c_uint;
        /// <mach/mach_vm.h>：`at` 所在的、没有就是它后面头一段有人用着的，从哪里起、多大
        fn mach_vm_region(
            target: libc::c_uint,
            at: *mut u64,
            size: *mut u64,
            flavor: libc::c_int,
            info: *mut libc::c_int,
            count: *mut libc::c_uint,
            object: *mut libc::c_uint,
        ) -> libc::c_int;
    }

    fn taken() -> bool {
        let (mut at, mut size, mut object) = (PLACE.start, 0, 0);
        let (mut info, mut count) = ([0; VM_REGION_BASIC_INFO_COUNT_64], VM_REGION_BASIC_INFO_COUNT_64 as u32);
        // 安全：都是自己的变量，count 说的是 info 有几个 int
        let failed = unsafe {
            mach_vm_region(
                mach_task_self_,
                &mut at,
                &mut size,
                VM_REGION_BASIC_INFO_64,
                info.as_mut_ptr(),
                &mut count,
                &mut object,
            )
        };
        failed == 0 && at < PLACE.end
    }

    /// 空着就占住，免得装底座自己的库时又给 `malloc` 拿走。答占了哪里、多大
    fn keep() -> Option<(usize, usize)> {
        let (at, size) = (PLACE.start as usize, (PLACE.end - PLACE.start) as usize);
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_NORESERVE;
        // 安全：没带 MAP_FIXED，只会给空着的地方；给了别处就还回去
        let got = unsafe { libc::mmap(at as *mut _, size, libc::PROT_NONE, flags, -1, 0) };
        if got as usize != at {
            if got != libc::MAP_FAILED {
                // 安全：刚拿的，没人用
                unsafe { libc::munmap(got, size) };
            }
            return None;
        }
        Some((at, size))
    }

    pub fn unless_the_place_is_free() -> Option<(usize, usize)> {
        let tried = std::env::var(TRIED).ok().and_then(|tried| tried.parse().ok()).unwrap_or(0);
        if tried < ENOUGH && taken() {
            if let Ok(me) = std::env::current_exe() {
                let mut arguments = std::env::args_os();
                let mut again = std::process::Command::new(me);
                if let Some(name) = arguments.next() {
                    again.arg0(name);
                }
                // 换不成的照旧跑：这个进程自己没事，只是和别人不在一处
                let _ = again.args(arguments).env(TRIED, (tried + 1).to_string()).exec();
            }
        }
        if tried > 0 {
            std::env::remove_var(TRIED);
        }
        keep()
    }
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
        let key = if resources.join("program").exists() { "shell.open_again" } else { "shell.program_gone" };
        let name = std::ffi::CString::new(me.file_name().unwrap_or_default().as_encoded_bytes()).unwrap_or_default();
        let message = crate::texts::say!(key);
        eprintln!("{message}");
        if std::env::var_os("KEAINIE_BASE_HEADLESS").is_some() {
            return;
        }
        if std::ffi::CString::new(message).ok().and_then(|s| tell(&name, &s)).is_none() {
            eprintln!("{}", crate::texts::say!("base.notice_failed"));
        }
    }

    /// 苹果 CFUserNotificationDisplayNotice：进程结束后仍可显示。打不开 dylib 时也能用内置语言文件。
    fn tell(name: &CStr, message: &CStr) -> Option<()> {
        const UTF8: u32 = 0x0800_0100;
        let framework = c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
        // 安全：路径、名字都以 0 结尾；几个函数的签名照 CoreFoundation 的头文件；拿到的几个对象到进程结束都不放，不会先没了
        unsafe {
            let library = libc::dlopen(framework.as_ptr(), libc::RTLD_NOW);
            let find = |name: &CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|found| !found.is_null());
            let string: extern "C" fn(Ref, *const c_char, u32) -> Ref =
                std::mem::transmute(find(c"CFStringCreateWithCString")?);
            let notice: extern "C" fn(f64, u64, Ref, Ref, Ref, Ref, Ref, Ref) -> i32 =
                std::mem::transmute(find(c"CFUserNotificationDisplayNotice")?);
            let none = std::ptr::null();
            let (title, text) = (string(none, name.as_ptr(), UTF8), string(none, message.as_ptr(), UTF8));
            if title.is_null() || text.is_null() {
                return None;
            }
            notice(0.0, 1, none, none, none, title, text, none);
        }
        Some(())
    }
}

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() -> std::process::ExitCode {
    eprintln!("{}", texts::say!("base.arch"));
    126.into()
}
