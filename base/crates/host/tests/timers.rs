// SPDX-License-Identifier: LGPL-2.1-or-later
//! 可等待计时器（ADR 0292，`tools/nt-answers/q_timer.h`）：建、设、取消、查，等它（一个、几个），到点时等的线程自己醒。
//! 期望的答案照真 Windows（Server 2022、2025）；时间只看关系和宽的范围。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::{Object, Status};
use std::time::{Duration, Instant};
use waits::*;

const TIMER_ALL_ACCESS: u32 = 0x1F_0003;
const MARK: u8 = 0xA5;

fn call(calls: &std::sync::Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x61;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// 建一个无名的：答案和句柄（没建成是 0）
fn create(calls: &std::sync::Arc<TestCalls>, kind: u32) -> (Status, Handle) {
    let mut handle: Handle = 0;
    let status = call(
        calls,
        "NtCreateTimer",
        &[&raw mut handle as u64, JUNK | u64::from(TIMER_ALL_ACCESS), 0, JUNK | u64::from(kind)],
    );
    (status, handle)
}

/// 设：到点时间（负数是从现在起多久，100 纳秒）、周期（毫秒）；答案和以前的状态（没写是 MARK）
fn set(calls: &std::sync::Arc<TestCalls>, handle: Handle, due: i64, period: i32) -> (Status, u8) {
    let due = Box::new(due);
    let mut previous = MARK;
    let status = call(
        calls,
        "NtSetTimer",
        &[
            handle as u64,
            &*due as *const i64 as u64,
            0,
            0,
            0,
            JUNK | u64::from(period as u32),
            &raw mut previous as u64,
        ],
    );
    (status, previous)
}

fn cancel(calls: &std::sync::Arc<TestCalls>, handle: Handle) -> (Status, u8) {
    let mut state = MARK;
    let status = call(calls, "NtCancelTimer", &[handle as u64, &raw mut state as u64]);
    (status, state)
}

/// 查第 0 类：答案、写了几个字节、还剩多久、状态。后面 7 个填充的字节不动（/unset 这些 after=A5）
fn query(calls: &std::sync::Arc<TestCalls>, handle: Handle, class: u32, length: u32) -> (Status, u32, i64, u8) {
    let mut buffer = [MARK; 16];
    let mut size = 0xA5A5_A5A5u32;
    let status = call(
        calls,
        "NtQueryTimer",
        &[
            handle as u64,
            JUNK | u64::from(class),
            buffer.as_mut_ptr() as u64,
            JUNK | u64::from(length),
            &raw mut size as u64,
        ],
    );
    assert!(buffer[9..].iter().all(|b| *b == MARK), "填充的字节动了");
    (status, size, i64::from_le_bytes(buffer[..8].try_into().unwrap()), buffer[8])
}

/// 没在走的计时器剩下的时间是负的开机时长（/unset、/cancelled、/expired_*、/signaled、/absolute_past）
fn not_running(answer: (Status, u32, i64, u8), state: u8) {
    let (status, size, left, got) = answer;
    assert_eq!((status, size, got), (Status::SUCCESS, 16, state));
    assert!(left < -10_000_000, "负的开机时长：{left}");
}

fn wait_one(calls: &std::sync::Arc<TestCalls>, handle: Handle, timeout: Option<i64>) -> Status {
    let timeout = timeout.map(Box::new);
    let at = timeout.as_ref().map_or(0, |t| &**t as *const i64 as u64);
    call(calls, "NtWaitForSingleObject", &[handle as u64, 0, at])
}

const MS: i64 = 10_000;

/// /notification、/synchronization、/bad_type、/bad_type_negative、/null_handle
#[test]
fn create_takes_two_kinds() {
    let calls = calls();
    for kind in [0, 1] {
        let (status, handle) = create(&calls, kind);
        assert_eq!(status, Status::SUCCESS);
        assert_eq!(wait_one(&calls, handle, Some(NOW)), Status::TIMEOUT, "新建的没触发");
    }
    for kind in [2, u32::MAX] {
        assert_eq!(create(&calls, kind), (Status::INVALID_PARAMETER_4, 0));
    }
    assert_eq!(call(&calls, "NtCreateTimer", &[0, u64::from(TIMER_ALL_ACCESS), 0, 0]), Status::ACCESS_VIOLATION);
}

/// /relative、/notification_stays、/resets_state、/synchronization_once：等的线程到点自己醒，手动的一直触发着，自动的拿一次就复原
#[test]
fn waits_wake_when_due() {
    let calls = calls();
    let (_, manual) = create(&calls, 0);
    let started = Instant::now();
    assert_eq!(set(&calls, manual, -20 * MS, 0), (Status::SUCCESS, 0));
    assert_eq!(wait_one(&calls, manual, Some(NOW)), Status::TIMEOUT);
    assert_eq!(wait_one(&calls, manual, None), Status::SUCCESS, "一直等也到点醒");
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(20) && waited < Duration::from_millis(1500), "{waited:?}");
    assert_eq!(wait_one(&calls, manual, Some(NOW)), Status::SUCCESS);
    assert_eq!(set(&calls, manual, -10_000 * MS, 0), (Status::SUCCESS, 1), "以前触发着");
    assert_eq!(wait_one(&calls, manual, Some(NOW)), Status::TIMEOUT, "设完复原");

    let (_, auto) = create(&calls, 1);
    set(&calls, auto, -10 * MS, 0);
    assert_eq!(wait_one(&calls, auto, Some(-2000 * MS)), Status::SUCCESS, "超时比到点晚：到点醒");
    assert_eq!(wait_one(&calls, auto, Some(NOW)), Status::TIMEOUT, "自动的拿一次就复原");
}

/// /before_due、/again、/after_signaled、/absolute_past、/zero
#[test]
fn cancel_stops_but_keeps_the_state() {
    let calls = calls();
    let (_, timer) = create(&calls, 0);
    set(&calls, timer, -10_000 * MS, 0);
    assert_eq!(cancel(&calls, timer), (Status::SUCCESS, 0));
    assert_eq!(wait_one(&calls, timer, Some(-50 * MS)), Status::TIMEOUT);
    assert_eq!(set(&calls, timer, 0, 0), (Status::SUCCESS, 0), "0 是 1601 年，早就过了");
    assert_eq!(wait_one(&calls, timer, Some(NOW)), Status::SUCCESS);
    assert_eq!(cancel(&calls, timer), (Status::SUCCESS, 1));
    assert_eq!(wait_one(&calls, timer, Some(NOW)), Status::SUCCESS, "取消了照样触发着");
}

/// /null_due、/negative_period、/bad_handle、/event_handle、/synchronize_only
#[test]
fn set_and_cancel_check_their_arguments() {
    let calls = calls();
    let (_, timer) = create(&calls, 0);
    assert_eq!(call(&calls, "NtSetTimer", &[timer as u64, 0, 0, 0, 0, 0, 0]), Status::ACCESS_VIOLATION);
    assert_eq!(set(&calls, timer, -MS, -1), (Status::INVALID_PARAMETER_6, MARK));
    assert_eq!(set(&calls, 0x1230, -MS, 0), (Status::INVALID_HANDLE, MARK));
    let (events, _) = events(&calls, "0");
    assert_eq!(set(&calls, events[0], -MS, 0), (Status::OBJECT_TYPE_MISMATCH, MARK));
    assert_eq!(cancel(&calls, events[0]), (Status::OBJECT_TYPE_MISMATCH, MARK));
    let object = calls.handles.get(timer).unwrap().object;
    let weak = calls.handles.insert(object, SYNCHRONIZE);
    assert_eq!(set(&calls, weak, -MS, 0), (Status::ACCESS_DENIED, MARK));
    assert_eq!(cancel(&calls, weak), (Status::ACCESS_DENIED, MARK));
    assert_eq!(query(&calls, weak, 0, 16).0, Status::ACCESS_DENIED);
}

/// /unset、/set_one_second、/bad_class、/short_buffer、/long_buffer、/cancelled、/signaled（第二版细分了剩下的时间）
#[test]
fn query_answers_time_left_and_state() {
    let calls = calls();
    let (_, timer) = create(&calls, 0);
    not_running(query(&calls, timer, 0, 16), 0);
    set(&calls, timer, -1000 * MS, 0);
    let (status, size, left, state) = query(&calls, timer, 0, 16);
    assert_eq!((status, size, state), (Status::SUCCESS, 16, 0));
    assert!(left > 500 * MS && left <= 1000 * MS, "{left}");
    assert_eq!(query(&calls, timer, 1, 16), (Status::INVALID_INFO_CLASS, 0xA5A5_A5A5, -0x5A5A_5A5A_5A5A_5A5B, MARK));
    for length in [15, 32] {
        assert_eq!(query(&calls, timer, 0, length).0, Status::INFO_LENGTH_MISMATCH);
    }
    cancel(&calls, timer);
    not_running(query(&calls, timer, 0, 16), 0);
    set(&calls, timer, 0, 0);
    not_running(query(&calls, timer, 0, 16), 1);
}

/// /periodic、/wait_any：周期的每到一次能等到一次；同时等事件和计时器，计时器到点时醒
#[test]
fn periodic_timers_and_waiting_for_several() {
    let calls = calls();
    let (_, timer) = create(&calls, 1);
    set(&calls, timer, -10 * MS, 20);
    let started = Instant::now();
    let mut count = 0;
    while started.elapsed() < Duration::from_millis(300) {
        if wait_one(&calls, timer, Some(-50 * MS)) == Status::SUCCESS {
            count += 1;
        }
    }
    // 真 Windows 的题放宽到 6～20 次；这里只看周期的能反复等到、不会多过到点的次数：CI 的 Mac 虚拟机上醒得晚，
    // 错过的几次只算一次（真 Windows 也这样），300 毫秒只等到过 5 次。错过几次怎么算由 base_nt 的 periods_skip_what_was_missed 按确定的时间点测
    assert!((3..=20).contains(&count), "{count}");
    cancel(&calls, timer);
    assert_eq!(wait_one(&calls, timer, Some(-100 * MS)), Status::TIMEOUT);

    let (_, timer) = create(&calls, 0);
    let (events, _) = events(&calls, "0");
    set(&calls, timer, -10 * MS, 0);
    assert_eq!(ask_list(&calls, &[events[0], timer], ANY, None), Status(1), "一直等也到点醒");
    assert_eq!(ask_list(&calls, &[events[0], timer], ALL, Some(-100 * MS)), Status::TIMEOUT);
    let Object::Timer(_) = calls.handles.get(timer).unwrap().object else { panic!("不是计时器") };
}
