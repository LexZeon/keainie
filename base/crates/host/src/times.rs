// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程、线程什么时候开始的、用了多少 CPU（查进程第 4 类、查线程第 1 类，文档「GetProcessTimes」「GetThreadTimes」；
//! 手册轮次账 v5-3：Python 的 time.process_time() 在底座上报错）。
//!
//! 用的都是苹果公开的接口：`proc_pidinfo` 的 PROC_PIDTBSDINFO（libproc.h）、`getrusage`（man getrusage）、
//! `thread_info` 的 THREAD_BASIC_INFO（mach/thread_info.h）、`pthread_mach_thread_np`（pthread.h）。

use std::sync::OnceLock;

/// 调用它的这条 Mac 线程（线程开始跑时记进 [`base_nt::thread::Thread::set_host`]，以后取它的 CPU 时间）
pub fn this_mac_thread() -> u64 {
    // 安全：没有参数；拿到的端口跟着线程走，不多一个引用
    u64::from(unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) })
}

/// 这个进程什么时候开始的（Windows 的系统时间）。问不到用第一次问的时刻
pub fn process_started() -> u64 {
    static STARTED: OnceLock<u64> = OnceLock::new();
    *STARTED.get_or_init(|| {
        // 安全：全是整数的结构
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // 安全：给的是这个结构和它多大
        let got =
            unsafe { libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
        if got == size {
            base_nt::info::system_time_from_unix(info.pbi_start_tvsec as i64, info.pbi_start_tvusec as i64 * 1000)
        } else {
            base_nt::info::system_time(std::time::SystemTime::now())
        }
    })
}

/// 100 纳秒为单位
fn ticks(seconds: i64, microseconds: i64) -> u64 {
    (seconds.max(0) as u64) * 10_000_000 + (microseconds.max(0) as u64) * 10
}

/// 整个进程（所有线程加起来）的内核时间、用户时间
pub fn process_cpu() -> (u64, u64) {
    // 安全：全是整数的结构
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // 安全：给的是一个 rusage
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return (0, 0);
    }
    (
        ticks(usage.ru_stime.tv_sec, usage.ru_stime.tv_usec.into()),
        ticks(usage.ru_utime.tv_sec, usage.ru_utime.tv_usec.into()),
    )
}

/// 一条 Mac 线程的内核时间、用户时间；线程没了、不知道是哪条（0）答 0
pub fn thread_cpu(thread: u64) -> (u64, u64) {
    if thread == 0 {
        return (0, 0);
    }
    // 安全：全是整数的结构
    let mut info: libc::thread_basic_info = unsafe { std::mem::zeroed() };
    let mut count = libc::THREAD_BASIC_INFO_COUNT;
    // 安全：给的是这个结构和它有几个 integer_t 大
    #[allow(deprecated)] // libc 建议换 mach2，这里只用这一个
    let ok = unsafe {
        libc::thread_info(
            thread as libc::mach_port_t,
            libc::THREAD_BASIC_INFO as u32,
            (&raw mut info).cast(),
            &mut count,
        )
    };
    if ok != libc::KERN_SUCCESS {
        return (0, 0);
    }
    let t = |v: libc::time_value_t| ticks(v.seconds.into(), v.microseconds.into());
    (t(info.system_time), t(info.user_time))
}

/// KERNEL_USER_TIMES 的四格：建的时刻、退出的时刻（还在跑是 0，真 Windows 的 /times 的 exit=0）、内核、用户
pub fn bytes(created: u64, exited: u64, (kernel, user): (u64, u64)) -> [u8; 32] {
    let mut out = [0; 32];
    for (i, v) in [created, exited, kernel, user].into_iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_started_before_now_and_has_used_some_cpu() {
        let now = base_nt::info::system_time(std::time::SystemTime::now());
        let started = process_started();
        assert!(started <= now && started > now - 10 * 60 * 10_000_000, "测试进程是十分钟内开的");
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_add(i * i);
        }
        std::hint::black_box(x);
        let (kernel, user) = process_cpu();
        assert!(kernel + user > 0);
        let (k, u) = thread_cpu(this_mac_thread());
        assert!(k + u > 0, "这条线程刚算过");
        assert!(k + u <= kernel + user + 10_000, "一条线程不比整个进程多");
        assert_eq!(thread_cpu(0), (0, 0));
    }

    #[test]
    fn times_are_laid_out_create_exit_kernel_user() {
        let b = bytes(1, 0, (3, 4));
        assert_eq!(u64::from_le_bytes(b[0..8].try_into().unwrap()), 1);
        assert_eq!(u64::from_le_bytes(b[8..16].try_into().unwrap()), 0);
        assert_eq!(u64::from_le_bytes(b[16..24].try_into().unwrap()), 3);
        assert_eq!(u64::from_le_bytes(b[24..32].try_into().unwrap()), 4);
    }
}
