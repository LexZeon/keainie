// SPDX-License-Identifier: LGPL-2.1-or-later
//! 共享数据页里的时间（ADR 0231）。程序读 GetTickCount、GetTickCount64、QueryInterruptTime 不进系统调用，直接读 0x7ffe0000 上的几格
//! （[`crate::wine::SHARED_TICK_COUNT`] 那几个）。底座在 Mac 这一侧开一条线程，每隔一段时间写一次；多久写一次默认是系统时钟的一格，
//! 15.625 毫秒（[`base_nt::info::TICK`]，文档「GetTickCount」：精度受系统时钟限制，一般 10～16 毫秒）。

use crate::wine::{
    SHARED_INTERRUPT_TIME, SHARED_SYSTEM_TIME, SHARED_TICK_COUNT, SHARED_TICK_COUNT_LOW_DEPRECATED,
    SHARED_TICK_COUNT_MULTIPLIER,
};
use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

/// 多久写一次，100 纳秒为单位
static PERIOD: AtomicU64 = AtomicU64::new(base_nt::info::TICK);

/// 最近一次写进共享页的 TickCount（[`update`]）：消息里的时间（MSG.time）用它，程序拿 GetTickCount 减它不会是负的
/// （ADR 0271：按这一刻现算的比页里的快一格，真 Windows 的 `Window/input_left_fields` 抓到了）
static LAST_TICK: AtomicU64 = AtomicU64::new(0);

/// 程序此刻读 GetTickCount 会读到的；共享页还没开始写时按这一刻现算（[`tick_count`]），那时才去问 `interrupt`
pub fn shared_tick_count(interrupt: impl FnOnce() -> u64) -> u64 {
    match LAST_TICK.load(Ordering::Acquire) {
        0 => tick_count(interrupt()),
        tick => tick,
    }
}

/// 此刻大概是第几毫秒，差一格以内：只读一个数，写文件每回都记它（[`base_nt::traffic::Saving`]）
pub fn lately() -> u64 {
    match LAST_TICK.load(Ordering::Relaxed) {
        0 => tick_count(crate::calls::counter()),
        tick => tick,
    }
}

/// 三格的 64 位时间：Low、High1、High2
pub type Time = [AtomicU32; 3];

/// 写一个 64 位的时间。读的一方先读 High1、再读 Low、最后读 High2，两个 High 一样才算数（[`load`]）；
/// 所以这里反过来：先 High2、再 Low、最后 High1，每一格都是 Release，前面写的一定先被看见。
/// 读到的 High1 是新的，Low 和 High2 也就是新的（或者更新的）；读到一半正在写，两个 High 就对不上，重读
pub fn store(time: &Time, value: u64) {
    let high = (value >> 32) as u32;
    time[2].store(high, Ordering::Release);
    time[0].store(value as u32, Ordering::Release);
    time[1].store(high, Ordering::Release);
}

/// 照借来的 kernelbase 的 GetTickCount64 那样读（`dlls/kernelbase/sync.c` 196–201 行）
pub fn load(time: &Time) -> u64 {
    loop {
        let high = time[1].load(Ordering::Acquire);
        let low = time[0].load(Ordering::Acquire);
        if time[2].load(Ordering::Acquire) == high {
            return u64::from(high) << 32 | u64::from(low);
        }
        std::hint::spin_loop();
    }
}

/// 这一页里 `offset` 那一格的时间
///
/// # Safety
/// `page` 指着一直在、能读写的一页，`offset` 按 4 对齐、后面还有 12 字节
unsafe fn at(page: *mut u8, offset: usize) -> &'static Time {
    // 安全：见上；AtomicU32 和 u32 一样大、一样对齐
    unsafe { &*page.add(offset).cast::<Time>() }
}

/// 中断时间这一刻的 TickCount（毫秒）。真 Windows 的 TickCount 只在时钟中断时走，一步一格（15 或 16 毫秒）；这里按格取整：
/// 写的线程醒晚了，这一步多走、下一步不会只走几毫秒（ADR 0231 后来，SharedTime/tick_step 在机器忙时答错过）。
/// 消息里的时间用写进页里的那个（[`shared_tick_count`]）
pub fn tick_count(interrupt: u64) -> u64 {
    interrupt / base_nt::info::TICK * base_nt::info::TICK / 10_000
}

/// 写一次：中断时间（就是 NtQueryPerformanceCounter 用的那个 Mac 的钟）、系统时间（1601 年起）、TickCount（中断时间按格取整的毫秒数）。
/// 次序照 Wine 的服务器：系统时间、中断时间、TickCount（`server/fd.c` 404–415 行）
///
/// # Safety
/// `page` 指着一直在、能读写的一页
pub unsafe fn update(page: *mut u8, interrupt: u64, system: u64) {
    // 安全：时间那几格都在这一页里、按 4 对齐
    unsafe {
        store(at(page, SHARED_SYSTEM_TIME), system);
        store(at(page, SHARED_INTERRUPT_TIME), interrupt);
        let tick = tick_count(interrupt);
        LAST_TICK.store(tick, Ordering::Release);
        store(at(page, SHARED_TICK_COUNT), tick);
        AtomicU32::from_ptr(page.add(SHARED_TICK_COUNT_LOW_DEPRECATED).cast()).store(tick as u32, Ordering::Release);
    }
}

/// 现在的中断时间、系统时间
fn now() -> (u64, u64) {
    (crate::calls::counter(), crate::calls::now())
}

/// 程序看得见这一页以前：填好乘数、写第一次
///
/// # Safety
/// `page` 指着一直在、能读写的一页
pub unsafe fn prepare(page: *mut u8) {
    let (interrupt, system) = now();
    // 安全：见上
    unsafe {
        page.add(SHARED_TICK_COUNT_MULTIPLIER).cast::<u32>().write(1 << 24);
        update(page, interrupt, system);
    }
}

struct Page(*mut u8);
// 安全：只是一个地址，那一页一直在；里面每一格都按原子的读写
unsafe impl Send for Page {}

/// 一下一下地等，每隔 [`PERIOD`] 一下。用 kqueue 的周期定时器（man kqueue：EVFILT_TIMER、NOTE_NSECONDS），带 NOTE_CRITICAL，
/// macOS 不拿它和别的定时器合并：实测 15.625 毫秒一下时每一步 15.4～15.9 毫秒（12 个核都占满时 14.4～16.6）。
/// `thread::sleep` 睡 15.625 毫秒平均要 21.5 毫秒，把线程的服务质量调到最高也一样（ADR 0231）
struct Ticker(libc::c_int);

impl Ticker {
    fn new() -> Option<Ticker> {
        // 安全：要一个新的 kqueue，失败答 -1
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return None;
        }
        let ticker = Ticker(queue);
        let nanoseconds = PERIOD.load(Ordering::Relaxed) * 100;
        let timer = libc::kevent {
            ident: 1,
            filter: libc::EVFILT_TIMER,
            flags: libc::EV_ADD | libc::EV_ENABLE,
            fflags: libc::NOTE_NSECONDS | libc::NOTE_CRITICAL,
            data: nanoseconds as isize,
            udata: std::ptr::null_mut(),
        };
        // 安全：只交一个改动、不收事件
        let added = unsafe { libc::kevent(queue, &timer, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
        (added == 0).then_some(ticker)
    }

    /// 等下一下；kqueue 出了错答 false
    fn wait(&self) -> bool {
        // 安全：只往自己栈上的一个事件里收
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        loop {
            // 安全：同上，一直等到有一下
            match unsafe { libc::kevent(self.0, std::ptr::null(), 0, &mut event, 1, std::ptr::null()) } {
                1 => return true,
                -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => continue,
                _ => return false,
            }
        }
    }
}

/// 睡一会儿（NtDelayExecution 用，ADR 0267）：kqueue 的一次性定时器带 NOTE_CRITICAL，macOS 不拿它和别的定时器合并。
/// 量过（经 Rosetta 的 x86_64 小程序，每种 400 次 1 毫秒）：`thread::sleep`（nanosleep）空闲时平均 1.47 毫秒、12 个核占满时 1.65；
/// 这样睡空闲 1.03、占满 1.17，最慢的 1% 从 2.4 到 1.9，每次用的 CPU 一样（7～8 微秒）。不自旋。
/// 和等待用同一个 kqueue（[`Waiting`]，每条线程一个，第一次用时开，线程结束时关）；开不了就照旧 `thread::sleep`。
/// 被信号打断、被以前等待时留下的叫醒叫醒、定时器按它的钟早到一点点，都接着睡剩下的
pub fn sleep(time: Duration) {
    if time.is_zero() {
        return;
    }
    let until = std::time::Instant::now() + time;
    let Some(me) = this_thread() else { return std::thread::sleep(time) };
    while std::time::Instant::now() < until {
        if !me.wait(Some(until)) {
            std::thread::sleep(until.saturating_duration_since(std::time::Instant::now()));
        }
    }
}

/// 程序要了 1 毫秒或更细的时钟精度（NtSetTimerResolution，ADR 0269）
static FINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 开着时间约束调度的线程有几条
static URGENT_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// 最多几条线程开（ADR 0269）：开着的线程算活时也先拿 CPU，一个程序开太多会挤着整台 Mac。
/// 帧循环、声音、输入一般各一条，4 条够用
const MOST_URGENT: usize = 4;
/// 等这么久以内的才开：一帧（60 Hz）。等得更久的不在乎差零点几毫秒
const SHORT: Duration = Duration::from_millis(16);

/// 程序要没要 1 毫秒或更细的精度（calls 的 NtSetTimerResolution 设完、撤完告诉这里）
pub fn fine_timers(on: bool) {
    FINE.store(on, Ordering::Relaxed);
}

/// 这条线程开着时间约束调度没有（测试、排查用）
pub fn urgent() -> bool {
    URGENT.try_with(|urgent| urgent.0.get()).unwrap_or(false)
}

/// 这条线程开着时间约束调度没有；线程结束时把名额还回去（调度策略跟着线程没了）
struct Urgent(std::cell::Cell<bool>);

impl Drop for Urgent {
    fn drop(&mut self) {
        if self.0.get() {
            URGENT_THREADS.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

thread_local! {
    static URGENT: Urgent = const { Urgent(std::cell::Cell::new(false)) };
}

/// 等之前看一眼（ADR 0269）：程序要了 1 毫秒精度、这次等得短、还有名额，就给这条线程开时间约束调度，开了一直开着；
/// 程序撤了，开着的线程下一次等时回到普通。量过（经 Rosetta 的 x86_64 小程序，等 1 毫秒 400 次，12 个核占满）：
/// 不开平均 1.19、最慢 1% 2.0 毫秒；开一次一直开着 1.017、1.03，每次的 CPU 一样；每次等前开、醒了关 1.05、1.5～1.8，CPU 多一倍
fn follow_resolution(wait: Duration) {
    let fine = FINE.load(Ordering::Relaxed);
    let _ = URGENT.try_with(|urgent| {
        if fine && !urgent.0.get() && wait <= SHORT {
            if URGENT_THREADS.fetch_add(1, Ordering::Relaxed) < MOST_URGENT && time_constraint(true) {
                urgent.0.set(true);
            } else {
                URGENT_THREADS.fetch_sub(1, Ordering::Relaxed);
            }
        } else if !fine && urgent.0.get() {
            time_constraint(false);
            urgent.0.set(false);
            URGENT_THREADS.fetch_sub(1, Ordering::Relaxed);
        }
    });
}

/// `<mach/mach_time.h>`：Mach 的时间单位和纳秒怎么换（libc 这个 crate 里的那份标了不建议用）
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
}

/// 纳秒换成 Mach 绝对时间的单位（Apple 芯片上不是纳秒，照 `mach_timebase_info` 换）
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn mach_units(nanoseconds: u64) -> u64 {
    let mut timebase = Timebase { numer: 0, denom: 0 };
    // 安全：往自己栈上的一个结构里写
    unsafe { mach_timebase_info(&mut timebase) };
    (u128::from(nanoseconds) * u128::from(timebase.denom.max(1)) / u128::from(timebase.numer.max(1))) as u64
}

/// 这条线程开、关 Mach 的时间约束调度（`thread_policy_set`，THREAD_TIME_CONSTRAINT_POLICY，公开接口）：
/// 不定周期，每次醒来要 0.1 毫秒 CPU、1 毫秒内跑完，能被抢。关就是回到普通（THREAD_STANDARD_POLICY）
fn time_constraint(on: bool) -> bool {
    // 安全：自己这条线程的 Mach 端口（不加引用，不用还）
    let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
    let status = if on {
        let mut timebase = Timebase { numer: 0, denom: 0 };
        // 安全：往自己栈上的一个结构里写
        unsafe { mach_timebase_info(&mut timebase) };
        let units =
            |nanoseconds: u64| (nanoseconds * u64::from(timebase.denom) / u64::from(timebase.numer.max(1))) as u32;
        let mut policy = libc::thread_time_constraint_policy {
            period: 0,
            computation: units(100_000),
            constraint: units(1_000_000),
            preemptible: 1,
        };
        // 安全：交自己栈上的一个结构，个数是它的
        unsafe {
            libc::thread_policy_set(
                me,
                libc::THREAD_TIME_CONSTRAINT_POLICY as _,
                (&mut policy as *mut libc::thread_time_constraint_policy).cast(),
                libc::THREAD_TIME_CONSTRAINT_POLICY_COUNT,
            )
        }
    } else {
        let mut policy: libc::thread_standard_policy = unsafe { std::mem::zeroed() };
        // 安全：交自己栈上的一个结构，个数是它的
        unsafe {
            libc::thread_policy_set(
                me,
                libc::THREAD_STANDARD_POLICY as _,
                (&mut policy as *mut libc::thread_standard_policy).cast(),
                libc::THREAD_STANDARD_POLICY_COUNT as _,
            )
        }
    };
    status == 0
}

/// 一条线程等待用的 kqueue（ADR 0268，`base_nt::wait::Sleeper`）：超时是一次性定时器带 NOTE_CRITICAL（和 [`sleep`] 一样不合并），
/// 叫醒是用户事件（EVFILT_USER，EV_CLEAR：收到一次就复位；还没睡下就叫了的，睡下时马上收到）。
/// 量过（经 Rosetta 的 x86_64 小程序，各 400 次等 1 毫秒没人叫）：条件变量的超时空闲 1.25、12 个核占满 1.46 毫秒，
/// 这样等空闲 1.02、占满 1.19～1.23，CPU 一样；标准库的 `park_timeout`、`sleep` 和条件变量一样不准
pub struct Waiting(libc::c_int);

const TIMER: usize = 1;
const CALL: usize = 2;

fn event(ident: usize, filter: i16, flags: u16, fflags: u32, data: isize) -> libc::kevent {
    libc::kevent { ident, filter, flags, fflags, data, udata: std::ptr::null_mut() }
}

impl Waiting {
    pub fn new() -> Option<Waiting> {
        // 安全：要一个新的 kqueue，失败答 -1
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return None;
        }
        let waiting = Waiting(queue);
        let call = event(CALL, libc::EVFILT_USER, libc::EV_ADD | libc::EV_CLEAR, 0, 0);
        // 安全：只交一个事件，不收
        let added = unsafe { libc::kevent(queue, &call, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
        (added == 0).then_some(waiting)
    }
}

impl Waiting {
    /// 睡到被叫醒、到了 `until`（`None` 是一直睡）或者被信号打断；kqueue 出错（不是被信号打断）答 false
    fn wait(&self, until: Option<std::time::Instant>) -> bool {
        let timer = match until {
            None => None,
            Some(until) => {
                let left = until.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return true;
                }
                follow_resolution(left);
                let nanoseconds = left.as_nanos().min(isize::MAX as u128) as isize;
                let flags = libc::EV_ADD | libc::EV_ONESHOT;
                Some(event(TIMER, libc::EVFILT_TIMER, flags, libc::NOTE_NSECONDS | libc::NOTE_CRITICAL, nanoseconds))
            }
        };
        let changes = timer.as_ref().map_or(std::ptr::null(), |timer| timer as *const libc::kevent);
        // 安全：交零或一个事件、往自己栈上的一个事件里收，一直等到定时器到或者被叫醒（被信号打断就回去，调用的人会再查）
        let mut got: libc::kevent = unsafe { std::mem::zeroed() };
        let count = unsafe { libc::kevent(self.0, changes, i32::from(timer.is_some()), &mut got, 1, std::ptr::null()) };
        let failed = count < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted;
        // 叫醒先到、定时器还挂着：摘掉，免得下一次一直睡时被它叫醒（已经到过的一次性定时器没了，摘的时候答 ENOENT，不管）
        if timer.is_some() && !(count == 1 && got.filter == libc::EVFILT_TIMER) {
            let remove = event(TIMER, libc::EVFILT_TIMER, libc::EV_DELETE, 0, 0);
            // 安全：只交一个事件，不收
            unsafe { libc::kevent(self.0, &remove, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
        }
        !failed
    }
}

impl base_nt::wait::Sleeper for Waiting {
    /// kqueue 出错（不是被信号打断）时睡最多 1 毫秒就回去，调用的人再查：不空转
    fn sleep(&self, until: Option<std::time::Instant>) {
        if !self.wait(until) {
            let most = Duration::from_millis(1);
            std::thread::sleep(
                until.map_or(most, |until| until.saturating_duration_since(std::time::Instant::now()).min(most)),
            );
        }
    }

    fn wake(&self) {
        let call = event(CALL, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER, 0);
        // 安全：只交一个事件，不收
        unsafe { libc::kevent(self.0, &call, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        // 安全：自己开的 kqueue
        unsafe { libc::close(self.0) };
    }
}

/// 这条线程等待用的（[`start`] 交给 `base_nt::wait::use_sleeper`）：第一次问时开，线程结束时关；开不了答 None，照旧用条件变量
pub fn waiting() -> Option<std::sync::Arc<dyn base_nt::wait::Sleeper>> {
    this_thread().map(|me| me as std::sync::Arc<dyn base_nt::wait::Sleeper>)
}

/// 这条线程的 [`Waiting`]，[`sleep`] 也用它：一条线程只开一个 kqueue（打开的文件数有上限，ADR 0268「后来」）
fn this_thread() -> Option<std::sync::Arc<Waiting>> {
    thread_local! {
        static ME: Option<std::sync::Arc<Waiting>> = Waiting::new().map(std::sync::Arc::new);
    }
    ME.with(Option::clone)
}

impl Drop for Ticker {
    fn drop(&mut self) {
        // 安全：自己开的 kqueue
        unsafe { libc::close(self.0) };
    }
}

/// 开一条线程一直写，每隔 [`PERIOD`] 一次。kqueue 用不了时按时刻表睡：每一步不准，平均快慢还是对的
///
/// # Safety
/// `page` 指着一直在、能读写的一页（这个 Mac 进程结束以前都在）
pub unsafe fn start(page: *mut u8) -> io::Result<()> {
    // 等待带超时也用不合并的定时器（ADR 0268）
    base_nt::wait::use_sleeper(waiting);
    let page = Page(page);
    std::thread::Builder::new().name("keainie-clock".into()).spawn(move || {
        let page = page;
        let write = || {
            let (interrupt, system) = now();
            // 安全：start 的调用者保证这一页一直在
            unsafe { update(page.0, interrupt, system) };
        };
        if let Some(ticker) = Ticker::new() {
            while ticker.wait() {
                write();
            }
        }
        let mut due = std::time::Instant::now();
        loop {
            due += Duration::from_nanos(PERIOD.load(Ordering::Relaxed) * 100);
            std::thread::sleep(due.saturating_duration_since(std::time::Instant::now()));
            write();
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::info::TICK;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    /// 一条线程一直写往上走、一再跨过低 32 位回绕的值，另一条照 GetTickCount64 的读法读：读到的每一个都是写过的、而且不往回走。
    ///
    /// 这种读法（两个 High 夹着 Low）只在时间不往回走时可靠：以前这道题写到 0x8_0000_002f 又写回 0x7_ffff_fff0，读的一方在两次读 High
    /// 之间停得久一点，会读到 High1 = 8、写回去那次的 Low、再往后又写到 8 的 High2，拼出 0x8_ffff_fff0 当真（2026-12-14 check.sh 里碰到过一次）。
    /// 真的时间只往上走，不会这样。现在写的值每次加 `STEP`：低 32 位大约每 32 次回绕一次；撕开的（高低两半来自不同的两次）
    /// 差 2^32 的整数倍，不在 `START + k * STEP` 上，也会往回走，两样都查
    #[test]
    fn a_reader_never_sees_half_a_time() {
        const START: u64 = 0x7_ffff_fff0;
        const STEP: u64 = 0x0800_0001;
        let time = Arc::new([AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)]);
        store(&time, START);
        let done = Arc::new(AtomicBool::new(false));
        let writer = {
            let (time, done) = (time.clone(), done.clone());
            std::thread::spawn(move || {
                for n in 1..2_000_000u64 {
                    store(&time, START + n * STEP);
                }
                done.store(true, Ordering::Release);
            })
        };
        let (mut reads, mut last) = (0u64, START);
        while !done.load(Ordering::Acquire) {
            let seen = load(&time);
            assert!(seen >= START && (seen - START).is_multiple_of(STEP), "读到撕开的 {seen:#x}");
            assert!(seen >= last, "往回走：{last:#x} 以后读到 {seen:#x}");
            last = seen;
            reads += 1;
        }
        writer.join().unwrap();
        assert!(reads > 0);
    }

    /// kqueue 坏了（这里拿关掉的描述符当它）：`wait` 答 false，`Sleeper::sleep` 一直睡的那种也只睡 1 毫秒左右就回来，不卡、不空转；
    /// 睡和等用这条线程的同一个 kqueue
    #[test]
    fn a_broken_queue_neither_hangs_nor_spins_and_one_queue_serves_both() {
        use base_nt::wait::Sleeper;
        let broken = std::mem::ManuallyDrop::new(Waiting(-1));
        assert!(!broken.wait(Some(std::time::Instant::now() + Duration::from_millis(10))));
        let started = std::time::Instant::now();
        broken.sleep(None);
        assert!(
            (Duration::from_micros(900)..Duration::from_secs(1)).contains(&started.elapsed()),
            "{:?}",
            started.elapsed()
        );
        std::thread::spawn(|| {
            sleep(Duration::from_micros(100));
            let first = this_thread().unwrap();
            assert!(std::sync::Arc::ptr_eq(&first, &this_thread().unwrap()));
        })
        .join()
        .unwrap();
    }

    /// 等待用的 kqueue（ADR 0268）：别的线程叫得醒；到时间回来、不早回；睡下以前先被叫过的，睡下马上回来（不漏）；
    /// 叫醒以后定时器摘了，下一次一直睡也不会被上一次的定时器叫醒
    #[test]
    fn a_waiting_queue_wakes_on_a_call_or_its_deadline() {
        use base_nt::wait::Sleeper;
        let me = Waiting::new().unwrap();
        // 先被叫过：睡下马上回来
        me.wake();
        let started = std::time::Instant::now();
        me.sleep(Some(started + Duration::from_secs(5)));
        assert!(started.elapsed() < Duration::from_secs(1));
        // 到时间回来、不早回
        for wanted in [Duration::from_micros(200), Duration::from_millis(1), Duration::from_millis(5)] {
            let started = std::time::Instant::now();
            me.sleep(Some(started + wanted));
            assert!(started.elapsed() >= wanted, "要等 {wanted:?}，只等了 {:?}", started.elapsed());
        }
        // 别的线程叫醒一直睡的；上一次的定时器已经摘了，不会把这一次叫醒
        let me = std::sync::Arc::new(me);
        me.wake();
        me.sleep(Some(std::time::Instant::now() + Duration::from_millis(30)));
        let caller = {
            let me = me.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                me.wake();
            })
        };
        let started = std::time::Instant::now();
        me.sleep(None);
        assert!(started.elapsed() >= Duration::from_millis(50), "被上一次的定时器叫醒了：{:?}", started.elapsed());
        caller.join().unwrap();
    }

    /// 睡（ADR 0267）：不会早醒；0 马上回来；几次连着睡也一样
    #[test]
    fn a_sleep_never_wakes_early() {
        for wanted in [Duration::ZERO, Duration::from_micros(100), Duration::from_millis(1), Duration::from_millis(5)] {
            for _ in 0..5 {
                let started = std::time::Instant::now();
                sleep(wanted);
                let slept = started.elapsed();
                assert!(slept >= wanted, "要睡 {wanted:?}，只睡了 {slept:?}");
                assert!(slept < wanted + Duration::from_secs(1), "要睡 {wanted:?}，睡了 {slept:?}");
            }
        }
    }

    /// TickCount 一格一格走（ADR 0231 后来）：第 n 格是 n × 15.625 毫秒取整；写的线程醒晚了，这一步多走、下一步不少走
    #[test]
    fn the_tick_count_moves_in_whole_ticks() {
        let mut page = vec![0u32; 0x400];
        let at = page.as_mut_ptr().cast::<u8>();
        // 安全：自己的一块内存，比一页大
        let tick = |interrupt: u64| unsafe {
            update(at, interrupt, 0);
            load(super::at(at, SHARED_TICK_COUNT))
        };
        for n in 0..64 {
            assert_eq!(tick(n * TICK), n * TICK / 10_000, "第 {n} 格");
            assert_eq!(tick(n * TICK + TICK - 1), n * TICK / 10_000, "第 {n} 格快完了");
        }
        // 第 10 格晚醒 10 毫秒，第 11 格准时：两步都是一格（16、15 毫秒），以前是 26 和 5
        let (before, late, on_time) = (tick(9 * TICK), tick(10 * TICK + 100_000), tick(11 * TICK));
        assert_eq!((late - before, on_time - late), (16, 15));
    }

    /// 写一次：TickCount 是中断时间按格取整的毫秒数，旧的那一格是它的低 32 位
    #[test]
    fn one_update_fills_every_clock() {
        let mut page = vec![0u32; 0x400];
        let at = page.as_mut_ptr().cast::<u8>();
        // 安全：自己的一块内存，比一页大
        unsafe {
            prepare(at);
            update(at, 0x1_2345_6789_0000, 0x01dc_0000_0000_0000);
            assert_eq!(load(super::at(at, SHARED_INTERRUPT_TIME)), 0x1_2345_6789_0000);
            assert_eq!(load(super::at(at, SHARED_SYSTEM_TIME)), 0x01dc_0000_0000_0000);
            assert_eq!(load(super::at(at, SHARED_TICK_COUNT)), 0x1_2345_6789_0000 / TICK * TICK / 10_000);
        }
        assert_eq!(page[SHARED_TICK_COUNT_LOW_DEPRECATED / 4], (0x1_2345_6789_0000u64 / TICK * TICK / 10_000) as u32);
        assert_eq!(page[SHARED_TICK_COUNT_MULTIPLIER / 4], 1 << 24);
    }
}
