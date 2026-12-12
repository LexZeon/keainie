// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座第一次真的执行 Windows 代码：把 crates/pe/tests/fixture.c 编成的 dll 映射进来，调用它导出的函数。
//! 只有 x86_64 进程能跑（scripts/check-base.sh 用 --target x86_64-apple-darwin 跑，经 Rosetta）。
#![cfg(target_arch = "x86_64")]

use base_host::Module;
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;

/// 没装 mingw-w64 时返回 None 并说明；CI 里设了 KEAINIE_BASE_REQUIRE_MINGW，缺了就失败。
fn fixture(who: &str) -> Option<Vec<u8>> {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("host-{who}.dll"));
    let result = Command::new("x86_64-w64-mingw32-gcc")
        .args(["-O2", "-shared", "-nostdlib", "-ffreestanding", "-Wl,-e,entry", "-Wl,--no-insert-timestamp", "-o"])
        .arg(&out)
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../pe/tests/fixture.c"))
        .status();
    match result {
        Ok(status) => {
            assert!(status.success(), "编译测试用的 dll 失败");
            Some(std::fs::read(&out).unwrap())
        }
        Err(e) if std::env::var_os("KEAINIE_BASE_REQUIRE_MINGW").is_none() => {
            eprintln!("跳过：没有 x86_64-w64-mingw32-gcc（brew install mingw-w64）：{e}");
            None
        }
        Err(e) => panic!("没有 x86_64-w64-mingw32-gcc：{e}"),
    }
}

fn function(module: &Module, name: &str) -> *const c_void {
    module.export(name).unwrap().unwrap_or_else(|| panic!("没有导出 {name}"))
}

#[test]
fn windows_functions_run_and_return_what_they_should() {
    let Some(file) = fixture("run") else { return };
    // 两份同时在：各有各的地址和数据
    let (a, b) = (Module::map(&file).unwrap(), Module::map(&file).unwrap());
    for module in [&a, &b] {
        assert_eq!(module.base() as usize % 0x10000, 0, "Windows 按 64 KB 分地址（align64k 题）");
    }
    assert_ne!(a.base(), b.base());

    for module in [&a, &b] {
        type Entry = unsafe extern "win64" fn(*const c_void, u32, *const c_void) -> i32;
        type AddOne = unsafe extern "win64" fn(i32) -> i32;
        type Mix = unsafe extern "win64" fn(i32, f64, i64, f32, i32, f64, i16) -> f64;
        // 安全：类型照 fixture.c 的声明写，映像在 module 活着时一直在
        unsafe {
            let entry: Entry = std::mem::transmute(module.entry_point().unwrap());
            assert_eq!(entry(module.base().cast(), 1, std::ptr::null()), 1);
            assert_eq!(entry(std::ptr::null(), 1, std::ptr::null()), 0);

            let add_one: AddOne = std::mem::transmute(function(module, "add_one"));
            // 偶数走 twice、"alpha"，奇数走 thrice、"beta"：经过重定位过的函数表和字符串表
            assert_eq!(add_one(4), 8 + 1 + i32::from(b'a'));
            assert_eq!(add_one(5), 15 + 2 + i32::from(b'b'));

            let mix: Mix = std::mem::transmute(function(module, "mix"));
            let want = 1.0 + 2.5 * 2.0 - 3.0 * 3.0 + 4.25 * 4.0 + 5.0 * 5.0 + 6.5 * 6.0 - 7.0 * 7.0;
            assert_eq!(mix(1, 2.5, -3, 4.25, 5, 6.5, -7), want);
        }
    }
}

#[test]
fn windows_code_can_call_back_into_the_host() {
    unsafe extern "win64" fn host(a: i32, b: i64, c: i32, d: i64, e: i32, f: i64, g: i32) -> i64 {
        // 打印会走 Mac 自己的代码，看来回切换以后它还正常
        println!("从 Windows 代码里调回来了：{a} {b} {c} {d} {e} {f} {g}");
        i64::from(a) + b * 10 + i64::from(c) * 100 + d + i64::from(e) * 1000 + f * 10_000 + i64::from(g) * 100_000
    }
    type Host = unsafe extern "win64" fn(i32, i64, i32, i64, i32, i64, i32) -> i64;
    type CallBack = unsafe extern "win64" fn(Host, i32) -> i64;
    let Some(file) = fixture("callback") else { return };
    let module = Module::map(&file).unwrap();
    // 安全：类型照 fixture.c 的声明写
    let call_back: CallBack = unsafe { std::mem::transmute(function(&module, "call_back")) };
    for x in 0..1000 {
        let want = i64::from(x) - 20 + 300 + (1 << 40) + 5000 - 60_000 + 700_000;
        assert_eq!(unsafe { call_back(host, x) }, want + i64::from(x));
    }
}

/// 在子进程里碰一下某个地址，返回让它结束的信号（0 是没事）
fn signal_from(touch: impl FnOnce()) -> i32 {
    // 安全：子进程只碰一个地址就 _exit，不分配内存、不碰锁
    unsafe {
        match libc::fork() {
            -1 => panic!("fork：{}", std::io::Error::last_os_error()),
            0 => {
                libc::signal(libc::SIGSEGV, libc::SIG_DFL);
                libc::signal(libc::SIGBUS, libc::SIG_DFL);
                touch();
                libc::_exit(0)
            }
            pid => {
                let mut status = 0;
                assert_eq!(libc::waitpid(pid, &mut status, 0), pid);
                if libc::WIFSIGNALED(status) {
                    libc::WTERMSIG(status)
                } else {
                    libc::WEXITSTATUS(status)
                }
            }
        }
    }
}

#[test]
fn each_section_has_only_the_access_it_asks_for() {
    let Some(file) = fixture("access") else { return };
    let module = Module::map(&file).unwrap();
    let code = function(&module, "add_one") as *mut u8;
    let data = function(&module, "zeroed") as *mut u8;
    let header = module.base().cast_mut();
    let write = |p: *mut u8| signal_from(|| unsafe { p.write_volatile(1) });
    let run = |p: *mut u8| {
        signal_from(|| {
            let f: unsafe extern "win64" fn(i32) -> i32 = unsafe { std::mem::transmute(p) };
            let _ = unsafe { f(0) };
        })
    };
    let stopped = |s: i32| s == libc::SIGSEGV || s == libc::SIGBUS;
    assert!(stopped(write(code)), "代码不能写");
    assert!(stopped(write(header)), "文件头不能写");
    assert!(stopped(run(data)), "数据不能执行");
    assert_eq!((write(data), run(code)), (0, 0));

    type Writes = unsafe extern "win64" fn(i32) -> i32;
    let writes: Writes = unsafe { std::mem::transmute(function(&module, "writes")) };
    assert_eq!(unsafe { (writes(40), writes(2)) }, (40, 42));
}

#[test]
fn unmapped_memory_is_gone_and_damaged_files_do_not_leak() {
    let Some(file) = fixture("unmap") else { return };
    let module = Module::map(&file).unwrap();
    let base = module.base();
    let read = || {
        let _ = unsafe { base.read_volatile() };
    };
    assert_eq!(signal_from(read), 0);
    drop(module);
    let gone = signal_from(read);
    assert!(gone == libc::SIGSEGV || gone == libc::SIGBUS, "放掉以后还能读：{gone}");
    assert!(Module::map(&file[..file.len() / 2]).is_err());
    assert!(Module::map(b"MZ").is_err());
}
