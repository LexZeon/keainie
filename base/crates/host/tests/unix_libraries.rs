// SPDX-License-Identifier: LGPL-2.1-or-later
//! 别的 dll 的 unix 库（ADR 0235）：Wine 的 dll 拿自己的映像地址问 `NtQueryVirtualMemory` 的 1000 类，底座装上旁边
//! `<处理器>-unix` 文件夹里同名的 `.so`，答它的函数表；以后带着这个数调 unix 调用，底座照表调过去。
//! 测试用的 unix 库是 build.rs 编的 `fixture.so`（crates/host/unix/fixture_so.rs），链接替身 `ntdll.so`。
//! 不执行 Windows 代码，映像只映射不运行，arm64 上也能测。
#![cfg(target_os = "macos")]

use base_host::calls::{Arguments, Calls};
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_nt::handles::Handle;
use base_nt::process::{self, ThisProcess};
use base_nt::{Host, Status};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

type TestCalls = Calls<TestHost, Alone>;

/// Wine 放 dll 和 unix 库的两个文件夹，按这台 Mac 的处理器起名（x86_64-windows、x86_64-unix）
fn folders(root: &Path) -> (PathBuf, PathBuf) {
    let arch = std::env::consts::ARCH;
    (root.join(format!("{arch}-windows")), root.join(format!("{arch}-unix")))
}

/// 一个 64 位的小 dll（和 tests/images.rs 的一样），能挪。照文档「PE Format」拼。
fn small_dll() -> Vec<u8> {
    let base = 0x7_0000_0000u64;
    let mut pe = vec![0u8; 0x600];
    let mut put = |at: usize, value: &[u8]| pe[at..at + value.len()].copy_from_slice(value);
    put(0, b"MZ");
    put(0x3c, &0x80u32.to_le_bytes());
    put(0x80, b"PE\0\0");
    let (coff, opt) = (0x84, 0x98);
    put(coff, &0x8664u16.to_le_bytes());
    put(coff + 2, &2u16.to_le_bytes());
    put(coff + 16, &0xf0u16.to_le_bytes());
    put(coff + 18, &0x2022u16.to_le_bytes());
    put(opt, &0x20bu16.to_le_bytes());
    put(opt + 24, &base.to_le_bytes());
    for (at, value) in [(32, 0x1000u32), (36, 0x200), (56, 0x3000), (60, 0x200), (108, 16)] {
        put(opt + at, &value.to_le_bytes());
    }
    put(opt + 68, &3u16.to_le_bytes());
    put(opt + 70, &0x40u16.to_le_bytes());
    put(opt + 112 + 5 * 8, &[0x00, 0x20, 0, 0, 12, 0, 0, 0]);
    let table = opt + 0xf0;
    for (i, (rva, file, flags)) in
        [(0x1000u32, 0x200u32, 0x6000_0020u32), (0x2000, 0x400, 0x4200_0040)].iter().enumerate()
    {
        let at = table + i * 40;
        put(at, b".s");
        for (field, value) in [(8, 0x10u32), (12, *rva), (16, 0x200), (20, *file), (36, *flags)] {
            put(at + field, &value.to_le_bytes());
        }
    }
    put(0x200, &(base + 0x1000).to_le_bytes());
    put(0x400, &[0x00, 0x10, 0, 0, 12, 0, 0, 0, 0x00, 0xa0, 0x00, 0x00]);
    pe
}

/// 把 dll 放到 `at`，映射进来，返回映像的开头
fn map(calls: &TestCalls, at: &Path) -> u64 {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, small_dll()).unwrap();
    calls.map_image(std::fs::File::open(at).unwrap()).unwrap().0.start
}

fn call(calls: &TestCalls, name: &str, arguments: &[u64]) -> Status {
    let handler = TestCalls::named(name).unwrap();
    handler(calls, &unsafe { Arguments::new(arguments.as_ptr()) })
}

/// 拿映像的开头问 1000 类，`length` 是答案的地方多大（Wine 要正好 8 个字节）
fn ask(calls: &TestCalls, image: u64, length: u64) -> (Status, u64) {
    let mut answer = 0u64;
    let status = call(calls, "NtQueryVirtualMemory", &[u64::MAX, image, 1000, &raw mut answer as u64, length, 0]);
    (status, answer)
}

fn new_event(calls: &TestCalls) -> Handle {
    let mut handle: Handle = 0;
    // 手动复位的事件，开始时没触发
    let status = call(calls, "NtCreateEvent", &[&raw mut handle as u64, 0x001f_0003, 0, 0, 0]);
    assert_eq!(status, Status::SUCCESS);
    handle
}

/// 再触发一次，答原来触发了没有
fn was_set(calls: &TestCalls, event: Handle) -> bool {
    let mut previous = -1i32;
    assert_eq!(call(calls, "NtSetEvent", &[event as u64, &raw mut previous as u64]), Status::SUCCESS);
    previous == 1
}

#[repr(C)]
struct Add {
    a: u64,
    b: u64,
    sum: u64,
}

#[test]
fn a_dll_gets_the_functions_of_its_unix_library() {
    let calls = Arc::new(TestCalls::new(Alone, MacPages::without_low()));
    calls.serve_mac_side();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("unix-libraries-{}", std::process::id()));
    let (windows, unix) = folders(&root);
    std::fs::create_dir_all(&unix).unwrap();
    std::fs::copy(concat!(env!("OUT_DIR"), "/fixture.so"), unix.join("fixture.so")).unwrap();
    // 运行时自己的 dll 文件夹：旁边的 unix 库是 Wine 自己 unix 那一半的，底座顶替了它们，不装（也不试）
    let (runtime, runtime_unix) = folders(&root.join("runtime"));
    std::fs::create_dir_all(&runtime_unix).unwrap();
    std::fs::copy(concat!(env!("OUT_DIR"), "/fixture.so"), runtime_unix.join("fixture.so")).unwrap();
    // 经过符号链接告诉它，放 dll 的文件夹这时还没有：映像的路径是解开了的真路径，照样要认得（CI 的目录里有符号链接，以前在那里认不出）
    let link = root.join("link");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    calls.set_runtime_folder(&link.join("runtime").join(runtime.file_name().unwrap()));

    let image = map(&calls, &windows.join("fixture.dll"));
    let (status, library) = ask(&calls, image, 8);
    assert_eq!(status, Status::SUCCESS);
    assert_ne!(library, 0);
    // 再问还是同一张表，不再装一次
    assert_eq!(ask(&calls, image, 8), (Status::SUCCESS, library));
    // 答案的地方不是正好 8 个字节（Wine 的 unixlib_handle_t）
    assert_eq!(ask(&calls, image, 4).0, Status::INFO_LENGTH_MISMATCH);
    assert_eq!(ask(&calls, image, 16).0, Status::INFO_LENGTH_MISMATCH);
    // 要拿映像的开头问，映像中间的不算（Wine 的 get_builtin_unix_funcs 也是）
    assert_eq!(ask(&calls, image + 0x1000, 8).0, Status::DLL_NOT_FOUND);

    // 0 号：两个数加起来
    let mut add = Add { a: 3, b: 4, sum: 0 };
    assert_eq!(calls.unix_call(library, 0, (&raw mut add) as u64), Status::SUCCESS.0);
    assert_eq!(add.sum, 7);
    // 1 号空着（表里是空指针）：不调，说没做。后面的照样能调
    assert_eq!(calls.unix_call(library, 1, 0), Status::NOT_IMPLEMENTED.0);
    // 2 号：unix 库经替身 ntdll.so 调回底座的 NtSetEvent
    let event = new_event(&calls);
    assert_eq!(calls.unix_call(library, 2, (&raw const event) as u64), Status::SUCCESS.0);
    assert!(was_set(&calls, event), "unix 库触发了事件");
    // 别的 Mac 线程上也行（DXMT 从 Metal 的线程上调）
    let other = new_event(&calls);
    let from = std::thread::scope(|s| s.spawn(|| calls.unix_call(library, 2, (&raw const other) as u64)).join());
    assert_eq!(from.unwrap(), Status::SUCCESS.0);
    assert!(was_set(&calls, other));
    // 表外面的编号不调，说没做
    assert_eq!(calls.unix_call(library, 0x1000_0000, 0), Status::NOT_IMPLEMENTED.0);
    // 不是给出去过的数：照旧不认得
    assert_eq!(calls.unix_call(library ^ 0x10, 0, 0), Status::NOT_IMPLEMENTED.0);

    // 运行时自己的：答找不到 dll
    assert_eq!(ask(&calls, map(&calls, &runtime.join("fixture.dll")), 8).0, Status::DLL_NOT_FOUND);
    // 旁边没有同名的 .so：和 Wine 一样说找不到 dll
    assert_eq!(ask(&calls, map(&calls, &windows.join("lonely.dll")), 8).0, Status::DLL_NOT_FOUND);
    // 不在 <处理器>-windows 文件夹里
    let elsewhere = map(&calls, &root.join("elsewhere").join("fixture.dll"));
    assert_eq!(ask(&calls, elsewhere, 8).0, Status::DLL_NOT_FOUND);
    // .so 里没有函数表：Wine 答 STATUS_ENTRYPOINT_NOT_FOUND
    std::fs::copy(concat!(env!("OUT_DIR"), "/winemac.so"), unix.join("plain.so")).unwrap();
    assert_eq!(ask(&calls, map(&calls, &windows.join("plain.dll")), 8).0, Status::ENTRYPOINT_NOT_FOUND);
    // 不是映像：程序自己申请的内存
    let (mut at, mut size) = (0u64, 0x1000u64);
    let status =
        call(&calls, "NtAllocateVirtualMemory", &[u64::MAX, &raw mut at as u64, 0, &raw mut size as u64, 0x3000, 4]);
    assert_eq!(status, Status::SUCCESS);
    assert_eq!(ask(&calls, at, 8).0, Status::DLL_NOT_FOUND);

    std::fs::remove_dir_all(&root).unwrap();
}
