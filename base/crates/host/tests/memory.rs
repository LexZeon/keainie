// SPDX-License-Identifier: LGPL-2.1-or-later
//! 坏地址要查得出来；不归我们管的崩溃要照样崩。
#![cfg(target_os = "macos")]

use base_host::files::{self, MacFile};
use base_host::memory::{help_with, ProgramMemory};
use base_host::pages::{MacPages, MacSource};
use base_nt::handles::Handles;
use base_nt::image::Images;
use base_nt::section::{self, Create, Section};
use base_nt::space::{MapView, Space, PAGE, PAGE_READWRITE, PAGE_WRITECOPY};
use base_nt::{process, Host, Memory, Object, Status};
use std::os::unix::process::ExitStatusExt;
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

/// 三页：能读能写、只读、不许碰。返回开头和一页多大。
fn three_pages() -> (u64, u64) {
    unsafe {
        let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
        let start = libc::mmap(std::ptr::null_mut(), page * 3, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
        assert_ne!(start, libc::MAP_FAILED);
        start.cast::<u8>().write_bytes(7, page * 2);
        assert_eq!(libc::mprotect(start.add(page), page, libc::PROT_READ), 0);
        assert_eq!(libc::mprotect(start.add(page * 2), page, libc::PROT_NONE), 0);
        (start as u64, page as u64)
    }
}

#[test]
fn bad_addresses_are_found() {
    let (start, page) = three_pages();
    let memory = ProgramMemory::new();
    let (read_only, none) = (start + page, start + page * 2);
    for (at, len, read, write) in [
        (start, page, true, true),
        (start, page + 1, true, false),
        (start, page * 2, true, false),
        (start, page * 2 + 1, false, false),
        (read_only - 1, 1, true, true),
        (read_only - 1, 2, true, false),
        (none - 1, 1, true, false),
        (none - 1, 2, false, false),
        (none, 1, false, false),
        (none, 0, true, true),
        (0, 1, false, false),
        (0, 0, true, true),
        (8, 8, false, false),
        (u64::MAX, 1, false, false),
        (u64::MAX - 3, 8, false, false),
        (start, usize::MAX as u64, false, false),
    ] {
        assert_eq!(memory.can_read(at, len as usize), read, "读 {at:#x} {len:#x}");
        assert_eq!(memory.can_write(at, len as usize), write, "写 {at:#x} {len:#x}");
    }
    assert_eq!(memory.read_i64(read_only - 4), Some(0x0707_0707_0707_0707));
    assert_eq!(memory.read_i64(none - 8), Some(0x0707_0707_0707_0707));
    assert_eq!([none - 4, none, 0, 8].map(|at| memory.read_i64(at)), [None; 4]);
    // 问能不能写，不能把内容改了
    assert!(unsafe { std::slice::from_raw_parts(start as *const u8, page as usize * 2) }.iter().all(|b| *b == 7));
}

const CRASH: &str = "KEAINIE_BASE_CRASH";

#[test]
#[ignore = "不是测试：下面那个测试拿它当会崩的子进程"]
fn crash_on_purpose() {
    if std::env::var_os(CRASH).is_some() {
        let (start, page) = three_pages();
        let memory = ProgramMemory::new();
        assert!(!memory.can_read(start + page * 2, 1));
        unsafe { ((start + page * 2) as *const u8).read_volatile() };
    }
}

#[test]
fn other_crashes_still_crash() {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_on_purpose", "--ignored"])
        .env(CRASH, "1")
        .status()
        .unwrap();
    assert!(matches!(status.signal(), Some(libc::SIGBUS | libc::SIGSEGV)), "{status}");
}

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

/// 一块共享内存，或者整个文件。
fn new_section(size: Option<i64>, file: Option<std::fs::File>) -> Arc<Section<MacSource>> {
    let handles = Handles::<Object<TestHost>>::default();
    let file = file
        .map_or(0, |file| handles.insert(Object::File(Arc::new(files::wrap(file.into(), true).unwrap())), 0x0012_01bf));
    let call =
        Create { access: section::SECTION_ALL_ACCESS, size, protect: PAGE_READWRITE, attributes: 0x800_0000, file };
    let images = Images::default();
    section::find(&handles, section::create(&handles, &images, call).unwrap(), 0).unwrap()
}

/// 以后第一次写的时候，由这张内存表来补。
fn new_space() -> Arc<Space<MacPages>> {
    let space = Arc::new(Space::new(MacPages::without_low()));
    let helper = space.clone();
    help_with(Box::new(move |at, write| helper.fault(at, write)));
    space
}
/// 映射整个 section。
fn view(space: &Space<MacPages>, section: &Arc<Section<MacSource>>, protect: u32) -> u64 {
    let call = MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect };
    space.map_view(section, call).unwrap().0.start
}

const TRUNCATED: &str = "KEAINIE_BASE_TRUNCATED";

#[test]
#[ignore = "不是测试：下面那个测试拿它当会崩的子进程"]
fn write_to_a_truncated_file() {
    let Some(path) = std::env::var_os(TRUNCATED) else { return };
    let open = || std::fs::File::options().read(true).write(true).open(&path).unwrap();
    open().set_len(0x1_0000).unwrap();
    let space = new_space();
    let at = view(&space, &new_section(None, Some(open())), PAGE_READWRITE);
    assert!(ProgramMemory::new().write(at, &[1]));
    open().set_len(0).unwrap();
    // 底座自己来写，只是「写不了」；程序来写，是真的错
    assert!(!ProgramMemory::new().write(at + 0x8000, &[1]));
    println!("底座没事");
    unsafe { ((at + 0x8000) as *mut u8).write_volatile(1) };
}

/// 表里说能写、Mac 说不行：文件在映射着的时候被别的程序截短了。要当成错误，不能一直重试。
#[test]
fn a_view_of_a_truncated_file_is_an_error_not_a_hang() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cut-{}.bin", std::process::id()));
    std::fs::write(&path, "").unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "write_to_a_truncated_file", "--ignored", "--nocapture"])
        .env(TRUNCATED, &path)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("一直在重试");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    std::fs::remove_file(path).unwrap();
    let said = std::io::read_to_string(child.stdout.take().unwrap()).unwrap();
    assert!(said.contains("底座没事"), "{said}");
    assert!(matches!(status.signal(), Some(libc::SIGBUS | libc::SIGSEGV)), "{status}");
}

/// 写时复制的视图，几条线程同时第一次写同一页：一个字节都不能丢，别处也看不见。
#[test]
fn first_writes_from_many_threads_all_count() {
    const SIZE: u64 = 4 << 20;
    const THREADS: u64 = 8;
    let section = new_section(Some(SIZE as i64), None);
    let space = new_space();
    let (mine, other) = (view(&space, &section, PAGE_WRITECOPY), view(&space, &section, PAGE_READWRITE));
    let start = Barrier::new(THREADS as usize);
    std::thread::scope(|threads| {
        for which in 0..THREADS {
            let start = &start;
            threads.spawn(move || {
                start.wait();
                for page in 0..SIZE / PAGE {
                    // 直接写，和程序一样：出错由信号来补
                    unsafe { ((mine + page * PAGE + which) as *mut u8).write_volatile(which as u8 + 1) };
                }
            });
        }
    });
    let memory = ProgramMemory::new();
    for page in 0..SIZE / PAGE {
        assert_eq!(memory.read_i64(mine + page * PAGE), Some(0x0807_0605_0403_0201), "第 {page} 页");
        assert_eq!(memory.read_i64(other + page * PAGE), Some(0), "第 {page} 页");
    }
}

/// 第一次写一页多花多少时间，和 macOS 自己的写时复制比。
#[test]
#[ignore = "量时间用：cargo test --release … -- --ignored --nocapture how_long"]
fn how_long_a_first_write_takes() {
    const SIZE: u64 = 64 << 20;
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    let each = |at: u64| {
        let start = Instant::now();
        for page in (0..SIZE).step_by(page as usize) {
            unsafe { ((at + page) as *mut u8).write_volatile(1) };
        }
        start.elapsed().as_nanos() as u64 / (SIZE / page)
    };
    let section = new_section(Some(SIZE as i64), None);
    let space = new_space();
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cow-{}.bin", std::process::id()));
    std::fs::write(&path, vec![1; SIZE as usize]).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    for _ in 0..3 {
        let at = view(&space, &section, PAGE_WRITECOPY);
        let ours = each(at);
        space.unmap_view(at).unwrap();
        let theirs = unsafe {
            use std::os::fd::AsRawFd;
            let protect = libc::PROT_READ | libc::PROT_WRITE;
            let at = libc::mmap(std::ptr::null_mut(), SIZE as usize, protect, libc::MAP_PRIVATE, file.as_raw_fd(), 0);
            assert_ne!(at, libc::MAP_FAILED);
            let time = each(at as u64);
            libc::munmap(at, SIZE as usize);
            time
        };
        println!("每页（{page:#x}）：底座 {ours} 纳秒，macOS 的 MAP_PRIVATE {theirs} 纳秒");
    }
    std::fs::remove_file(path).unwrap();
}
