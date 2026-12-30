// SPDX-License-Identifier: LGPL-2.1-or-later
//! 线程数据块：Windows 代码从 gs 的固定位置找到它。同一段 gs 是 macOS 自己的线程数据，
//! 所以进出 Windows 代码都要换，换漏了会出什么事也在这里测（ADR 0128）。
//! Windows 代码在线程自己的 Windows 栈上跑，回到 Mac 这边的代码在 Mac 线程自己的栈上跑（ADR 0144）。
#![cfg(target_arch = "x86_64")]

mod common;

use base_host::calls::Arguments;
use base_host::{Module, Process, Thread};
use common::{fixture, function};
use std::cell::Cell;
use std::ffi::c_void;
use std::os::unix::process::ExitStatusExt;
use std::process::Command;

/// 这里的 Windows 代码都不做系统调用
fn no_calls(number: u32, _: Arguments) -> u32 {
    panic!("没想到有系统调用 {number:#x}")
}

type FromGs = unsafe extern "win64" fn(u64) -> u64;

/// macOS 这边现在的三格：0x30、0x58、0x60
fn slots() -> [u64; 3] {
    let read = |at: u64| {
        let v: u64;
        // 安全：gs 指着本线程的数据，这几格总能读
        unsafe { std::arch::asm!("mov {}, qword ptr gs:[{}]", out(reg) v, in(reg) at, options(nostack, readonly)) };
        v
    };
    [read(0x30), read(0x58), read(0x60)]
}

/// 程序直接从 gs 取、往 gs 写的另外四格：栈的两头、当前纤程、留给程序用的（文档「NT_TIB」）
const STACK_AND_FIBER: [u64; 4] = [0x08, 0x10, 0x20, 0x28];

fn read_gs(at: u64) -> u64 {
    let v: u64;
    // 安全：gs 指着本线程的数据，前几百个字节总能读
    unsafe { std::arch::asm!("mov {}, qword ptr gs:[{}]", out(reg) v, in(reg) at, options(nostack, readonly)) };
    v
}

/// 安全：只在 Windows 那一侧写上面那几格和 0x68
unsafe fn write_gs(at: u64, v: u64) {
    unsafe { std::arch::asm!("mov qword ptr gs:[{}], {}", in(reg) at, in(reg) v, options(nostack)) };
}

/// 栈底、栈的低头、当前纤程直接从 gs 取，要和经 TEB 的地址取到的一样：MSYS2 的运行时靠 `gs:8` 找自己的线程数据，
/// MSVC 编的探栈看 `gs:0x10`，`GetCurrentFiber` 展开成取 `gs:0x20`。两边谁写了，过一次系统调用另一边都看得到
#[test]
fn the_stack_and_the_fiber_are_read_straight_from_gs() {
    let process: &'static Process = Box::leak(Box::new(Process::new(no_calls).unwrap()));
    let before = STACK_AND_FIBER.map(read_gs);
    let thread = Thread::new(process).unwrap();
    let field = |at: u64| unsafe { thread.teb().add(at as usize).cast::<u64>().cast_mut() };
    thread.windows(|| {
        let in_teb = STACK_AND_FIBER.map(|at| unsafe { field(at).read() });
        assert_eq!(STACK_AND_FIBER.map(read_gs), in_teb, "进来时");
        assert!(in_teb[0] > in_teb[1] && in_teb[1] != 0);
        // 经 TEB 写的，过一次系统调用 gs 里跟上
        unsafe { field(0x20).write(0x1111) };
        thread.mac(|| assert_eq!(STACK_AND_FIBER.map(read_gs), before, "Mac 这边是系统自己的"));
        assert_eq!(read_gs(0x20), 0x1111, "经 TEB 写的");
        // 直接写 gs 的，抄回 TEB，别的不动
        unsafe { write_gs(0x20, 0x2222) };
        thread.mac(|| assert_eq!(STACK_AND_FIBER.map(read_gs), before));
        assert_eq!((read_gs(0x20), unsafe { field(0x20).read() }), (0x2222, 0x2222), "直接写 gs 的");
        assert_eq!([0x08, 0x10].map(read_gs), in_teb[..2]);
        unsafe { write_gs(0x20, 0x3333) };
    });
    assert_eq!(unsafe { field(0x20).read() }, 0x3333, "最后一次离开也抄");
    assert_eq!(STACK_AND_FIBER.map(read_gs), before, "出来以后恢复原值");
}

/// 上一次的错误号（`gs:0x68`）有三种写法：直接写 gs、拿着 TEB 的指针写（Go 的运行时）、两处和 0x16c8 都写（`SetLastError`）。
/// 怎么混着写，过一次系统调用都以最后写的为准；Mac 那边的原值一位不差地还回去（tools/nt-answers/twenty/gserror.c）
#[test]
fn the_last_error_goes_by_whoever_wrote_it_last() {
    const AT: u64 = 0x68;
    let process: &'static Process = Box::leak(Box::new(Process::new(no_calls).unwrap()));
    // gmtime 把自己申请的内存记在这一格
    unsafe { libc::gmtime(&0) };
    let before = read_gs(AT);
    assert_ne!(before, 0, "Mac 上这一格是 gmtime 的");
    let thread = Thread::new(process).unwrap();
    let cell = |at: u64| unsafe { thread.teb().add(at as usize).cast::<u32>().cast_mut() };
    let direct = |v: u32| unsafe { std::arch::asm!("mov dword ptr gs:[0x68], {:e}", in(reg) v, options(nostack)) };
    let pointer = |v: u32| unsafe { cell(AT).write(v) };
    let set = |v: u32| {
        direct(v);
        pointer(v);
        unsafe { cell(0x16c8).write(v) };
    };
    thread.windows(|| {
        assert_eq!(read_gs(AT), 0, "线程开始时没有错");
        let settled = |what: &str, wanted: u32| {
            thread.mac(|| assert_eq!((read_gs(AT), unsafe { cell(AT).read() }), (before, wanted), "{what}：Mac 这边"));
            assert_eq!((read_gs(AT), unsafe { cell(AT).read() }), (wanted.into(), wanted), "{what}：回来以后");
        };
        direct(5);
        settled("直接写", 5);
        direct(0);
        settled("直接写 0", 0);
        pointer(6);
        settled("经指针写", 6);
        set(7);
        pointer(0);
        settled("SetLastError 以后经指针清掉", 0);
        set(7);
        direct(4);
        settled("SetLastError 以后直接写", 4);
        direct(8);
        set(9);
        settled("直接写以后 SetLastError", 9);
        // 同一段里还直接写了别的格子：抄回那一格时，不能拿 gs 里旧的错误号盖掉经指针写的
        pointer(10);
        unsafe { write_gs(0x28, 1) };
        settled("经指针写、又直接写了别的格子", 10);
        // 答系统调用时底座自己写的（窗口调用失败）
        thread.mac(|| pointer(1400));
        settled("底座写的", 1400);
        direct(3);
    });
    assert_eq!((read_gs(AT), unsafe { cell(AT).read() }), (before, 3), "出来以后");
}

/// 系统的 localtime 给出的年、月、日、时、分、秒
fn localtime(time: i64) -> [i32; 6] {
    let fields = |t: &libc::tm| [t.tm_year, t.tm_mon, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec];
    // 安全：返回的指针在本线程下一次调用以前有效
    unsafe { fields(&*libc::localtime(&time)) }
}

/// 同一个时刻，用不占线程数据的 localtime_r 算
fn localtime_r(time: i64) -> [i32; 6] {
    // 安全：tm 全是整数和一个可以为空的指针
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    assert!(!unsafe { libc::localtime_r(&time, &mut t) }.is_null());
    [t.tm_year, t.tm_mon, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec]
}

#[test]
fn windows_code_finds_its_own_thread_block() {
    let Some(file) = fixture("teb") else { return };
    let process = Process::new(no_calls).unwrap();
    let module = Module::map(&file).unwrap();
    let from_gs: FromGs = unsafe { std::mem::transmute(function(&module, "from_gs")) };
    let look = || {
        // 新线程上 macOS 自己没用这几格：前两格苹果说给 Windows 留空，第三格要等 localtime
        assert_eq!(slots(), [0; 3]);
        let thread = Thread::new(&process).unwrap();
        let (seen, stack) = thread.windows(|| {
            let local = 0u8;
            let here = &raw const local as u64;
            let seen = [0x30, 0x58, 0x60].map(|at| unsafe { from_gs(at) });
            let teb = seen[0] as *const u64;
            // 文档「NT_TIB」：第 2、3 项是栈的最高处和最低处
            (seen, unsafe { *teb.add(2) < here && here < *teb.add(1) })
        });
        assert_eq!(seen, [thread.teb() as u64, 0, process.peb() as u64]);
        assert!(stack, "栈的范围要包住现在用的栈");
        // 数据块里记的和 gs 里看到的一样
        assert_eq!(
            unsafe { [*thread.teb().cast::<u64>().add(6), *thread.teb().cast::<u64>().add(12)] },
            [seen[0], seen[2]]
        );
        assert_eq!(slots(), [0; 3], "出来以后恢复原值");
        seen[0]
    };
    let mut blocks: Vec<u64> = std::thread::scope(|s| {
        let all: Vec<_> = (0..4).map(|_| s.spawn(look)).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    // 已经退出的线程的内存可能被下一个线程用上，所以不比地址是不是都不同，只看都对齐
    blocks.retain(|b| b % 0x1000 != 0);
    assert!(blocks.is_empty());
}

#[test]
fn mac_code_works_while_windows_code_waits_for_it() {
    thread_local!(static COUNT: Cell<u32> = const { Cell::new(0) });
    thread_local!(static NOW: Cell<*const Thread<'static>> = const { Cell::new(std::ptr::null()) });

    extern "win64" fn host() {
        let thread = unsafe { &*NOW.get() };
        thread.mac(|| {
            COUNT.set(COUNT.get() + 1);
            let time = 86_400 * 200 * i64::from(COUNT.get());
            assert_eq!(localtime(time), localtime_r(time));
            println!("Windows 代码等着的时候，Mac 这边照常：第 {} 次", COUNT.get());
        });
    }

    let Some(file) = fixture("wait") else { return };
    let process: &'static Process = Box::leak(Box::new(Process::new(no_calls).unwrap()));
    let peb = || unsafe { std::slice::from_raw_parts(process.peb(), 0x1000) }.to_vec();
    let module = Module::map(&file).unwrap();
    type Same = unsafe extern "win64" fn(extern "win64" fn()) -> i32;
    let same: Same = unsafe { std::mem::transmute(function(&module, "same_thread_after")) };

    let thread = Thread::new(process).unwrap();
    NOW.set(&raw const thread);
    let clean = peb();
    // 第一次回来时 localtime 才给自己申请内存：这个新值要留到下一次
    for _ in 0..3 {
        assert_eq!(thread.windows(|| unsafe { same(host) }), 1);
    }
    assert_eq!(COUNT.get(), 3);
    assert!(peb() == clean, "PEB 一个字节都没被碰过");
    assert_ne!(slots()[2], 0, "localtime 记着自己的内存");
    assert_eq!(localtime(1_000_000_000), localtime_r(1_000_000_000));

    // 对照：不换回来就调用 localtime，它会把 PEB 当成自己的内存来写
    thread.windows(|| localtime(1_000_000_000));
    assert!(peb() != clean, "对照没出事，说明上面的测试抓不到问题");
    assert_eq!(localtime(0), localtime_r(0));
}

#[test]
fn slots_are_restored_when_windows_code_is_left_by_a_panic() {
    let process = Process::new(no_calls).unwrap();
    let thread = Thread::new(&process).unwrap();
    localtime(0);
    let before = slots();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| thread.windows(|| panic!("测试用的"))));
    assert!(result.is_err());
    assert_eq!(slots(), before);
    // 在里面再进一次、在外面再出一次都是写错了，直接拦下
    let twice = |f: &dyn Fn()| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err();
    assert!(twice(&|| thread.windows(|| thread.windows(|| ()))));
    assert!(twice(&|| thread.mac(|| ())));
    assert_eq!(slots(), before);
    // 回到 Mac 这边以后 panic：先在 Mac 的栈上接住，换回 Windows 的栈再抛，再换回 Mac 的栈再抛，一层一层出来
    assert!(twice(&|| thread.windows(|| thread.mac(|| panic!("测试用的")))));
    assert_eq!(slots(), before);
    assert_eq!(thread.windows(|| thread.mac(|| 7)), 7, "出过事以后照常能进出");
}

/// Mac 线程自己的栈在哪
fn mac_stack() -> std::ops::Range<u64> {
    // 安全：查的是自己这条线程；返回的是栈的最高处和大小
    let (top, size) = unsafe {
        let me = libc::pthread_self();
        (libc::pthread_get_stackaddr_np(me) as u64, libc::pthread_get_stacksize_np(me) as u64)
    };
    top - size..top
}

#[test]
fn windows_code_runs_on_its_own_stack_and_mac_code_on_the_mac_one() {
    type Where = unsafe extern "win64" fn() -> u64;
    thread_local!(static NOW: Cell<*const Thread<'static>> = const { Cell::new(std::ptr::null()) });
    thread_local!(static WHERE: Cell<Option<Where>> = const { Cell::new(None) });
    thread_local!(static SEEN: Cell<[u64; 3]> = const { Cell::new([0; 3]) });

    // Windows 代码调回来：这一层还在 Windows 的栈上；回 Mac 这边，在 Mac 的栈上；从那里再进 Windows，接着往下用 Windows 的栈
    extern "win64" fn host() {
        let thread = unsafe { &*NOW.get() };
        let local = 0u8;
        let windows_side = &raw const local as u64;
        let (mac_side, nested) = thread.mac(|| {
            let local = 0u8;
            let nested = thread.windows(|| unsafe { WHERE.get().unwrap()() });
            (&raw const local as u64, nested)
        });
        SEEN.set([windows_side, mac_side, nested]);
    }

    let Some(file) = fixture("stack") else { return };
    let process: &'static Process = Box::leak(Box::new(Process::new(no_calls).unwrap()));
    let module = Module::map(&file).unwrap();
    type Same = unsafe extern "win64" fn(extern "win64" fn()) -> i32;
    let same: Same = unsafe { std::mem::transmute(function(&module, "same_thread_after")) };
    let where_: Where = unsafe { std::mem::transmute(function(&module, "where_stack")) };
    WHERE.set(Some(where_));

    let thread = Thread::new(process).unwrap();
    NOW.set(&raw const thread);
    let mac = mac_stack();
    // 文档「NT_TIB」：第 2、3 项是栈的最高处和最低处
    let teb = thread.teb().cast::<u64>();
    let windows = unsafe { *teb.add(2)..*teb.add(1) };
    assert!(windows.end <= mac.start || windows.start >= mac.end, "两个栈不重叠：{windows:x?} {mac:x?}");

    let outer = thread.windows(|| unsafe { where_() });
    assert!(windows.contains(&outer), "{outer:x} 不在 {windows:x?}");
    assert_eq!(thread.windows(|| unsafe { same(host) }), 1);
    let [windows_side, mac_side, nested] = SEEN.get();
    assert!(windows.contains(&windows_side), "调回来的那一层还在 Windows 的栈上：{windows_side:x}");
    assert!(mac.contains(&mac_side), "回 Mac 这边的代码在 Mac 的栈上：{mac_side:x} 不在 {mac:x?}");
    assert!(windows.contains(&nested) && nested < windows_side, "再进 Windows 接着往下用，不盖掉外面那层：{nested:x}");
    // 出来以后再进，从栈顶重新用起
    assert_eq!(thread.windows(|| unsafe { where_() }), outer);
}

/// 进程里只要有一条线程调用过 localtime，系统就会在**每条**线程退出时 free 掉 0x60 那一格（苹果公开的 Libc、libpthread 源码）。
/// 恢复过原值的线程正常退出；故意不恢复的整个进程被杀，证明这个测试抓得到。
#[test]
fn a_thread_must_not_exit_with_the_windows_values_in_place() {
    const HOW: &str = "KEAINIE_BASE_TEST_THREAD_EXIT";
    extern "C" fn careless(process: *mut c_void) -> *mut c_void {
        let process: &'static Process = unsafe { &*process.cast_const().cast() };
        let thread = Thread::new(process).unwrap();
        // 线程在 Windows 代码里直接结束，没有经过恢复
        thread.windows(|| unsafe {
            write_gs(0x68, 5);
            libc::pthread_exit(std::ptr::null_mut())
        })
    }
    if let Some(how) = std::env::var_os(HOW) {
        let process: &'static Process = Box::leak(Box::new(Process::new(no_calls).unwrap()));
        // 0x68 那一格是 gmtime 的，一样登记了 free
        if how == "careless, gmtime" || how == "restored" {
            std::thread::spawn(|| unsafe { libc::gmtime(&0) as usize }).join().unwrap();
        }
        if how == "careless" || how == "restored" {
            std::thread::spawn(|| localtime(0)).join().unwrap();
        }
        if how == "restored" {
            for _ in 0..100 {
                let run = || Thread::new(process).unwrap().windows(|| unsafe { write_gs(0x68, 5) });
                std::thread::spawn(run).join().unwrap();
            }
        } else {
            unsafe {
                let mut id = std::mem::zeroed();
                let process = std::ptr::from_ref(process).cast_mut().cast();
                assert_eq!(libc::pthread_create(&mut id, std::ptr::null(), careless, process), 0);
                libc::pthread_join(id, std::ptr::null_mut());
            }
        }
        return;
    }
    let child = |how: &str| {
        let name = "a_thread_must_not_exit_with_the_windows_values_in_place";
        Command::new(std::env::current_exe().unwrap()).args(["--exact", name]).env(HOW, how).output().unwrap()
    };
    let restored = child("restored");
    assert!(restored.status.success(), "{}", String::from_utf8_lossy(&restored.stderr));
    // 没人调用过 localtime 就没事：出事的原因是它登记的 free，不是别的
    let lucky = child("careless, no localtime");
    assert!(lucky.status.success(), "{}", String::from_utf8_lossy(&lucky.stderr));
    for how in ["careless", "careless, gmtime"] {
        let careless = child(how);
        assert!(
            careless.status.signal().is_some(),
            "{how}：不恢复也没事？那上面的测试抓不到问题：{:?}",
            careless.status
        );
    }
}

/// 走 ntdll.dll 自己的启动流程时（ADR 0162），底座就是 Wine 说的 unix 侧：Wine 的 64 位 ntdll.dll 认定线程数据块有 0x3800 字节，
/// 有几项要先填好（Wine 的 dlls/ntdll/unix/virtual.c 里的 init_teb，unix_private.h 里的 teb_size；位置照 Wine 的 include/winternl.h）。
#[test]
fn a_thread_block_has_what_wines_ntdll_expects() {
    let process = Process::new(no_calls).unwrap();
    let thread = Thread::new(&process).unwrap();
    let teb = thread.teb() as u64;
    // 安全：都在这条线程的数据块里，按 8 字节对齐
    let read = |at: u64| unsafe { *((teb + at) as *const u64) };
    // activation context 的栈：指着 TEB 里自带的那一个（0x290），它的空链表指着自己
    assert_eq!(read(0x2c8), teb + 0x290);
    assert_eq!([read(0x298), read(0x2a0)], [teb + 0x298; 2]);
    // 静态 Unicode 串：长度 0，最多 261 个字符，缓冲区是 TEB 里自带的（0x1268）
    assert_eq!(read(0x1258), 0x20a << 16);
    assert_eq!(read(0x1260), teb + 0x1268);
    // 栈预留的那一块从哪开始：不高于栈的最低处（NT_TIB 第 3 项；这里的栈是 Mac 的内存，整块都能用，两个一样）
    assert!(read(0x1478) != 0 && read(0x1478) <= read(0x10), "{:#x} {:#x}", read(0x1478), read(0x10));
    // 0x3000 起的 0x800 字节是 ntdll.dll 放调试输出的地方（thread.c 的 get_info）：清零的、能写。
    // 底座自己那一格在它后面，编译时查（thread.rs 的 OURS）
    // 安全：在这条线程的数据块里
    let debug = unsafe { std::slice::from_raw_parts_mut((teb + 0x3000) as *mut u8, 0x800) };
    assert!(debug.iter().all(|b| *b == 0));
    debug.fill(0xcc);
}
