// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程、线程什么时候开始的、用了多少 CPU（查进程第 4 类、查线程第 1 类，文档「GetProcessTimes」「GetThreadTimes」；
//! 手册轮次账 v5-3：Python 的 time.process_time() 在底座上报错）。
//!
//! 用的都是苹果公开的接口：`proc_pidinfo` 的 PROC_PIDTBSDINFO（libproc.h）、`getrusage`（man getrusage）、
//! `thread_info` 的 THREAD_BASIC_INFO（mach/thread_info.h）、`pthread_mach_thread_np`（pthread.h）。

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// 调用它的这条 Mac 线程（线程开始跑时记进 [`base_nt::thread::Thread::set_host`]，以后取它的 CPU 时间）
pub fn this_mac_thread() -> u64 {
    // 安全：没有参数；拿到的端口跟着线程走，不多一个引用
    u64::from(unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) })
}

/// 这个进程什么时候开始的（Windows 的系统时间）。问不到用第一次问的时刻
pub fn process_started() -> u64 {
    static STARTED: OnceLock<u64> = OnceLock::new();
    *STARTED.get_or_init(|| {
        started(std::process::id()).unwrap_or_else(|| base_nt::info::system_time(std::time::SystemTime::now()))
    })
}

/// Mac 进程号是 `mac` 的进程什么时候开始的（Windows 的系统时间）。已经结束的问不到
pub fn started(mac: u32) -> Option<u64> {
    let info = about(mac)?;
    Some(base_nt::info::system_time_from_unix(info.pbi_start_tvsec as i64, info.pbi_start_tvusec as i64 * 1000))
}

/// 是谁开出来的（它的 Mac 进程号）。开它的先没了的是 1
pub fn parent(mac: u32) -> Option<u32> {
    about(mac).map(|info| info.pbi_ppid)
}

/// 它开的、还在的（`proc_listchildpids`，libproc.h），还没露面的也在里面
pub fn children(mac: u32) -> Vec<u32> {
    let mut kids = vec![0i32; 1024];
    // 安全：给的是自己的一块内存和它多大
    let count =
        unsafe { libc::proc_listchildpids(mac as i32, kids.as_mut_ptr().cast(), size_of_val(&kids[..]) as i32) };
    kids.truncate(usize::try_from(count).unwrap_or(0));
    // 结束了、还没收尾的不算：问不到它的样子
    kids.into_iter().filter_map(|kid| u32::try_from(kid).ok().filter(|&kid| kid != 0 && about(kid).is_some())).collect()
}

/// 它开的、它们又开的，从外到里。`apart` 认得的不算，它下面的也不算
pub fn below(mac: u32, apart: impl Fn(u32) -> bool) -> Vec<u32> {
    let mut all = vec![mac];
    let mut at = 0;
    while let Some(&parent) = all.get(at) {
        all.extend(children(parent).into_iter().filter(|&kid| !apart(kid)));
        at += 1;
    }
    all.split_off(1)
}

/// 叫它停住（SIGSTOP）以后，真停住了没有：还有线程在跑、在 Mac 内核里等着盘的不算，它正在开的子进程、正在写的这一笔还没完。
/// 已经没了的也答停住了
pub fn stopped(mac: u32) -> bool {
    about(mac).is_none_or(|info| info.pbi_status == libc::SSTOP && !runs(mac))
}

fn about(mac: u32) -> Option<libc::proc_bsdinfo> {
    // 安全：全是整数的结构
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // 安全：给的是这个结构和它多大
    let got = unsafe { libc::proc_pidinfo(mac as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info)
}

/// 同一个用户的另一个进程用了多少 CPU：内核、用户。结束了、还没收尾的也问得到，收了尾的问不到。
///
/// `proc_pid_rusage`（libproc.h、sys/resource.h）数的是处理器的时钟走了几格，一秒几格看 `hw.tbfrequency`：
/// Rosetta 里 `mach_timebase_info` 说一格是一纳秒，这几个数却没换算（在 M 系列上量过：1.214 秒答 29135983 格）
pub fn cpu_of(mac: u32) -> Option<(u64, u64)> {
    // 安全：全是整数的结构
    let mut info: libc::rusage_info_v0 = unsafe { std::mem::zeroed() };
    // 安全：给的是第 0 版的结构
    if unsafe { libc::proc_pid_rusage(mac as i32, libc::RUSAGE_INFO_V0, (&raw mut info).cast()) } != 0 {
        return None;
    }
    static FREQUENCY: OnceLock<u64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let (mut hertz, mut size) = (0u64, std::mem::size_of::<u64>());
        // 安全：给的是 8 个字节的地方和它多大
        let got = unsafe {
            libc::sysctlbyname(c"hw.tbfrequency".as_ptr(), (&raw mut hertz).cast(), &mut size, std::ptr::null_mut(), 0)
        };
        // 问不到：英特尔处理器上一格是一纳秒
        if got == 0 && hertz != 0 {
            hertz
        } else {
            1_000_000_000
        }
    });
    let hundreds = |count: u64| (u128::from(count) * 10_000_000 / u128::from(frequency)) as u64;
    Some((hundreds(info.ri_system_time), hundreds(info.ri_user_time)))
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
    let (kernel, user, _) = thread_now(thread);
    (kernel, user)
}

/// 同上，再加上这会儿在跑没有
pub fn thread_now(thread: u64) -> (u64, u64, bool) {
    if thread == 0 {
        return (0, 0, false);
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
        return (0, 0, false);
    }
    let t = |v: libc::time_value_t| ticks(v.seconds.into(), v.microseconds.into());
    /// mach/thread_info.h 的 TH_STATE_RUNNING
    const RUNNING: libc::integer_t = 1;
    (t(info.system_time), t(info.user_time), info.run_state == RUNNING)
}

/// 一条 Mac 线程到现在用了多少纳秒 CPU（`thread_info` 的 THREAD_EXTENDED_INFO，mach/thread_info.h：用户、内核时间，纳秒）；
/// 比 [`thread_cpu`] 细（那个是微秒），问不到答 0
pub fn thread_nanoseconds(thread: u64) -> u64 {
    if thread == 0 {
        return 0;
    }
    // 安全：全是整数的结构
    let mut info: libc::thread_extended_info = unsafe { std::mem::zeroed() };
    let mut count = libc::THREAD_EXTENDED_INFO_COUNT;
    // 安全：给的是这个结构和它有几个 integer_t 大
    #[allow(deprecated)] // libc 建议换 mach2，这里只用这一个
    let ok = unsafe {
        libc::thread_info(
            thread as libc::mach_port_t,
            libc::THREAD_EXTENDED_INFO as u32,
            (&raw mut info).cast(),
            &mut count,
        )
    };
    if ok != libc::KERN_SUCCESS {
        return 0;
    }
    info.pth_user_time.wrapping_add(info.pth_system_time)
}

/// 整个进程到现在用了多少纳秒 CPU（man clock_gettime 的 CLOCK_PROCESS_CPUTIME_ID）
pub fn process_nanoseconds() -> u64 {
    // 安全：全是整数的结构
    let mut time: libc::timespec = unsafe { std::mem::zeroed() };
    // 安全：给的是一个 timespec
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) } != 0 {
        return 0;
    }
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

/// 进程 `mac` 往盘上写了多少（`proc_pid_rusage` 的 ri_logical_writes、ri_diskio_byteswritten，libproc.h、sys/resource.h），问不到答 0。
/// 看得出往映射的内存里写的（[`base_nt::traffic::Saving`] 看不见）。照页算，写脏了、还没写回去的那一页再写不算
fn written(mac: u32) -> (u64, u64) {
    // 安全：全是整数的结构
    let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // 安全：要第 4 版，给的就是第 4 版的结构
    let ok = unsafe { libc::proc_pid_rusage(mac as i32, libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) };
    if ok == 0 {
        (usage.ri_logical_writes, usage.ri_diskio_byteswritten)
    } else {
        (0, 0)
    }
}

/// 从某一刻起看着几个进程有没有事在做：有没有线程在跑，往盘上写了没有（停环境时看，ADR 0320 第 4 条）。
///
/// 一眼里有一条线程在跑就算这一眼忙，不管是哪条：活分给八条线程轮着做的，每条都只忙一两成。不把几条的加起来：闲着的软件几条线程一起醒，
/// 加起来比真的在算的一条还多。也不看用了多少处理器：机器忙的时候，一直在算的线程也只分到两成，可它每回看都在跑、在排队等处理器
#[derive(Debug)]
pub struct Watch {
    since: Instant,
    /// 每个进程往盘上写了多少
    written: HashMap<u32, (u64, u64)>,
    /// 最近看的这些眼：什么时候，忙不忙
    looks: VecDeque<(Instant, bool)>,
}

impl Watch {
    /// 看这么久才算数
    pub const LONG: Duration = Duration::from_secs(1);
    /// 至少也要看这么多眼。平常隔 50 毫秒看一眼，1 秒十八九眼；被 Mac 降到后台优先级的，1 秒只看得到四五眼
    const ENOUGH: usize = 12;

    #[allow(clippy::new_without_default)] // 从现在起
    pub fn new() -> Watch {
        Watch { since: Instant::now(), written: HashMap::new(), looks: VecDeque::new() }
    }

    /// 看了多久
    pub fn time(&self) -> Duration {
        self.since.elapsed()
    }

    /// 再看一眼 `all` 这几个进程：隔几十毫秒看一回，看的这条线程自己不算。答往盘上写过没有，写过的要从头看
    pub fn look(&mut self, all: &[u32]) -> bool {
        self.looks.push_back((Instant::now(), all.iter().any(|&mac| runs(mac))));
        while self.looks.len() > Watch::ENOUGH && self.looks[0].0.elapsed() > Watch::LONG {
            self.looks.pop_front();
        }
        // 每个都要记下来，不能看到一个就停
        all.iter().fold(false, |wrote, &mac| {
            let now = written(mac);
            self.written.insert(mac, now).is_some_and(|was| was != now) || wrote
        })
    }

    /// 看满了 `time`，近来也没有忙：闲着的
    pub fn proves(&self, time: Duration) -> bool {
        // 三成的眼数有线程在跑的就是忙着。2026-12-26 量的：收进托盘、开着没人动的 Electron、Ditto、VLC、7-Zip、PuTTY 不到两成，机器负载 44 时
        // Electron 收进托盘最多 28%、平均 14%；一直在算的、分给八条线程轮着算的十成，算 0.3 秒写一块的八成五。
        // 取低的那头：把闲的认成忙，只是多问用户一句；把忙的认成闲，丢文件
        let busy = self.looks.iter().filter(|(_, busy)| *busy).count();
        self.looks.len() >= Watch::ENOUGH && self.time() >= time && busy * 10 < self.looks.len() * 3
    }
}

/// 进程 `mac` 里有没有正在跑、等着处理器、等着盘的线程（`proc_pidinfo` 的 PROC_PIDLISTTHREADS、PROC_PIDTHREADINFO，libproc.h）。
/// 叫的这条线程自己不算
fn runs(mac: u32) -> bool {
    // sys/proc_info.h；libc 没有这一个
    const PROC_PIDLISTTHREADS: i32 = 6;
    let mut handles = vec![0u64; 1024];
    let size = size_of_val(&handles[..]) as i32;
    // 安全：给的是自己的一块内存和它多大
    let got = unsafe { libc::proc_pidinfo(mac as i32, PROC_PIDLISTTHREADS, 0, handles.as_mut_ptr().cast(), size) };
    handles.truncate(usize::try_from(got).unwrap_or(0) / size_of::<u64>());
    let me = (mac == std::process::id()).then(this_handle);
    // Rosetta 自己的那条句柄是 0，问不了
    handles.into_iter().filter(|&handle| handle != 0 && Some(handle) != me).any(|handle| {
        // 安全：全是整数的结构
        let mut info: libc::proc_threadinfo = unsafe { std::mem::zeroed() };
        let size = size_of::<libc::proc_threadinfo>() as i32;
        // 安全：给的是这个结构和它多大
        let got =
            unsafe { libc::proc_pidinfo(mac as i32, libc::PROC_PIDTHREADINFO, handle, (&raw mut info).cast(), size) };
        got == size && matches!(info.pth_run_state, libc::TH_STATE_RUNNING | libc::TH_STATE_UNINTERRUPTIBLE)
    })
}

/// 这条线程在 `proc_pidinfo` 里的句柄（`thread_info` 的 THREAD_IDENTIFIER_INFO，mach/thread_info.h）
fn this_handle() -> u64 {
    // 安全：全是整数的结构
    let mut info: libc::thread_identifier_info = unsafe { std::mem::zeroed() };
    let mut count = libc::THREAD_IDENTIFIER_INFO_COUNT;
    // 安全：给的是这个结构和它有几个 integer_t 大；问不到的是 0，哪条都不是
    #[allow(deprecated)] // libc 建议换 mach2，这里只用这一个
    unsafe {
        libc::thread_info(
            this_mac_thread() as libc::mach_port_t,
            libc::THREAD_IDENTIFIER_INFO as u32,
            (&raw mut info).cast(),
            &mut count,
        )
    };
    info.thread_handle
}

/// CPU 时间换成周期（文档「QueryThreadCycleTime」「QueryProcessCycleTime」：说明数是处理器周期，别拿它换算时间）。
/// 一纳秒几个周期看这个进程到头一回问为止用掉的（`proc_pid_rusage` 的 ri_cycles，libproc.h、sys/resource.h），问不到当 3；
/// 只算一回，以后一直用它：两次相减不会倒着走，线程加起来和进程对得上
pub fn cycles(nanoseconds: u64) -> u64 {
    /// 每 1024 纳秒几个周期
    static RATE: OnceLock<u64> = OnceLock::new();
    let rate = *RATE.get_or_init(|| {
        // 安全：全是整数的结构
        let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // 安全：要第 4 版，给的就是第 4 版的结构
        let ok = unsafe { libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) };
        let spent = process_nanoseconds();
        if ok != 0 || spent < 1_000_000 {
            return 3 << 10;
        }
        ((u128::from(usage.ri_cycles) << 10) / u128::from(spent)).clamp(1 << 9, 8 << 10) as u64
    });
    ((u128::from(nanoseconds) * u128::from(rate)) >> 10) as u64
}

/// 让 Mac 照 Windows 的绝对优先级排这条线程：`thread_policy_set` 的 THREAD_PRECEDENCE_POLICY（mach/thread_policy.h，公开接口）——
/// 同一个进程里的线程谁先谁后，普通（8）是 0，高的加、低的减。量过（12 核、24 条抢着算的线程）：高 2 级的那条拿到整个核
/// （别的只有三成多），低 7 级的比别的少四成；没人抢时快慢一样。不动 QoS：调低不等于赶到慢核上去，
/// Windows 上没别的活时低优先级的线程照样跑满（文档「Scheduling Priorities」）。答成没成
pub fn set_importance(thread: u64, priority: i32) -> bool {
    const NORMAL: i32 = 8;
    let importance = priority - NORMAL;
    match importance_of(thread) {
        None => return false,
        // 设一回这条线程就不归 QoS 管了：本来就是这么排的不动它
        Some(now) if now == importance => return true,
        Some(_) => {}
    }
    let mut policy = libc::thread_precedence_policy { importance };
    // 安全：交自己栈上的一个结构，个数是它的
    let status = unsafe {
        libc::thread_policy_set(
            thread as libc::mach_port_t,
            libc::THREAD_PRECEDENCE_POLICY as _,
            (&raw mut policy).cast(),
            libc::THREAD_PRECEDENCE_POLICY_COUNT,
        )
    };
    status == libc::KERN_SUCCESS
}

/// 现在设成多少（没设过是 0）；问不到答 None
fn importance_of(thread: u64) -> Option<i32> {
    if thread == 0 {
        return None;
    }
    let mut policy = libc::thread_precedence_policy { importance: 0 };
    let mut count = libc::THREAD_PRECEDENCE_POLICY_COUNT;
    let mut default = 0;
    // 安全：给的都是自己栈上的，个数是这个结构的
    let status = unsafe {
        libc::thread_policy_get(
            thread as libc::mach_port_t,
            libc::THREAD_PRECEDENCE_POLICY as _,
            (&raw mut policy).cast(),
            &mut count,
            &mut default,
        )
    };
    (status == libc::KERN_SUCCESS).then_some(policy.importance)
}

/// 每个处理器从开机到现在空着、内核、用户用了多少（100 纳秒）：`host_processor_info` 的 PROCESSOR_CPU_LOAD_INFO（mach/processor_info.h），
/// 一格是一个时钟滴答（man sysconf 的 _SC_CLK_TCK，一秒 100 个）。让位的（nice）算用户的。问不到答空的
pub fn processors() -> Vec<(u64, u64, u64)> {
    let mut count = 0;
    let mut info: libc::processor_info_array_t = std::ptr::null_mut();
    let mut words = 0;
    // 安全：三个地方都是自己栈上的；拿到的数组照文档用完还掉
    unsafe {
        #[allow(deprecated)] // libc 建议换 mach2，这里只用这几个
        let host = libc::mach_host_self();
        if libc::host_processor_info(host, libc::PROCESSOR_CPU_LOAD_INFO, &mut count, &mut info, &mut words)
            != libc::KERN_SUCCESS
            || info.is_null()
        {
            return Vec::new();
        }
        let all = std::slice::from_raw_parts(info.cast::<u32>(), words as usize);
        let unit = 10_000_000 / libc::sysconf(libc::_SC_CLK_TCK).max(1) as u64;
        let out = all
            .as_chunks::<{ libc::CPU_STATE_MAX as usize }>()
            .0
            .iter()
            .map(|c| {
                let at = |state: i32| u64::from(c[state as usize]) * unit;
                (
                    at(libc::CPU_STATE_IDLE),
                    at(libc::CPU_STATE_SYSTEM),
                    at(libc::CPU_STATE_USER) + at(libc::CPU_STATE_NICE),
                )
            })
            .collect();
        #[allow(deprecated)]
        libc::vm_deallocate(libc::mach_task_self(), info as libc::vm_address_t, words as usize * 4);
        out
    }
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

    /// 这个进程现在跑的是哪个程序
    fn image(pid: u32) -> Vec<u8> {
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // 安全：最多写 path 那么长，答写了多少
        let n = unsafe { libc::proc_pidpath(pid as i32, path.as_mut_ptr().cast(), path.len() as u32) };
        path.truncate(n.max(0) as usize);
        path
    }

    /// 一直在算的看得出来，机器多忙都一样，活分给几个轮着做的也是；睡着的不算。看自己时，看的这条线程不算
    #[test]
    fn a_family_that_keeps_computing_is_seen() {
        let proves = |script: &str, every: u64, looks: u32| {
            let mut child = std::process::Command::new("/bin/sh").args(["-c", script]).spawn().unwrap();
            // 开门那一下不算。机器忙时 300 毫秒里 sh 还没换成 sleep，会当成在算，所以先看到它换了
            let started = std::time::Instant::now();
            while script.contains("exec ") && !image(child.id()).ends_with(b"/sleep") {
                assert!(started.elapsed() < Duration::from_secs(20), "sleep 没开起来");
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(300));
            let mut watch = Watch::new();
            for _ in 0..looks {
                std::thread::sleep(Duration::from_millis(every));
                let mut all = children(child.id());
                all.push(child.id());
                watch.look(&all);
            }
            let proves = watch.proves(Watch::LONG);
            for kid in children(child.id()) {
                // 安全：只是发信号，是刚开的那几个
                unsafe { libc::kill(kid as i32, libc::SIGKILL) };
            }
            child.kill().unwrap();
            child.wait().unwrap();
            proves
        };
        assert!(!proves("while :; do :; done", 50, 25));
        assert!(!proves("while :; do :; done & exec /bin/sleep 60", 50, 25), "它开的在算");
        assert!(proves("exec /bin/sleep 60", 50, 25));
        // 时间够了，没看几眼的不算
        assert!(!proves("exec /bin/sleep 60", 300, 5));
        assert!(proves("exec /bin/sleep 60", 200, 12));
        assert!(this_handle() != 0 && this_handle() != std::thread::spawn(this_handle).join().unwrap());
    }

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

    /// 按进程号问自己，和 getrusage 说的差不多（换算错了会差几十倍）
    #[test]
    fn another_process_is_measured_in_the_same_units() {
        let mut x = 0u64;
        for i in 0..60_000_000u64 {
            x = x.wrapping_add(std::hint::black_box(i) * i);
        }
        std::hint::black_box(x);
        let me = std::process::id();
        let (asked, own) = (cpu_of(me).unwrap(), process_cpu());
        let (asked, own) = (asked.0 + asked.1, own.0 + own.1);
        assert!(asked.abs_diff(own) < own / 4 + 200_000, "{asked} 和 {own}");
        assert_eq!(started(me), Some(process_started()));
        // 这个号上没有进程
        assert_eq!((started(0x3fff_ffff), cpu_of(0x3fff_ffff)), (None, None));
    }

    #[test]
    fn cycles_and_processor_times_move_forward() {
        let me = this_mac_thread();
        let (a, whole) = (thread_nanoseconds(me), process_nanoseconds());
        let mut x = 1u64;
        for i in 0..5_000_000u64 {
            x = std::hint::black_box(x.wrapping_mul(i | 1));
        }
        let b = thread_nanoseconds(me);
        assert!(b > a, "{a} {b}");
        assert!(process_nanoseconds() >= whole + (b - a) / 2);
        assert!(cycles(b) > cycles(a) && cycles(b - a) >= (b - a) / 2, "{} 纳秒算成 {} 个周期", b - a, cycles(b - a));
        assert_eq!(thread_nanoseconds(0), 0);
        let all = processors();
        assert!(!all.is_empty());
        assert!(all.iter().any(|p| p.0 > 0) && all.iter().any(|p| p.2 > 0));
    }

    /// 调高、调低以后 Mac 那边记的真的变了；不用变的不去动
    #[test]
    fn importance_reaches_the_mac_scheduler() {
        std::thread::spawn(|| {
            let me = this_mac_thread();
            assert_eq!(importance_of(me), Some(0));
            for (priority, want) in [(8, 0), (15, 7), (1, -7), (8, 0)] {
                assert!(set_importance(me, priority));
                assert_eq!(importance_of(me), Some(want), "优先级 {priority}");
            }
            assert!(!set_importance(0, 8));
        })
        .join()
        .unwrap();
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
