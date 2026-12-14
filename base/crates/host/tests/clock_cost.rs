// SPDX-License-Identifier: LGPL-2.1-or-later
//! 写共享数据页里的时间要花多少（ADR 0231）：程序闲着、什么也不做的时候，底座为这个花多少 CPU。
//! 单独一个测试程序：进程的 CPU 时间里只有它。
#![cfg(target_arch = "x86_64")]

use std::time::Duration;

fn cpu_microseconds() -> u64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // 安全：只往自己栈上的 rusage 写
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) }, 0);
    let time = |t: libc::timeval| t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64;
    time(usage.ru_utime) + time(usage.ru_stime)
}

/// 默认 15.625 毫秒写一次：闲着的 3 秒里花的 CPU 不到 1%（30 毫秒）
#[test]
fn an_idle_process_spends_little_on_the_clock() {
    base_host::low::prepare().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let before = cpu_microseconds();
    std::thread::sleep(Duration::from_secs(3));
    let spent = cpu_microseconds() - before;
    println!("闲着 3 秒，进程花了 {spent} 微秒 CPU");
    assert!(spent < 30_000, "闲着 3 秒花了 {spent} 微秒");
}
