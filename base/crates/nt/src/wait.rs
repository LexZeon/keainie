//! 等一个东西触发（NtWaitForSingleObject，ADR 0179）。
//!
//! 依据：文档「ZwWaitForSingleObject function (ntifs.h)」「NtWaitForSingleObject function (winternl.h)」，
//! 和真 Windows 的答案（第二十七批，`tools/nt-answers/q_wait.h`，Server 2022、2025 和 32 位答得一样）：
//! 1. 先读超时：放超时的地方不能读就是 C0000005，句柄不对、没有权限时也先说它；
//! 2. 再看句柄：不对 C0000008；
//! 3. 再看权限：没有 SYNCHRONIZE C0000022；
//! 4. 最后看触发没有：事件照它自己的；文件、管道一直是触发的；自己这个进程、这条线程没有；
//!    section、目录不能等，真 Windows 一律答 C0000022（目录再开一个要了 SYNCHRONIZE 的句柄照样是这个）。
//!
//! 底座现在只有一条 Windows 线程，读写也都做完才返回：等的时候没有谁能把没触发的东西触发。
//! 所以没触发的就等到超时为止（[`Wait::Sleep`]），一直等的还没做（[`Wait::Forever`]），以后有了别的线程再换成真的等。

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::process::Process;
use crate::thread::Thread;
use crate::{Host, Memory, Object, Status};

/// 文档「Synchronization Object Security and Access Rights」：等要这个权限
pub const SYNCHRONIZE: u32 = 0x10_0000;

/// 等的结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// 马上有了：等到了（[`Status::SUCCESS`]）、超时是 0 或者早就过了（[`Status::TIMEOUT`]）、出错
    Done(Status),
    /// 没触发，也没有谁会触发：等这么久，然后答 [`Status::TIMEOUT`]
    Sleep(Duration),
    /// 没触发，又要一直等：还没做
    Forever,
}

/// `timeout_at` 是程序放 LARGE_INTEGER 的地方，0 是一直等；`now` 读现在的时间，和 NtQuerySystemTime 一样从 1601 年算起、100 纳秒为单位。
/// 只有超时是正数（到哪个时刻）、又真要等时才读：一直等、已经触发、从现在起多久都用不上（ADR 0205）。
pub fn wait_for_single<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    handle: Handle,
    timeout_at: u64,
    now: impl FnOnce() -> u64,
) -> Wait {
    let timeout = match timeout_at {
        0 => None,
        at => match memory.read_i64(at) {
            Some(value) => Some(value),
            None => return Wait::Done(Status::ACCESS_VIOLATION),
        },
    };
    match signaled(handles, handle) {
        Ok(true) => Wait::Done(Status::SUCCESS),
        Ok(false) => match timeout {
            None => Wait::Forever,
            Some(value) => left(value, now).map_or(Wait::Done(Status::TIMEOUT), Wait::Sleep),
        },
        Err(status) => Wait::Done(status),
    }
}

/// 触发了没有。自动重置的事件等到了就复原（文档「EVENT_TYPE」，/auto_set）。
fn signaled<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<bool, Status> {
    let object = match handle {
        // 伪句柄什么权限都有；自己这个进程、这条线程还在跑，没触发（/current_process、/current_thread）
        CURRENT_PROCESS | CURRENT_THREAD => return Ok(false),
        handle => {
            let opened = handles.get(handle)?;
            if opened.access & SYNCHRONIZE == 0 {
                return Err(Status::ACCESS_DENIED);
            }
            opened.object
        }
    };
    match object {
        Object::Event(event) => Ok(event.take()),
        // 同步、异步打开的，读过没读过，管道的两端，都是马上等到（/file_*、/pipe_*）
        Object::File(_) => Ok(true),
        Object::Process(process) if process.is_this_process() => Ok(false),
        Object::Thread(thread) if Thread::current().is_some_and(|me| Arc::ptr_eq(&me, &thread)) => Ok(false),
        // 线程结束了就算触发，一直是（文档「WaitForSingleObject」，ADR 0194）
        Object::Thread(thread) => Ok(thread.exit_code().is_some()),
        // 别的进程结束了就算触发，一直是（文档「WaitForSingleObject」；子进程，ADR 0211）
        Object::Process(process) => Ok(process.exit_code().is_some()),
        // 不能等的（/section、/directory、/directory_synchronize）；链接没问过
        Object::Section(_) | Object::Directory(_) | Object::Link(_) | Object::Token(_) | Object::Key(_) => {
            Err(Status::ACCESS_DENIED)
        }
    }
}

/// 睡的结果（[`delay`]）
/// `NtSetEvent`：触发事件，返回原来触发了没有（文档「ZwSetEvent」）。要 EVENT_MODIFY_STATE（文档「Synchronization Object Security
/// and Access Rights」）；不是事件的是 C0000024。
pub fn set_event<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<bool, Status> {
    use crate::file::EVENT_MODIFY_STATE;
    match handle {
        CURRENT_PROCESS | CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Event(_), access } if access & EVENT_MODIFY_STATE == 0 => {
                Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Event(event), .. } => Ok(event.set()),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// 有东西变了（事件触发、线程结束）就加一，等着的线程都叫醒（ADR 0194）。一个 Mac 进程里只有一个 Windows 进程，所以是全局的。
/// 等的人先记下 [`generation`]，再查等的东西，没触发才 [`wait_for_change`]：查完到睡下之间变了也不会错过。
static CHANGES: Mutex<u64> = Mutex::new(0);
static CHANGED: Condvar = Condvar::new();

pub fn changed() {
    *CHANGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
    CHANGED.notify_all();
}

pub fn generation() -> u64 {
    *CHANGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 等到 [`generation`] 不再是 `seen`，或者到了 `until`。
pub fn wait_for_change(seen: u64, until: Option<Instant>) {
    let mut now = CHANGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    while *now == seen {
        now = match until {
            None => CHANGED.wait(now).unwrap_or_else(std::sync::PoisonError::into_inner),
            Some(until) => {
                let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { return };
                CHANGED.wait_timeout(now, left).unwrap_or_else(std::sync::PoisonError::into_inner).0
            }
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delay {
    /// 睡 0：让一下就回来，答 [`Status::NO_YIELD_PERFORMED`]
    Yield,
    /// 睡这么久再回来，答 [`Status::SUCCESS`]；早就过了的时刻是 0
    Sleep(Duration),
}

/// 让这条线程睡一会儿（NtDelayExecution，kernel32 的 Sleep、SleepEx 用它，ADR 0181）。`interval_at` 是程序放 LARGE_INTEGER 的地方。
///
/// 依据：文档「KeDelayExecutionThread」（睡多久的算法和等的超时一样）、「SleepEx」（0 是让出这一次的时间片，没有别的线程要跑就马上回来），
/// 和真 Windows 的答案（第二十九批，`tools/nt-answers/q_delay.h`，Server 2022、2025 和 32 位答得一样）：
/// 1. 地址不是 4 的倍数：80000002（没对齐），能不能读都不看（/bad_interval 是 1、/misaligned_by_1）；只差 8 的倍数的照样睡（/misaligned_by_4）；
/// 2. 读不了：C0000005（/top_page_interval）；
/// 3. 0：40000024（没让出去，/zero）；很短的、早就过了的时刻：0。
///
/// 底座只有一条 Windows 线程，没有谁能来叫醒它，能被叫醒的和不能的一样（/zero_alertable、/one_millisecond_alertable）。
/// `now` 和 [`wait_for_single`] 的一样，只有睡到哪个时刻时才读（ADR 0205）。
pub fn delay(memory: &impl Memory, interval_at: u64, now: impl FnOnce() -> u64) -> Result<Delay, Status> {
    if !interval_at.is_multiple_of(4) {
        return Err(Status::DATATYPE_MISALIGNMENT);
    }
    match memory.read_i64(interval_at).ok_or(Status::ACCESS_VIOLATION)? {
        0 => Ok(Delay::Yield),
        value => Ok(Delay::Sleep(left(value, now).unwrap_or_default())),
    }
}

/// 超时还剩多久；0 或者已经过了是 `None`。负数是从现在起多久，正数是到哪个时刻：只有正数才读 `now`。
fn left(value: i64, now: impl FnOnce() -> u64) -> Option<Duration> {
    let ticks = match value {
        0 => 0,
        ..0 => value.unsigned_abs(),
        _ => (value as u64).saturating_sub(now()),
    };
    (ticks > 0).then(|| Duration::from_nanos(ticks.saturating_mul(100)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_wakes_whoever_waits_and_a_deadline_ends_the_wait() {
        let seen = generation();
        let waiter = std::thread::spawn(move || wait_for_change(seen, None));
        std::thread::sleep(Duration::from_millis(20));
        changed();
        waiter.join().unwrap();
        // 已经变过了：马上回来
        wait_for_change(seen, None);
        let started = Instant::now();
        wait_for_change(generation(), Some(started + Duration::from_millis(30)));
        assert!(started.elapsed() >= Duration::from_millis(30));
    }

    #[test]
    fn timeouts_count_in_hundreds_of_nanoseconds() {
        let now = 1_000_000;
        let clock = || now;
        // 0 和负数（从现在起多久）用不上现在几点：读了就算错（ADR 0205）
        let never = || -> u64 { panic!("用不上现在的时间") };
        assert_eq!(left(0, never), None);
        assert_eq!(left(-1, never), Some(Duration::from_nanos(100)));
        assert_eq!(left(-10_000, never), Some(Duration::from_millis(1)));
        // 正数是时刻：早就过了的、正好是现在的不等，以后的等到那时
        assert_eq!(left(1, clock), None);
        assert_eq!(left(now as i64, clock), None);
        assert_eq!(left(now as i64 + 30, clock), Some(Duration::from_nanos(3000)));
        // 最长的一段：不溢出
        assert_eq!(left(i64::MIN, never), Some(Duration::from_nanos(u64::MAX)));
    }
}
