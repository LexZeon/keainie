// SPDX-License-Identifier: LGPL-2.1-or-later
//! Windows 的线程数据块（TEB）和进程数据块（PEB），以及进出 Windows 代码时的切换（ADR 0128）。
//!
//! 64 位的 Windows 代码固定从 `gs:0x30`、`gs:0x58`、`gs:0x60` 找到它们，编译时就写死了。macOS 上 gs 指着系统自己的线程数据，
//! 所以只能往里面写这几格。写这三格参考了 Wine：dlls/ntdll/unix/signal_x86_64.c（CrossOver 26.3.0 的源码），
//! Copyright 1999, 2005 Alexandre Julliard，LGPL-2.1-or-later。
//! 和 Wine 不同的是，这里每次回到 Mac 代码都把系统的原值换回去。
//!
//! 另外换几格：`gs:0x08`、`gs:0x10`（栈的两头）、`gs:0x20`（当前纤程，winnt.h 的 `GetCurrentFiber` 就地展开成取它）、`gs:0x28`（留给
//! 程序随便用的，Go 的运行时拿它放自己的线程）、`gs:0x68`（上一次的错误号，ADR 0405）。程序也直接从 gs 取它们：MSYS2 的运行时靠栈底找
//! 自己的线程数据，MSVC 编的探栈看栈的低头，Unity 的 Mono 叫完系统接口从 0x68 取错误号。没换以前读到的是 macOS 自己的东西
//! （errno 的地址、Mach 端口号）。换过去的是抄来的一份，两边会各写各的：见 [`Thread::enter`]、[`Thread::leave`]。
//!
//! 各项的位置：前 0x38 字节是公开文档里的 NT_TIB；0x58 是 x64 编译器取线程局部变量的地方；0x60 是文档「TEB structure」里的 PEB 指针。
//!
//! 栈也换（ADR 0144）：Windows 代码在线程自己的 Windows 栈上跑（从内存表要的，ADR 0143），回到 Mac 这边的代码在 Mac 线程自己的栈上跑。
//! 程序的栈可能很小，也不该看到底座用了多少；Mac 这边的代码也不该踩到程序的保护页。

use crate::blocks::{Blocks, ProcessBlocks, StackBlock, TebBlock};
use crate::callback::Brought;
use crate::calls::Arguments;
use crate::low;
use crate::module::{Error, Region};
use crate::resume::{self, Context};
use base_nt::context::{self, Segments};
use base_nt::space::Growth;
use base_nt::start::Start;
use base_nt::Status;
use std::arch::asm;
use std::cell::{Cell, UnsafeCell};
use std::ffi::c_void;
use std::sync::Arc;

const STACK_BASE: usize = 0x08;
const STACK_LIMIT: usize = 0x10;
/// 当前纤程（文档「NT_TIB」的 FiberData）
const FIBER_DATA: usize = 0x20;
/// 留给程序用的一格（文档「NT_TIB」的 ArbitraryUserPointer）
const ARBITRARY: usize = 0x28;
const SELF: usize = 0x30;
/// 真 Windows 上总是 0（tools/nt-answers/twenty/gsteb.c）；和 [`SELF`] 挨着，一起换不多花
const ENVIRONMENT: usize = 0x38;
/// 进程号、线程号（CLIENT_ID；文档「TEB structure」没列，位置照 Wine 的 include/winternl.h）。`GetCurrentThreadId` 从这里读
const CLIENT_ID: usize = 0x40;
const THREAD_ID: usize = CLIENT_ID + 8;
/// 不叫 dll 的线程通知这些（Wine 的 include/winternl.h）
const SAME_TEB_FLAGS: usize = 0x17ee;
const TLS_POINTER: usize = 0x58;
const PEB: usize = 0x60;
/// 上一次的错误号（`GetLastError` 答的），前 4 个字节
const LAST_ERROR: usize = crate::wine::TEB_LAST_ERROR as usize;
/// 上一次 gs 和 TEB 里的错误号写成一样时是几（4 个字节，在 TEB 里没有人用的 Instrumentation 第三格）。程序有三种写法：叫
/// `SetLastError`（两处和这里都写，补丁 0900）、直接写 gs、拿着 TEB 的指针写（Go 的运行时，runtime/sys_windows_amd64.s 的 asmstdcall）。
/// gs 里的和这个不一样，是后来有人写了 gs，以它为准；一样的以 TEB 里的为准。系统库的 `GetLastError` 照同一条认
const LAST_ERROR_AGREED: usize = 0x16c8;

/// 走 ntdll.dll 自己的启动流程时，Wine 的 unix 侧先填好的几项（ADR 0162；Wine 的 dlls/ntdll/unix/virtual.c 里的 init_teb，
/// 位置照 include/winternl.h）：activation context 的栈指着 TEB 自带的那一个、它的空链表指着自己；静态 Unicode 串的缓冲区；
/// 栈预留那一块的开头。
const ACTIVATION_CONTEXT_STACK: usize = 0x290;
const FRAME_LIST_CACHE: usize = 0x298;
const ACTIVATION_CONTEXT_STACK_POINTER: usize = 0x2c8;
const STATIC_UNICODE_STRING: usize = 0x1258;
const STATIC_UNICODE_BUFFER: usize = 0x1268;
/// 261 个字符
const STATIC_UNICODE_BYTES: usize = 0x20a;
const DEALLOCATION_STACK: usize = 0x1478;
/// 程序设的栈的保底（文档「SetThreadStackGuarantee」）：kernelbase 写在这里，栈用完时照它留（ADR 0247）。
/// 实测：设 0x5000 以后整个 TEB 只有这 4 个字节变了；位置和 Wine 的 include/winternl.h 的 GuaranteedStackBytes 一样
const GUARANTEED_STACK_BYTES: usize = 0x1748;
/// Wine 在 macOS 上给自己的 ntdll.dll 留的话（TEB 的 Instrumentation 第一格，位置照 include/winternl.h）：这条线程的 gs 指着哪。
/// ntdll.dll 换 TLS 指针时，TEB 里的和 gs 里的两处都写（dlls/ntdll/loader.c 的 alloc_thread_tls、alloc_tls_slot、LdrShutdownThread）；
/// 没有它就只写 TEB，gs 里的要等下一次系统调用回去时才跟上，这中间程序的 TLS 回调读到的是空指针
const GS_BASE: usize = 0x16b8;

/// 线程本地存储的头 64 格（文档「TEB structure」的 TlsSlots），和放着后面 1024 格的那一块的指针（TlsExpansionSlots）。
///
/// 程序直接从 gs 读写它们：Mono 编出来的代码、Go 的运行时都这样（真 Windows 的 tools/nt-answers/gstls.c）。以 gs 里的为准，kernelbase
/// 的 TlsAlloc、TlsSetValue 两处都写（补丁 0060）。在 Mac 上是 pthread 的 656 到 719 号和 752 号键（[`keep_keys`] 占着），
/// 进出 Windows 时不用换。
const TLS_SLOTS: usize = 0x1480;
const TLS_SLOT_COUNT: usize = 64;
const TLS_EXPANSION_SLOTS: usize = 0x1780;

/// 在跑着的线程，各自的 gs 指着哪。放掉一格本地存储时别的线程里的也要清；拿着锁，那条线程就还没结束
static RUNNING: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

fn running() -> std::sync::MutexGuard<'static, Vec<usize>> {
    RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 每条线程的 gs 里第 `index` 格清零（`ThreadZeroTlsCell`）；后面 1024 格不在 gs 里
pub(crate) fn clear_tls_slot(index: usize) {
    if index < TLS_SLOT_COUNT {
        for base in running().iter() {
            let at = (base + TLS_SLOTS + 8 * index) as *mut usize;
            // 安全：在 [`RUNNING`] 里的线程还没结束，它的线程数据在；按 8 字节对齐
            unsafe { std::sync::atomic::AtomicUsize::from_ptr(at) }.store(0, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// 占住 [`TLS_SLOTS`]、[`TLS_EXPANSION_SLOTS`] 对着的 pthread 键，Mac 的库就拿不到它们。键从 258 号起挨个发，
/// 要一直要到最后那个，多要的还掉（495 个，一共 55 微秒）；没有收尾函数，线程结束时 Mac 不碰里面的值
fn keep_keys() {
    const FIRST: usize = TLS_SLOTS / 8;
    const LAST: usize = TLS_EXPANSION_SLOTS / 8;
    let mut ours = 0;
    let mut spare = Vec::with_capacity(LAST);
    loop {
        let mut key: libc::pthread_key_t = 0;
        // 安全：key 是自己的；没有收尾函数
        if unsafe { libc::pthread_key_create(&mut key, None) } != 0 {
            break;
        }
        match key as usize {
            at if (FIRST..FIRST + TLS_SLOT_COUNT).contains(&at) || at == LAST => ours += 1,
            _ => spare.push(key),
        }
        if key as usize >= LAST {
            break;
        }
    }
    for key in spare {
        // 安全：刚要来的，没有人用过
        unsafe { libc::pthread_key_delete(key) };
    }
    if ours != TLS_SLOT_COUNT + 1 {
        diagnostic!("底座：线程本地存储的 {} 格只占住了 {ours} 格", TLS_SLOT_COUNT + 1);
    }
}

/// 这条线程要进 Windows 了：那几格清零（Mac 会拿结束了的线程留下的那块内存给新的用），记下它的 gs 指着哪
fn begin_tls(base: usize) {
    static KEPT: std::sync::Once = std::sync::Once::new();
    KEPT.call_once(keep_keys);
    // 安全：自己这条线程的，没有别的人用（见 [`TLS_SLOTS`]）
    unsafe {
        asm!(
            "2:",
            "mov qword ptr gs:[{at} + {start}], 0",
            "add {at}, 8",
            "cmp {at}, {size}",
            "jb 2b",
            "mov qword ptr gs:[{more}], 0",
            at = inout(reg) 0usize => _,
            start = const TLS_SLOTS, size = const TLS_SLOT_COUNT * 8, more = const TLS_EXPANSION_SLOTS,
            options(nostack)
        );
    }
    if base != 0 {
        running().push(base);
    }
}

/// 这条线程不再回 Windows 了，在它自己上叫
fn end_tls(base: usize) {
    running().retain(|&at| at != base);
}

/// 借来的 ntdll.dll 开线程时从现场所在的那一页往下清这么多（dlls/ntdll/signal_x86_64.c 的 signal_start_thread，15 页）
const START_CLEARS: u64 = 0xf000;

/// Wine 的 64 位 ntdll.dll 认定的线程数据块：64 位 TEB 0x2000、32 位 TEB 0x1000、放调试输出的 0x800
/// （Wine 的 dlls/ntdll/unix/unix_private.h 里的 teb_size、thread.c 里的 get_info）。小了调试输出会写到块外面（ADR 0162）
const WINE_TEB_SIZE: usize = 0x3800;
/// 数据块后面一格放底座自己的 `Thread` 的地址。系统调用进来时靠它找回来
const OURS: usize = WINE_TEB_SIZE;
/// 再后面一格放「要不要停一停」那个字节的地址（[`base_nt::thread::Thread::pending_at`]）：回程序的最后几条指令自己看
pub(crate) const PENDING: usize = OURS + 8;
/// 每条线程要的一块
const BLOCK_SIZE: usize = 0x4000;
const _: () = assert!(PENDING + 8 <= BLOCK_SIZE);
/// 没有当哪个 Windows 线程的（测试直接跑 Windows 代码），没人挂起它
static NEVER: u8 = 0;

/// gs 里要换的几格在哪：[`Slots`] 照这个次序。挨着的两格排在一起，一条指令搬两格（每次系统调用都要换两遍）
///
/// 进程号、线程号也在里面：Qt 6 的 `QThread::currentThreadId` 展开成直接取 `gs:0x48`（qtbase 的 qthread.h）。那一格在 Mac 上是
/// libdispatch 放信号量的，几条线程读到同一个数，从别的线程发来的信号就当场叫、不排队，界面和工作线程一起改同一样东西
///
/// 0x18（SubSystemTib，真 Windows 上总是 0）不能换：Mac 上是这条线程的 Mach 端口号，别的线程 `pthread_kill`、
/// `pthread_from_mach_thread_np` 都从那里取（apple-oss-distributions 的 libpthread 的 src/pthread.c），换掉就挂不起它了
const SLOTS: [usize; 11] = [
    STACK_BASE,
    STACK_LIMIT,
    FIBER_DATA,
    ARBITRARY,
    CLIENT_ID,
    THREAD_ID,
    TLS_POINTER,
    PEB,
    LAST_ERROR,
    SELF,
    ENVIRONMENT,
];
/// 前面这几格，程序会直接往 gs 里写（自己换栈、换纤程的），出来时要抄回 TEB。[`LAST_ERROR`] 也会写，另照 [`LAST_ERROR_AGREED`] 认
const WRITTEN: usize = 4;
/// [`TLS_POINTER`]、[`LAST_ERROR`] 在 [`Slots`] 里排第几
const TLS_POINTER_AT: usize = 6;
const LAST_ERROR_AT: usize = 8;
const _: () = assert!(SLOTS[TLS_POINTER_AT] == TLS_POINTER && SLOTS[LAST_ERROR_AT] == LAST_ERROR);
type Slots = [usize; SLOTS.len()];

/// 换成程序那边的：从线程数据块 `teb` 抄进 gs，顺便记下给了什么（`given`、[`LAST_ERROR_AGREED`]）。
/// 0x30 那一格（和挨着的 0x38）最先写，回去时最后写：信号来时照它认在哪一侧。不经过栈上的临时一份，每次系统调用省几纳秒。
///
/// 安全：只能在自己的线程上用，`teb` 是它的数据块；从这以后、[`put_mac`] 以前，不能让 macOS 用到这几格：0x60（localtime、线程退出）、
/// 0x68（gmtime、线程退出）、0x08（errno）、0x10（Mach 调用的回信端口）、0x20（线程的优先档）、0x28（libdispatch 的工作线程用）、
/// 0x38（setjmp 打乱指针的数）、0x40（Mach 的专用回信端口）、0x48（libdispatch 的信号量），各是什么照 apple-oss-distributions 的
/// libsyscall/os/tsd.h 和 libpthread 的 private/pthread/tsd_private.h。
#[inline(always)]
unsafe fn put_windows(teb: *mut u8, given: *mut [usize; WRITTEN]) {
    // 安全：叫的人保证
    unsafe {
        asm!(
            "movups {a}, [{teb} + 0x30]",
            "movups gs:[0x30], {a}",
            "movups {a}, [{teb} + 0x08]",
            "movups gs:[0x08], {a}",
            "movups [{given}], {a}",
            "movups {a}, [{teb} + 0x20]",
            "movups gs:[0x20], {a}",
            "movups [{given} + 0x10], {a}",
            "movups {a}, [{teb} + 0x40]",
            "movups gs:[0x40], {a}",
            "movups {a}, [{teb} + 0x58]",
            "movups gs:[0x58], {a}",
            "mov {e:e}, [{teb} + 0x68]",
            "mov gs:[0x68], {e}",
            "mov [{teb} + {agreed}], {e:e}",
            teb = in(reg) teb,
            given = in(reg) given,
            agreed = const LAST_ERROR_AGREED,
            a = out(xmm_reg) _, e = out(reg) _,
            options(nostack, preserves_flags)
        );
    }
}

/// 换回 Mac 的原值。
///
/// 安全：`mac` 是进去以前从同一条线程读到的
#[inline(always)]
unsafe fn put_mac(mac: *const Slots) {
    // 安全：叫的人保证；从 mac 里读，正好这几格
    unsafe {
        asm!(
            "movups {a}, [{mac}]",
            "movups gs:[0x08], {a}",
            "movups {a}, [{mac} + 0x10]",
            "movups gs:[0x20], {a}",
            "movups {a}, [{mac} + 0x20]",
            "movups gs:[0x40], {a}",
            "movups {a}, [{mac} + 0x30]",
            "movups gs:[0x58], {a}",
            "mov {e}, [{mac} + 0x40]",
            "mov gs:[0x68], {e}",
            "movups {a}, [{mac} + 0x48]",
            "movups gs:[0x30], {a}",
            mac = in(reg) mac,
            a = out(xmm_reg) _, e = out(reg) _,
            options(nostack, preserves_flags)
        );
    }
}

/// 记下 gs 里现在的几格。一次搬多宽和 [`put_mac`] 一样：刚写的两半合起来一次读，处理器要等它们落地
///
/// 安全：`into` 放得下
#[inline(always)]
unsafe fn take_mac(into: *mut Slots) {
    // 安全：gs 总是指着本线程的数据，只读；写进 into，正好这几格
    unsafe {
        asm!(
            "movups {a}, gs:[0x08]",
            "movups [{into}], {a}",
            "movups {a}, gs:[0x20]",
            "movups [{into} + 0x10], {a}",
            "movups {a}, gs:[0x40]",
            "movups [{into} + 0x20], {a}",
            "movups {a}, gs:[0x58]",
            "movups [{into} + 0x30], {a}",
            "mov {e}, gs:[0x68]",
            "mov [{into} + 0x40], {e}",
            "movups {a}, gs:[0x30]",
            "movups [{into} + 0x48], {a}",
            into = in(reg) into,
            a = out(xmm_reg) _, e = out(reg) _,
            options(nostack, preserves_flags)
        );
    }
}

// 换栈执行 `run(data)`（rdi = save，rsi = load，rdx = run，rcx = data）：现在的栈指针记进 `*save`，嵌套着进出时另一边从那里往下接着用；
// 栈指针换成 `*load`（往下对齐到 16），执行完换回来，`*save` 恢复成原来的值。rbp 记着来的地方，.cfi 照它写，
// 所以出了这个函数也能一层一层往回找（panic、回溯）。
std::arch::global_asm!(
    ".globl _keainie_base_switch",
    "_keainie_base_switch:",
    ".cfi_startproc",
    "push rbp",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset rbp, -16",
    "mov rbp, rsp",
    ".cfi_def_cfa_register rbp",
    "push rbx",
    ".cfi_offset rbx, -24",
    "push qword ptr [rdi]",
    "mov rbx, rdi",
    "mov qword ptr [rdi], rsp",
    "mov rsp, qword ptr [rsi]",
    "and rsp, -16",
    "mov rdi, rcx",
    "call rdx",
    "lea rsp, [rbp - 16]",
    "pop qword ptr [rbx]",
    "pop rbx",
    "pop rbp",
    ".cfi_def_cfa rsp, 8",
    "ret",
    ".cfi_endproc",
);

extern "C" {
    fn keainie_base_switch(save: *mut u64, load: *const u64, run: extern "C" fn(*mut c_void), data: *mut c_void);
}

// 照 Wine 的 unix 侧进 ntdll.dll 自己的启动流程（ADR 0162）：rcx 指着摆好的 CONTEXT，rsp 在它下面 8 字节（当返回地址的那一格），
// 跳到 LdrInitializeThunk（rdi = CONTEXT，rsi = LdrInitializeThunk）。它做完准备用 NtContinue 照 CONTEXT 接着执行，不会回来。
//
// 从底座直接进程序的三处（这里、keainie_base_resume、keainie_base_call_back）和 entry.rs 的 `look` 一样，最后几条指令自己看要不要停：
// 要停的什么也没动就返回，叫的人停好了再来。看过了、还没进程序的那几条（…_out 到 …_end）里被挂起，信号处理替它走完（[`stop_here`]）
std::arch::global_asm!(
    ".globl _keainie_base_jump",
    "_keainie_base_jump:",
    "mov r11, gs:[0x30]",
    "mov r11, [r11 + {pending}]",
    // 启动时先让 ntdll 初始化，排队的调用从它第一次回程序的地方交。
    "test byte ptr [r11], {stop}",
    ".globl _keainie_base_jump_out",
    ".alt_entry _keainie_base_jump_out",
    "_keainie_base_jump_out:",
    "jne 2f",
    "mov rcx, rdi",
    "lea rsp, [rdi - 8]",
    "jmp rsi",
    ".globl _keainie_base_jump_end",
    ".alt_entry _keainie_base_jump_end",
    "_keainie_base_jump_end:",
    "2: ret",
    pending = const PENDING,
    stop = const !base_nt::thread::SPECIAL,
);

extern "C" {
    fn keainie_base_jump(context: u64, to: u64);
    fn keainie_base_jump_out();
    fn keainie_base_jump_end();
}

// NtContinue 的最后一步（ADR 0167）：rdi 指着底座自己的一份 CONTEXT（16 字节对齐，`prepare_to_continue` 查过），照它换掉寄存器，
// 从它的 Rip 接着执行。位置照文档「CONTEXT structure」。给了浮点那组的先用 fxrstor 换 x87、MXCSR 和 xmm0～15。
// 换到新的栈上以后，先把 Rip 和标志压在栈下面，整数寄存器都换好、rdi 最后换，再 popfq、ret：
// 栈指针以下的地方本来就随时会被覆盖（Windows 的 x64 约定没有红区），碰到保护页时照常往下长。
// 要停一停的什么也没动就返回，见 keainie_base_jump
std::arch::global_asm!(
    ".globl _keainie_base_resume",
    "_keainie_base_resume:",
    "mov r11, gs:[0x30]",
    "mov r11, [r11 + {pending}]",
    "test byte ptr [r11], sil",
    ".globl _keainie_base_resume_out",
    ".alt_entry _keainie_base_resume_out",
    "_keainie_base_resume_out:",
    "jne 3f",
    "test dword ptr [rdi + 0x30], 8",
    "jz 2f",
    "fxrstor [rdi + 0x100]",
    "2:",
    "mov rsp, qword ptr [rdi + 0x98]",
    "push qword ptr [rdi + 0xf8]",
    "mov eax, dword ptr [rdi + 0x44]",
    "push rax",
    "mov rax, qword ptr [rdi + 0x78]",
    "mov rcx, qword ptr [rdi + 0x80]",
    "mov rdx, qword ptr [rdi + 0x88]",
    "mov rbx, qword ptr [rdi + 0x90]",
    "mov rbp, qword ptr [rdi + 0xa0]",
    "mov rsi, qword ptr [rdi + 0xa8]",
    "mov r8, qword ptr [rdi + 0xb8]",
    "mov r9, qword ptr [rdi + 0xc0]",
    "mov r10, qword ptr [rdi + 0xc8]",
    "mov r11, qword ptr [rdi + 0xd0]",
    "mov r12, qword ptr [rdi + 0xd8]",
    "mov r13, qword ptr [rdi + 0xe0]",
    "mov r14, qword ptr [rdi + 0xe8]",
    "mov r15, qword ptr [rdi + 0xf0]",
    "mov rdi, qword ptr [rdi + 0xb0]",
    "popfq",
    "ret",
    ".globl _keainie_base_resume_end",
    ".alt_entry _keainie_base_resume_end",
    "_keainie_base_resume_end:",
    "3: ret",
    pending = const PENDING,
);

extern "C" {
    fn keainie_base_resume(context: *const Context, check: u8);
    fn keainie_base_resume_out();
    fn keainie_base_resume_end();
}

// 新开的线程的出口（ADR 0194）：`keainie_base_run_thread(run, data, exit)` 存好 Mac 这边要保存的寄存器，栈指针记进 `*exit`，
// 再执行 `run(data)`。线程结束自己时，回到 Mac 这一侧以后用 `keainie_base_leave_thread(*exit)` 跳回来，
// 像 `run` 返回了一样接着往下：中间那几层（进 Windows、系统调用进来的几层）都丢掉，Windows 那边的栈帧 Rust 退不出去。
std::arch::global_asm!(
    ".globl _keainie_base_run_thread",
    "_keainie_base_run_thread:",
    "push rbp",
    "push rbx",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "sub rsp, 8",
    "mov qword ptr [rdx], rsp",
    "mov rax, rdi",
    "mov rdi, rsi",
    "call rax",
    "jmp 1f",
    ".globl _keainie_base_leave_thread",
    "_keainie_base_leave_thread:",
    "mov rsp, rdi",
    "1:",
    "add rsp, 8",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
);

extern "C" {
    fn keainie_base_run_thread(run: extern "C" fn(*mut c_void), data: *mut c_void, exit: *mut u64);
    fn keainie_base_leave_thread(exit: u64) -> !;
}

// 进用户态回调（ADR 0229）：栈指针换成 rdi（摆好的头，16 字节对齐），跳到 rsi（ntdll.dll 的 KiUserCallbackDispatcher）。
// 不回来：程序用 NtCallbackReturn 回去时，线程从开回调的那一层（keainie_base_run_thread 记下的地方）接着执行。
// 挂起着的什么也没动就返回，见 keainie_base_jump；只看挂起着没有，外面那次系统调用回去时要换的寄存器不归这里管
std::arch::global_asm!(
    ".globl _keainie_base_call_back",
    "_keainie_base_call_back:",
    "mov r11, gs:[0x30]",
    "mov r11, [r11 + {pending}]",
    "test byte ptr [r11], {suspended}",
    ".globl _keainie_base_call_back_out",
    ".alt_entry _keainie_base_call_back_out",
    "_keainie_base_call_back_out:",
    "jnz 2f",
    "mov rsp, rdi",
    "jmp rsi",
    ".globl _keainie_base_call_back_end",
    ".alt_entry _keainie_base_call_back_end",
    "_keainie_base_call_back_end:",
    "2: ret",
    pending = const PENDING,
    suspended = const base_nt::thread::SUSPENDED,
);

extern "C" {
    fn keainie_base_call_back(frame: u64, to: u64);
    fn keainie_base_call_back_out();
    fn keainie_base_call_back_end();
}

// 回程序以前先跑排给这条线程的调用（[`Thread::before_queued`]）。system_call 答完以后不回 ntdll.dll 的入口，回到这里：
// 该留着的寄存器（rbx、rbp、rsi、rdi、r12～r15、xmm6～xmm15、两个浮点控制字）这时都已经是程序的，只有在这里才拿得全；
// rax 是答的，栈顶和真回去时一样。在栈顶下面照 `AtReturn` 存成一份交给 `queued`，不再回来。
// 入口在这次调用的参数下面存的那一整块（[`crate::entry::SAVED`]，栈顶在参数下面 8 个字节）先空着：正要回来时被挂起的，已经说过停在
// 这次调用里，别的线程正照那一块取、换寄存器，`queued` 里等他们完了才动得（tools/nt-answers/stopping.c 的 `registers_queued*`）
std::arch::global_asm!(
    ".globl _keainie_base_queued",
    "_keainie_base_queued:",
    "mov rcx, rsp",
    "sub rsp, {room}",
    "and rsp, -16",
    "fxsave [rsp + 0x20]",
    "mov [rsp + 0x220], rax",
    "mov [rsp + 0x228], rbx",
    "mov [rsp + 0x230], rcx",
    "mov [rsp + 0x238], rbp",
    "mov [rsp + 0x240], rsi",
    "mov [rsp + 0x248], rdi",
    "mov [rsp + 0x250], r12",
    "mov [rsp + 0x258], r13",
    "mov [rsp + 0x260], r14",
    "mov [rsp + 0x268], r15",
    "lea rcx, [rsp + 0x20]",
    "call {queued}",
    "ud2",
    queued = sym queued,
    room = const QUEUED_ROOM,
);

/// keainie_base_queued 把栈顶往下挪多少：底下留 0x20 给被调用的人，上面是 [`AtReturn`]，再上面空着入口存的
const QUEUED_ROOM: usize = 0x280 + crate::entry::SAVED as usize;
// 栈顶在参数下面 8 个字节，对齐时还可能再往下：`AtReturn` 的末尾不高过入口存的那一块的开头
const _: () = assert!(8 + QUEUED_ROOM - 0x20 - std::mem::size_of::<AtReturn>() >= crate::entry::SAVED as usize);

extern "C" {
    fn keainie_base_queued();
}

/// keainie_base_queued 的地址：入口的返回地址换成了它（[`Thread::before_queued`]）的认得出来
pub(crate) fn queued_at() -> u64 {
    keainie_base_queued as *const () as u64
}

/// 系统调用答完、正要回程序那一刻的寄存器（keainie_base_queued 存的）
#[repr(C, align(16))]
struct AtReturn {
    /// `fxsave` 的：x87、MXCSR、xmm0～15
    flt_save: [u8; 512],
    rax: u64,
    rbx: u64,
    rsp: u64,
    rbp: u64,
    rsi: u64,
    rdi: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
}

extern "win64" fn queued(now: *const AtReturn) -> ! {
    // 安全：刚从系统调用回到程序那一侧，gs 还指着这条线程的数据块；now 指着上面存好的一份
    let (thread, now) = unsafe { (Thread::current(), &*now) };
    thread.mac(|| thread.queued(now))
}

/// 正在回答的系统调用（[`CALL`]）
type Call = Option<(*const c_void, u64)>;

thread_local! {
    /// 正在回答的系统调用：哪条线程（`Thread`，生命期抹掉了）、参数从哪里起。开回调要知道回到哪；
    /// 只在 Mac 这一侧回答的时候有，套着的调用回答完换回外面那一次的
    static CALL: Cell<Call> = const { Cell::new(None) };
    /// 这条 Mac 线程的 `Thread`（生命期抹掉了），信号里在 Mac 这一侧时靠它找
    static HOST: Cell<*const c_void> = const { Cell::new(std::ptr::null()) };
    /// 正在运行时里 Mac 那一半的库里（它们是 C，不能从中间退出来）
    static IN_LIBRARY: Cell<bool> = const { Cell::new(false) };
}

/// 要这条线程结束时，现在能不能从等的地方直接退到进系统调用那里（[`base_nt::wait::may_leave`]）
fn may_leave() -> bool {
    CALL.get().is_some() && !IN_LIBRARY.get()
}

/// 这条线程正在 Mac 的库里（信号处理里问的）
pub(crate) fn in_library() -> bool {
    IN_LIBRARY.get()
}

/// 开着的一层回调，放在开它的那一层的 Mac 栈上：从哪里接着执行、外面一层、程序带回来的
struct Opened {
    /// keainie_base_run_thread 记下的栈指针
    point: u64,
    outer: *mut Opened,
    /// 连它自己一共开着几个（不算的不加，[`crate::callback::uncounted`]）
    depth: u32,
    /// 开它的 `Thread`（生命期抹掉了）
    thread: *const c_void,
    /// 开它的那次调用的参数从哪里起（[`Thread`] 的 `at`）
    at: u64,
    /// 别人在那次调用里换过的寄存器：等它回去才用
    aside: Cell<Option<Box<[u8; context::SIZE]>>>,
    frame: u64,
    dispatcher: u64,
    result: Option<(u32, Brought)>,
}

/// 停在系统调用里时别人换过的寄存器 `wanted`：照它接着跑，Rax 还是这次调用的答案。不能照它跑的（段寄存器不对这些）是 None
fn instead(mut wanted: Box<[u8; context::SIZE]>, answer: u64) -> Option<Box<Context>> {
    context::put_answer(&mut wanted, answer);
    context::prepare_to_continue(&mut wanted).ok()?;
    Some(Box::new(Context(*wanted)))
}

/// 见 [`crate::callback::user_callback`]
pub(crate) fn call_back(id: u32, arguments: &[u8]) -> Result<(u32, Brought), Status> {
    let Some(call) = CALL.get() else { return Err(Status::NOT_IMPLEMENTED) };
    // 安全：CALL 只在这条线程回答系统调用的时候有，那时它的 Thread 一直在
    let thread = unsafe { &*call.0.cast::<Thread>() };
    let at = thread.at.get();
    let back = thread.call_back(call.1, id, arguments);
    // 回调里的系统调用回答完都换回去了；从回调跳回来的那一次没有，这里补上
    CALL.set(Some(call));
    thread.at.set(at);
    back
}

/// 见 [`crate::callback::active`]
pub(crate) fn in_callback() -> bool {
    // 安全：同 call_back
    CALL.get().is_some_and(|(thread, _)| unsafe { !(*thread.cast::<Thread>()).callback.get().is_null() })
}

/// 这条线程开着几个回调（[`crate::callback::full`]）
pub(crate) fn callbacks_open() -> u32 {
    // 安全：同 call_back
    CALL.get().map_or(0, |(thread, _)| unsafe { &*thread.cast::<Thread>() }.callbacks_open())
}

/// 见 [`crate::callback::ending`]
pub(crate) fn ending() -> bool {
    // 安全：同 call_back
    CALL.get().is_some_and(|(thread, _)| unsafe { (*thread.cast::<Thread>()).exiting.get().is_some() })
}

/// 这台机器上真在用的段寄存器（Wine 的 unix 侧也照这样填 CONTEXT）
fn segments() -> Segments {
    let (cs, ds, es, fs, gs, ss): (u16, u16, u16, u16, u16, u16);
    // 安全：只读段寄存器
    unsafe {
        asm!(
            "mov {0:x}, cs",
            "mov {1:x}, ds",
            "mov {2:x}, es",
            "mov {3:x}, fs",
            "mov {4:x}, gs",
            "mov {5:x}, ss",
            out(reg) cs, out(reg) ds, out(reg) es, out(reg) fs, out(reg) gs, out(reg) ss,
            options(nomem, nostack, preserves_flags)
        );
    }
    Segments { cs, ds, es, fs, gs, ss }
}

/// 换到 `load` 记着的栈上执行 `f`，现在的栈记进 `save`（见 keainie_base_switch）。`f` 里的 panic 在那边先接住，换回来再抛：
/// 不让它跨过换栈的那几条指令。
fn on_stack<R, F: FnOnce() -> R>(save: &Cell<u64>, load: &Cell<u64>, f: F) -> R {
    struct Job<F, R> {
        f: Option<F>,
        out: Option<std::thread::Result<R>>,
    }
    extern "C" fn run<R, F: FnOnce() -> R>(job: *mut c_void) {
        // 安全：下面传进来的就是它，这时没有别人在用
        let job = unsafe { &mut *job.cast::<Job<F, R>>() };
        if let Some(f) = job.f.take() {
            job.out = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)));
        }
    }
    let mut job = Job { f: Some(f), out: None };
    // 安全：两个格子都是这条线程自己的；load 里是栈顶，或者换过来以前记下的栈指针，下面都没人用；run 不让 panic 出来
    unsafe { keainie_base_switch(save.as_ptr(), load.as_ptr(), run::<R, F>, (&raw mut job).cast()) };
    match job.out.expect("换了栈却没执行") {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// 这条线程的 gs 指着哪：公开头文件 `<mach/thread_info.h>` 的 THREAD_IDENTIFIER_INFO 里的 thread_handle。
/// 问到了还核一遍：从那里读 0x30 那一格，和 gs 读的一样才算；问不到、对不上答 0，照没有的样子跑
fn gs_base() -> u64 {
    // 安全：只问自己这条线程；info 够大，size 说了多大
    let handle = unsafe {
        let mut info: libc::thread_identifier_info = std::mem::zeroed();
        let mut size = libc::THREAD_IDENTIFIER_INFO_COUNT;
        let me = libc::pthread_mach_thread_np(libc::pthread_self());
        let got = libc::thread_info(me, libc::THREAD_IDENTIFIER_INFO as u32, (&raw mut info).cast(), &mut size);
        if got != libc::KERN_SUCCESS {
            return 0;
        }
        info.thread_handle
    };
    if handle == 0 || handle % 8 != 0 {
        return 0;
    }
    // 安全：线程数据在进程自己的内存里，前面几百个字节都在用；只读
    let there = unsafe { SLOTS.map(|at| ((handle as usize + at) as *const usize).read()) };
    if there == read_slots() {
        handle
    } else {
        0
    }
}

/// 程序直接往 gs 里写过没有：前 [`WRITTEN`] 格和 `given` 不一样，或者错误号和 `agreed` 指着的不一样。每次系统调用进来都要看一眼
#[inline(always)]
fn written(given: *const [usize; WRITTEN], agreed: *const u32) -> bool {
    let changed: u64;
    // 安全：gs 总是指着本线程的数据，只读；given、agreed 是叫的人给的
    unsafe {
        asm!(
            "mov {a}, [{given}]",
            "mov {b}, [{given} + 0x08]",
            "mov {c}, [{given} + 0x10]",
            "mov {d}, [{given} + 0x18]",
            "mov {e:e}, [{agreed}]",
            "xor {a}, gs:[0x08]",
            "xor {b}, gs:[0x10]",
            "xor {c}, gs:[0x20]",
            "xor {d}, gs:[0x28]",
            "xor {e:e}, gs:[0x68]",
            "or {a}, {b}",
            "or {c}, {d}",
            "or {a}, {e}",
            "or {a}, {c}",
            given = in(reg) given,
            agreed = in(reg) agreed,
            a = out(reg) changed, b = out(reg) _, c = out(reg) _, d = out(reg) _, e = out(reg) _,
            options(nostack, readonly)
        );
    }
    changed != 0
}

/// gs 里现在的几格
fn read_slots() -> Slots {
    let mut into = [0; SLOTS.len()];
    // 安全：是自己的
    unsafe { take_mac(&raw mut into) };
    into
}

/// 一个 Windows 进程共用的东西：PEB、启动参数（见 [`crate::blocks`]），和回答系统调用的函数。
pub struct Process {
    blocks: ProcessBlocks,
    on_call: Box<dyn Fn(u32, Arguments) -> u32 + Send + Sync>,
    /// 回答 ntdll.dll 的 unix 调用（ADR 0162）：库的句柄、编号、参数块的地址。没有的话都是没做
    on_unix_call: Option<UnixCall>,
    /// 把异常交给程序时从这里接着执行（ntdll.dll 的 `KiUserExceptionDispatcher`，ADR 0175）。0 是不交
    exception_dispatcher: u64,
    /// 排给线程的调用从这里开始执行（ntdll.dll 的 `KiUserApcDispatcher`）。0 是跑不了
    apc_dispatcher: u64,
    /// ntdll.dll 的 `NtTerminateThread`（[`Thread::to_end`]）
    end_thread: u64,
    /// 线程要没了，记下退出码以前先叫（[`Process::set_leaving`]）
    on_leaving: Option<Box<dyn Fn() + Send + Sync>>,
    /// 在 Rosetta 里：信号现场里的 MXCSR 不对，要用信号处理里读到的（见 [`deliver_exception`]）
    translated: bool,
    /// 开用户态回调时从这里开始执行（ntdll.dll 的 `KiUserCallbackDispatcher`，ADR 0229）。0 是开不了
    callback_dispatcher: u64,
    /// 32 位程序的线程从这里开始执行 32 位代码（32 位 ntdll.dll 的 `RtlUserThreadStart`）
    narrow_start: u64,
}

type UnixCall = Box<dyn Fn(u64, u32, u64) -> u32 + Send + Sync>;

impl Process {
    /// `on_call` 收到编号和参数，返回状态码；总是在 Mac 这一侧执行。
    ///
    /// PEB、TEB 用 Mac 自己的内存，不在内存表里，程序查不到：只给测进出 Windows 代码的测试用。真跑程序用 [`Process::in_table`]。
    pub fn new(on_call: impl Fn(u32, Arguments) -> u32 + Send + Sync + 'static) -> Result<Process, Error> {
        Process::in_table(on_call, Arc::new(MacBlocks))
    }

    /// PEB、TEB、启动参数从 `blocks` 要（真跑程序时是内存表，ADR 0140）。
    ///
    /// 先放好低地址里的共享数据页：有了 `Process` 才有 `Thread`，有了 `Thread` 才能执行系统调用的入口。
    pub fn in_table(
        on_call: impl Fn(u32, Arguments) -> u32 + Send + Sync + 'static,
        blocks: Arc<dyn Blocks>,
    ) -> Result<Process, Error> {
        low::prepare()?;
        base_nt::wait::may_leave(may_leave);
        Ok(Process {
            blocks: ProcessBlocks::new(blocks, BLOCK_SIZE)?,
            on_call: Box::new(on_call),
            on_unix_call: None,
            exception_dispatcher: 0,
            apc_dispatcher: 0,
            end_thread: 0,
            on_leaving: None,
            translated: false,
            callback_dispatcher: 0,
            narrow_start: 0,
        })
    }

    /// 备好主程序启动时要看的东西。`&mut`：还没有线程的时候才能叫。`stack` 是 exe 文件头里栈的预留和提交大小。
    pub fn set_start(&mut self, start: &Start, image_base: *const u8, stack: (u64, u64)) -> Result<(), Error> {
        self.blocks.set_start(start, image_base as u64, stack)
    }

    pub fn peb(&self) -> *const u8 {
        self.blocks.peb()
    }

    /// 谁来回答 ntdll.dll 的 unix 调用（ADR 0162），总是在 Mac 这一侧执行。`&mut`：还没有线程的时候才能设。
    pub fn set_unix_calls(&mut self, on_unix_call: impl Fn(u64, u32, u64) -> u32 + Send + Sync + 'static) {
        self.on_unix_call = Some(Box::new(on_unix_call));
    }

    /// 程序自己的代码出错时，把异常交给 `dispatcher`（ntdll.dll 的 `KiUserExceptionDispatcher`，ADR 0175）。
    /// 不设就不交，出错照旧结束进程。`&mut`：还没有线程的时候才能设。
    pub fn set_exception_dispatcher(&mut self, dispatcher: u64) {
        self.exception_dispatcher = dispatcher;
        self.translated = translated_once();
    }

    /// 回答系统调用时开的用户态回调从 `dispatcher` 开始执行（ntdll.dll 的 `KiUserCallbackDispatcher`，ADR 0229）。
    /// 不设就开不了。`&mut`：还没有线程的时候才能设。
    pub fn set_callback_dispatcher(&mut self, dispatcher: u64) {
        self.callback_dispatcher = dispatcher;
    }

    /// 32 位程序的线程从 `start` 开始执行 32 位代码（[`base_nt::wow`]）。`&mut`：还没有线程的时候才能设。
    pub fn set_narrow_start(&mut self, start: u64) {
        self.narrow_start = start;
    }

    /// 排给线程的调用从 `dispatcher` 开始执行（ntdll.dll 的 `KiUserApcDispatcher`）。不设就跑不了。`&mut`：还没有线程的时候才能设。
    pub fn set_apc_dispatcher(&mut self, dispatcher: u64) {
        self.apc_dispatcher = dispatcher;
    }
    /// 线程不管怎么没的，记下退出码、叫醒等它的以前先在它自己这里叫 `f`：没走 DllMain 那一套的（TerminateThread），窗口也要收
    pub fn set_leaving(&mut self, f: impl Fn() + Send + Sync + 'static) {
        self.on_leaving = Some(Box::new(f));
    }
    /// 要别的线程结束时，它从 `entry`（ntdll.dll 的 `NtTerminateThread`）走，和结束自己是一条路
    pub fn set_end_thread(&mut self, entry: u64) {
        self.end_thread = entry;
    }
}

/// [`translated`]，只问一次。信号里也用：进 Windows 以前问过一次
fn translated_once() -> bool {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ONCE.get_or_init(translated)
}

/// 是不是在 Rosetta 里跑：`sysctl.proc_translated` 是 1（苹果的文档「About the Rosetta translation environment」）
fn translated() -> bool {
    let (mut value, mut size) = (0i32, size_of::<i32>());
    // 安全：按文档给一个 int 和它的大小
    let ok = unsafe {
        libc::sysctlbyname(
            c"sysctl.proc_translated".as_ptr(),
            (&raw mut value).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    ok == 0 && value == 1
}

/// 程序自己的代码出了错（比如碰了别处的保护页），把异常交给它（ADR 0175）：照 Wine 的 unix 侧，在出错线程自己的栈上、
/// 出错时的栈顶以下摆好寄存器现场和记录（[`base_nt::exception::frame`]），信号返回以后从 `KiUserExceptionDispatcher` 接着执行。
/// 处理函数说接着执行，ntdll.dll 用 `NtContinue` 照改过的现场回去（ADR 0167）。
///
/// 交不了的（不在 Windows 那一侧、没设入口、栈不是这条线程自己的、栈长不出来）返回 false，照旧当错误。
/// 在信号里执行：只写这条线程自己的栈，不申请内存。`shift` 是现场里浮点那一段往后挪了多少（[`crate::wow::float_shift`]），
/// `back` 是交给程序以前把指令指针退回了几个字节（断点）
pub(crate) fn deliver_exception(
    machine: &mut libc::__darwin_mcontext64,
    shift: usize,
    code: Status,
    information: &[u64],
    back: u64,
) -> bool {
    let here = crate::wow::float_now();
    on_mac_side(|thread| {
        thread.is_some_and(|thread| {
            crate::debug::is_on() && thread.debugger_takes(machine, shift, code, information, (&here, back))
                || thread.deliver(machine, shift, code, information, &here)
        })
    })
}

/// `fxsave` 的 512 个字节里，x87 和 MXCSR 到这里为止，后面是 xmm
const X87_END: usize = size_of::<context::X87>();

/// 信号现场的寄存器，按 CONTEXT 的样子（交异常、挂起时交出寄存器）。`here` 是信号处理一开头 `fxsave` 存的
fn machine_from(
    machine: &libc::__darwin_mcontext64,
    shift: usize,
    translated: bool,
    here: &[u8; 512],
) -> context::Machine {
    let ss = &machine.__ss;
    // 信号现场的浮点部分从第 8 个字节起就是 fxsave 的 512 字节（x87 控制字、MXCSR、st0～7、xmm0～15，Wine 也照抄）
    let mut flt_save = [0u8; 512];
    // 安全：__fs 至少有 8 + 512 字节（__darwin_x86_float_state64）；往后挪的，整个现场也大那么多（uc_mcsize 说的）
    unsafe {
        let from = (&raw const machine.__fs).cast::<u8>().add(8 + shift);
        std::ptr::copy_nonoverlapping(from, flt_save.as_mut_ptr(), 512)
    };
    // Rosetta 里，现场里的 MXCSR 和 x87 寄存器都不是真的（MXCSR 是 CrossOver 的 Wine 源码 save_context 里的 CW Hack 24256 写的；
    // x87 是实测：st 按寄存器自己的号放，见 [`context::by_register`]），信号处理里自己 fxsave 存的才是出错那一刻的；xmm 是对的
    if translated {
        flt_save[..X87_END].copy_from_slice(&here[..X87_END]);
    }
    let mxcsr = u32::from_le_bytes(flt_save[0x18..0x1c].try_into().unwrap());
    let integer = [
        ss.__rax, ss.__rcx, ss.__rdx, ss.__rbx, ss.__rsp, ss.__rbp, ss.__rsi, ss.__rdi, ss.__r8, ss.__r9, ss.__r10,
        ss.__r11, ss.__r12, ss.__r13, ss.__r14, ss.__r15,
    ];
    context::Machine {
        integer,
        rip: ss.__rip,
        eflags: ss.__rflags as u32,
        mxcsr,
        flt_save,
        segments: Segments { cs: ss.__cs as u16, fs: ss.__fs as u16, ..segments() },
    }
}

/// 照 `now` 改信号现场，信号返回后照它接着跑（挂起的线程被改了寄存器）。段寄存器不动
fn put_back(machine: &mut libc::__darwin_mcontext64, shift: usize, translated: bool, now: &context::Machine) {
    let ss = &mut machine.__ss;
    let [rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8, r9, r10, r11, r12, r13, r14, r15] = now.integer;
    (ss.__rax, ss.__rcx, ss.__rdx, ss.__rbx, ss.__rsp, ss.__rbp, ss.__rsi, ss.__rdi) =
        (rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi);
    (ss.__r8, ss.__r9, ss.__r10, ss.__r11, ss.__r12, ss.__r13, ss.__r14, ss.__r15) =
        (r8, r9, r10, r11, r12, r13, r14, r15);
    ss.__rip = now.rip;
    ss.__rflags = u64::from(now.eflags);
    let mut flt_save = now.flt_save;
    flt_save[0x18..0x1c].copy_from_slice(&now.mxcsr.to_le_bytes());
    if translated {
        context::by_register(&mut flt_save);
    }
    // 安全：同 machine_from
    unsafe {
        let to = (&raw mut machine.__fs).cast::<u8>().add(8 + shift);
        std::ptr::copy_nonoverlapping(flt_save.as_ptr(), to, 512)
    };
}

/// 挂起的线程停在程序代码里（v5-23，[`crate::suspend`]）：在它自己的信号处理里交出寄存器、等到恢复；
/// 别人改了寄存器的，照改过的接着跑。gs 是 Windows 的时候叫。
///
/// gs 是 Windows 的，不等于在跑程序的代码：也可能在底座进出系统调用的几条指令上，这时的寄存器有一半是底座的。都不能当程序的交出去
/// （tools/nt-answers/stopping.c 的 `calling_*`），也不能在这里要内存、等恢复：
/// - 看过「要不要停」、正往程序回去的：退回去重看，那里会停（[`crate::entry::back_to_look`]）
/// - 从底座直接进程序的那几条：寄存器要换成什么已经定了，替它走完，算停在程序里
/// - 别的：往下总要看一眼，到那里会停。这一回不停，等着的过一下再叫
pub(crate) fn stop_here(machine: &mut libc::__darwin_mcontext64, shift: usize, me: &base_nt::thread::Thread) {
    let here = crate::wow::float_now();
    let rip = machine.__ss.__rip;
    let between = |from: unsafe extern "C" fn(), end: unsafe extern "C" fn()| {
        (from as *const () as u64..end as *const () as u64).contains(&rip)
    };
    let mut resuming = false;
    if crate::suspend::is_ours(rip) {
        let ss = &mut machine.__ss;
        if let Some((look, popped)) = crate::entry::back_to_look(rip) {
            ss.__rip = look;
            if popped {
                ss.__rbp = ss.__rsp - 8;
            }
            return;
        }
        if between(keainie_base_resume_out, keainie_base_resume_end) {
            resuming = true;
        } else if between(keainie_base_jump_out, keainie_base_jump_end) {
            (ss.__rcx, ss.__rsp, ss.__rip) = (ss.__rdi, ss.__rdi - 8, ss.__rsi);
        } else if between(keainie_base_call_back_out, keainie_base_call_back_end) {
            (ss.__rsp, ss.__rip) = (ss.__rdi, ss.__rsi);
        } else {
            return me.not_here();
        }
    }
    on_mac_side(|thread| {
        let Some(thread) = thread else { return };
        let translated = thread.process.translated;
        let mut now = context::at_exception(&machine_from(machine, shift, translated, &here));
        if resuming {
            // 安全：自己线程上的格子，正照它换寄存器
            let mut next = unsafe { *thread.resume.get() }.0;
            if context::flags_of(&next) & 8 == 0 {
                // 没给浮点的，现在的就是（keainie_base_resume 也不换）
                context::put_float(&mut next, context::float_of(&now));
            }
            now = next;
        }
        let wanted = me.stop_in_program(Box::new(now));
        if me.doomed().is_some_and(|code| thread.end_from_signal(machine, code)) {
            return;
        }
        // 文档「QueueUserAPC2」：正在执行程序时当场打断。只摆好现场；信号返回、锁都放掉后才进程序。
        let back = wanted.as_deref().unwrap_or(&now);
        if let Some(next) = thread.special(me, &Context(*back)) {
            put_back(machine, shift, translated, &context::machine_of(&next.0));
        } else if resuming || wanted.is_some() {
            put_back(machine, shift, translated, &context::machine_of(back));
        }
        if crate::debug::is_on() {
            crate::debug::went_on(
                machine.__ss.__rip,
                machine.__ss.__rsp,
                machine.__ss.__rflags & crate::memory::TRAP_FLAG != 0,
            );
        }
    });
}

/// 现在是不是在执行 Windows 代码（信号处理里用：0x30 那一格不是空的，就是在 Windows 那一侧）
pub(crate) fn in_windows_code() -> bool {
    self_slot() != 0
}

/// 正在回答的系统调用的参数从哪里起；不在回答时是 0
pub(crate) fn call_at() -> u64 {
    CALL.get().map_or(0, |call| call.1)
}

/// 这条 Mac 线程上的 `Thread`：在 Windows 里、或者正在答它的调用时有。在 Mac 这一侧用（线程局部变量）
pub(crate) fn host_thread<'a>() -> Option<&'a Thread<'a>> {
    // 安全：进 Windows 时记的，出来时去掉，中间一直在；只有这条线程自己用
    unsafe { HOST.get().cast::<Thread>().as_ref() }
}

/// 这条 Mac 线程现在停在哪次调用里（系统调用、unix 调用套着的，看最里面那一次）：参数从哪里起；一次也没进来过、不在 Windows 里
/// 是 0。Mac 这一侧用
pub(crate) fn parked_at() -> u64 {
    host_thread().map_or(0, |thread| thread.at.get())
}

/// 答自己的调用时，要改写的正好是别的线程取、换它的寄存器也读写的那一块（32 位程序停在调用里的现场，在 64 位栈顶）：
/// `work` 做的时候不算停在这次调用里。说过停在里面的，等取的人读完、换完再做；不然换回去的是改以前的，这次改的就丢了
/// （stopping.c 的 32 位 `faulting_put_back`：32 位的 NtContinue 靠改这一块回去）
pub(crate) fn apart_from_others<R>(work: impl FnOnce() -> R) -> R {
    let Some(thread) = host_thread() else { return work() };
    let at = thread.at.get();
    let aside = thread.leave_call(at, 0);
    let result = work();
    thread.at.set(at);
    if let (Some(me), Some(wanted)) = (thread.me(), aside) {
        me.back_in_call(wanted);
    }
    result
}

/// 信号打断了 Mac 这一侧时，程序的 x87 和 MXCSR：Mac 的代码不改它们。同 [`machine_from`]，Rosetta 里现场里的不是真的
pub(crate) fn x87_in(machine: &libc::__darwin_mcontext64, shift: usize) -> context::X87 {
    let here = crate::wow::float_now();
    head_of(&machine_from(machine, shift, translated_once(), &here).flt_save)
}

/// 这时的 x87 和 MXCSR（不在信号里、在 Mac 这一侧用：就是程序的）
pub(crate) fn x87_now() -> context::X87 {
    #[repr(align(16))]
    struct Area(std::mem::MaybeUninit<[u8; 512]>);
    let mut area = Area(std::mem::MaybeUninit::uninit());
    let mut head = context::X87::default();
    // 安全：fxsave 写满自己的 512 个字节，16 对齐；只抄它写过的前一段
    unsafe {
        asm!("fxsave [{}]", in(reg) &raw mut area.0, options(nostack, preserves_flags));
        head.as_flattened_mut().as_mut_ptr().copy_from_nonoverlapping(area.0.as_ptr().cast(), X87_END);
    }
    head
}

fn head_of(float: &[u8; 512]) -> context::X87 {
    let mut head = context::X87::default();
    head.as_flattened_mut().copy_from_slice(&float[..X87_END]);
    head
}

/// 停在一次调用里的寄存器，见 [`crate::entry::in_call`]
pub(crate) use crate::entry::in_call;

/// 这台机器上真在用的段寄存器
pub(crate) fn segments_here() -> Segments {
    segments()
}

/// Mac 自己的内存，按 64 KB 对齐，不在内存表里
struct MacBlocks;

impl Blocks for MacBlocks {
    fn take(&self, size: usize) -> Result<*mut u8, Error> {
        let region = Region::new(size)?;
        let base = region.base;
        // 由 give 还
        std::mem::forget(region);
        Ok(base)
    }

    fn give(&self, at: *mut u8, size: usize) {
        drop(Region { base: at, size });
    }
}

/// 当前这条线程的 Windows 一面。里面有裸指针，编译器不让它离开创建它的线程。
pub struct Thread<'p> {
    teb: TebBlock<'p>,
    /// Windows 代码用的栈（ADR 0143）
    stack: StackBlock<'p>,
    /// 不在 Mac 这边时，系统自己的那几个值存在这里
    mac: Cell<Slots>,
    /// 上次进 Windows 时写进 gs 的前几格：出来时和它不一样的，是程序直接写的
    given: Cell<[usize; WRITTEN]>,
    /// 下一次回 Mac 这边，栈从哪里往下接着用：进 Windows 时记下
    mac_stack: Cell<u64>,
    /// 下一次进 Windows，栈从哪里往下接着用：开始是栈顶，回 Mac 这边时记下
    windows_stack: Cell<u64>,
    in_windows: Cell<bool>,
    /// `NtContinue` 要接着执行的那一份，跳过去以前从 Mac 那一侧抄到这里（ADR 0167）
    resume: UnsafeCell<Context>,
    /// 新开的线程结束时跳回哪（[`Thread::run_until_exit`]）。0 是没有：主线程
    exit_point: Cell<u64>,
    /// 最里面那一层开着的回调（ADR 0229），没有是空指针
    callback: Cell<*mut Opened>,
    /// 回调里结束了这条线程（ADR 0229 后来）：退出码。开回调的各层照常回来以后，最外面那次系统调用回答完再结束
    exiting: Cell<Option<u32>>,
    /// 栈先整块提交着，到从这里（程序的起始函数）执行时摆回去；0 是没有（[`Thread::open_small_stack`]）
    opened_until: Cell<u64>,
    /// 32 位程序的线程多出来的那一半
    narrow: Option<Narrow<'p>>,
    /// 它当的 Windows 线程：回程序以前看挂起着没有。进 Windows 时从 [`crate::suspend::me`] 记下，没有的是空的
    me: Cell<*const base_nt::thread::Thread>,
    /// 要停一停时不是 0 的那一格（[`base_nt::thread::Thread::pending_at`]）；还不是谁的指着 [`NEVER`]
    pending: Cell<*const u8>,
    /// 从不能被叫醒的调用回去时，只跑特殊调用，不拿走普通的。
    special_only: Cell<bool>,
    /// 最近一次从程序进来的调用（系统调用、unix 调用）的参数从哪里起（和 [`CALL`] 里的一样算），在 Mac 这一侧时停在它里面。
    /// 进来时换到 Mac 那一侧以前记，回去以后不清：不在里面的时候没人看它
    at: Cell<u64>,
    process: &'p Process,
}

/// 32 位程序的线程的 32 位那一半（[`base_nt::wow`]）
struct Narrow<'p> {
    /// 32 位代码用的栈。[`Thread`] 的 `stack` 是 64 位那边用的
    stack: StackBlock<'p>,
    selectors: base_nt::wow::Selectors,
}

impl<'p> Thread<'p> {
    pub fn new(process: &'p Process) -> Result<Thread<'p>, Error> {
        Thread::with_stack(process, 0, 0)
    }

    /// 栈预留 `reserve`、提交 `commit`，给 0 的照 exe 文件头（[`crate::blocks::ProcessBlocks::stack_sized`]）。
    pub fn with_stack(process: &'p Process, reserve: u64, commit: u64) -> Result<Thread<'p>, Error> {
        let teb = process.blocks.teb()?;
        let mut stack = process.blocks.stack_sized(reserve, commit)?;
        let mut narrow = None;
        if base_nt::wow::is_on() {
            // 刚要的那个是 32 位代码的，64 位那边的另要
            let wide = process.blocks.wide_stack()?;
            let selectors = crate::wow::selectors(teb.base() as u64).map_err(Error::Status)?;
            narrow = Some(Narrow { stack: std::mem::replace(&mut stack, wide), selectors });
        }
        // 32 位程序的：栈顶那一块放 32 位那边的寄存器，64 位那边的栈从它下面起
        let top = match &narrow {
            Some(_) => base_nt::wow::cpu_area(stack.top() as u64) as usize,
            None => stack.top() as usize,
        };
        let (limit, bottom) = (stack.limit() as usize, stack.bottom() as usize);
        let thread = Thread {
            teb,
            stack,
            mac: Cell::new([0; SLOTS.len()]),
            given: Cell::new([0; WRITTEN]),
            mac_stack: Cell::new(0),
            windows_stack: Cell::new(top as u64),
            in_windows: Cell::new(false),
            resume: UnsafeCell::new(Context([0; base_nt::context::SIZE])),
            exit_point: Cell::new(0),
            callback: Cell::new(std::ptr::null_mut()),
            exiting: Cell::new(None),
            opened_until: Cell::new(0),
            narrow,
            me: Cell::new(std::ptr::null()),
            pending: Cell::new(&raw const NEVER),
            special_only: Cell::new(false),
            at: Cell::new(0),
            process,
        };
        let base = thread.teb.base() as usize;
        for (at, value) in [
            (STACK_BASE, top),
            (STACK_LIMIT, limit),
            (SELF, base),
            (PEB, process.peb() as usize),
            (ACTIVATION_CONTEXT_STACK_POINTER, base + ACTIVATION_CONTEXT_STACK),
            (FRAME_LIST_CACHE, base + FRAME_LIST_CACHE),
            (FRAME_LIST_CACHE + 8, base + FRAME_LIST_CACHE),
            (STATIC_UNICODE_STRING, STATIC_UNICODE_BYTES << 16),
            (STATIC_UNICODE_STRING + 8, base + STATIC_UNICODE_BUFFER),
            (DEALLOCATION_STACK, bottom),
        ] {
            // 安全：都在自己刚申请的内存里，按 8 字节对齐
            unsafe { thread.teb.base().add(at).cast::<usize>().write(value) };
        }
        if let Some(narrow) = &thread.narrow {
            let places = base_nt::wow::Places {
                teb: base as u64,
                peb: process.peb() as u64 + base_nt::wow::PEB_AFTER,
                stack_bottom: narrow.stack.bottom() as u64,
                stack_limit: narrow.stack.limit() as u64,
                stack_top: narrow.stack.top() as u64,
            };
            let teb_32 = base + base_nt::wow::TEB_AFTER as usize;
            use base_nt::wow::teb64::{CPU_AREA, EXCEPTION_LIST, WOW_TEB_OFFSET};
            // 安全：同上；32 位的数据块在同一块里，后面 0x2000 起的一页
            unsafe {
                thread.teb.base().add(EXCEPTION_LIST).cast::<usize>().write(teb_32);
                thread.teb.base().add(CPU_AREA).cast::<usize>().write(top);
                thread.teb.base().add(WOW_TEB_OFFSET).cast::<u32>().write(base_nt::wow::TEB_AFTER as u32);
                crate::blocks::put_all(teb_32 as *mut u8, &base_nt::wow::teb(places));
            }
        }
        Ok(thread)
    }

    /// 64 位那边的栈顶（TEB 的 StackBase）
    fn top(&self) -> u64 {
        // 安全：自己的 TEB，按 8 字节对齐
        unsafe { self.teb.base().add(STACK_BASE).cast::<u64>().read() }
    }

    pub fn teb(&self) -> *const u8 {
        self.teb.base()
    }

    /// 进程号、线程号写进 TEB（`GetCurrentProcessId`、`GetCurrentThreadId` 读的那两格）。
    pub fn set_ids(&self, process: u64, thread: u64) {
        // 安全：自己的 TEB，按 8 字节对齐
        unsafe {
            self.teb.base().add(CLIENT_ID).cast::<u64>().write(process);
            self.teb.base().add(THREAD_ID).cast::<u64>().write(thread);
            if self.narrow.is_some() {
                let teb_32 = self.teb.base().add(base_nt::wow::TEB_AFTER as usize);
                crate::blocks::put_all(teb_32, &base_nt::wow::ids(process, thread));
            }
        }
    }

    /// TEB 的 SameTebFlags（0x17ee，Wine 的 include/winternl.h）加上这几位。
    pub fn set_same_teb_flags(&self, flags: u16) {
        // 安全：自己的 TEB，按 2 字节对齐
        unsafe {
            let at = self.teb.base().add(SAME_TEB_FLAGS).cast::<u16>();
            at.write(at.read() | flags);
            if self.narrow.is_some() {
                let teb_32 = self.teb.base().add(base_nt::wow::TEB_AFTER as usize);
                let at = teb_32.add(base_nt::wow::teb32::SAME_TEB_FLAGS).cast::<u16>();
                at.write(at.read() | flags);
            }
        }
    }

    /// 这条线程照 Wine 的 unix 侧开始时的 CONTEXT：从 `start`（`RtlUserThreadStart`）开始，交给它 `entry` 和 `argument` 两个参数
    pub fn first_context(&self, start: u64, entry: u64, argument: u64) -> Context {
        Context(context::first(start, entry, argument, self.top(), segments()))
    }

    /// 新开的线程：照 [`Thread::start_in_ntdll`] 进 Windows，线程结束自己（`NtTerminateThread`）时回到这里。
    pub fn run_until_exit(&self, init: u64, context: Context) {
        struct Job<'a, 'p> {
            thread: &'a Thread<'p>,
            init: u64,
            context: Context,
        }
        extern "C" fn run(job: *mut c_void) {
            // 安全：下面传进来的就是它，在 keainie_base_run_thread 回来以前一直在
            let job = unsafe { &*job.cast::<Job>() };
            job.thread.start_in_ntdll(job.init, &job.context)
        }
        let job = Job { thread: self, init, context };
        // 安全：exit_point 是这条线程自己的；run 不返回，只会被 keainie_base_leave_thread 带回来
        unsafe { keainie_base_run_thread(run, (&raw const job).cast_mut().cast(), self.exit_point.as_ptr()) };
        self.exit_point.set(0);
        // 安全：自己的 TEB，按 8 字节对齐；start_in_ntdll 写的
        end_tls(unsafe { self.teb.base().add(GS_BASE).cast::<usize>().read() });
        // 从 [`Thread::windows`] 里面直接跳出来的，那边没机会收拾
        HOST.set(std::ptr::null());
    }

    /// 别的线程要这条结束（[`base_nt::thread::Thread::doom`]）：退出码
    fn doomed(&self) -> Option<u32> {
        self.me().filter(|me| me.pending())?.doomed()
    }

    /// 要这条结束的，就在这里结束：在回调里的先回到开回调的那一层，同 [`Thread::system_call`]。在 Mac 这一侧、什么也没拿着时叫
    fn end_if_doomed(&self) {
        if let Some(code) = self.doomed() {
            self.exiting.set(Some(code));
            if self.callback.get().is_null() {
                self.end(code);
            }
            self.close_callback(None);
        }
    }

    /// 要它结束时正在跑程序的代码：不在信号里收尾，让它从 ntdll.dll 的 `NtTerminateThread` 接着走，和自己结束自己一样
    /// （文档「TerminateThread」：用户态的代码没有机会再跑）。答做了没有：开着回调、栈顶又指到别处去了的，等它下一回进系统调用
    fn end_from_signal(&self, machine: &mut libc::__darwin_mcontext64, code: u32) -> bool {
        const GAP: u64 = 0x2000;
        let (entry, wide) = (self.process.end_thread, segments().cs);
        let ss = &mut machine.__ss;
        // 32 位代码：64 位那边的栈用到哪在 r14 里，同 [`Thread::deliver`]
        let used = if self.narrow.is_some() && ss.__cs as u16 != wide { ss.__r14 } else { ss.__rsp };
        let mine = self.stack.bottom() as u64 + 2 * GAP..=self.stack.top() as u64;
        // 进函数时栈顶是返回地址：离 16 的倍数差 8（文档「x64 stack usage」）
        let place = |from: u64| ((from - GAP) & !15) - 8;
        let at = if mine.contains(&used) && self.room_on_stack(place(used), used) {
            place(used)
        } else if self.callback.get().is_null() {
            // 程序那一侧的几层都不要了，从头用
            place(self.top())
        } else {
            return false;
        };
        if entry == 0 {
            return false;
        }
        ss.__cs = wide.into();
        (ss.__rip, ss.__rsp) = (entry, at);
        (ss.__rcx, ss.__rdx) = (base_nt::handles::CURRENT_THREAD as u64, code.into());
        ss.__rflags &= !base_nt::exception::EFLAGS_CLEARED;
        true
    }

    /// 这条线程结束自己（`NtTerminateThread`，ADR 0194）：记下退出码、叫醒等它的；最后一条线程结束整个进程。
    /// 新开的线程跳回 [`Thread::run_until_exit`]，主线程没有出口，就在 Mac 这一侧一直睡，别的线程接着跑。
    /// 在 Mac 这一侧、Mac 的栈上叫；中间那几层不再回去。
    fn end(&self, code: u32) -> ! {
        if let Some(me) = self.me().filter(|_| crate::debug::is_on()) {
            crate::debug::thread_ends(me, code);
        }
        if let Some(leaving) = &self.process.on_leaving {
            leaving();
        }
        let none_left = base_nt::thread::Thread::current().is_some_and(|me| me.exit(code));
        if none_left {
            crate::run::exit_now(code);
        }
        // ADR 0336：直接跳走，不经过 windows 栈上的析构。
        crate::clock::leave();
        match self.exit_point.get() {
            // 安全：run_until_exit 记下的，那几层还在 Mac 的栈上；这时已经在 Mac 这一侧，什么锁也没拿着
            exit if exit != 0 => unsafe { keainie_base_leave_thread(exit) },
            _ => loop {
                std::thread::park();
            },
        }
    }

    /// 在这条线程的 Windows 栈上执行 `f`，里面可以调用 Windows 代码。返回或者 panic 时恢复系统的原值，换回原来的栈。
    ///
    /// `f` 里不要直接用 Mac 的系统函数，先用 [`Thread::mac`] 换回来。线程也不能在 `f` 里直接结束（`pthread_exit`）：
    /// 系统会拿 0x60 那一格去 `free`。
    pub fn windows<R>(&self, f: impl FnOnce() -> R) -> R {
        assert!(!self.in_windows.get(), "已经在 Windows 这边了");
        let me = crate::suspend::me();
        self.me.set(me.map_or(std::ptr::null(), |me| me));
        // 安全：自己多要的那一页，按 8 字节对齐
        unsafe {
            let pending = me.map_or(&raw const NEVER, |me| me.pending_at());
            self.pending.set(pending);
            self.teb.base().add(PENDING).cast::<*const u8>().write(pending);
        }
        let _reader = crate::clock::enter();
        self.at.set(0);
        HOST.set((self as *const Thread).cast());
        self.enter();
        let _back = OnDrop(|| {
            self.leave();
            HOST.set(std::ptr::null());
        });
        on_stack(&self.mac_stack, &self.windows_stack, f)
    }

    /// Windows 代码调回来时用：换回 Mac 线程自己的栈和系统的原值再执行 `f`，结束后再换成 Windows 的。
    pub fn mac<R>(&self, f: impl FnOnce() -> R) -> R {
        assert!(self.in_windows.get(), "本来就在 Mac 这边");
        // 先换栈再换那几格：换栈的这几步还在程序的栈上，碰到保护页时，信号里要靠那几格认出是哪条线程的栈
        on_stack(&self.windows_stack, &self.mac_stack, || self.here_on_mac(f))
    }

    /// 不换栈，只把那几格换回系统的原值执行 `f`。
    fn here_on_mac<R>(&self, f: impl FnOnce() -> R) -> R {
        self.leave();
        let _back = OnDrop(|| self.enter());
        f()
    }

    /// 碰到保护页的是不是这条线程自己的栈：是的话往下长一页，TEB 里的 StackLimit 跟着改，返回 true（ADR 0143、0144）。
    pub(crate) fn grow_stack(&self, at: u64) -> Option<Growth> {
        if let Some(growth) = self.grow_narrow_stack(at) {
            return Some(growth);
        }
        // 安全：自己的 TEB，按 4 字节对齐
        let guarantee = unsafe { self.teb.base().add(GUARANTEED_STACK_BYTES).cast::<u32>().read() };
        let growth = self.stack.grow_under(self.stack_field(STACK_BASE), at, guarantee)?;
        let (Growth::Grew(limit) | Growth::Overflow(limit)) = growth;
        // 安全：自己的 TEB，按 8 字节对齐
        unsafe { self.teb.base().add(STACK_LIMIT).cast::<u64>().write(limit) };
        Some(growth)
    }

    /// 同 [`Thread::grow_stack`]，32 位代码的栈（只有 32 位程序的线程有）
    fn grow_narrow_stack(&self, at: u64) -> Option<Growth> {
        use base_nt::wow::teb32::{GUARANTEED_STACK_BYTES, STACK_BASE, STACK_LIMIT};
        let narrow = self.narrow.as_ref()?;
        let top = self.narrow_field(STACK_BASE).into();
        let growth = narrow.stack.grow_under(top, at, self.narrow_field(GUARANTEED_STACK_BYTES))?;
        let (Growth::Grew(limit) | Growth::Overflow(limit)) = growth;
        // 安全：自己的 32 位数据块，按 4 字节对齐
        unsafe { self.narrow_teb().add(STACK_LIMIT).cast::<u32>().write(limit as u32) };
        Some(growth)
    }

    /// 32 位的数据块（只有 32 位程序的线程里有东西）
    fn narrow_teb(&self) -> *mut u8 {
        // 安全：在同一块里
        unsafe { self.teb.base().add(base_nt::wow::TEB_AFTER as usize) }
    }

    fn narrow_field(&self, at: usize) -> u32 {
        // 安全：自己的 32 位数据块，按 4 字节对齐
        unsafe { self.narrow_teb().add(at).cast::<u32>().read() }
    }

    fn deliver(
        &self,
        machine: &mut libc::__darwin_mcontext64,
        shift: usize,
        code: Status,
        information: &[u64],
        here: &[u8; 512],
    ) -> bool {
        use base_nt::exception::{frame, frame_at, EFLAGS_CLEARED, FRAME_SIZE};
        let dispatcher = self.process.exception_dispatcher;
        let ss = &machine.__ss;
        // 32 位代码出的错：从 64 位的 KiUserExceptionDispatcher 起，借来的 wow64.dll 从那里换成 32 位的样子交给 32 位的 ntdll.dll。
        // 那一块摆在这条线程 64 位那边的栈上，不碰 32 位的栈：32 位的栈可能快用完了（exception/stack_overflow_*），程序也可能
        // 拿 esp 当平常的寄存器用。64 位那边的栈用到哪，wow64cpu.dll 进 32 位代码以前放在 r14 里（照 Wine 的 dlls/wow64cpu，
        // LGPL，只看了接口），32 位代码碰不到它。r14 不像的，照样摆在 32 位的栈上。
        // 隔开 NARROW_GAP：wow64.dll 从 r14 往下照抄一份，抄的时候两块不能叠着
        const NARROW_GAP: u64 = 0x2000;
        let wide = segments().cs;
        let narrow = self.narrow.is_some() && ss.__cs as u16 != wide;
        let wide_stack = self.stack.bottom() as u64 + 2 * NARROW_GAP..self.stack.top() as u64;
        let (at, room) = if narrow && wide_stack.contains(&ss.__r14) {
            let at = frame_at(ss.__r14 - NARROW_GAP);
            (at, self.room_on_stack(at, ss.__r14))
        } else if narrow {
            let at = frame_at(ss.__rsp);
            (at, self.room_on_narrow_stack(at, ss.__rsp))
        } else {
            let at = frame_at(ss.__rsp);
            (at, self.room_on_stack(at, ss.__rsp))
        };
        if dispatcher == 0 || !room {
            return false;
        }
        let now = machine_from(machine, shift, self.process.translated, here);
        let frame = frame(&context::at_exception(&now), code, information);
        // 安全：room_on_stack 查过，这一段在这条线程自己的栈里、已经提交了
        unsafe { std::ptr::copy_nonoverlapping(frame.as_ptr(), at as *mut u8, FRAME_SIZE) };
        let ss = &mut machine.__ss;
        ss.__cs = wide.into();
        ss.__rip = dispatcher;
        ss.__rsp = at;
        ss.__rflags &= !EFLAGS_CLEARED;
        true
    }

    /// 有人调试的，出错先给调试器看（第一次机会，文档「Debugger Exception Handling」）。答 true 是不用再交给程序了：
    /// 它说接着跑（现场照它换过的摆好了），或者要这条线程结束。
    ///
    /// 断点停下时调试器看到的指令指针在 int3 后面，记录里的地址是 int3 自己（twenty/dbg.c 的 `rip-at 1`）；
    /// 它说没处理的，换过的寄存器不算数（dbg2.c 的 `changed 80010001`）。
    fn debugger_takes(
        &self,
        machine: &mut libc::__darwin_mcontext64,
        shift: usize,
        code: Status,
        information: &[u64],
        (here, back): (&[u8; 512], u64),
    ) -> bool {
        let Some(me) = self.me().filter(|_| self.narrow.is_none()) else { return false };
        crate::debug::stepped();
        let translated = self.process.translated;
        let mut now = machine_from(machine, shift, translated, here);
        let record = base_nt::exception::record(&context::at_exception(&now), code, information);
        now.rip += back;
        let seen = context::at_exception(&now);
        let Some((status, wanted)) = crate::debug::exception(me, Box::new(seen), &record, true) else { return false };
        if me.doomed().is_some_and(|code| self.end_from_signal(machine, code)) {
            return true;
        }
        if status == base_nt::debug::DBG_EXCEPTION_NOT_HANDLED {
            return false;
        }
        put_back(machine, shift, translated, &context::machine_of(wanted.as_deref().unwrap_or(&seen)));
        crate::debug::went_on(
            machine.__ss.__rip,
            machine.__ss.__rsp,
            machine.__ss.__rflags & crate::memory::TRAP_FLAG != 0,
        );
        true
    }

    /// 线程数据块里栈的两头：程序会改（换到自己的栈上、换纤程）
    fn stack_field(&self, at: usize) -> u64 {
        // 安全：自己的 TEB，按 8 字节对齐
        unsafe { self.teb.base().add(at).cast::<u64>().read() }
    }

    /// 程序换了栈：那一块是底座往下提交过的（[`base_nt::space::Space::lay_stack`]），StackLimit 照实写——程序写的是它自己提交到的地方，
    /// 往下长时底座本来会改，这回没有那一下。ntdll.dll 拿它核对展开到的每一层在不在栈里
    fn look_at_stack(&self) {
        let top = self.stack_field(STACK_BASE);
        if top == self.given.get()[0] as u64 {
            return;
        }
        if let Some(limit) = self.stack.laid_limit(top).filter(|limit| *limit < self.stack_field(STACK_LIMIT)) {
            self.set_stack_limit(limit);
        }
    }

    /// 从 `at` 到 `rsp` 能不能放（[`StackBlock::has_room`]）
    fn room_on_stack(&self, at: u64, rsp: u64) -> bool {
        self.look_at_stack();
        let limit = || self.stack_field(STACK_LIMIT);
        self.stack.has_room(at, rsp, self.stack_field(STACK_BASE), limit, |guard| {
            crate::memory::unguard(guard).then(|| self.grow_stack(guard))?
        })
    }

    /// 同 [`Thread::room_on_stack`]，32 位代码的栈
    fn room_on_narrow_stack(&self, at: u64, esp: u64) -> bool {
        use base_nt::wow::teb32::{STACK_BASE, STACK_LIMIT};
        let Some(narrow) = &self.narrow else { return false };
        let limit = || self.narrow_field(STACK_LIMIT).into();
        let top = self.narrow_field(STACK_BASE).into();
        narrow.stack.has_room(at, esp, top, limit, |guard| {
            crate::memory::unguard(guard).then(|| self.grow_narrow_stack(guard))?
        })
    }

    /// 现在是不是在 Windows 这一侧。
    pub fn in_windows(&self) -> bool {
        self.in_windows.get()
    }

    /// 正在执行 Windows 代码的这条线程。
    ///
    /// 安全：只能在 [`Thread::windows`] 里面、没有换回 Mac 的时候用。
    pub(crate) unsafe fn current<'a>() -> &'a Thread<'a> {
        let teb = self_slot() as *const u8;
        unsafe { &**teb.add(OURS).cast::<*const Thread<'a>>() }
    }

    /// 处理完回到 Windows 那一侧。`NtContinue` 这类不回到调用的地方的，在 Mac 那一侧把 CONTEXT 抄到这条线程上
    /// （那里能放心地释放内存），回到 Windows 这一侧以后再跳：这时 Mac 那一侧的几层都已经结束，什么也没拿着（ADR 0167）。
    pub(crate) fn system_call(&self, number: u32, arguments: Arguments) -> u64 {
        // 换到 Mac 那一侧以前就记下：在那边的什么时候被挂起，都说得出停在哪次调用里
        let at = arguments.address();
        self.at.set(at);
        let (status, resume) = self.mac(|| {
            let outer = CALL.replace(Some(((self as *const Thread).cast(), at)));
            // 在等东西时别的线程要它结束的，从等的地方直接退到这里（[`base_nt::wait::Doomed`]）
            let on_call = std::panic::AssertUnwindSafe(|| (self.process.on_call)(number, arguments));
            let (status, doomed) = match std::panic::catch_unwind(on_call) {
                Ok(status) => (status, false),
                Err(why) if why.is::<base_nt::wait::Doomed>() => (Status::THREAD_IS_TERMINATING.0, true),
                Err(why) => std::panic::resume_unwind(why),
            };
            CALL.set(outer);
            // 答的值：win32u 有的调用答 64 位的，高 32 位另外放（[`crate::calls::take_after_call`]，ADR 0280），别的高位是 0
            let after = crate::calls::take_after_call();
            let status = u64::from(after.high) << 32 | u64::from(status);
            // 没在等东西时要它结束的不在这里问：回程序的最后几条指令看得见，走 [`Thread::end_if_doomed`]
            if let Some(code) = after.exit.or_else(|| doomed.then(|| self.doomed()).flatten()) {
                self.exiting.set(Some(code));
            }
            if let Some(code) = self.exiting.get() {
                // 在回调里结束的：先回到开回调的那一层，它收到 STATUS_THREAD_IS_TERMINATING，照常回来、放掉拿着的东西；
                // 一层层回到最外面那次系统调用，回答完再结束。程序那一侧的几层不再回去（Codex T-260 B、C）
                if self.callback.get().is_null() {
                    self.end(code);
                }
                self.close_callback(None);
            }
            if let Some(back) = crate::callback::take_return() {
                // 安全：开着的那一层在 Mac 的栈上等着，只有这条线程碰它
                self.leave_call(at, unsafe { self.callback.get().as_ref() }.map_or(0, |opened| opened.at));
                self.close_callback(Some(back));
            }
            let mut context = resume::take();
            if context.is_some() {
                // 不回到调用的地方：别人在这次调用里换的寄存器不算（stopping.c 的 `faulting_put_back`）。这以后挂起的，
                // 停在要接着执行的地方
                self.leave_call(at, 0);
            } else {
                // 挂起着：在这里停下，恢复了再回去；别人改了寄存器的，照改过的接着跑（v5-23）
                context = self.stop_in_call(at, status);
            }
            if context.is_none() && !after.apcs {
                return (status, false);
            }
            (status, self.go_elsewhere(at, context, after.apcs, outer))
        });
        // 上面看过以后才挂起的，回程序的最后几条指令自己看得到（entry.rs 的 `look`、keainie_base_resume）
        if resume {
            // 安全：上面抄好、查过；这时已经回到 Windows 那一侧，gs 和栈都是 Windows 的
            unsafe { keainie_base_resume(self.resume.get(), u8::MAX) }
            // 回来了：挂起着
            self.mac(|| {
                // 安全：自己线程上的格子，刚抄好
                self.drop_and_go(unsafe { *self.resume.get() })
            })
        }
        status
    }

    /// 要停一停时不是 0 的那一格
    pub(crate) fn pending_at(&self) -> *const u8 {
        self.pending.get()
    }

    /// 参数从 `at` 起的这次系统调用不是平常地回去（Mac 这一侧，什么也没拿着）：先跑排着的调用（`apcs`），或者照 `context` 接着跑。
    /// 答是不是回到 Windows 那一侧以后照 `self.resume` 跳，不是的还回到调用的地方。
    ///
    /// 单独放：里面有几整份寄存器，和平常的调用写在一起，每次都要在栈上给它们留地方
    #[cold]
    #[inline(never)]
    fn go_elsewhere(&self, at: u64, context: Option<Box<Context>>, apcs: bool, outer: Call) -> bool {
        let Some(context) = context else {
            self.before_queued(at);
            return false;
        };
        if let Some(record) = resume::take_raised() {
            self.raise(context, record, outer);
        }
        if apcs {
            // 本来就不回到调用的地方：回去时的寄存器是一整份现成的。这一份在 Mac 的堆上，先放掉再走
            let back = *context;
            drop(context);
            self.run_queued(back, outer)
        }
        self.settle_stack(&context);
        // 安全：自己线程上的格子，只有这里写、系统调用回去以前读
        unsafe { *self.resume.get() = *context };
        true
    }

    /// 它当的 Windows 线程
    fn me(&self) -> Option<&base_nt::thread::Thread> {
        // 安全：进 Windows 时记的，线程活着时一直在
        unsafe { self.me.get().as_ref() }
    }

    /// 参数从 `at` 起的这次调用要回去了（Mac 这一侧，什么锁也没拿着）：挂起着就停在这里等到恢复；别人改了寄存器的，不回到调用的地方，
    /// 答照什么接着跑，Rax 还是这次调用的答案
    fn stop_in_call(&self, at: u64, answer: u64) -> Option<Box<Context>> {
        let me = self.me().filter(|me| me.pending())?;
        let wanted = me.stop_in_call(at, &x87_now(), || self.at.set(0))?;
        let context = instead(wanted, answer);
        if context.is_none() {
            self.at.set(at);
        }
        context
    }

    /// 参数从 `at` 起的这次调用不回到调用它的地方，以后停在 `next` 那次里（0 是不在调用里）。答别人在它里面换过的寄存器，
    /// 见 [`base_nt::thread::Thread::leave_call`]
    fn leave_call(&self, at: u64, next: u64) -> Option<Box<[u8; context::SIZE]>> {
        self.at.set(0);
        // 信号处理在这条线程上看这一格：先写好，再看有没有人要它停
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        let left = || self.at.set(next);
        match self.me() {
            Some(me) => me.leave_call(at, left),
            None => {
                left();
                None
            }
        }
    }

    /// 答完了、已经换回程序那一侧，看到要停一停（entry.rs 的 `look`）：回 Mac 那一侧停下，恢复了再回来。`answer` 是要答的。
    /// 别人换了寄存器的不回来，照换过的走。答是不是不用再看、直接回去
    #[cold]
    #[inline(never)]
    pub(crate) fn stop_before_going(&self, at: u64, answer: u64) -> bool {
        // 排着的调用要跑：不回入口，绕到 keainie_base_queued，那里（[`Thread::go`]）会停
        // 安全：那次系统调用的参数前面两格是入口压的返回地址，在程序的栈上
        if unsafe { ((at - 0x10) as *const u64).read() } == queued_at() {
            return true;
        }
        self.mac(|| {
            self.end_if_doomed();
            if let Some(next) = self.stop_in_call(at, answer) {
                let context = *next;
                drop(next);
                self.drop_and_go(context)
            }
            self.end_if_doomed();
            if self.me().is_some_and(|me| me.has_special()) {
                self.special_only.set(true);
                self.before_queued(at);
                return true;
            }
            false
        })
    }

    /// 不回到调用的地方，照 `next` 走（[`Thread::go`]）。在 [`Thread::mac`] 里面叫
    fn drop_and_go(&self, next: Context) -> ! {
        // 同 run_queued：程序那一侧的栈顶还成换以前的
        // 安全：正在 Thread::mac 里面，那一格指着 keainie_base_switch 刚压好的
        self.windows_stack.set(unsafe { (self.windows_stack.get() as *const u64).read() });
        self.go(next, CALL.get())
    }

    /// 开 `id` 号回调（ADR 0229）。`at` 是这次系统调用的参数从哪里起：前面两格是回到 ntdll.dll 入口里、回到程序的返回地址
    /// （entry.rs），机器帧照 Wine 填回到入口里的地方、入口返回以后的栈顶。
    ///
    /// 头和参数摆在程序那一侧现在用到的地方下面：系统调用进来的几层 Rust 也在程序的栈上，不能盖掉。
    /// 回调里程序再进系统调用，Mac 这一侧从开回调的这一层下面接着用；带结果回来以后，两边的栈都换回开回调以前的。
    fn call_back(&self, at: u64, id: u32, arguments: &[u8]) -> Result<(u32, Brought), Status> {
        use crate::wine::{callback_head, CALLBACK_HEAD, SYSTEM_CALL_RIP_BACK};
        let dispatcher = self.process.callback_dispatcher;
        if dispatcher == 0 {
            return Err(Status::NOT_IMPLEMENTED);
        }
        if self.exiting.get().is_some() {
            return Err(Status::THREAD_IS_TERMINATING);
        }
        // 套到顶了：不再开（`Nesting/*`）
        if crate::callback::full() {
            return Err(Status::STACK_OVERFLOW);
        }
        let length = u32::try_from(arguments.len()).map_err(|_| Status::INVALID_PARAMETER)?;
        // 安全：at 是这次系统调用的参数，前面两格是入口压的返回地址，在程序的栈上
        let rip = unsafe { ((at - 0x10) as *const u64).read() } - SYSTEM_CALL_RIP_BACK;
        let rsp = at - 8;
        let used = self.windows_stack.get().min(rsp);
        // Wine 的 User32DragDropEnter（ADR 0327）：照片的几个格式合起来常比整条栈还大。
        let picture = id == 20 && arguments.len() > 32768;
        let inline = if picture { &[][..] } else { arguments };
        let frame = used.checked_sub((CALLBACK_HEAD + inline.len()) as u64).ok_or(Status::STACK_OVERFLOW)? & !15;
        if !self.room_on_stack(frame, used) {
            return Err(Status::STACK_OVERFLOW);
        }
        let mut head = callback_head(frame, length, id, rip, rsp);
        let mut enter = |address: Option<u64>| {
            if let Some(address) = address {
                head[0x20..0x28].copy_from_slice(&address.to_le_bytes());
            }
            // 安全：room_on_stack 查过，这一段在这条线程自己的栈里、已经提交了，在程序正用着的地方下面
            unsafe {
                std::ptr::copy_nonoverlapping(head.as_ptr(), frame as *mut u8, CALLBACK_HEAD);
                std::ptr::copy_nonoverlapping(inline.as_ptr(), (frame as *mut u8).add(CALLBACK_HEAD), inline.len());
            }
            let counted = crate::callback::count_from_here();
            #[cfg(feature = "window-count")]
            let _callback = crate::count::CALLBACK.scope();
            let back = self.run_in_windows(frame, dispatcher, counted);
            crate::callback::counted_again(counted);
            back
        };
        if picture {
            self.process.blocks.with_drag_bytes(arguments, |at| enter(Some(at))).ok_or(Status::NO_MEMORY)?
        } else {
            enter(None)
        }
    }

    /// 参数从 `at` 起的这次系统调用回去时先绕到 keainie_base_queued：换掉入口压的返回地址，原来的放在留给被调的函数存第一个参数的
    /// 那一格（答完了，参数不再用）
    #[cold]
    #[inline(never)]
    fn before_queued(&self, at: u64) {
        // 安全：两格都在程序的栈上（entry.rs），归这次系统调用用
        unsafe {
            let back = (at - 0x10) as *mut u64;
            (at as *mut u64).write(back.read());
            back.write(queued_at());
        }
    }

    /// 系统调用答完了，该留着的寄存器都在 `now` 里：照它们回程序以前跑排着的（[`Thread::run_queued`]）
    fn queued(&self, now: &AtReturn) -> ! {
        // 从栈顶起：回到调用入口的人，再就是这次系统调用的参数（entry.rs）
        let at = now.rsp + 8;
        // 安全：before_queued 换过的两格；换回来，别的线程这时来读寄存器看到的还是回到入口里
        let rip = unsafe {
            let rip = (at as *const u64).read();
            ((at - 0x10) as *mut u64).write(rip);
            rip
        };
        let outer = CALL.replace(Some(((self as *const Thread).cast(), at)));
        let machine = context::Machine {
            integer: [
                now.rax, 0, 0, now.rbx, now.rsp, now.rbp, now.rsi, now.rdi, 0, 0, 0, 0, now.r12, now.r13, now.r14,
                now.r15,
            ],
            rip,
            eflags: 0x200,
            mxcsr: u32::from_le_bytes(now.flt_save[0x18..0x1c].try_into().unwrap()),
            flt_save: now.flt_save,
            segments: segments(),
        };
        let instead = self.leave_call(at, 0).and_then(|wanted| instead(wanted, now.rax));
        let back = instead.map_or_else(|| Context(context::at_exception(&machine)), |context| *context);
        self.run_queued(back, outer)
    }

    /// 要照 `back` 回程序了：先跑排给这条线程的头一个。在程序的栈上摆好 [`base_nt::apc::frame`]，从 ntdll.dll 的
    /// `KiUserApcDispatcher` 开始执行；它调完函数用 `NtContinue` 照摆的 `back` 回来，那时还有排着的再从这里跑下一个。
    ///
    /// 和真 Windows 一样是从系统调用回去时才跑：Mac 这一侧一层也不留，函数抛异常、`longjmp` 跳到哪去都行，不用谁来收拾。
    /// `outer` 是这次系统调用外面那一次（[`CALL`]）。在 Mac 这一侧、什么也没拿着的时候叫
    #[cold]
    #[inline(never)]
    fn run_queued(&self, back: Context, outer: Call) -> ! {
        // 这次系统调用换过来的栈不再换回去：程序那一侧的栈顶还成换以前的（keainie_base_switch 压在最上面）。
        // 要在摆那一整块以前，会盖掉
        // 安全：正在 Thread::mac 里面，那一格指着 keainie_base_switch 刚压好的
        self.windows_stack.set(unsafe { (self.windows_stack.get() as *const u64).read() });
        if self.special_only.replace(false) {
            self.go(back, outer)
        }
        let next = base_nt::thread::Thread::current().and_then(|me| me.apcs().pop_user());
        let start = next.map(|(apc, data)| self.place_queued(&apc, &back, data, false));
        if matches!(start, Some(None)) {
            diagnostic!("底座：排给线程的调用没跑成：没接 KiUserApcDispatcher，或者程序的栈放不下");
        }
        self.go(start.flatten().unwrap_or(back), outer)
    }

    /// `NtRaiseException` 的第一次机会：照 `context` 的寄存器把 `record` 交给程序，和 [`Thread::deliver`] 一样摆在它的栈上，
    /// 从 `KiUserExceptionDispatcher` 起。摆不了的照没人接的异常结束进程
    #[cold]
    #[inline(never)]
    fn raise(&self, context: Box<Context>, record: Box<resume::Record>, outer: Call) -> ! {
        use base_nt::exception::{frame_at, frame_with, FRAME_SIZE};
        // 同 run_queued：程序那一侧的栈顶还成换以前的，摆的那一块会盖掉压在上面的
        // 安全：正在 Thread::mac 里面，那一格指着 keainie_base_switch 刚压好的
        self.windows_stack.set(unsafe { (self.windows_stack.get() as *const u64).read() });
        let (back, rsp) = (*context, context::rsp_of(&context.0));
        let bytes = frame_with(&back.0, &record);
        let code = u32::from_le_bytes(record[..4].try_into().unwrap());
        let last = resume::take_last();
        if let Some(me) = self.me().filter(|_| crate::debug::is_on()) {
            // 先给调试器看；它说接着跑的，照它换过的走
            let seen = crate::debug::exception(me, Box::new(back.0), &record, !last);
            if let Some((_, wanted)) = seen.filter(|(status, _)| *status != base_nt::debug::DBG_EXCEPTION_NOT_HANDLED) {
                let next = Context(wanted.map_or(back.0, |wanted| *wanted));
                drop((context, record));
                self.go(next, outer)
            }
        }
        drop((context, record));
        if last {
            crate::run::exit_now(code);
        }
        let (at, dispatcher) = (frame_at(rsp), self.process.exception_dispatcher);
        if dispatcher == 0 || !self.room_on_stack(at, rsp) {
            diagnostic!("底座：程序抛的异常 {code:08X} 交不出去（栈放不下，或者没接 KiUserExceptionDispatcher）");
            crate::run::exit_now(code);
        }
        // 安全：room_on_stack 查过，这一段在这条线程自己的栈里、已经提交了，在接着执行时的栈顶下面，没有人用
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, FRAME_SIZE) };
        self.go(Context(base_nt::apc::start(&back.0, dispatcher, at)), outer)
    }

    /// 文档「QueueUserAPC2」：只取特殊队列。普通的还要等能叫醒的等待。
    fn special(&self, me: &base_nt::thread::Thread, back: &Context) -> Option<Context> {
        let (apc, data) = me.take_special()?;
        self.place_queued(&apc, back, data, true)
    }

    /// 摆好 `apc`，答从哪开始执行；没有接 `KiUserApcDispatcher`、栈放不下是 None
    fn place_queued(&self, apc: &base_nt::apc::Apc, back: &Context, data: bool, special: bool) -> Option<Context> {
        use base_nt::apc::{place, start, user_frame, FRAME_SIZE};
        let dispatcher = self.process.apc_dispatcher;
        let place = place(&back.0)?;
        if dispatcher == 0 || !self.room_on_stack(place, context::rsp_of(&back.0)) {
            return None;
        }
        // Wine 的 wow64_private.h 把 32 位函数和首参合在第一格。保留它，只把第二格换成
        // 32 位 APC_CALLBACK_DATA 的地址；等到出队才取目标线程的 Esp（specialapc.c）。
        let bytes = if data && self.narrow.is_some() {
            use base_nt::{wow, Memory};
            let memory = crate::memory::ProgramMemory::new();
            let area = memory.read_i64(self.teb() as u64 + wow::teb64::CPU_AREA as u64)? as u64;
            let mut esp = [0; 4];
            if !memory.read(area.checked_add(wow::CPU_ESP)?, &mut esp) {
                return None;
            }
            let esp = u32::from_le_bytes(esp);
            let mut narrow = *apc;
            let (frame, at, record) = wow::apc_data(esp, apc.arguments[1] as u32)?;
            if !self.room_on_narrow_stack(frame.into(), esp.into()) || !memory.write(at.into(), &record) {
                return None;
            }
            narrow.arguments[1] = at.into();
            user_frame(&narrow, &back.0, place, false, special)
        } else {
            user_frame(apc, &back.0, place, data, special)
        };
        // 安全：room_on_stack 查过，这一段在这条线程自己的栈里、已经提交了，在回去时的栈顶下面，没有人用
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), place as *mut u8, FRAME_SIZE) };
        Some(Context(start(&back.0, dispatcher, place)))
    }

    /// 从 Mac 这一侧直接照 `next` 回程序，这次系统调用在两边的几层都丢掉：叫以前什么也不能拿着。
    ///
    /// 挂起着的不能跑程序的代码：keainie_base_resume 在最后几条指令里看，挂起着就回来，在这里停在要开始的地方，等到恢复；
    /// 别人改了寄存器的，照改过的
    fn go(&self, mut next: Context, outer: Call) -> ! {
        let me = crate::suspend::me();
        let mut check = u8::MAX;
        loop {
            // 安全：自己线程上的格子，只有这条线程读写
            unsafe { *self.resume.get() = next };
            CALL.set(outer);
            self.enter();
            // 安全：back 查过（prepare_to_continue）或者是底座自己填的；gs 已经是 Windows 的
            unsafe { keainie_base_resume(self.resume.get(), check) }
            self.leave();
            if let Some(mut changed) = me.and_then(|me| me.stop_in_program(Box::new(next.0))) {
                if context::prepare_to_continue(&mut changed).is_ok() {
                    next = Context(*changed);
                }
            }
            self.end_if_doomed();
            // 文档「QueueUserAPC2」允许嵌套。同一次等待里排好的先交队首，先后顺序待 specialapc.c 核对。
            // 不把队列倒过来一口气全压在栈上。下次回程序（包括 NtContinueEx）再看，挂起仍然每次都看。
            if check == u8::MAX {
                if let Some(start) = me.and_then(|me| self.special(me, &next)) {
                    next = start;
                    check = !base_nt::thread::SPECIAL;
                }
            }
        }
    }

    /// 这条线程开着几个算数的回调
    fn callbacks_open(&self) -> u32 {
        // 安全：不是空的就是开着的那一层，在 Mac 的栈上等着，只有这条线程碰它
        unsafe { self.callback.get().as_ref() }.map_or(0, |opened| opened.depth)
    }

    /// 在程序那一侧从 `dispatcher` 开始执行，栈顶是 `frame`，等 [`Thread::close_callback`] 跳回来。答带回来的；
    /// 没带结果回来的是线程在里面结束了
    fn run_in_windows(&self, frame: u64, dispatcher: u64, counted: bool) -> Result<(u32, Brought), Status> {
        extern "C" fn open(opened: *mut c_void) {
            // 安全：下面传进来的就是它，在 keainie_base_run_thread 回来以前一直在
            let opened = unsafe { &*opened.cast::<Opened>() };
            // 安全：开它的线程，这时在 Mac 这一侧等着
            let thread = unsafe { &*opened.thread.cast::<Thread>() };
            thread.mac_stack.set(opened.point);
            // 挂起着的不能跑程序的代码，同 [`Thread::go`]；别人换过的寄存器是这次系统调用回去时用的，不动
            loop {
                thread.enter();
                // 安全：摆好了；dispatcher 是 ntdll.dll 里的入口，这时 gs 已经换成 Windows 的
                unsafe { keainie_base_call_back(opened.frame, opened.dispatcher) }
                thread.leave();
                if let Some(wanted) = thread.me().and_then(|me| me.stop_in_call(opened.at, &x87_now(), || {})) {
                    opened.aside.set(Some(wanted));
                }
                thread.end_if_doomed();
            }
        }
        let mut opened = Opened {
            point: 0,
            outer: self.callback.get(),
            depth: self.callbacks_open() + u32::from(counted),
            thread: (self as *const Thread).cast(),
            at: self.at.get(),
            aside: Cell::new(None),
            frame,
            dispatcher,
            result: None,
        };
        // 程序在回调里被挂起，和外面这次调用没关系：在这次调用里换过的先收着，回来了再还
        opened.aside.set(self.leave_call(opened.at, 0));
        let (mac, windows) = (self.mac_stack.get(), self.windows_stack.get());
        self.callback.set(&raw mut opened);
        let in_library = IN_LIBRARY.replace(false);
        // 安全：open 不返回，只会被 close_callback 用 keainie_base_leave_thread 带回来；这时在 Mac 这一侧，什么锁也没拿着
        unsafe { keainie_base_run_thread(open, (&raw mut opened).cast(), &raw mut opened.point) };
        self.callback.set(opened.outer);
        IN_LIBRARY.set(in_library);
        self.mac_stack.set(mac);
        self.windows_stack.set(windows);
        if let (Some(me), Some(wanted)) = (self.me(), opened.aside.take()) {
            me.back_in_call(wanted);
        }
        // 没带结果回来的：线程在回调里结束了
        opened.result.take().ok_or(Status::THREAD_IS_TERMINATING)
    }

    /// 程序用 `NtCallbackReturn` 带回了结果（`back`），或者线程在回调里结束了（None）：跳回最里面那一层开回调的地方
    /// （[`Thread::call_back`]）。在 Mac 这一侧、这次系统调用回答完以后叫，什么也没拿着；中间那几层（回调、这次系统调用进来的几层）不再回去。
    fn close_callback(&self, back: Option<(u32, Brought)>) -> ! {
        let opened = self.callback.get();
        assert!(!opened.is_null(), "没有开着的回调");
        // 安全：开着的那一层在 Mac 的栈上等着，只有这条线程碰它
        unsafe {
            (*opened).result = back;
            keainie_base_leave_thread((*opened).point)
        }
    }

    /// 开得很小的栈（预留 64 KB），借来的 ntdll.dll 开线程时要清的 15 页放不下保护页和保底：先整块提交，
    /// 进了程序的起始函数再照原来的样子摆（[`Thread::settle_stack`]）。真 Windows 上 64 KB 的栈照样能开线程，
    /// 预留的就是 64 KB（答案 exception/stack_overflow_64k），所以不能把它变大。
    fn open_small_stack(&self, context: u64, start: u64) {
        let bottom = self.stack.bottom() as u64;
        let lowest = (context & !(base_nt::space::PAGE - 1)).saturating_sub(START_CLEARS);
        // 碰到离底只剩「1 页 + 保底」的地方就算用完了（[`base_nt::space::Space::grow_stack`]）
        if lowest > bottom + base_nt::space::PAGE + base_nt::space::stack_guarantee(0, true) {
            return;
        }
        if self.stack.open() {
            self.set_stack_limit(bottom);
            self.opened_until.set(start);
        }
    }

    /// 从 `context` 接着执行以前：是进程序的起始函数，就把 [`Thread::open_small_stack`] 整块提交的摆回原来的样子。
    /// 这时这次系统调用进来的几层还在程序的栈上，它们用着的（再多留一页）不动；用得太深、摆不下的就照整块提交的样子跑
    fn settle_stack(&self, context: &Context) {
        let start = self.opened_until.get();
        if start == 0 || base_nt::context::rip_of(&context.0) != start {
            return;
        }
        self.opened_until.set(0);
        let page = base_nt::space::PAGE;
        let limit = (self.stack.limit() as u64).min((self.windows_stack.get() & !(page - 1)) - page);
        if self.stack.settle(limit) {
            self.set_stack_limit(limit);
        }
    }

    fn set_stack_limit(&self, limit: u64) {
        // 安全：自己的 TEB，按 8 字节对齐
        unsafe { self.teb.base().add(STACK_LIMIT).cast::<u64>().write(limit) };
    }

    /// `at` 和系统调用的参数从哪里起一样算（entry.rs）：前面存着程序那一侧的寄存器
    pub(crate) fn unix_call(&self, handle: u64, code: u32, args: u64, at: u64) -> u32 {
        self.at.set(at);
        // 回去以前要停的，入口的最后几条指令看得到，和系统调用一样
        self.mac(|| {
            let outer = IN_LIBRARY.replace(true);
            let f = self.process.on_unix_call.as_ref();
            let status = f.map_or(Status::NOT_IMPLEMENTED.0, |f| f(handle, code, args));
            IN_LIBRARY.set(outer);
            status
        })
    }

    /// 32 位程序的线程：摆好 32 位那边从哪起、带什么参数。别的线程拿得到它以前叫：刚建好、还没跑就取它的寄存器、
    /// 换掉它的（文档「CREATE_SUSPENDED」以后「Wow64SetThreadContext」）都在这一块里
    pub fn lay_narrow(&self, entry: u64, argument: u64) {
        let Some(narrow) = &self.narrow else { return };
        // 主线程的是进程数据块，给它 32 位的那一份
        let peb = self.process.peb() as u64;
        let given = if argument == peb { peb + base_nt::wow::PEB_AFTER } else { argument };
        let bottom = narrow.stack.top() as u64;
        let area = base_nt::wow::first(self.process.narrow_start, entry, given, bottom, narrow.selectors);
        // 安全：栈顶留的那一块，刚要来、提交了，放得下（cpu_area）
        unsafe { std::ptr::copy_nonoverlapping(area.as_ptr(), self.top() as *mut u8, area.len()) };
    }

    /// 照 Wine 的 unix 侧，从 ntdll.dll 的 `init`（`LdrInitializeThunk`）开始执行这条线程，不再回来（ADR 0162）。
    /// 32 位程序的先叫过 [`Thread::lay_narrow`]。
    /// 栈顶下面摆上 `context`（[`Thread::first_context`]），它从那里接着跑。
    ///
    /// 只能在这条线程第一次进 Windows 时用。
    pub fn start_in_ntdll(&self, init: u64, context: &Context) -> ! {
        assert!(!self.in_windows.get(), "已经在 Windows 这边了");
        let top = self.top();
        if let Some(narrow) = &self.narrow {
            // 安全：换成这条线程的 32 位数据块，Mac 这边不用 fs
            unsafe { asm!("mov fs, {:x}", in(reg) narrow.selectors.fs, options(nostack, preserves_flags)) };
        }
        let at = context::below(top - 0x28);
        // 安全：栈顶下面这一段在刚要来、提交了的栈里，还没有人用
        unsafe { std::ptr::copy_nonoverlapping(context.0.as_ptr(), at as *mut u8, context::SIZE) };
        // 换过去以后 Rust 这边的几层放在 CONTEXT 下面，跳走以后就不要了
        self.windows_stack.set(at - 0x100);
        self.open_small_stack(at, context::rip_of(&context.0));
        let gs = gs_base();
        // 安全：自己的 TEB，按 8 字节对齐
        unsafe { self.teb.base().add(GS_BASE).cast::<u64>().write(gs) };
        begin_tls(gs as usize);
        // 安全：上面摆好的那一份，还没有人用
        let first = unsafe { &mut *(at as *mut [u8; context::SIZE]) };
        let me = crate::suspend::me();
        // 到这里才算开始跑：以前别人取、换的都是 [`base_nt::thread::Thread::begin_with`] 那一份，换过的照换过的起。
        // 要内存、释放、拿锁的都在 Mac 这一侧做完，换到 Windows 那一侧以后除了跳走什么都不做
        if let Some(me) = me {
            me.begin(first);
        }
        self.end_if_doomed();
        self.windows(|| loop {
            if self.narrow.is_some() {
                // 32 位程序的线程不从上面那一份接着跑，wow64.dll 头一件事是取 32 位的现场，浮点是这时寄存器里的
                // 安全：[`Thread::lay_narrow`] 摆好的那一块；这里到跳走为止不用浮点
                unsafe { float_from_area(self.teb.base()) };
            }
            // 安全：at 是上面摆好的 CONTEXT；init 是 ntdll.dll 里的函数，这时在 Windows 这边、gs 和栈都换好了
            unsafe { keainie_base_jump(at, init) }
            // 回来了：挂起着，同 [`Thread::go`]
            self.here_on_mac(|| {
                if let Some(changed) = me.and_then(|me| me.stop_in_program(Box::new(*first))) {
                    *first = *changed;
                }
                self.end_if_doomed();
            });
        })
    }

    fn enter(&self) {
        // `Thread` 在两次进来之间可能搬过家，所以每次都写
        // 安全：自己多要的那一页
        unsafe { self.teb.base().add(OURS).cast::<*const Thread>().write(self) };
        // 以线程数据块里记的为准：Mac 这边可能替它换过 TLS 指针
        self.look_at_stack();
        let teb = self.teb.base();
        // 安全：mac 是自己的，只有这条线程用，还没换过去，这时来的信号不碰它；TEB 按 8 字节对齐
        unsafe {
            let tls = &raw mut (*self.mac.as_ptr())[TLS_POINTER_AT];
            let before = tls.read();
            take_mac(self.mac.as_ptr());
            if !tls_is_macs(tls.read(), teb.add(TLS_POINTER).cast::<usize>().read()) {
                tls.write(before);
            }
        }
        self.in_windows.set(true);
        // 安全：离开以前只执行 Windows 代码，见 windows 的说明
        unsafe { put_windows(teb, self.given.as_ptr()) };
    }

    /// 见 [`LAST_ERROR_AGREED`]
    fn agreed(&self) -> *mut u32 {
        // 安全：在自己的 TEB 里
        unsafe { self.teb.base().add(LAST_ERROR_AGREED).cast() }
    }

    fn leave(&self) {
        // 程序换栈、换纤程有两种写法：经 TEB 的地址写（下次进去照 TEB 的重新抄），或者直接写 gs（和进去时给的不一样了，抄回 TEB）
        // 读到的总是整套：信号落在换那几格的指令上时不走到这里（[`stop_here`] 看出是底座自己的代码，过一下再来）
        if written(self.given.as_ptr(), self.agreed()) {
            self.take_written();
        }
        // 安全：这是进来时从同一条线程读到的原值
        unsafe { put_mac(self.mac.as_ptr()) };
        self.in_windows.set(false);
    }

    /// 程序直接写进 gs 的抄回 TEB
    #[cold]
    #[inline(never)]
    fn take_written(&self) {
        let given = self.given.get();
        let now = read_slots();
        // 安全：自己的 TEB，按 4、8 字节对齐
        unsafe {
            for i in 0..WRITTEN {
                if now[i] != given[i] {
                    self.teb.base().add(SLOTS[i]).cast::<usize>().write(now[i]);
                }
            }
            let error = now[LAST_ERROR_AT] as u32;
            if error != self.agreed().read() {
                self.teb.base().add(LAST_ERROR).cast::<u32>().write(error);
            }
        }
    }
}

/// 0x30 那一格
fn self_slot() -> usize {
    let at;
    // 安全：gs 总是指着本线程的数据，只读
    unsafe { asm!("mov {}, qword ptr gs:[0x30]", out(reg) at, options(nostack, preserves_flags, readonly)) };
    at
}

/// 信号来的时候，这条线程可能在 Windows 那一侧，也可能不在。不管在哪一侧，都在 Mac 这一侧执行 `f`；在 Windows 那一侧时，
/// 把这条线程交给 `f`。不换栈：信号本来就在备用栈上（`SA_ONSTACK`）。
///
/// 0x30 这一格系统不用（apple-oss-distributions 的 libsyscall/os/tsd.h 把 6 号格留给 Win64），不是 0 就是我们放的。
pub(crate) fn on_mac_side<R>(f: impl FnOnce(Option<&Thread>) -> R) -> R {
    if self_slot() == 0 {
        return f(None);
    }
    // 安全：那一格不是空的，就是在 Thread::windows 里面
    let thread = unsafe { Thread::current() };
    thread.here_on_mac(|| f(Some(thread)))
}

/// 进 Windows 以前从 gs 的 0x58 读到的 `now` 是不是 Mac 的原值。`windows` 是 TEB 里的。
///
/// 别的线程装带线程局部变量的 dll 时，ntdll.dll 把新的 TLS 指针先写进这条线程的 TEB、再照 [`GS_BASE`] 直接写进它的 gs
/// （alloc_tls_slot）；那时这条线程可能正在 Mac 这一侧，那一格的 Mac 原值就给盖了。读到的和 TEB 里的一样就是这么来的，
/// 原值以上一次记的为准：不还原，这条线程结束时 macOS 会把它当自己的指针去释放
#[inline(always)]
fn tls_is_macs(now: usize, windows: usize) -> bool {
    now != windows || now == 0
}

/// 不管怎么离开作用域都执行一次
struct OnDrop<F: Fn()>(F);

impl<F: Fn()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        self.0();
    }
}

/// 换上 64 位栈顶那一块里的浮点寄存器（`fxsave` 的样子）。
///
/// 安全：`teb` 是这条线程的 64 位数据块，那一块摆好了
unsafe fn float_from_area(teb: *mut u8) {
    // 安全：叫的人保证
    let area = unsafe { teb.add(base_nt::wow::teb64::CPU_AREA).cast::<u64>().read() } + base_nt::wow::AREA_FLOAT as u64;
    // 安全：同上；动的寄存器都写在下面
    unsafe {
        asm!("fxrstor [{}]", in(reg) area, out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _,
             out("xmm5") _, out("xmm6") _, out("xmm7") _, out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _,
             out("xmm12") _, out("xmm13") _, out("xmm14") _, out("xmm15") _, out("st(0)") _, out("st(1)") _, out("st(2)") _,
             out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _, options(nostack))
    };
}

/// 新开一条线程（`NtCreateThreadEx`，ADR 0194）：开一条 Mac 线程，要好它的 TEB 和栈，返回 TEB 的地址。
/// 它先等到恢复（`NtResumeThread`），再照 Wine 的 unix 侧从 `init`（`LdrInitializeThunk`）进 Windows，
/// CONTEXT 从 `start`（`RtlUserThreadStart`）开始、交给它程序的起始函数和参数；结束时还回 TEB 和栈。
pub fn spawn(process: &'static Process, init: u64, start: u64, new: crate::calls::NewThread) -> Result<u64, Status> {
    let (told, teb) = std::sync::mpsc::sync_channel(1);
    let name = format!("windows-{:x}", new.object.id());
    std::thread::Builder::new()
        .name(name)
        .spawn(move || {
            let _signals = crate::memory::signal_stack();
            let thread = match Thread::with_stack(process, new.reserve, new.commit) {
                Ok(thread) => thread,
                Err(e) => {
                    let _ = told.send(Err(match e {
                        Error::Status(status) => status,
                        _ => Status::NO_MEMORY,
                    }));
                    return;
                }
            };
            thread.set_ids(base_nt::process::this_id().into(), new.object.id());
            thread.set_same_teb_flags(new.teb_flags);
            new.object.set_teb(thread.teb() as u64);
            // 开它的人一拿到就可能取它的寄存器：在那以前都摆好。还没进 Windows 的，取到的是它要从哪起
            thread.lay_narrow(new.entry, new.argument);
            let first = thread.first_context(start, new.entry, new.argument);
            new.object.begin_with(first.0);
            new.object.set_host(crate::times::this_mac_thread());
            crate::suspend::here(&new.object);
            let _ = told.send(Ok(thread.teb() as u64));
            let _entered = new.object.enter();
            settle_priority(&new.object);
            new.object.wait_until_resumed();
            crate::debug::thread_starts(&new.object);
            thread.run_until_exit(init, first);
        })
        .map_err(|_| Status::NO_MEMORY)?;
    teb.recv().unwrap_or(Err(Status::NO_MEMORY))
}

/// 线程刚在 Mac 上开起来：开跑以前就设过优先级，或者进程不是普通类别的，叫 Mac 照着排；不用改的不多叫一次
pub(crate) fn settle_priority(thread: &base_nt::thread::Thread) {
    let priority = thread.tuning().priority(&base_nt::tuning::PROCESS);
    if u64::try_from(priority) != Ok(base_nt::info::NORMAL_PRIORITY) {
        crate::times::set_importance(thread.host(), priority);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 问到的 gs 基址真的指着这条线程的数据：另一条线程的不一样
    #[test]
    fn the_gs_base_points_at_this_threads_data() {
        let here = gs_base();
        assert_ne!(here, 0);
        let there = std::thread::spawn(gs_base).join().unwrap();
        assert!(there != 0 && there != here);
    }

    /// 别的线程把 TLS 指针写进了 gs 那一格（和 TEB 里的一样）：Mac 的原值照上一次记的；没写过的照读到的
    #[test]
    fn a_tls_pointer_written_from_another_thread_is_not_taken_for_the_macs() {
        assert!(!tls_is_macs(0x5000, 0x5000));
        assert!(tls_is_macs(6, 0x5000));
        // TEB 里还没有 TLS 指针（线程刚开）：读到的就是 Mac 的
        assert!(tls_is_macs(0, 0));
    }
}
