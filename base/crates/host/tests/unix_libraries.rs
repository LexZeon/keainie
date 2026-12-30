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

/// fixture.so 3 号的参数块（unix/fixture_so.rs）
#[repr(C)]
#[derive(Default, Debug)]
struct Bridge {
    event: u64,
    wait: u32,
    delay: u32,
    counter: i64,
    frequency: i64,
    allocate: u32,
    free: u32,
    allocated: u64,
    teb: u64,
    create: u32,
    disposition: u32,
    set: u32,
    query: u32,
    value: u32,
    close: u32,
}

/// fixture.so 4 号的参数块
#[repr(C)]
#[derive(Default, Debug)]
struct Debug {
    header: i32,
    flags: u8,
    copied: u8,
    output: i32,
}

/// fixture_so.rs 的 `Strings`
#[repr(C)]
#[derive(Debug, Default)]
struct Strings {
    wide: [u16; 8],
    wide_count: u32,
    strict: i32,
    loose: i32,
    narrow: [u8; 8],
    same: i32,
    first_three: i32,
}

/// fixture_so.rs 的 `UnixName`
#[repr(C)]
struct UnixName {
    dos: *const u16,
    disposition: u32,
    status: u32,
    length: u32,
    path: [u8; 512],
}

/// 替身转给底座的（unix/ntdll_calls.rs）：除了 NtCurrentTeb、ntdll_get_unix_file_name、RtlSetLastWin32Error（底座在 unix.rs 单独接），
/// 每一个底座都要有自己的系统调用，不然编号对上了也没人答
#[test]
fn every_call_of_the_stand_in_has_an_answer() {
    assert!(base_host::unix_libraries::STAND_IN_CALLS.len() >= 9);
    for name in base_host::unix_libraries::STAND_IN_CALLS {
        let special = ["NtCurrentTeb", "ntdll_get_unix_file_name", "RtlSetLastWin32Error"].contains(name);
        assert!(special || TestCalls::named(name).is_some(), "底座没有 {name}");
    }
}

#[test]
fn a_dll_gets_the_functions_of_its_unix_library() {
    let calls = Arc::new(TestCalls::new(Alone, MacPages::without_low()));
    calls.serve_mac_side();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("unix-libraries-{}", std::process::id()));
    let (windows, unix) = folders(&root);
    std::fs::create_dir_all(&unix).unwrap();
    std::fs::copy(concat!(env!("OUT_DIR"), "/fixture.so"), unix.join("fixture.so")).unwrap();
    // 运行时自己的 dll 文件夹：旁边的 unix 库里，底座顶替了的那几个（Wine 的内核、窗口、Mac 驱动 unix 那一半）不装也不试，别的照装（ADR 0263）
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

    // 3 号：unix 库经替身调底座的一串系统调用。这条测试线程不是底座开的：没有 TEB，NtCurrentTeb 答 0
    let unset = new_event(&calls);
    let mut bridge = Bridge { event: unset as u64, ..Bridge::default() };
    assert_eq!(calls.unix_call(library, 3, (&raw mut bridge) as u64), Status::SUCCESS.0);
    assert_eq!(bridge.wait, Status::TIMEOUT.0, "{bridge:?}");
    assert_eq!(bridge.delay, Status::SUCCESS.0, "{bridge:?}");
    assert!(bridge.counter > 0 && bridge.frequency > 0, "{bridge:?}");
    assert_eq!((bridge.allocate, bridge.free), (0, 0), "{bridge:?}");
    assert_ne!(bridge.allocated, 0);
    assert_eq!(bridge.teb, 0);
    // 第 7 个参数（x86_64 上在栈上）也带过去了：新建的键答 REG_CREATED_NEW_KEY
    assert_eq!((bridge.create, bridge.disposition), (0, 1), "{bridge:?}");
    assert_eq!((bridge.set, bridge.query, bridge.value, bridge.close), (0, 0, 0x1234_5678, 0), "{bridge:?}");
    // 在底座开的线程上：NtCurrentTeb 答这条线程的 TEB；事件触发了不用等；键已经有了答 REG_OPENED_EXISTING_KEY
    let thread = Arc::new(base_nt::thread::Thread::new(0));
    thread.set_teb(0x7_1234_0000);
    let entered = thread.enter();
    let mut bridge = Bridge { event: event as u64, ..Bridge::default() };
    assert_eq!(calls.unix_call(library, 3, (&raw mut bridge) as u64), Status::SUCCESS.0);
    drop(entered);
    assert_eq!((bridge.wait, bridge.teb, bridge.disposition), (0, 0x7_1234_0000, 2), "{bridge:?}");
    // 4 号：Wine 打日志的几个函数。没开 KEAINIE_BASE_VERBOSE、WINEDEBUG 时什么都不打：头答 -1，频道记成全关
    if std::env::var_os("KEAINIE_BASE_VERBOSE").is_none() && std::env::var_os("WINEDEBUG").is_none() {
        let mut debug = Debug::default();
        assert_eq!(calls.unix_call(library, 4, (&raw mut debug) as u64), Status::SUCCESS.0);
        assert_eq!((debug.header, debug.flags, debug.copied, debug.output), (-1, 0, 1, 0), "{debug:?}");
    }
    // 5 号：替身里的字符串小函数（ADR 0266）。Mac 给的分解的「Café」合成 4 个字；落单的代理项严格换 -1、不严格 4 个字节
    let mut strings = Strings::default();
    assert_eq!(calls.unix_call(library, 5, (&raw mut strings) as u64), Status::SUCCESS.0);
    let cafe: Vec<u16> = "Café".encode_utf16().collect();
    assert_eq!((&strings.wide[..strings.wide_count as usize], strings.strict, strings.loose), (cafe.as_slice(), -1, 4));
    assert_eq!((&strings.narrow[..4], strings.same, strings.first_three), (&b"A\xef\xbf\xbd"[..], 0, 0), "{strings:?}");
    // 6 号：经替身问 Windows 路径在 Mac 上是哪儿（ADR 0270）。找到了给路径；只缺最后一段，FILE_OPEN_IF 答 C000000F 也给路径，
    // FILE_OPEN 答 C0000034 不给
    let c = root.join("c");
    std::fs::create_dir_all(c.join("Windows")).unwrap();
    calls.drives.set(b'C', c.clone());
    let unix_name = |dos: &str, disposition: u32| {
        let dos: Vec<u16> = dos.encode_utf16().chain([0]).collect();
        let mut name = UnixName { dos: dos.as_ptr(), disposition, status: 0, length: 0, path: [0; 512] };
        assert_eq!(calls.unix_call(library, 6, (&raw mut name) as u64), Status::SUCCESS.0);
        (name.status, String::from_utf8_lossy(&name.path[..name.length as usize]).into_owned())
    };
    let shown = |path: PathBuf| path.to_string_lossy().into_owned();
    assert_eq!(unix_name(r"C:\Windows", 1), (0, shown(c.join("Windows"))));
    assert_eq!(unix_name(r"C:\Windows\new.txt", 3), (0xC000_000F, shown(c.join("Windows").join("new.txt"))));
    assert_eq!(unix_name(r"C:\Windows\new.txt", 1), (0xC000_0034, String::new()));

    // 运行时自己的 unix 库也装（声音驱动这些底座没有顶替），和别人的一样
    let (status, from_runtime) = ask(&calls, map(&calls, &runtime.join("fixture.dll")), 8);
    assert_eq!(status, Status::SUCCESS);
    let mut add = Add { a: 5, b: 6, sum: 0 };
    assert_eq!(calls.unix_call(from_runtime, 0, (&raw mut add) as u64), Status::SUCCESS.0);
    assert_eq!(add.sum, 11);
    // 底座顶替了的那几个（Wine 的内核、窗口、Mac 驱动 unix 那一半）不装，也不试
    for name in ["ntdll", "win32u", "winemac"] {
        std::fs::copy(concat!(env!("OUT_DIR"), "/fixture.so"), runtime_unix.join(format!("{name}.so"))).unwrap();
        let image = map(&calls, &runtime.join(format!("{name}.dll")));
        assert_eq!(ask(&calls, image, 8).0, Status::DLL_NOT_FOUND, "{name}");
    }
    // 要替身 ntdll.so 里没有的函数：不装（装到一半才发现缺）。把一个导入的名字改掉一个字母
    let bytes = std::fs::read(concat!(env!("OUT_DIR"), "/fixture.so")).unwrap();
    let (from, to) = (b"_NtClose\0".as_slice(), b"_NtClosX\0".as_slice());
    let mut changed = bytes.clone();
    let mut found = 0;
    for at in 0..changed.len().saturating_sub(from.len()) {
        if &changed[at..at + from.len()] == from {
            changed[at..at + to.len()].copy_from_slice(to);
            found += 1;
        }
    }
    assert!(found >= 1, "fixture.so 里找不到 _NtClose");
    std::fs::write(unix.join("missing.so"), changed).unwrap();
    assert_eq!(ask(&calls, map(&calls, &windows.join("missing.dll")), 8).0, Status::DLL_NOT_FOUND);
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

/// ADR 0266。还没换过非 ASCII 的字，装替身本身不用 CoreFoundation。
#[test]
fn stand_in_does_not_link_the_normalizer() -> Result<(), String> {
    let path = Path::new(env!("OUT_DIR")).join("ntdll.so");
    let needs = base_host::unix_libraries::needs(&path)?;
    assert!(!needs.libraries.iter().any(|name| name.contains("CoreFoundation")), "{needs:?}");
    Ok(())
}
