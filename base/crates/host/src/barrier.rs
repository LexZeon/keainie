// SPDX-License-Identifier: LGPL-2.1-or-later
//! 让这个进程的每条线程都过一道内存屏障（文档「FlushProcessWriteBuffers」：正在跑这个进程的线程的每个处理器，写缓冲都冲掉）。
//!
//! 程序拿它做一头轻一头重的屏障：常走的那条线程写了「我在用」接着就读全局标志，一条屏障也不放；难得走一次的那条写了标志、
//! 叫这个、再看谁在用。x86 准许写还留在缓冲里就先读后面的（Intel 手册卷 3「Memory Ordering」），所以光在自己这条线程上放屏障不够：
//! 两边都会看不见对方写的（tools/nt-answers/q_misc4.h 的 `/other_threads`，真 Windows 一次也没有）。
//!
//! 做法是让每条线程从处理器上下来一次：停下（系统等它真下来了才回来）马上又放开，它写过的就都让别人看见了。
//! .NET 每回垃圾回收都叫，线程又大多在睡，所以先问它在不在跑：没在跑的已经从处理器上下来了，一样过了（下来、再上去都要拿系统里
//! 这条线程的锁）。
//!
//! .NET 的运行时（MIT）、Wine（LGPL）在 Mac 上是对线程要一次寄存器（`thread_get_register_pointer_values`），底座以前也是。
//! 可在 Rosetta 里，那条线程要是正好在收信号（停线程就靠信号，.NET 的垃圾回收停完人紧接着就过屏障），翻译那一层还原不出 x86 的寄存器，
//! 整个进程当场中止，有时是卡死：paint.net 开二十三回撞上三回（B159），`tools/base-bench/rosetta-signal.c` 几秒必现。
//! 停下再放开不碰寄存器，同一个小程序两千七百多万次没出过事；每次都是二十微秒上下，不漏（同一处文件夹的 `barrier-litmus.c`：
//! 不放屏障漏百分之一，这样两百万回一次不漏）。
//!
//! 停下和放开之间不许做别的事：停着的那条可能正拿着谁都要的锁（内存、翻译代码的）。放开那一步头一次叫时要现找它在哪，
//! 所以先空放一次；几条线程一起过时排队，不然两条互相停下，谁也放不开谁。
//!
//! 用的都是公开接口：`task_threads`（mach/task.h）、`thread_info` 的 THREAD_BASIC_INFO（mach/thread_info.h）、
//! `thread_suspend`、`thread_resume`（mach/thread_act.h）、`mach_port_deallocate`（mach/mach_port.h）。

use std::ffi::c_int;
use std::sync::atomic::{fence, Ordering};
use std::sync::Mutex;

unsafe extern "C" {
    static mach_task_self_: libc::mach_port_t;
    fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> c_int;
    fn thread_suspend(thread: libc::mach_port_t) -> c_int;
    fn thread_resume(thread: libc::mach_port_t) -> c_int;
}

/// 这条线程是不是在跑（在等处理器的也算）。问不到的当在跑
fn may_be_running(thread: libc::mach_port_t) -> bool {
    // 安全：全是整数的结构
    let mut info: libc::thread_basic_info = unsafe { std::mem::zeroed() };
    let mut count = libc::THREAD_BASIC_INFO_COUNT;
    // 安全：给的是这个结构和它有几格
    let got = unsafe { libc::thread_info(thread, libc::THREAD_BASIC_INFO as u32, (&raw mut info).cast(), &mut count) };
    got != 0 || info.run_state == libc::TH_STATE_RUNNING
}

/// 正在过的那一条。停着的线程不会是拿着它的：拿着它的正在这里跑
static PASSING: Mutex<()> = Mutex::new(());

/// 让这条线程从处理器上下来一次。叫的人拿着 [`PASSING`]
fn bring_down(thread: libc::mach_port_t) {
    // 安全：是自己这个进程的线程，不是叫的这一条；停成了马上放开，中间什么也不做。这期间结束了的答错误，它写过的早就看得见了
    unsafe {
        if thread_suspend(thread) == 0 {
            thread_resume(thread);
        }
    }
}

/// 每条线程（系统替进程开的也算）在这以前写的，这条线程回来以后都看得见；这条线程在这以前写的，它们往后都看得见。
/// 列不出有哪些线程（内存不够）答 false：只有自己这条过了
pub fn everywhere() -> bool {
    fence(Ordering::SeqCst);
    let (mut threads, mut count) = (std::ptr::null_mut(), 0);
    // 安全：问的是自己这个进程；要到的那一块、里头每个端口的引用都由下面放掉
    if unsafe { libc::task_threads(mach_task_self_, &mut threads, &mut count) } != 0 {
        return false;
    }
    // 安全：没有参数；拿到的端口不多一个引用
    let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
    let passing = PASSING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // 安全：没停着的线程放开一次只是答错误。先叫一次，免得有人停着时才去找它在哪
    unsafe { thread_resume(me) };
    for i in 0..count as usize {
        // 安全：`threads` 有 `count` 个，每个多着一个引用，放掉的就是它
        unsafe {
            let thread = *threads.add(i);
            if thread != me && may_be_running(thread) {
                bring_down(thread);
            }
            mach_port_deallocate(mach_task_self_, thread);
        }
    }
    drop(passing);
    // 安全：task_threads 给的那一块，照它的大小还
    unsafe { libc::vm_deallocate(mach_task_self_, threads as usize, count as usize * size_of::<libc::mach_port_t>()) };
    fence(Ordering::SeqCst);
    true
}
