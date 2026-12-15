// SPDX-License-Identifier: LGPL-2.1-or-later
//! 打开的文件够用（ADR 0268「后来」）：从访达、启动器开的 Mac 进程软上限只有 256，底座每条线程还有一个 kqueue。
//! 单独一个测试程序：要先把这个进程的软上限降下来，不能和别的测试在同一个进程里。

use std::sync::{Arc, Barrier};
use std::time::Duration;

#[test]
fn a_thousand_files_and_three_hundred_threads_fit() {
    // 先照访达开的进程那样，软上限 256
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // 安全：往自己栈上的一个 rlimit 里写、再交回去
    assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) }, 0);
    limit.rlim_cur = 256;
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);

    let now = base_host::limits::more_open_files().unwrap();
    assert!(now >= 4096, "只抬到 {now}");
    let files: Vec<_> = (0..1000)
        .map(|i| std::fs::File::open("/dev/null").unwrap_or_else(|error| panic!("第 {i} 个文件打不开：{error}")))
        .collect();
    // 300 条线程都睡过、等过，自己的 kqueue 同时开着
    let ready = Arc::new(Barrier::new(301));
    let threads: Vec<_> = (0..300)
        .map(|_| {
            let ready = ready.clone();
            std::thread::spawn(move || {
                base_host::clock::sleep(Duration::from_micros(100));
                let waiting = base_host::clock::waiting().is_some();
                ready.wait();
                waiting
            })
        })
        .collect();
    ready.wait();
    let opened = threads.into_iter().map(|thread| thread.join().unwrap()).filter(|waiting| *waiting).count();
    assert_eq!(opened, 300, "有线程没开成 kqueue");
    drop(files);
}
