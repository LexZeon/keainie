// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序要了 1 毫秒的时钟精度时，等得短的线程开时间约束调度（ADR 0269）。
//! 单独一个测试程序：开没开是整个进程的，不能和别的测试在同一个进程里。

use std::sync::{Arc, Barrier};
use std::time::Duration;

use base_host::clock;

/// 几条线程各睡一下，同时报开没开
fn urgent_threads(count: usize, sleep: Duration) -> usize {
    let ready = Arc::new(Barrier::new(count + 1));
    let threads: Vec<_> = (0..count)
        .map(|_| {
            let ready = ready.clone();
            std::thread::spawn(move || {
                clock::sleep(sleep);
                let urgent = clock::urgent();
                ready.wait();
                urgent
            })
        })
        .collect();
    ready.wait();
    threads.into_iter().map(|thread| thread.join().unwrap()).filter(|urgent| *urgent).count()
}

#[test]
fn short_waits_turn_urgent_only_while_a_fine_resolution_is_asked_for() {
    // 没要：谁都不开
    assert_eq!(urgent_threads(2, Duration::from_millis(1)), 0);
    clock::fine_timers(true);
    // 要了：等得短的开，最多 4 条
    assert_eq!(urgent_threads(6, Duration::from_millis(1)), 4);
    // 线程结束名额还回来；等得长（超过一帧）的不开
    assert_eq!(urgent_threads(2, Duration::from_millis(20)), 0);
    assert_eq!(urgent_threads(4, Duration::from_millis(1)), 4);
    // 撤了：开着的线程下一次等时回到普通
    std::thread::spawn(|| {
        clock::sleep(Duration::from_millis(1));
        assert!(clock::urgent());
        clock::fine_timers(false);
        clock::sleep(Duration::from_millis(1));
        assert!(!clock::urgent());
    })
    .join()
    .unwrap();
}
