// SPDX-License-Identifier: LGPL-2.1-or-later
//! 让这个进程的每条线程都过一道内存屏障（文档「FlushProcessWriteBuffers」：正在跑这个进程的线程的每个处理器，写缓冲都冲掉）。
//!
//! 程序拿它做一头轻一头重的屏障：常走的那条线程写了「我在用」接着就读全局标志，一条屏障也不放；难得走一次的那条写了标志、
//! 叫这个、再看谁在用。x86 准许写还留在缓冲里就先读后面的（Intel 手册卷 3「Memory Ordering」），所以光在自己这条线程上放屏障不够：
//! 两边都会看不见对方写的（tools/nt-answers/q_misc4.h 的 `/other_threads`，真 Windows 一次也没有）。
//!
//! 做法和 .NET 的运行时（MIT）、Wine（LGPL）在 Mac 上的一样：对线程要一次寄存器。要到以前系统得先让它从处理器上下来，
//! 那条线程写过的就都让别人看见了。Rosetta 里这样一次要 8 微秒以上，.NET 每回垃圾回收都叫，线程又大多在睡，
//! 所以先问它在不在跑：没在跑的已经从处理器上下来了，一样过了（下来、再上去都要拿系统里这条线程的锁）。
//!
//! 用的都是公开接口：`task_threads`（mach/task.h）、`thread_info` 的 THREAD_BASIC_INFO（mach/thread_info.h）、
//! `thread_get_register_pointer_values`（mach/thread_state.h，macOS 10.14 起）、`mach_port_deallocate`（mach/mach_port.h）。

use std::ffi::c_int;
use std::sync::atomic::{fence, Ordering};

unsafe extern "C" {
    static mach_task_self_: libc::mach_port_t;
    fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> c_int;
    fn thread_get_register_pointer_values(
        thread: libc::mach_port_t,
        sp: *mut usize,
        length: *mut usize,
        values: *mut usize,
    ) -> c_int;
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

/// 让这条线程从处理器上下来一次
fn bring_down(thread: libc::mach_port_t) {
    // 一条线程的寄存器放得下；放不下只是要不全，屏障照样过了
    let (mut sp, mut values) = (0, [0usize; 128]);
    let mut length = values.len();
    // 安全：放寄存器的地方有 `length` 格。这期间结束了的线程答错误，它写过的早就看得见了
    unsafe { thread_get_register_pointer_values(thread, &mut sp, &mut length, values.as_mut_ptr()) };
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
    // 安全：task_threads 给的那一块，照它的大小还
    unsafe { libc::vm_deallocate(mach_task_self_, threads as usize, count as usize * size_of::<libc::mach_port_t>()) };
    fence(Ordering::SeqCst);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// 这个进程的线程一共下来过几次（libproc.h 的 proc_taskinfo：pti_csw）
    fn switches() -> i64 {
        // 安全：全是整数的结构
        let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
        let (me, size) = (std::process::id() as i32, size_of::<libc::proc_taskinfo>() as i32);
        // 安全：给的是这个结构和它多大
        let got = unsafe { libc::proc_pidinfo(me, libc::PROC_PIDTASKINFO, 0, (&raw mut info).cast(), size) };
        assert_eq!(got, size);
        info.pti_csw.into()
    }

    /// 一条一直转、从不叫系统的线程：过一道，它就从处理器上下来一次。真漏了的样子（两边都没看见对方写的）几万回才碰上几回，
    /// 放在题里（q_misc4.h 的 `/other_threads`），这里数线程下来了几次。它正好在排队、不在处理器上的那几道不用请它下来，
    /// 系统和别的测试平常也换线程，所以过一批、空等一样久，轮流来：过的时候要多得多
    #[test]
    fn a_running_thread_is_brought_down() {
        const BATCH: u32 = 100;
        let (running, stop) = (AtomicBool::new(false), AtomicBool::new(false));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                running.store(true, Ordering::Release);
                while !stop.load(Ordering::Relaxed) {
                    std::hint::spin_loop()
                }
            });
            while !running.load(Ordering::Acquire) {
                std::hint::spin_loop()
            }
            let (mut all, mut passing, mut idle) = (true, 0, 0);
            let more = (0..1000).any(|_| {
                let (from, before) = (std::time::Instant::now(), switches());
                all &= (0..BATCH).all(|_| everywhere());
                let (took, between) = (from.elapsed(), switches());
                while from.elapsed() < took * 2 {
                    std::hint::spin_loop()
                }
                passing += between - before;
                idle += switches() - between;
                passing > 500 + idle * 2
            });
            stop.store(true, Ordering::Relaxed);
            assert!(all && more, "过的时候下来 {passing} 次，空等时 {idle} 次");
        });
    }

    /// 量一量过一遍要多久。平常不跑：
    /// `cargo test --release --target x86_64-apple-darwin -p base-host --lib how_much_it_costs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn how_much_it_costs() {
        let (lock, stop) = (std::sync::Mutex::new(()), AtomicBool::new(false));
        std::thread::scope(|scope| {
            let held = lock.lock().unwrap();
            let time = |what: &str| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let from = std::time::Instant::now();
                (0..1000).for_each(|_| assert!(everywhere()));
                println!("{what}：{:?} 一次", from.elapsed() / 1000);
            };
            time("没有别的线程");
            for (more, all) in [(10, 10), (40, 50), (150, 200)] {
                (0..more).for_each(|_| drop(scope.spawn(|| drop(lock.lock()))));
                time(&format!("{all} 条睡着的"));
            }
            for running in 1..=4 {
                scope.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        std::hint::spin_loop()
                    }
                });
                time(&format!("再加 {running} 条在跑的"));
            }
            stop.store(true, Ordering::Relaxed);
            drop(held);
        });
    }
}
