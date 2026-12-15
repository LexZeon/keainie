// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按线程号等提醒（ADR 0293，`tools/nt-answers/q_alert.h`）：NtWaitForAlertByThreadId、NtAlertThreadByThreadId、
//! NtAlertMultipleThreadByThreadId。期望的答案照真 Windows（Server 2022、2025）；时间只看关系和宽的范围。
//! 每个测试先装上底座真用的睡法（每线程一个 kqueue，`base_host::clock::waiting`），提醒走只叫醒那一条的路；
//! 没装时的退路（[`base_nt::wait::wait_for_change`]）由 base_nt 的单元测试测。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::thread::Thread;
use base_nt::Status;
use std::sync::Arc;
use std::time::{Duration, Instant};
use waits::*;

const ALERTED: Status = Status(0x101);
const INVALID_CID: Status = Status(0xC000_000B);

/// 装上底座真用的睡法（一个测试进程只装一次，后来的不管）
fn sleep_like_the_base() {
    base_nt::wait::use_sleeper(base_host::clock::waiting);
}

fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x62;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// 等提醒：超时（100 纳秒，负数是从现在起多久；None 是一直等）
fn wait(calls: &Arc<TestCalls>, timeout: Option<i64>) -> Status {
    let timeout = timeout.map(Box::new);
    let at = timeout.as_deref().map_or(0, |t| t as *const i64 as u64);
    call(calls, "NtWaitForAlertByThreadId", &[0x1234, at])
}

fn alert(calls: &Arc<TestCalls>, id: u64) -> Status {
    call(calls, "NtAlertThreadByThreadId", &[id])
}

/// 一条登记过的底座线程，在调用的 Mac 线程上当它
fn thread() -> Arc<Thread> {
    let thread = Arc::new(Thread::new(0x1000));
    thread.register();
    thread
}

#[test]
fn alerts_are_one_flag_per_thread() {
    sleep_like_the_base();
    let calls = calls();
    let me = thread();
    let _me = me.enter();
    assert_eq!(alert(&calls, me.id()), Status::SUCCESS);
    assert_eq!(wait(&calls, Some(NOW)), ALERTED, "提醒过自己再等：马上答被提醒了");
    assert_eq!(wait(&calls, Some(NOW)), Status::TIMEOUT, "没提醒等 0：超时");
    let started = Instant::now();
    assert_eq!(wait(&calls, Some(-100_000)), Status::TIMEOUT);
    assert!(started.elapsed() >= Duration::from_millis(8), "等 10 毫秒：{:?}", started.elapsed());
    alert(&calls, me.id());
    alert(&calls, me.id());
    assert_eq!((wait(&calls, Some(NOW)), wait(&calls, Some(NOW))), (ALERTED, Status::TIMEOUT), "提醒两次只记一次");
    assert_eq!(alert(&calls, 0xFFFF_FFF0), INVALID_CID);
    assert_eq!(alert(&calls, 0), INVALID_CID);
    assert_eq!(call(&calls, "NtWaitForAlertByThreadId", &[0, 8]), Status::ACCESS_VIOLATION, "超时读不了");
}

#[test]
fn another_thread_is_woken_by_id() {
    sleep_like_the_base();
    let calls = calls();
    let other = thread();
    let id = other.id();
    let waiter = {
        let calls = calls.clone();
        std::thread::spawn(move || {
            let _other = other.enter();
            let started = Instant::now();
            // 等 5 秒（不是一直等）：没叫醒时测试失败，不卡住
            (wait(&calls, Some(-50_000_000)), started.elapsed())
        })
    };
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(alert(&calls, id), Status::SUCCESS);
    let (status, waited) = waiter.join().unwrap();
    assert_eq!(status, ALERTED);
    assert!(waited >= Duration::from_millis(25), "要等到提醒才回来：{waited:?}");
    assert!(waited < Duration::from_secs(2), "提醒了就醒，不等到超时：{waited:?}");
    assert_eq!(alert(&calls, id), INVALID_CID, "线程没了：找不到");
    // 结束了、对象还有人拿着的也找不到（真 Windows 的 exited_thread）
    let ended = thread();
    ended.started();
    ended.exit(0);
    assert_eq!(alert(&calls, ended.id()), INVALID_CID, "线程结束了：找不到");
}

#[test]
fn several_threads_at_once() {
    sleep_like_the_base();
    let calls = calls();
    let (a, b) = (thread(), thread());
    let ids = [a.id(), b.id(), 0xFFFF_FFF0];
    let waiters: Vec<_> = [a, b]
        .into_iter()
        .map(|thread| {
            let calls = calls.clone();
            std::thread::spawn(move || {
                let _thread = thread.enter();
                let started = Instant::now();
                (wait(&calls, Some(-50_000_000)), started.elapsed() < Duration::from_secs(2))
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(40));
    let status = call(&calls, "NtAlertMultipleThreadByThreadId", &[ids.as_ptr() as u64, JUNK | 3, 0, 0]);
    assert_eq!(status, INVALID_CID, "有一个找不到");
    for waiter in waiters {
        assert_eq!(waiter.join().unwrap(), (ALERTED, true), "提醒了就醒，不等到超时");
    }
    assert_eq!(call(&calls, "NtAlertMultipleThreadByThreadId", &[8, 2, 0, 0]), Status::ACCESS_VIOLATION);
}
