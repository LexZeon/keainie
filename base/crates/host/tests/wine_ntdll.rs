// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把借来当脚手架的 ntdll.dll（Keainie Wine 的）映射进来，执行里面几个不靠系统调用、不看线程数据块的函数。
//! 进程里没有 Wine 的 unix 侧代码，也没有 wineserver。由 scripts/check-base.sh 核对 sha256 后用 KEAINIE_BASE_NTDLL 传进来。
#![cfg(target_arch = "x86_64")]

use base_host::calls::Arguments;
use base_host::{Module, Process, Thread};
use std::ffi::c_void;

/// 这里的 Windows 代码都不做系统调用
fn no_calls(number: u32, _: Arguments) -> u32 {
    panic!("没想到有系统调用 {number:#x}")
}

unsafe extern "win64" fn descending(a: *const c_void, b: *const c_void) -> i32 {
    let (a, b) = unsafe { (*a.cast::<i32>(), *b.cast::<i32>()) };
    b.cmp(&a) as i32
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn plain_ntdll_functions_run() {
    let file = std::fs::read(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).unwrap();
    let module = Module::map(&file).unwrap();
    let find = |name: &str| module.export(name).unwrap().unwrap_or_else(|| panic!("没有导出 {name}"));

    // 原型见微软公开文档：C 运行时的 strlen、qsort，wdm 的 RtlCompareMemory（返回从头开始相同的字节数）
    type Strlen = unsafe extern "win64" fn(*const u8) -> usize;
    type CompareMemory = unsafe extern "win64" fn(*const u8, *const u8, usize) -> usize;
    type Compare = unsafe extern "win64" fn(*const c_void, *const c_void) -> i32;
    type Qsort = unsafe extern "win64" fn(*mut c_void, usize, usize, Compare);
    unsafe {
        let strlen: Strlen = std::mem::transmute(find("strlen"));
        assert_eq!((strlen(c"".as_ptr().cast()), strlen(c"keainie".as_ptr().cast())), (0, 7));

        let compare: CompareMemory = std::mem::transmute(find("RtlCompareMemory"));
        assert_eq!(compare(b"abcdef".as_ptr(), b"abcxef".as_ptr(), 6), 3);

        // ntdll 的代码反过来调用底座的比较函数
        let qsort: Qsort = std::mem::transmute(find("qsort"));
        let mut numbers: Vec<i32> = (0..10_000).map(|i| (i * 7919) % 10_007).collect();
        let mut want = numbers.clone();
        want.sort_by(|a, b| b.cmp(a));
        qsort(numbers.as_mut_ptr().cast(), numbers.len(), 4, descending);
        assert!(numbers == want);
    }
}

/// 出错代码（LastError）存在线程数据块里：每条线程各有一份，存进去的读得回来。
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn last_error_is_kept_per_thread() {
    let file = std::fs::read(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).unwrap();
    let module = Module::map(&file).unwrap();
    let find = |name: &str| module.export(name).unwrap().unwrap_or_else(|| panic!("没有导出 {name}"));
    // 公开文档：SetLastError、GetLastError；RtlGetCurrentPeb 返回 PEB 的地址
    type Set = unsafe extern "win64" fn(u32);
    type Get = unsafe extern "win64" fn() -> u32;
    type Peb = unsafe extern "win64" fn() -> *const u8;
    let (set, get, peb) = unsafe {
        (
            std::mem::transmute::<*const c_void, Set>(find("RtlSetLastWin32Error")),
            std::mem::transmute::<*const c_void, Get>(find("RtlGetLastWin32Error")),
            std::mem::transmute::<*const c_void, Peb>(find("RtlGetCurrentPeb")),
        )
    };
    let process = Process::new(no_calls).unwrap();
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|s| {
        for n in 1..=4u32 {
            let (process, barrier) = (&process, &barrier);
            s.spawn(move || {
                let thread = Thread::new(process).unwrap();
                assert_eq!(thread.windows(|| unsafe { get() }), 0);
                for round in 0..1000 {
                    thread.windows(|| unsafe { set(n * 10_000 + round) });
                    if round % 100 == 0 {
                        barrier.wait(); // 四条线程都写完了再读
                    }
                    assert_eq!(thread.windows(|| unsafe { (get(), peb()) }), (n * 10_000 + round, process.peb()));
                }
            });
        }
    });
}

/// 窗口那些系统调用的编号在 win32u.dll 里，入口和 ntdll.dll 的一个样（ADR 0214「后来」）：不装进内存，从文件读得出来，
/// 编号都在 0x1000 以上、和 ntdll.dll 的不撞，建窗口的那个在里面。
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn window_calls_are_numbered_in_win32u() {
    let ntdll = std::path::PathBuf::from(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
    let base = base_nt::numbers::read_file(&std::fs::read(&ntdll).unwrap()).unwrap();
    let windows = base_nt::numbers::read_file(&std::fs::read(ntdll.with_file_name("win32u.dll")).unwrap()).unwrap();
    assert!(windows.len() > 500, "只读到 {} 个", windows.len());
    assert!(windows.keys().all(|n| *n >= 0x1000), "{:?}", windows.first_key_value());
    assert!(windows.keys().all(|n| !base.contains_key(n)));
    assert!(windows.values().any(|name| name == "NtUserCreateWindowEx"));
    // Window/bits_app_id：calls.rs 还接 Wine 的两项 AppUserModelID 扩展，旧运行时可以没有。
    let extras = [
        "__wine_get_current_process_explicit_app_user_model_id",
        "__wine_set_current_process_explicit_app_user_model_id",
    ];
    assert!(windows.values().all(|name| name.starts_with("Nt") || extras.contains(&name.as_str())));
}
