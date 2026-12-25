// SPDX-License-Identifier: LGPL-2.1-or-later
//! 每条线程都过一道屏障（[`base_host::barrier`]）。数的是整个进程换了几次线程，别的测试一起跑会搅进来，所以单独一个进程
#![cfg(target_os = "macos")]

use base_host::barrier::everywhere;
use std::sync::atomic::{AtomicBool, Ordering};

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
/// 系统平常也换线程，所以过一批、空等一样久，轮流来：过的时候要多得多。机器太忙时空等一批也换四五次到十几次（平常一次上下），
/// 数不出是谁让它下来的，说一声、不算错
#[test]
fn a_running_thread_is_brought_down() {
    const BATCH: u32 = 100;
    const BATCHES: i64 = 1000;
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
        let more = (0..BATCHES).any(|_| {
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
        assert!(all);
        let counted = format!("过的时候下来 {passing} 次，空等时 {idle} 次");
        if !more && idle > BATCHES * 2 {
            println!("机器太忙，数不出来：{counted}");
            return;
        }
        assert!(more, "{counted}");
    });
}

/// 量一量过一遍要多久。平常不跑：
/// `cargo test --release --target x86_64-apple-darwin -p base-host --test barrier how_much_it_costs -- --ignored --nocapture`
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
