// SPDX-License-Identifier: LGPL-2.1-or-later
//! 共享数据页里的时间（ADR 0231）：程序不进系统调用、直接读 0x7ffe0000 上的几格，借来的 kernelbase 的 GetTickCount、GetTickCount64、
//! QueryInterruptTime 都这样读。这里照它们的读法（先 High1、再 Low、最后 High2，不一样就重读）从旁边读，不用底座自己的读法。
#![cfg(target_arch = "x86_64")]

use base_host::wine;
use std::time::{Duration, Instant};

const PAGE: usize = 0x7ffe_0000;

/// 照借来的 kernelbase 的 GetTickCount64 那样读三格的 64 位时间
fn read_time(offset: usize) -> u64 {
    let at = (PAGE + offset) as *const u32;
    loop {
        // 安全：共享数据页一直在、能读；三格都按 4 对齐
        unsafe {
            let high = at.add(1).read_volatile();
            let low = at.read_volatile();
            if at.add(2).read_volatile() == high {
                return u64::from(high) << 32 | u64::from(low);
            }
        }
    }
}

fn read_u32(offset: usize) -> u32 {
    // 安全：同上
    unsafe { ((PAGE + offset) as *const u32).read_volatile() }
}

fn tick() -> u64 {
    read_time(wine::SHARED_TICK_COUNT)
}

fn mac_clock(clock: libc::clockid_t) -> (u64, u64) {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // 安全：只往自己栈上的 timespec 写
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut now) }, 0);
    (now.tv_sec as u64, now.tv_nsec as u64)
}

/// 留着答的那个：没有登记过的线程在跑时底座把钟停了省电（clock.rs），这几条是在普通线程里直接读的
fn prepare() -> impl Drop {
    base_host::low::prepare().unwrap();
    base_host::clock::enter()
}

/// 转到 TickCount 变了（最多一秒），答变了以后的值
fn next_tick(from: u64) -> Option<u64> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        let now = tick();
        if now != from {
            return Some(now);
        }
        std::hint::spin_loop();
    }
    None
}

/// 文档「GetTickCount」：开机以来的毫秒数，精度是系统时钟的一格（一般 10～16 毫秒）。底座默认 15.625 毫秒写一次
#[test]
fn the_tick_count_moves_one_tick_at_a_time() {
    let _running = prepare();
    let mut at = next_tick(tick()).expect("一秒内 TickCount 走了");
    let (mut low, mut high) = (u64::MAX, 0);
    for _ in 0..8 {
        let next = next_tick(at).expect("一秒内 TickCount 走了");
        assert!(next > at, "不往回走");
        low = low.min(next - at);
        high = high.max(next - at);
        at = next;
    }
    assert!((10..=17).contains(&low), "最小一步 {low} 毫秒，是系统时钟的一格");
    assert!(high < 100, "最大一步 {high} 毫秒");
}

/// 三个钟是同一个时刻写的：TickCount 是中断时间的毫秒数；中断时间就是 NtQueryPerformanceCounter 用的那个 Mac 的钟；
/// 系统时间是 1601 年起的 100 纳秒数。旧的那一格 TickCountLowDeprecated 和乘数照 Windows 的算法也算出毫秒
#[test]
fn the_clocks_agree() {
    let _running = prepare();
    next_tick(tick());
    let tick = tick();
    let interrupt = read_time(wine::SHARED_INTERRUPT_TIME);
    assert!((interrupt / 10_000).abs_diff(tick) <= 32, "中断时间 {interrupt}、TickCount {tick}");

    let (seconds, nanos) = mac_clock(libc::CLOCK_MONOTONIC_RAW);
    let counter = seconds * 10_000_000 + nanos / 100;
    assert!(counter.abs_diff(read_time(wine::SHARED_INTERRUPT_TIME)) <= 500_000, "和 Mac 的钟差不过 50 毫秒");

    let (seconds, nanos) = mac_clock(libc::CLOCK_REALTIME);
    let now = (seconds + 11_644_473_600) * 10_000_000 + nanos / 100;
    assert!(now.abs_diff(read_time(wine::SHARED_SYSTEM_TIME)) <= 500_000, "系统时间和现在差不过 50 毫秒");

    let multiplier = read_u32(wine::SHARED_TICK_COUNT_MULTIPLIER);
    assert_eq!(multiplier, 1 << 24);
    let old = read_u32(wine::SHARED_TICK_COUNT_LOW_DEPRECATED);
    let old_way = (u64::from(old) * u64::from(multiplier)) >> 24;
    assert!(old_way.abs_diff(tick & 0xffff_ffff) <= 32, "旧的一格照旧的算法也是毫秒");
}

/// 系统调用的那一格（ADR 0129）还在：ntdll.dll 的入口靠它走 syscall 还是间接调用
#[test]
fn the_system_call_flag_stays() {
    let _running = prepare();
    // 安全：共享数据页一直在、能读
    assert_eq!(unsafe { (base_nt::numbers::SYSTEM_CALL_FLAG as *const u8).read_volatile() }, 1);
}

/// 处理器特性那 64 格（ADR 0264）：照这个进程自己执行 cpuid 看到的算（程序执行 cpuid 看到的也是这个）。64 位的 x86 都有
/// CMPXCHG8B、SSE、RDTSC、SSE2，64 位 Windows 都开着 PAE、NX；fail-fast 底座还不会，先答没有。以前一格都没填，FAudio 照它挑
/// SSE2 的转换函数，挑不到就调空指针
#[test]
fn processor_features_are_on_the_page() {
    let _running = prepare();
    let mut page = [0u8; base_nt::processor::COUNT];
    for (pf, value) in page.iter_mut().enumerate() {
        // 安全：共享数据页一直在、能读
        *value = unsafe { ((PAGE + wine::SHARED_PROCESSOR_FEATURES + pf) as *const u8).read_volatile() };
    }
    assert_eq!(page, base_host::low::processor_features());
    for pf in [2, 6, 8, 9, 10, 12] {
        assert_eq!(page[pf], 1, "PF {pf}");
    }
    // fail-fast（ADR 0265）：底座会照真 Windows 结束 int 0x29 了
    assert_eq!(page[23], 1);
}
