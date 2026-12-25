// SPDX-License-Identifier: LGPL-2.1-or-later
//! 挂起别的线程（v5-23，里程碑 M6：.NET 的垃圾回收挂起别的线程、读它停在哪、改道）。
//!
//! 挂起次数记在 [`base_nt::thread::Thread`] 上；这里管让那条线程真的停下来。挂起次数从 0 变 1 时，给跑它的 Mac 线程发一个
//! SIGUSR2（man pthread_kill、sigaction）。信号处理在那条线程自己身上执行，看它正在哪一侧：
//! - 在执行 Windows 代码：交出寄存器（信号现场，和交异常时一样），就在信号处理里等到恢复；别人改了寄存器的，改信号现场，
//!   信号返回后照改过的接着跑（[`crate::thread::stop_here`]）。这时被打断的是程序的代码，没拿着 Mac 这边的锁。
//! - 在 Mac 这一侧（正在回答系统调用）：只记下这次系统调用的参数从哪里起，马上返回，不碰锁（被打断的地方可能拿着锁）。
//!   系统调用回去以前看一眼挂起着没有，挂起着就在那里等到恢复（[`before_return`]）。真 Windows 也是回到用户态以前才停，
//!   读到的寄存器停在 ntdll.dll 里（NtSuspendThread/context_sleeping）。
//!
//! 用的都是公开接口：`pthread_from_mach_thread_np`（pthread.h）、`pthread_kill`、`sigaction`。

use base_nt::thread::Thread;
use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::sync::{Arc, Once};

thread_local! {
    /// 这条 Mac 线程当的 Windows 线程。信号处理里用：不能借 RefCell，也不能加引用计数，就记个指针；线程活着时它一直在
    static ME: Cell<*const Thread> = const { Cell::new(std::ptr::null()) };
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
    // 安全：端口是那条线程开始时记的；拿不到（线程没了）是空的
    unsafe {
        let pthread = libc::pthread_from_mach_thread_np(port as libc::mach_port_t);
        if pthread != 0 {
            libc::pthread_kill(pthread, libc::SIGUSR2);
        }
    }
}

extern "C" fn on_signal(_signal: c_int, _info: *mut libc::siginfo_t, context: *mut c_void) {
    let me = ME.get();
    if me.is_null() {
        return;
    }
    // 安全：here 记的，线程活着时一直在
    let me = unsafe { &*me };
    if !me.pending() {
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
        me.in_call(crate::thread::parked_at(), &crate::thread::x87_in(machine, shift));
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

/// 调用回去以前（Mac 这一侧，什么锁也没拿着）：挂起着就停在这里等到恢复；别人改了寄存器的，不回到调用的地方，
/// 照改过的接着跑（和 `NtContinue` 一样走 [`crate::resume`]），Rax 还是这次调用的答案。`at` 是这次调用的参数从哪里起
pub fn before_return(at: u64, answer: u64) {
    let me = ME.get();
    if me.is_null() {
        return;
    }
    // 安全：同 on_signal
    let me = unsafe { &*me };
    if !me.pending() {
        return;
    }
    if let Some(mut wanted) = me.stop_in_call(at, &x87_now()) {
        base_nt::context::put_answer(&mut wanted, answer);
        if base_nt::context::prepare_to_continue(&mut wanted).is_ok() {
            crate::resume::request(Box::new(crate::resume::Context(*wanted)));
        }
    }
}
