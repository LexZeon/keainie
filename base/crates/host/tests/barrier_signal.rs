// SPDX-License-Identifier: LGPL-2.1-or-later
//! 过屏障撞上停线程的信号（[`base_host::barrier`]）。红的时候整个进程被 Rosetta 中止，所以单独一个进程
#![cfg(target_os = "macos")]

use base_host::barrier::everywhere;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

static ARRIVED: AtomicU32 = AtomicU32::new(0);

extern "C" fn arrive(_: c_int) {
    ARRIVED.fetch_add(1, Ordering::Release);
}

/// 停线程靠发信号（host/src/suspend.rs），.NET 的垃圾回收停下别的线程、紧接着就过屏障：一条线程正在收信号时来请它下来，
/// 不许出事。以前是问它的寄存器，Rosetta 在这当口会把整个进程中止（B159，tools/base-bench/rosetta-signal.c 几秒必现）
#[test]
fn a_thread_may_be_taking_a_signal() {
    // 安全：全是整数的结构，处理函数只动一个原子量。以前也会卡死不动，所以带一个闹钟：到时整个进程让 SIGALRM 收掉，算红
    unsafe {
        libc::alarm(40);
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = arrive as *const () as usize;
        assert_eq!(libc::sigaction(libc::SIGUSR2, &action, std::ptr::null_mut()), 0);
    }
    let (targets, stop) = (Mutex::new(Vec::new()), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let spin = || {
            // 安全：没有参数。pthread_t 就是个地址，当数记
            targets.lock().unwrap().push(unsafe { libc::pthread_self() } as usize);
            while !stop.load(Ordering::Relaxed) {
                std::hint::spin_loop()
            }
        };
        for _ in 0..3 {
            scope.spawn(spin);
        }
        while targets.lock().unwrap().len() < 3 {
            std::hint::spin_loop()
        }
        let targets = targets.lock().unwrap().clone();
        // 两条一起过：谁也不许把正在过的那条停住，两条互相停下就都起不来了
        for _ in 0..2 {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    assert!(everywhere());
                }
            });
        }
        let from = std::time::Instant::now();
        while from.elapsed() < std::time::Duration::from_secs(4) {
            for target in &targets {
                let before = ARRIVED.load(Ordering::Acquire);
                // 安全：这条线程还在转，stop 在后面才立
                assert_eq!(unsafe { libc::pthread_kill(*target as libc::pthread_t, libc::SIGUSR2) }, 0);
                while ARRIVED.load(Ordering::Acquire) == before {
                    std::hint::spin_loop()
                }
            }
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert!(ARRIVED.load(Ordering::Relaxed) > 100);
}
