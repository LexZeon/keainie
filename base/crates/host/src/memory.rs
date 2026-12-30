// SPDX-License-Identifier: LGPL-2.1-or-later
//! 安全地碰程序给的地址。
//!
//! 底座和 Windows 代码在同一个进程里，地址能不能用，碰一下就知道，不用过桥去问系统。碰到坏地址时 macOS 会发信号；
//! 信号来自这里的几条指令，就跳到「不行」那一句继续，别处来的照原样交回去。
//! 这之前先问一下内存表：写时复制的页第一次被写，补好就能接着写（见 [`help_with`]）。
//! 用的都是公开接口：`sigaction`，和它给的 `ucontext_t`（man sigaction）。

use base_nt::space::{Fault, Growth};
use base_nt::Memory;
use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::OnceLock;

/// 不大于任何一种 Mac 内存页（Intel 和 Rosetta 4 KB，Apple 芯片 16 KB），也是 Windows 的页
const PAGE: usize = 0x1000;

// 三个函数都不用栈，所以从中间任何一句跳到 keainie_base_failed 都能正常返回
// .alt_entry：和前面的算一整块。on_fault 靠「在 guarded 和 failed 之间」来认，链接器不能把它们拆开或者换顺序
#[cfg(target_arch = "aarch64")]
std::arch::global_asm!(
    ".p2align 2",
    ".globl _keainie_base_guarded",
    "_keainie_base_guarded:",
    ".globl _keainie_base_copy",
    ".alt_entry _keainie_base_copy", // (到哪, 从哪, 多少字节)
    "_keainie_base_copy:",
    // 一次 32 个字节（q0、q1 调用者自己保存，不用存），剩下的一个一个（ADR 0281：BitBlt 一次拷几 MB，以前一个字节一个字节慢）
    "cmp x2, #32",
    "b.lo 4f",
    "1: ldp q0, q1, [x1], #32",
    "stp q0, q1, [x0], #32",
    "sub x2, x2, #32",
    "cmp x2, #32",
    "b.hs 1b",
    "4: cbz x2, 3f",
    "2: ldrb w8, [x1], #1",
    "strb w8, [x0], #1",
    "subs x2, x2, #1",
    "b.ne 2b",
    "3: mov w0, #1",
    "ret",
    ".globl _keainie_base_touch_read",
    ".alt_entry _keainie_base_touch_read", // (第一个字节, 下一页, 还有几页)
    "_keainie_base_touch_read:",
    "ldrb w8, [x0]",
    "cbz x2, 3f",
    "2: ldrb w8, [x1]",
    "add x1, x1, #0x1000",
    "subs x2, x2, #1",
    "b.ne 2b",
    "3: mov w0, #1",
    "ret",
    ".globl _keainie_base_touch_write",
    ".alt_entry _keainie_base_touch_write", // 同上；加 0，不改内容，也不会盖掉别的线程刚写的
    "_keainie_base_touch_write:",
    "ldaddb wzr, w8, [x0]",
    "cbz x2, 3f",
    "2: ldaddb wzr, w8, [x1]",
    "add x1, x1, #0x1000",
    "subs x2, x2, #1",
    "b.ne 2b",
    "3: mov w0, #1",
    "ret",
    ".globl _keainie_base_failed",
    ".alt_entry _keainie_base_failed",
    "_keainie_base_failed:",
    "mov w0, #0",
    "ret",
);

#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".globl _keainie_base_guarded",
    "_keainie_base_guarded:",
    ".globl _keainie_base_copy",
    ".alt_entry _keainie_base_copy",
    "_keainie_base_copy:",
    // 一次 32 个字节（xmm0、xmm1 调用者自己保存），剩下的一个一个（同上）
    "cmp rdx, 32",
    "jb 4f",
    "1: movups xmm0, xmmword ptr [rsi]",
    "movups xmm1, xmmword ptr [rsi + 16]",
    "movups xmmword ptr [rdi], xmm0",
    "movups xmmword ptr [rdi + 16], xmm1",
    "add rsi, 32",
    "add rdi, 32",
    "sub rdx, 32",
    "cmp rdx, 32",
    "jae 1b",
    "4: test rdx, rdx",
    "je 3f",
    "2: mov al, byte ptr [rsi]",
    "mov byte ptr [rdi], al",
    "inc rsi",
    "inc rdi",
    "dec rdx",
    "jne 2b",
    "3: mov eax, 1",
    "ret",
    ".globl _keainie_base_touch_read",
    ".alt_entry _keainie_base_touch_read",
    "_keainie_base_touch_read:",
    "mov al, byte ptr [rdi]",
    "test rdx, rdx",
    "je 3f",
    "2: mov al, byte ptr [rsi]",
    "add rsi, 0x1000",
    "dec rdx",
    "jne 2b",
    "3: mov eax, 1",
    "ret",
    ".globl _keainie_base_touch_write",
    ".alt_entry _keainie_base_touch_write",
    "_keainie_base_touch_write:",
    "lock add byte ptr [rdi], 0",
    "test rdx, rdx",
    "je 3f",
    "2: lock add byte ptr [rsi], 0",
    "add rsi, 0x1000",
    "dec rdx",
    "jne 2b",
    "3: mov eax, 1",
    "ret",
    ".globl _keainie_base_failed",
    ".alt_entry _keainie_base_failed",
    "_keainie_base_failed:",
    "xor eax, eax",
    "ret",
);

extern "C" {
    fn keainie_base_guarded();
    fn keainie_base_copy(to: *mut u8, from: u64, len: usize) -> c_int;
    fn keainie_base_touch_read(first: u64, next_page: u64, pages: usize) -> c_int;
    fn keainie_base_touch_write(first: u64, next_page: u64, pages: usize) -> c_int;
    fn keainie_base_failed();
}

/// 坏地址在 macOS 上有两种信号：没有这块内存、有但不许这样碰。x86_64 上程序的代码还会除以零、碰到坏指令和断点（ADR 0191）
#[cfg(target_arch = "x86_64")]
const SIGNALS: [c_int; 5] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGFPE, libc::SIGILL, libc::SIGTRAP];
#[cfg(not(target_arch = "x86_64"))]
const SIGNALS: [c_int; 2] = [libc::SIGSEGV, libc::SIGBUS];
static BEFORE: OnceLock<[libc::sigaction; SIGNALS.len()]> = OnceLock::new();

/// 这条线程的备用信号栈（ADR 0246）。接信号的函数带着 `SA_ONSTACK`：程序的栈用完时（碰到栈底那一页），信号要在另一块栈上交。
///
/// 以前靠 Rust 标准库给它开的线程顺手装上；底座的代码搬进 dylib 以后，dylib 里的那份标准库没做过主程序的初始化，不再装，
/// 程序的栈用完时线程就卡住（exception/stack_overflow 那组题）。所以跑程序代码的线程开头自己装。
/// 已经有了就不动，返回的东西什么也不做；没有就要一块（前面一页不许碰，用穿了是错而不是盖掉别的），放好，丢掉时拆掉。
#[must_use = "丢掉就拆了"]
pub struct SignalStack(Option<(*mut c_void, usize)>);

/// 大小和标准库给的一样：macOS 的 SIGSTKSZ（<sys/signal.h>）
const SIGNAL_STACK: usize = libc::SIGSTKSZ;

/// 给这条线程装上备用信号栈，见 [`SignalStack`]。装不上（内存不够）就照没有的样子跑
pub fn signal_stack() -> SignalStack {
    // 安全：只问、只改这条线程自己的备用栈；要来的内存这条线程用完以前一直留着
    unsafe {
        let mut now: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut now) == 0 && now.ss_flags & libc::SS_DISABLE == 0 {
            return SignalStack(None);
        }
        let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
        let total = page + SIGNAL_STACK;
        let both = libc::PROT_READ | libc::PROT_WRITE;
        let start = libc::mmap(null_mut(), total, both, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0);
        if start == libc::MAP_FAILED {
            return SignalStack(None);
        }
        let stack = libc::stack_t { ss_sp: start.cast::<u8>().add(page).cast(), ss_size: SIGNAL_STACK, ss_flags: 0 };
        if libc::mprotect(start, page, libc::PROT_NONE) != 0 || libc::sigaltstack(&stack, null_mut()) != 0 {
            libc::munmap(start, total);
            return SignalStack(None);
        }
        SignalStack(Some((start, total)))
    }
}

impl Drop for SignalStack {
    fn drop(&mut self) {
        let Some((start, total)) = self.0 else { return };
        // macOS 关掉时也要给不小于 MINSIGSTKSZ 的大小（标准库里也这样写）
        let off = libc::stack_t { ss_sp: null_mut(), ss_size: SIGNAL_STACK, ss_flags: libc::SS_DISABLE };
        // 安全：关的是这条线程自己装的，关了以后才还内存
        unsafe {
            libc::sigaltstack(&off, null_mut());
            libc::munmap(start, total);
        }
    }
}

/// 程序给的地址，底座按原值碰。
#[derive(Debug, Clone, Copy)]
pub struct ProgramMemory(());

impl ProgramMemory {
    /// 第一次叫的时候装上接信号的函数。
    pub fn new() -> ProgramMemory {
        BEFORE.get_or_init(|| {
            SIGNALS.map(|signal| {
                // 安全：on_fault 只做信号里能做的事。先来的那个记在 BEFORE 里；装好到记下之间别的线程出错，
                // on_fault 会当成没有先来的，照默认处理
                unsafe {
                    let mut ours: libc::sigaction = std::mem::zeroed();
                    ours.sa_sigaction = on_fault as extern "C" fn(_, _, _) as usize;
                    ours.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                    // 挂起它的信号等交完异常再来：那时现场才是程序的（见 [`on_fault`]）
                    libc::sigemptyset(&mut ours.sa_mask);
                    libc::sigaddset(&mut ours.sa_mask, libc::SIGUSR2);
                    let mut before = std::mem::zeroed();
                    assert_eq!(libc::sigaction(signal, &ours, &mut before), 0);
                    before
                }
            })
        });
        ProgramMemory(())
    }
}

impl ProgramMemory {
    /// 写到程序给的地址。不能写就返回 false，前面能写的可能已经写了。
    pub fn write(&self, at: u64, bytes: &[u8]) -> bool {
        GUARD.set(false);
        // 安全：从自己的内存读；写到坏地址会回到 keainie_base_failed
        unsafe { keainie_base_copy(at as *mut u8, bytes.as_ptr() as u64, bytes.len()) != 0 }
    }
}

impl Default for ProgramMemory {
    fn default() -> Self {
        ProgramMemory::new()
    }
}

/// 碰了哪里、是不是写，答能不能补上。
pub type Helper = dyn Fn(u64, bool) -> Fault + Send + Sync;
static HELPER: AtomicPtr<Box<Helper>> = AtomicPtr::new(null_mut());

/// 以后有人碰了不许碰的内存，先问 `helper`。后来的换掉先来的；先来的不释放，别的线程可能正在用。
///
/// `helper` 在信号里执行，可以拿锁、申请内存：出错的总是程序的代码，或者这里的几条指令，那时这条线程没拿着底座的锁。
pub fn help_with(helper: Box<Helper>) {
    ProgramMemory::new();
    HELPER.store(Box::into_raw(Box::new(helper)), Ordering::Release);
}

/// 同一条指令在同一个地方最多连着再试几次。表里说能写、写了又出错，才会用到
const MOST_TRIES: u32 = 100;

thread_local! {
    /// 这条线程上一次碰程序的内存不行，是因为碰到了保护页（[`Memory::hit_guard`]）
    static GUARD: Cell<bool> = const { Cell::new(false) };
}

/// 碰不许碰的内存以后怎么办
#[derive(Clone, Copy, PartialEq, Eq)]
enum Help {
    /// 补好了，或者值得再试一次
    Again,
    /// 碰的是别处的保护页，保护已经去掉了：底座自己碰的算不行，程序的代码碰的要交给程序（ADR 0141、0175）
    Guard,
    /// 碰的是这条线程自己的栈，栈用完了：保底那几页已经提交。程序的代码碰的要交 STATUS_STACK_OVERFLOW（ADR 0247）
    Overflow,
    /// 不行
    No,
}

/// 摆异常记录以前，栈的保护页先去掉（ADR 0175）：`at` 是保护页、保护去掉了，答 true。
#[cfg(target_arch = "x86_64")]
pub(crate) fn unguard(at: u64) -> bool {
    // 安全：存进去以后就不释放
    unsafe { HELPER.load(Ordering::Acquire).as_ref() }.is_some_and(|helper| helper(at, true) == Fault::Guard)
}

fn helped(pc: u64, at: u64, write: bool) -> Help {
    thread_local!(static LAST: Cell<(u64, u64, u32)> = const { Cell::new((0, 0, 0)) });
    // 安全：存进去以后就不释放
    let Some(helper) = (unsafe { HELPER.load(Ordering::Acquire).as_ref() }) else { return Help::No };
    // grow：碰到的是不是正在执行 Windows 代码的这条线程自己的栈，是的话往下长一页（ADR 0143、0144），或者栈用完了（ADR 0247）
    let help = |grow: &dyn Fn(u64) -> Option<Growth>| {
        let tries = match helper(at, write) {
            Fault::Wrong => return Help::No,
            // 保护已经去掉了。线程自己的栈：往下长一页，接着执行，程序收不到异常（start_stack_grow）
            Fault::Guard => match grow(at) {
                Some(Growth::Grew(_)) => 0,
                Some(Growth::Overflow(_)) => return Help::Overflow,
                None => return Help::Guard,
            },
            Fault::Fixed => 0,
            Fault::Writable => match LAST.get() {
                (last_pc, last_at, tries) if (last_pc, last_at) == (pc, at) => tries + 1,
                _ => 1,
            },
        };
        LAST.set((pc, at, tries));
        if tries < MOST_TRIES {
            Help::Again
        } else {
            Help::No
        }
    };
    // Windows 代码出的错，要先换回 Mac 这一侧，才能用 Mac 的系统函数
    #[cfg(target_arch = "x86_64")]
    return crate::thread::on_mac_side(|thread| {
        // 本来就在 Mac 这一侧（系统调用正往程序的栈上写）：也是这条线程的栈。`_resetstkoflw` 给正用着的那页加上保护，
        // 头一个碰它的常是这次调用自己写答案（threads.c 的 `*_guarded`）
        let thread = thread.or_else(crate::thread::host_thread);
        help(&|at| thread.and_then(|t| t.grow_stack(at)))
    });
    #[cfg(not(target_arch = "x86_64"))]
    help(&|_| None)
}

/// 断点的陷阱号（Intel 手册卷 3「Exception and Interrupt Reference」）
#[cfg(target_arch = "x86_64")]
const BREAKPOINT: u16 = 3;
/// 单步、硬件断点的陷阱号，和 EFLAGS 里单步那一位（同上，「Debug Exceptions」）
#[cfg(target_arch = "x86_64")]
const DEBUG: u16 = 1;
#[cfg(target_arch = "x86_64")]
pub(crate) const TRAP_FLAG: u64 = 0x100;

/// 出错和挂起线程的信号（SIGUSR2，[`crate::suspend`]）可能同时到。Mac 先给一个摆好现场，再给另一个摆，后摆的先跑，它看到的现场是
/// 前一个的入口（[`crate::suspend::is_entry`]），不是程序。出错的在前时，挂起的先挡着（`sa_mask`）；挂起的在前时，出错的这一回
/// 什么都不做：前一个跑完，回到程序那条指令上，会再错一次（tools/nt-answers/stopping.c 的 `faulting*`）。断点不会再错：
/// 停下时指令指针已经越过 int3，记一笔，让前一个先退回去（[`crate::suspend::broke`]）。只认那一个地址：
/// 在信号处理里真的错了的照原来的办，不会原地打转
extern "C" fn on_fault(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    // 安全：带 SA_SIGINFO 时，第三个参数就是出错线程的 ucontext_t，改了它，返回时就从新的地方接着跑
    unsafe {
        let scene = &*context.cast::<libc::ucontext_t>();
        let machine = &mut *scene.uc_mcontext;
        #[cfg(target_arch = "x86_64")]
        let pc = machine.__ss.__rip;
        #[cfg(target_arch = "aarch64")]
        let pc = machine.__ss.__pc;
        if crate::suspend::is_entry(pc) {
            #[cfg(target_arch = "x86_64")]
            if signal == libc::SIGTRAP && machine.__es.__trapno == BREAKPOINT {
                crate::suspend::broke();
            }
            return;
        }
        #[cfg(target_arch = "x86_64")]
        let shift = crate::wow::float_shift(scene.uc_mcsize);
        #[cfg(target_arch = "x86_64")]
        match trap(signal, &*info, machine, shift) {
            Some(true) => return,
            Some(false) => return pass_on(signal, info, context, machine.__ss.__rip),
            None if signal != libc::SIGSEGV && signal != libc::SIGBUS => {
                return pass_on(signal, info, context, machine.__ss.__rip)
            }
            None => {}
        }
        // 是不是写：arm64 看 ESR 的 WnR 位（Arm 架构手册，数据异常的第 6 位），x86_64 看错误码的第 1 位（Intel 手册卷 3「Page-Fault Exception」）
        #[cfg(target_arch = "aarch64")]
        let (at, write) =
            (&mut machine.__ss.__pc, machine.__es.__esr >> 27 == 0b10010 && machine.__es.__esr & 0x40 != 0);
        #[cfg(target_arch = "x86_64")]
        let (at, write) = (&mut machine.__ss.__rip, machine.__es.__err & 2 != 0);
        let address = (*info).si_addr as u64;
        let (pc, help) = (*at, helped(*at, address, write));
        if help == Help::Again {
            return;
        }
        let failed = keainie_base_failed as *const () as u64;
        let ours = (keainie_base_guarded as *const () as u64..failed).contains(at);
        if ours && help == Help::Overflow {
            // 底座自己碰的（比如把结果写到程序栈上的缓冲区）把栈用完了：保底那几页已经提交，再碰一次就行。
            // 程序这时收不到异常（真 Windows 这时怎么报，还没问）
            return;
        }
        if ours {
            // 底座自己碰的：算不行，记下是不是保护页，各个调用照真 Windows 回答（guard_touch_by_*，ADR 0141）
            GUARD.set(help == Help::Guard);
            *at = failed;
            return;
        }
        // 程序的代码碰了别处的保护页，或者读写了坏地址、跳进了不能执行的页：把异常交给程序，两个参数是读 0、写 1、执行 8
        // 和碰的地址（文档「Creating Guard Pages」「EXCEPTION_RECORD」，答案 guard_touch_*、exception/read_reserved、
        // write_readonly、call_no_execute；错误码的第 1 位是写、第 4 位是取指令，Intel 手册卷 3「Page-Fault Exception」）。
        // 是不是程序的代码、交不交得了，`deliver_exception` 自己看（ADR 0175、0189）
        #[cfg(target_arch = "x86_64")]
        {
            let kind = (machine.__es.__err >> 1) as u64 & 9;
            // 栈用完了：两个参数一样是读写和碰的地址（答案 exception/stack_overflow：params=2 info0=1）
            let code = match help {
                Help::Guard => base_nt::Status::GUARD_PAGE_VIOLATION,
                Help::Overflow => base_nt::Status::STACK_OVERFLOW,
                _ => base_nt::Status::ACCESS_VIOLATION,
            };
            if crate::thread::deliver_exception(machine, shift, code, &[kind, address], 0) {
                // 访问违例多半是程序的毛病，查崩溃时要知道最早错在哪（ADR 0162）；有的程序靠它干活，所以只在详细模式里说
                if help != Help::Guard && crate::verbose_if_known() {
                    say_where(pc, address, write, "交给程序");
                }
                return;
            }
        }
        say_where(pc, address, write, "底座处理不了");
        pass_on(signal, info, context, pc);
    }
}

/// 不是这里的：交给先来的。没有先来的就恢复默认，返回后同一句再错一次，照常崩溃
fn pass_on(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void, pc: u64) {
    if signal != libc::SIGSEGV && signal != libc::SIGBUS {
        say_trap(pc, signal);
    }
    let which = SIGNALS.iter().position(|&s| s == signal).unwrap_or(0);
    // 安全：先来的是装在这几个信号上的处理函数，照它装的样子叫；参数原样转过去
    unsafe {
        match BEFORE.get().map(|b| b[which]) {
            Some(b) if b.sa_sigaction != libc::SIG_DFL && b.sa_sigaction != libc::SIG_IGN => {
                if b.sa_flags & libc::SA_SIGINFO != 0 {
                    let f: extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) =
                        std::mem::transmute(b.sa_sigaction);
                    f(signal, info, context);
                } else {
                    let f: extern "C" fn(c_int) = std::mem::transmute(b.sa_sigaction);
                    f(signal);
                }
            }
            _ => {
                libc::signal(signal, libc::SIG_DFL);
                // 断点停下时指令指针已经越过了 int3，返回后不会再停一次：自己再发一次，返回后照默认结束
                if signal == libc::SIGTRAP {
                    libc::raise(signal);
                }
            }
        }
    }
}

/// 除以零、断点、坏指令、特权指令（ADR 0191）：交给程序答 Some(true)，交不了 Some(false)，不是这几种 None。
///
/// 哪种信号对哪个状态码照标准答案（`exception/divide_by_zero`、`breakpoint`、`illegal_instruction`、`privileged_*`），
/// Rosetta 里给什么信号、陷阱号（Intel 手册卷 3「Exception and Interrupt Reference」的向量号）是实测的：
/// 除以零 SIGFPE（FPE_INTDIV），ud2 SIGILL（6），int3 SIGTRAP（3，指令指针已经越过它），hlt、rdmsr 这类 SIGSEGV（13，错误码 0）。
/// 对应关系也和 Wine 的 `dlls/ntdll/unix/signal_x86_64.c` 一样（LGPL，只看了对应关系）。
#[cfg(target_arch = "x86_64")]
fn trap(signal: c_int, info: &libc::siginfo_t, machine: &mut libc::__darwin_mcontext64, shift: usize) -> Option<bool> {
    use base_nt::Status;
    const GENERAL_PROTECTION: u16 = 13;
    // libc 这个版本没有它：macOS 的 <sys/signal.h> 里整数除以零是 7
    const FPE_INTDIV: c_int = 7;
    let rip = machine.__ss.__rip;
    // 安全：出这几种错时 CPU 已经取到了这条指令，它的字节都读得到；privileged 只读到这条指令里的字节
    let privileged = || base_nt::exception::privileged(|i| unsafe { *((rip + i as u64) as *const u8) });
    // back：断点停下时指令指针越过了 int3，交给程序以前退回去，出错的地址和接着执行的地址都指着它（答案 address=0 pc=0）
    let (code, information, back): (Status, &[u64], u64) = match (signal, machine.__es.__trapno) {
        // 除数是 0 是除以零，不是 0 就是商放不下（ADR 0192）
        (libc::SIGFPE, _) if info.si_code == FPE_INTDIV => match divisor_is_zero(machine) {
            true => (Status::INTEGER_DIVIDE_BY_ZERO, &[], 0),
            false => (Status::INTEGER_OVERFLOW, &[], 0),
        },
        (libc::SIGILL, _) if privileged() => (Status::PRIVILEGED_INSTRUCTION, &[], 0),
        (libc::SIGILL, _) => (Status::ILLEGAL_INSTRUCTION, &[], 0),
        // 断点带一个参数 0（答案 params=1 info0=0）
        (libc::SIGTRAP, BREAKPOINT) => {
            #[cfg(feature = "trace")]
            crate::calls::trace(format_args!("断点 {rip:#x}"));
            if crate::verbose_if_known() {
                // 多半是程序自己查出不对、要停下。在哪个文件里，照「程序映射了映像」那几行对
                say(format_args!("底座[{}]：程序停在断点 {rip:#x}\n", std::process::id()));
            }
            (Status::BREAKPOINT, &[0], 1)
        }
        // 走了一步：单步标志一回只管一步，处理的人要接着走得再设（twenty/dbg.c 每一步都重设）
        (libc::SIGTRAP, DEBUG) => {
            machine.__ss.__rflags &= !TRAP_FLAG;
            crate::debug::stepped();
            if crate::suspend::is_ours(rip) {
                // 单步走进了底座的系统调用：不在这里停，走过去
                return Some(true);
            }
            (Status::SINGLE_STEP, &[], 0)
        }
        (libc::SIGSEGV, GENERAL_PROTECTION) if machine.__es.__err == 0 && privileged() => {
            (Status::PRIVILEGED_INSTRUCTION, &[], 0)
        }
        // fail-fast（ADR 0265）：`__fastfail` 是 int 0x29，Rosetta 给一般保护错、错误码指着中断表第 0x29 项（实测）。
        // 真 Windows 不叫任何处理（向量化的、顶层过滤函数、atexit 都没有），整个进程马上以 STATUS_STACK_BUFFER_OVERRUN
        // 结束，给的代码是几都一样（答案 fastfail/int29_*）
        (libc::SIGSEGV, GENERAL_PROTECTION)
            if base_nt::exception::interrupt_vector(machine.__es.__err.into())
                == Some(base_nt::exception::FAST_FAIL_VECTOR) =>
        {
            if crate::verbose_if_known() {
                say(format_args!(
                    "底座：程序在 {rip:#x} 要求马上结束（fail-fast，代码 {:#x}）\n",
                    machine.__ss.__rcx as u32
                ));
            }
            crate::thread::on_mac_side(|_| crate::run::exit_now(Status::STACK_BUFFER_OVERRUN.0))
        }
        _ => return None,
    };
    machine.__ss.__rip = rip - back;
    if crate::thread::deliver_exception(machine, shift, code, information, back) {
        return Some(true);
    }
    machine.__ss.__rip = rip;
    Some(false)
}

/// 出 #DE 的那条除法指令的除数是不是 0（ADR 0192）。看不出来（不是认得的写法、读不到内存）当是 0，和以前一样答除以零。
#[cfg(target_arch = "x86_64")]
fn divisor_is_zero(machine: &libc::__darwin_mcontext64) -> bool {
    use base_nt::exception::{divisor, Divisor};
    let ss = &machine.__ss;
    let registers = [
        ss.__rax, ss.__rcx, ss.__rdx, ss.__rbx, ss.__rsp, ss.__rbp, ss.__rsi, ss.__rdi, ss.__r8, ss.__r9, ss.__r10,
        ss.__r11, ss.__r12, ss.__r13, ss.__r14, ss.__r15,
    ];
    let rip = ss.__rip;
    let narrow = ss.__cs != u64::from(crate::suspend::segments_here().cs);
    // 安全：CPU 已经取到了这条指令；divisor 只读到这条指令里的字节
    match divisor(|i| unsafe { *((rip + i as u64) as *const u8) }, &registers, rip, narrow) {
        Some(Divisor::Value(value)) => value == 0,
        Some(Divisor::Memory(at, size)) => {
            let mut bytes = [0u8; 8];
            // 底座读程序的内存要在 Mac 这一侧（读坏了靠线程局部的记号回来）。CPU 刚读过它，一般读得到
            let read = crate::thread::on_mac_side(|_| ProgramMemory::new().read(at, &mut bytes[..size]));
            !read || bytes == [0; 8]
        }
        None => true,
    }
}

/// 交不了的除以零、坏指令、断点：在终端说一句在哪条指令，和 [`say_where`] 一样不申请内存
fn say_trap(at: u64, signal: c_int) {
    let what = match signal {
        libc::SIGFPE => "算术出错（SIGFPE）",
        libc::SIGILL => "碰到坏指令（SIGILL）",
        libc::SIGTRAP => "停在断点（SIGTRAP）",
        _ => "出错",
    };
    say(format_args!("底座：程序在 {at:#x} {what}，底座处理不了\n"));
}

/// 底座处理不了的坏地址（`then` 说接下来怎样）：先在终端说一句在哪条指令、碰了哪个地址，不用调试器也知道崩在哪。
/// 交给先来的处理程序以后多半就崩了（Rust 自己的那个只认它的栈溢出）。在信号里，所以不申请内存，直接 `write` 到 2 号。
fn say_where(at: u64, address: u64, write: bool, then: &str) {
    let what = if write { "写" } else { "读或执行" };
    say(format_args!("底座：程序在 {at:#x} {what} {address:#x} 时出错，{then}\n"));
}

/// 在信号里往终端写一行：不申请内存，排在自己栈上直接 `write` 到 2 号
fn say(text: std::fmt::Arguments) {
    struct Line {
        bytes: [u8; 160],
        len: usize,
    }
    impl std::fmt::Write for Line {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            let end = self.len + s.len();
            self.bytes.get_mut(self.len..end).ok_or(std::fmt::Error)?.copy_from_slice(s.as_bytes());
            self.len = end;
            Ok(())
        }
    }
    let mut line = Line { bytes: [0; 160], len: 0 };
    if std::fmt::Write::write_fmt(&mut line, text).is_ok() {
        // 安全：写自己栈上的一段；终端关了就算了
        unsafe { libc::write(2, line.bytes.as_ptr().cast(), line.len) };
    }
}

/// 每一页碰一下。
fn touch(at: u64, len: usize, touch: unsafe extern "C" fn(u64, u64, usize) -> c_int) -> bool {
    GUARD.set(false);
    let Some(last) = (len as u64).checked_sub(1) else { return true };
    let Some(last) = at.checked_add(last) else { return false };
    let page = |a: u64| a / PAGE as u64;
    // 安全：碰到坏地址会回到 keainie_base_failed
    unsafe { touch(at, (page(at) + 1).wrapping_mul(PAGE as u64), (page(last) - page(at)) as usize) != 0 }
}

impl Memory for ProgramMemory {
    fn read_i64(&self, at: u64) -> Option<i64> {
        GUARD.set(false);
        let mut value = [0; 8];
        // 安全：写到自己的 8 个字节里；读到坏地址会回到 keainie_base_failed
        (unsafe { keainie_base_copy(value.as_mut_ptr(), at, 8) } != 0).then(|| i64::from_ne_bytes(value))
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        GUARD.set(false);
        // 安全：写到自己的 `out` 里；读到坏地址会回到 keainie_base_failed
        out.is_empty() || unsafe { keainie_base_copy(out.as_mut_ptr(), at, out.len()) } != 0
    }
    fn can_read(&self, at: u64, len: usize) -> bool {
        touch(at, len, keainie_base_touch_read)
    }
    fn can_write(&self, at: u64, len: usize) -> bool {
        touch(at, len, keainie_base_touch_write)
    }
    fn hit_guard(&self) -> bool {
        GUARD.get()
    }
    fn write(&self, at: u64, bytes: &[u8]) -> bool {
        ProgramMemory::write(self, at, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一次 32 个字节地拷（ADR 0281）：整块能碰的照样拷对，长短不齐的尾巴也对；拷到一半碰到不许碰的页答 false、不崩
    #[test]
    fn copies_run_in_blocks_and_still_stop_at_bad_pages() {
        let memory = ProgramMemory::new();
        let page = PAGE * 4; // 比 Apple 芯片的 16 KB 页大也行
                             // 安全：要两页新的，第二页改成不许碰；测完还回去
        let base = unsafe {
            let at = libc::mmap(
                null_mut(),
                page * 2,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            );
            assert_ne!(at, libc::MAP_FAILED);
            assert_eq!(libc::mprotect(at.cast::<u8>().add(page).cast(), page, libc::PROT_NONE), 0);
            at as u64
        };
        let pattern: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        for (len, skew) in [(1usize, 0u64), (31, 1), (32, 0), (33, 5), (100, 3), (1000, 7)] {
            assert!(memory.write(base + skew, &pattern[..len]), "{len}");
            let mut back = vec![0u8; len];
            assert!(memory.read(base + skew, &mut back), "{len}");
            assert_eq!(back, pattern[..len], "{len} 个、错开 {skew}");
        }
        let edge = base + page as u64 - 40;
        let mut back = vec![0u8; 100];
        assert!(!memory.read(edge, &mut back), "跨进不许碰的页");
        assert!(!memory.write(edge, &pattern[..100]));
        assert!(memory.read(edge, &mut back[..40]), "刚好到边上");
        // 安全：还回去
        unsafe { libc::munmap(base as *mut c_void, page * 2) };
    }

    fn now() -> libc::stack_t {
        // 安全：只问这条线程自己的
        unsafe {
            let mut stack: libc::stack_t = std::mem::zeroed();
            assert_eq!(libc::sigaltstack(std::ptr::null(), &mut stack), 0);
            stack
        }
    }

    #[test]
    fn a_thread_without_a_signal_stack_gets_one_until_it_is_dropped() {
        std::thread::spawn(|| {
            // 测试程序里标准库给新线程装了一块：先关掉，像 dylib 里的标准库开的线程那样（ADR 0246）
            let before = now();
            let off = libc::stack_t { ss_sp: null_mut(), ss_size: SIGNAL_STACK, ss_flags: libc::SS_DISABLE };
            // 安全：只改这条线程自己的，最后还原
            unsafe { assert_eq!(libc::sigaltstack(&off, null_mut()), 0) };
            let ours = signal_stack();
            let on = now();
            assert_eq!((on.ss_flags & libc::SS_DISABLE, on.ss_size), (0, SIGNAL_STACK));
            // 已经有了就不动，丢掉也不拆
            drop(signal_stack());
            assert_eq!((now().ss_sp, now().ss_flags & libc::SS_DISABLE), (on.ss_sp, 0));
            drop(ours);
            assert_ne!(now().ss_flags & libc::SS_DISABLE, 0);
            if before.ss_flags & libc::SS_DISABLE == 0 {
                // 安全：还回标准库那一块，线程结束时它自己拆
                unsafe { assert_eq!(libc::sigaltstack(&before, null_mut()), 0) };
            }
        })
        .join()
        .unwrap();
    }
}
