// SPDX-License-Identifier: LGPL-2.1-or-later
//! 挂起别的线程（v5-23，里程碑 M6：.NET 的垃圾回收挂起别的线程、读它停在哪、改道）。
//!
//! 挂起次数记在 [`base_nt::thread::Thread`] 上；这里管让那条线程真的停下来。挂起次数从 0 变 1 时，给跑它的 Mac 线程发一个
//! SIGUSR2（man pthread_kill、sigaction）。信号处理在那条线程自己身上执行，看它正在哪一侧：
//! - 在执行 Windows 代码：交出寄存器（信号现场，和交异常时一样），就在信号处理里等到恢复；别人改了寄存器的，改信号现场，
//!   信号返回后照改过的接着跑（[`crate::thread::stop_here`]）。这时被打断的是程序的代码，没拿着 Mac 这边的锁。
//! - 在进出系统调用的几条指令上（gs 是 Windows 的，跑的是底座的）：不停，走过这几条自己会停（[`crate::thread::stop_here`]）。
//! - 在 Mac 这一侧（正在回答系统调用）：只记下这次系统调用的参数从哪里起，马上返回，不碰锁（被打断的地方可能拿着锁）。
//!   系统调用回去以前看一眼挂起着没有，挂起着就在那里等到恢复（`crate::thread` 的 `stop_in_call`）。真 Windows 也是回到用户态以前才停，
//!   读到的寄存器停在 ntdll.dll 里（NtSuspendThread/context_sleeping）。
//!
//! 用的都是公开接口：`pthread_from_mach_thread_np`（pthread.h）、`pthread_kill`、`sigaction`。

use base_nt::thread::Thread;
use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Once};

thread_local! {
    /// 这条 Mac 线程当的 Windows 线程。信号处理里用：不能借 RefCell，也不能加引用计数，就记个指针；线程活着时它一直在
    static ME: Cell<*const Thread> = const { Cell::new(std::ptr::null()) };
    /// 断点和挂起的信号一起到、挂起的先摆好了：断点那个让了，欠着（[`broke`]）
    #[cfg(target_arch = "x86_64")]
    static BROKE: Cell<bool> = const { Cell::new(false) };
}

/// 这条 Mac 线程当 `thread`（线程开始跑时叫，和 [`Thread::set_host`] 一起）。`thread` 要比这条 Mac 线程活得久
pub fn here(thread: &Arc<Thread>) {
    install();
    ME.set(Arc::as_ptr(thread));
}

/// 这条 Mac 线程当的 Windows 线程；还没当是 None
#[cfg(target_arch = "x86_64")]
pub(crate) fn me<'a>() -> Option<&'a Thread> {
    // 安全：here 记的，线程活着时一直在；用的都是这条线程自己
    unsafe { ME.get().as_ref() }
}

fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        #[cfg(target_arch = "x86_64")]
        ours();
        entry();
        // 安全：装的是下面的函数；SA_ONSTACK 在信号栈上执行（每条线程开始时装了，memory::signal_stack），
        // SA_RESTART 让被打断的 Mac 系统调用接着做
        unsafe {
            let mut ours: libc::sigaction = std::mem::zeroed();
            ours.sa_sigaction = on_signal as extern "C" fn(_, _, _) as usize;
            ours.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESTART;
            libc::sigemptyset(&mut ours.sa_mask);
            assert_eq!(libc::sigaction(libc::SIGUSR2, &ours, std::ptr::null_mut()), 0);
        }
    });
}

/// 叫跑 `thread` 的 Mac 线程停下来（挂起次数刚从 0 变 1 时叫）。还没开始跑、已经结束的不发：
/// 没开始跑的开始以前自己会等到恢复
pub fn stop(thread: &Thread) {
    let port = thread.host();
    if port == 0 || thread.exit_code().is_some() {
        return;
    }
    // 它可能刚记下端口、还没走到 [`here`]：没装好就发，SIGUSR2 默认的做法是结束整个进程
    install();
    // 安全：端口是那条线程开始时记的；拿不到（线程没了）是空的
    unsafe {
        let pthread = libc::pthread_from_mach_thread_np(port as libc::mach_port_t);
        if pthread != 0 {
            libc::pthread_kill(pthread, libc::SIGUSR2);
        }
    }
}

/// 文档「TerminateThread」：让 `thread` 结束。睡着的叫醒，同步读写管道的撤掉，跑着程序代码的发信号；它自己来收尾，这里不等
pub fn end(thread: &Thread, code: u32) {
    if thread.doom(code) {
        crate::pipes::cancel_synchronous(thread.id(), None);
        stop(thread);
    }
}

/// 文档「ExitProcess」：除了叫的这一条，别的线程全结束，退出码都是 `code`；回来时它们都不再跑程序的代码，等它们的醒了，
/// 拿着的互斥体放弃了，窗口没了（真 Windows 的 tools/nt-answers/exiting.c）。
///
/// 正在 Mac 的库里的（在等声音、画面）出不来，不等它；别的最多等 `MOST`，一般一两毫秒就都走完了。没走完的替它记下结束：
/// 它从 Mac 那一侧回来以前先看见要它结束，不会再跑程序的代码
pub fn end_others(code: u32) {
    const MOST: std::time::Duration = std::time::Duration::from_millis(100);
    let me = Thread::current().map(|me| me.id());
    let others: Vec<_> = Thread::all().into_iter().filter(|thread| Some(thread.id()) != me).collect();
    for thread in &others {
        end(thread, code);
    }
    let until = std::time::Instant::now() + MOST;
    loop {
        let seen = base_nt::wait::generation();
        let now = std::time::Instant::now();
        if now >= until || others.iter().all(|thread| thread.exit_code().is_some() || thread.is_away()) {
            break;
        }
        // 说自己在库里的是信号处理，它不能叫醒谁，隔一毫秒看一眼
        base_nt::wait::wait_for_change(seen, Some(now + std::time::Duration::from_millis(1)));
    }
    for thread in &others {
        thread.exit(code);
    }
}

/// 底座自己的代码从哪到哪（装信号时问一次，[`ours`]）
#[cfg(target_arch = "x86_64")]
static OURS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// 问底座自己的代码（所在的 dylib，测试里是测试程序）在哪一段：man dladdr，公开头文件 <mach-o/getsect.h> 的 getsegmentdata。
/// 要整个能执行的段，光要 __text 不够：叫 memcpy 这些先经过 __stubs 里的跳板，抄 gs 那几格时停在跳板上，底座的寄存器就当成程序的
/// 交出去了（stopping.c 的 `faulting_get`、`faulting_put_back`、`calling_processor`，栈指针不在自己的栈里）
#[cfg(target_arch = "x86_64")]
fn ours() {
    extern "C" {
        fn getsegmentdata(header: *const c_void, segment: *const libc::c_char, size: *mut libc::c_ulong) -> *mut u8;
    }
    let mut size = 0;
    // 安全：问的是这个函数自己在哪个映像里，映像一直在；段名是 C 字符串
    let start = unsafe {
        let mut found: libc::Dl_info = std::mem::zeroed();
        assert_ne!(libc::dladdr(ours as *const () as *const c_void, &mut found), 0, "找不到底座自己的映像");
        getsegmentdata(found.dli_fbase, c"__TEXT".as_ptr(), &mut size)
    } as u64;
    OURS[0].store(start, Ordering::Relaxed);
    OURS[1].store(start + size, Ordering::Relaxed);
}

/// 这个地址上是底座自己的、或者 Mac 系统的代码，不是程序的
#[cfg(target_arch = "x86_64")]
pub(crate) fn is_ours(at: u64) -> bool {
    // 系统的 dylib 都在这一段里，程序拿不到这里的内存：公开头文件 <mach/shared_region.h> 的
    // SHARED_REGION_BASE_X86_64、SHARED_REGION_SIZE_X86_64
    const SYSTEM: std::ops::Range<u64> = 0x7ff8_0000_0000..0x7fff_fe00_0000;
    let [start, end] = OURS.each_ref().map(|at| at.load(Ordering::Relaxed));
    (start..end).contains(&at) || SYSTEM.contains(&at)
}

/// Mac 从哪里叫信号处理函数（系统库里的一小段，每个信号都从它的头一条指令进去）。0 是还没问过
static ENTRY: AtomicU64 = AtomicU64::new(0);

/// 停在这里的是一个刚摆好、还没开始跑的信号处理
pub(crate) fn is_entry(pc: u64) -> bool {
    pc != 0 && pc == ENTRY.load(Ordering::Relaxed)
}

// 只记下是谁叫的它：系统库里那一小段的中间，[`entry`] 再问它的头在哪里
extern "C" {
    fn keainie_base_who_calls();
}
#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".globl _keainie_base_who_calls",
    "_keainie_base_who_calls:",
    "mov rax, qword ptr [rsp]",
    "mov qword ptr [rip + {caller}], rax",
    "ret",
    caller = sym CALLER,
);
#[cfg(target_arch = "aarch64")]
std::arch::global_asm!(
    ".p2align 2",
    ".globl _keainie_base_who_calls",
    "_keainie_base_who_calls:",
    "adrp x8, {caller}@PAGE",
    "str x30, [x8, {caller}@PAGEOFF]",
    "ret",
    caller = sym CALLER,
);
static CALLER: AtomicU64 = AtomicU64::new(0);

/// 问 [`ENTRY`]：给自己发一回信号（man pthread_kill：发给自己、没挡着的，回来以前就跑过了），拿返回地址问它在哪个函数里
/// （man dladdr 的 dli_saddr）。装真的处理函数以前叫，那时还没有别的线程会发它
fn entry() {
    // 安全：处理函数只写一个数；dladdr 只往 found 里写
    unsafe {
        let mut ask: libc::sigaction = std::mem::zeroed();
        ask.sa_sigaction = keainie_base_who_calls as *const () as usize;
        ask.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigemptyset(&mut ask.sa_mask);
        assert_eq!(libc::sigaction(libc::SIGUSR2, &ask, std::ptr::null_mut()), 0);
        libc::pthread_kill(libc::pthread_self(), libc::SIGUSR2);
        let mut found: libc::Dl_info = std::mem::zeroed();
        let caller = CALLER.load(Ordering::Relaxed);
        if caller == 0 || libc::dladdr(caller as *const c_void, &mut found) == 0 || found.dli_saddr.is_null() {
            diagnostic!("底座：问不出 Mac 从哪里叫信号处理函数，正在出异常的线程这时被挂起会出错");
            return;
        }
        ENTRY.store(found.dli_saddr as u64, Ordering::Relaxed);
    }
}

/// 断点的信号压在挂起的信号上面、让给它了（`crate::memory` 的 `on_fault`）：接着就跑 [`on_signal`]，由它把指令指针退回 int3，
/// 恢复以后再停一次。这时程序的现场只有 `on_signal` 拿得到
///
/// 还剩一种救不了：信号正打在 int3 跟前时，SIGTRAP 有时从头到尾没来，现场里的指令指针已经在 int3 后面。不用底座、只有两条线程的
/// Mac 程序（x86_64，经 Rosetta）照样丢，十一万个丢两百来个。那时的现场和「程序处理完断点、停在它后面」一模一样，陷阱号也都是 3；
/// 看见前一个字节是 CC 就退回去，会把好端端的多报成断点，所以不猜。调试器写进来的断点认得出（[`crate::debug::lost_break`]）
#[cfg(target_arch = "x86_64")]
pub(crate) fn broke() {
    BROKE.set(true);
}

/// 停在断点时越过去的指令指针 `pc` 退回哪里：int3 是一个字节的 CC，也有两个字节的 CD 03；都不是就不动
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn before_break(pc: u64, byte: impl Fn(u64) -> u8) -> u64 {
    match byte(pc.wrapping_sub(1)) {
        0xcc => pc - 1,
        3 if byte(pc.wrapping_sub(2)) == 0xcd => pc - 2,
        _ => pc,
    }
}

/// 有人调试的：叫停的信号和断点、单步撞在一起，那两样有时就没了（[`crate::debug::lost_break`]）。丢了的断点退回去再撞一次；
/// 丢了的单步当场补报，答 true 是报过了，这个信号到此为止（报的时候也停过了）
#[cfg(target_arch = "x86_64")]
#[cold]
fn lost_trap(machine: &mut libc::__darwin_mcontext64, shift: usize) -> bool {
    let ss = &mut machine.__ss;
    if !crate::thread::in_windows_code() || is_ours(ss.__rip) {
        return false;
    }
    if crate::debug::lost_break(ss.__rip, ss.__rsp) {
        ss.__rip -= 1;
    }
    crate::debug::lost_step(ss.__rip) && {
        ss.__rflags &= !crate::memory::TRAP_FLAG;
        crate::thread::deliver_exception(machine, shift, base_nt::Status::SINGLE_STEP, &[], 0)
    }
}

extern "C" fn on_signal(_signal: c_int, _info: *mut libc::siginfo_t, context: *mut c_void) {
    // arm 上的断点停在它自己上，退不退都一样，也不跑 Windows 代码
    #[cfg(target_arch = "x86_64")]
    {
        // 安全：带 SA_SIGINFO 时，第三个参数就是这条线程的 ucontext_t；刚执行过的那条指令，它的字节读得到
        let scene = unsafe { &*context.cast::<libc::ucontext_t>() };
        let machine = unsafe { &mut *scene.uc_mcontext };
        if BROKE.replace(false) {
            machine.__ss.__rip = before_break(machine.__ss.__rip, |at| unsafe { *(at as *const u8) });
        }
        if crate::debug::is_on() && lost_trap(machine, crate::wow::float_shift(scene.uc_mcsize)) {
            return;
        }
    }
    let me = ME.get();
    if me.is_null() {
        return;
    }
    // 安全：here 记的，线程活着时一直在
    let me = unsafe { &*me };
    // 已经恢复了、信号才到。只是停在调用里时换过寄存器的，等那次调用回去才换，不在这里
    if !me.is_suspended() && !me.has_special() && !me.is_doomed() {
        return;
    }
    stop_in_signal(me, context);
}

/// 只有 x86_64 上跑 Windows 代码（`crate::thread`）；别的架构上没有 Windows 线程会收到这个信号
#[cfg(target_arch = "x86_64")]
fn stop_in_signal(me: &Thread, context: *mut c_void) {
    // 安全：带 SA_SIGINFO 时，第三个参数就是这条线程的 ucontext_t，改了它，返回时就从新的地方接着跑
    let scene = unsafe { &*context.cast::<libc::ucontext_t>() };
    let machine = unsafe { &mut *scene.uc_mcontext };
    let shift = crate::wow::float_shift(scene.uc_mcsize);
    if !crate::thread::in_windows_code() {
        if me.is_doomed() && crate::thread::in_library() {
            me.goes_away();
        }
        // 文档「QueueUserAPC2」：不打断系统调用，回程序前再跑。这里可能正拿着锁。
        if !me.is_suspended() {
            return;
        }
        // 一次也没进来过的（刚开、还没进 Windows）没什么可说：要从哪起另有一份（[`Thread::begin_with`]），进去以前会停
        match crate::thread::parked_at() {
            0 => {}
            at => me.in_call(at, &crate::thread::x87_in(machine, shift)),
        }
        return;
    }
    crate::thread::stop_here(machine, shift, me);
}

#[cfg(not(target_arch = "x86_64"))]
fn stop_in_signal(_me: &Thread, _context: *mut c_void) {}

/// 这条线程正在回答的系统调用的参数从哪里起（不在系统调用里是 0）
pub(crate) fn call_at() -> u64 {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::call_at();
    #[cfg(not(target_arch = "x86_64"))]
    0
}

/// 见 [`crate::thread::apart_from_others`]
pub(crate) fn apart_from_others<R>(work: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::apart_from_others(work);
    #[cfg(not(target_arch = "x86_64"))]
    work()
}

/// 这台机器上真在用的段寄存器
pub(crate) fn segments_here() -> base_nt::context::Segments {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::segments_here();
    #[cfg(not(target_arch = "x86_64"))]
    base_nt::context::Segments::default()
}

/// 停在一次调用里的线程留着的寄存器：参数从 `at` 起，`x87` 是它的 x87 和 MXCSR，`read` 读程序的内存
#[allow(unused_variables)]
pub(crate) fn registers_in_call(
    at: u64,
    x87: base_nt::context::X87,
    read: impl Fn(u64, &mut [u8]) -> bool,
) -> Option<base_nt::context::InCall> {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::in_call(at, x87, read);
    #[cfg(not(target_arch = "x86_64"))]
    None
}

/// 这时的 x87 和 MXCSR：回答系统调用时就是程序的
pub(crate) fn x87_now() -> base_nt::context::X87 {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::x87_now();
    #[cfg(not(target_arch = "x86_64"))]
    Default::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

    extern "C" fn note(signal: c_int, _info: *mut libc::siginfo_t, context: *mut c_void) {
        // 安全：带 SA_SIGINFO，第三个参数是现场
        let pc = unsafe {
            let machine = &*(*context.cast::<libc::ucontext_t>()).uc_mcontext;
            #[cfg(target_arch = "x86_64")]
            let pc = machine.__ss.__rip;
            #[cfg(target_arch = "aarch64")]
            let pc = machine.__ss.__pc;
            pc
        };
        SEEN[usize::from(signal == libc::SIGUSR1)].store(pc, Ordering::Relaxed);
    }

    /// 叫 Mac 库里的函数先经过 __stubs 里的跳板，停在那里也是底座自己的代码
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn jumping_to_a_mac_library_is_ours() {
        extern "C" {
            fn getsectiondata(
                header: *const c_void,
                segment: *const libc::c_char,
                section: *const libc::c_char,
                size: *mut libc::c_ulong,
            ) -> *mut u8;
        }
        install();
        for section in [c"__text", c"__stubs"] {
            let mut size = 0;
            // 安全：问的是这个函数自己在哪个映像里，映像一直在
            let start = unsafe {
                let mut found: libc::Dl_info = std::mem::zeroed();
                assert_ne!(libc::dladdr(ours as *const () as *const c_void, &mut found), 0);
                getsectiondata(found.dli_fbase, c"__TEXT".as_ptr(), section.as_ptr(), &mut size)
            } as u64;
            assert!(size > 0 && is_ours(start) && is_ours(start + size - 1), "{section:?}");
        }
        assert!(!is_ours(0x1000));
    }

    /// 两个信号一起到：后摆的先跑，看到的现场就是问出来的那个入口；先摆的看到的是原来的地方
    #[test]
    fn a_signal_on_top_of_another_sees_the_entry() {
        install();
        // 安全：处理函数只写数；挡上再放开的是这条测试线程自己的
        unsafe {
            let mut ours: libc::sigaction = std::mem::zeroed();
            ours.sa_sigaction = note as extern "C" fn(_, _, _) as usize;
            ours.sa_flags = libc::SA_SIGINFO;
            let (mut both, mut before) = (std::mem::zeroed(), std::mem::zeroed());
            libc::sigemptyset(&mut both);
            for signal in [libc::SIGUSR1, libc::SIGURG] {
                assert_eq!(libc::sigaction(signal, &ours, std::ptr::null_mut()), 0);
                libc::sigaddset(&mut both, signal);
            }
            libc::pthread_sigmask(libc::SIG_BLOCK, &both, &mut before);
            for signal in [libc::SIGUSR1, libc::SIGURG] {
                libc::pthread_kill(libc::pthread_self(), signal);
            }
            libc::pthread_sigmask(libc::SIG_SETMASK, &before, std::ptr::null_mut());
        }
        let seen = SEEN.each_ref().map(|pc| pc.load(Ordering::Relaxed));
        assert!(seen.iter().all(|&pc| pc != 0), "{seen:x?}");
        assert_eq!(seen.iter().filter(|&&pc| is_entry(pc)).count(), 1, "{seen:x?} {:x}", ENTRY.load(Ordering::Relaxed));
        assert!(!is_entry(0) && !is_entry(ENTRY.load(Ordering::Relaxed) + 1));
    }

    /// 底座叫系统的函数时经过的跳转也是底座的
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn the_jumps_to_the_system_are_ours() {
        extern "C" {
            fn getsectiondata(
                header: *const c_void,
                segment: *const libc::c_char,
                section: *const libc::c_char,
                size: *mut libc::c_ulong,
            ) -> *mut u8;
        }
        install();
        let mut size = 0;
        // 安全：同 ours
        let stubs = unsafe {
            let mut found: libc::Dl_info = std::mem::zeroed();
            assert_ne!(libc::dladdr(ours as *const () as *const c_void, &mut found), 0);
            getsectiondata(found.dli_fbase, c"__TEXT".as_ptr(), c"__stubs".as_ptr(), &mut size)
        } as u64;
        assert!(size > 0 && is_ours(stubs) && is_ours(stubs + size - 1));
        assert!(is_ours(ours as *const () as u64));
    }

    /// 断点让给挂起的信号以后退回哪里（stopping.c 的 `breaking*`）
    #[test]
    fn a_break_that_gave_way_goes_back_to_its_instruction() {
        let code = [0x90u8, 0xcc, 0x90, 0xcd, 0x03, 0x90, 0x03, 0x90];
        let byte = |at: u64| code[at as usize - 0x1000];
        assert_eq!(before_break(0x1002, byte), 0x1001);
        assert_eq!(before_break(0x1005, byte), 0x1003);
        // 前面不是断点的不动
        assert_eq!(before_break(0x1003, byte), 0x1003);
        assert_eq!(before_break(0x1007, byte), 0x1007);
    }
}
