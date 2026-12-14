// SPDX-License-Identifier: LGPL-2.1-or-later
//! 信号量（第四十六批，`tools/nt-answers/q_sync.h`）：建、放、查、等，和事件一起等。
//! 期望的答案照真 Windows（Server 2022、2025，64 位、32 位）的第四十六批；文档「Semaphore Objects」「ReleaseSemaphore」。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::names::{Name, OBJ_CASE_INSENSITIVE, OBJ_OPENIF};
use base_nt::{Object, Status};
use waits::*;

const SEMAPHORE_ALL_ACCESS: u32 = 0x1F_0003;
const MARK: u32 = 0x5A5A_5A5A;

/// 按名字问一次
fn call(calls: &std::sync::Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x60;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// 建一个无名的：答案和句柄（没建成是 0）
fn create(calls: &std::sync::Arc<TestCalls>, initial: i32, max: i32) -> (Status, Handle) {
    let mut handle: Handle = 0;
    let at = &raw mut handle as u64;
    let status = call(
        calls,
        "NtCreateSemaphore",
        &[
            at,
            JUNK | u64::from(SEMAPHORE_ALL_ACCESS),
            0,
            JUNK | u64::from(initial as u32),
            JUNK | u64::from(max as u32),
        ],
    );
    (status, if status.0 == 0 { handle } else { 0 })
}

/// 放 n 个：答案和写回的原来的计数（没写是 MARK）
fn release(calls: &std::sync::Arc<TestCalls>, handle: Handle, n: u32, want_previous: bool) -> (Status, u32) {
    let mut previous = MARK;
    let at = if want_previous { &raw mut previous as u64 } else { 0 };
    let status = call(calls, "NtReleaseSemaphore", &[handle as u64, JUNK | u64::from(n), at]);
    (status, previous)
}

/// 查：答案、写了几个字节、计数、上限
fn query(calls: &std::sync::Arc<TestCalls>, handle: Handle, class: u32, length: u32) -> (Status, u32, u32, u32) {
    let mut buffer = [MARK; 4];
    let mut size = MARK;
    let status = call(
        calls,
        "NtQuerySemaphore",
        &[
            handle as u64,
            JUNK | u64::from(class),
            buffer.as_mut_ptr() as u64,
            JUNK | u64::from(length),
            &raw mut size as u64,
        ],
    );
    (status, size, buffer[0], buffer[1])
}

fn now(calls: &std::sync::Arc<TestCalls>, handle: Handle) -> (u32, u32) {
    let (status, _, count, max) = query(calls, handle, 0, 8);
    assert_eq!(status, Status::SUCCESS);
    (count, max)
}

fn wait_one(calls: &std::sync::Arc<TestCalls>, handle: Handle, timeout: i64) -> Status {
    let timeout = Box::new(timeout);
    call(calls, "NtWaitForSingleObject", &[handle as u64, 0, &*timeout as *const i64 as u64])
}

/// /empty、/full、/negative_initial、/above_max、/zero_max、/negative_max、/max_long
#[test]
fn create_checks_count_and_limit() {
    let calls = calls();
    for (initial, max) in [(0, 2), (2, 2), (0, 0x7FFF_FFFF)] {
        let (status, handle) = create(&calls, initial, max);
        assert_eq!(status, Status::SUCCESS, "{initial}/{max}");
        assert_eq!(now(&calls, handle), (initial as u32, max as u32));
    }
    for (initial, max) in [(-1, 2), (3, 2), (0, 0), (0, -1)] {
        assert_eq!(create(&calls, initial, max).0, Status::INVALID_PARAMETER, "{initial}/{max}");
    }
}

/// /basic、/short、/long、/other_class、/sync_only
#[test]
fn query_wants_class_zero_eight_bytes_and_query_state() {
    let calls = calls();
    let (_, handle) = create(&calls, 2, 3);
    assert_eq!(query(&calls, handle, 0, 8), (Status::SUCCESS, 8, 2, 3));
    for length in [7, 9] {
        assert_eq!(query(&calls, handle, 0, length), (Status::INFO_LENGTH_MISMATCH, MARK, MARK, MARK));
    }
    assert_eq!(query(&calls, handle, 99, 8), (Status::INVALID_INFO_CLASS, MARK, MARK, MARK));
    let weak = calls.handles.insert(calls.handles.get(handle).unwrap().object, SYNCHRONIZE);
    assert_eq!(query(&calls, weak, 0, 8), (Status::ACCESS_DENIED, MARK, MARK, MARK));
}

/// /to_max、/exceed_max、/already_full、/zero、/minus_one_bits、/over_long、/no_previous、/sync_only。
/// 放几个按有符号的 4 字节看，要大于 0：0 和 0xFFFFFFFF（-1）都是 C000000D（文档「ReleaseSemaphore」：lReleaseCount 要大于 0）
#[test]
fn release_adds_up_to_the_limit() {
    let calls = calls();
    let cases: [(i32, i32, u32, Status, u32, u32); 6] = [
        (1, 3, 2, Status::SUCCESS, 1, 3),
        (2, 3, 2, Status::SEMAPHORE_LIMIT_EXCEEDED, MARK, 2),
        (3, 3, 1, Status::SEMAPHORE_LIMIT_EXCEEDED, MARK, 3),
        (1, 3, 0, Status::INVALID_PARAMETER, MARK, 1),
        (1, 3, 0xFFFF_FFFF, Status::INVALID_PARAMETER, MARK, 1),
        (0x7FFF_FFFE, 0x7FFF_FFFF, 2, Status::SEMAPHORE_LIMIT_EXCEEDED, MARK, 0x7FFF_FFFE),
    ];
    for (initial, max, n, status, previous, after) in cases {
        let (_, handle) = create(&calls, initial, max);
        assert_eq!(release(&calls, handle, n, true), (status, previous), "{initial}/{max} +{n}");
        assert_eq!(now(&calls, handle).0, after, "{initial}/{max} +{n}");
    }
    let (_, handle) = create(&calls, 0, 2);
    assert_eq!(release(&calls, handle, 1, false), (Status::SUCCESS, MARK));
    assert_eq!(now(&calls, handle).0, 1);
    let weak = calls.handles.insert(calls.handles.get(handle).unwrap().object, SYNCHRONIZE);
    assert_eq!(release(&calls, weak, 1, true), (Status::ACCESS_DENIED, MARK));
    assert_eq!(now(&calls, handle).0, 1);
    // 不是信号量
    let (list, _) = events(&calls, "0");
    assert_eq!(release(&calls, list[0], 1, true), (Status::OBJECT_TYPE_MISMATCH, MARK));
}

/// /semaphore_twice_then_empty：计数 2，等到两次，第三次超时
#[test]
fn each_wait_takes_one() {
    let calls = calls();
    let (_, handle) = create(&calls, 2, 3);
    assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
    assert_eq!(now(&calls, handle).0, 1);
    assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
    assert_eq!(wait_one(&calls, handle, NOW), Status::TIMEOUT);
    assert_eq!(now(&calls, handle).0, 0);
}

/// 等着的线程在别的线程放了以后等到（/other_thread 放的那边；文档「ReleaseSemaphore」）
#[test]
fn release_wakes_a_waiter() {
    let calls = calls();
    let (_, handle) = create(&calls, 0, 1);
    let waiter = {
        let calls = calls.clone();
        std::thread::spawn(move || wait_one(&calls, handle, -50_000_000))
    };
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(release(&calls, handle, 1, true), (Status::SUCCESS, 0));
    assert_eq!(waiter.join().unwrap(), Status::SUCCESS);
    assert_eq!(now(&calls, handle).0, 0);
}

/// 和自动重置事件一起等：任意一个只拿答的那个，全都要的全都触发了才一起拿，差一个一个也不拿
#[test]
fn semaphores_wait_together_with_events() {
    let calls = calls();
    let (_, empty) = create(&calls, 0, 3);
    let (list, made) = events(&calls, "A");
    assert_eq!(ask_list(&calls, &[empty, list[0]], ANY, Some(NOW)), Status(1));
    assert_eq!((now(&calls, empty).0, after(&made)), (0, "0".to_string()));

    let (_, one) = create(&calls, 1, 3);
    let (list, made) = events(&calls, "a");
    assert_eq!(ask_list(&calls, &[one, list[0]], ALL, Some(NOW)), Status::TIMEOUT);
    assert_eq!((now(&calls, one).0, after(&made)), (1, "0".to_string()), "差一个就一个也不拿");
    made[0].set();
    assert_eq!(ask_list(&calls, &[one, list[0]], ALL, Some(NOW)), Status::SUCCESS);
    assert_eq!((now(&calls, one).0, after(&made)), (0, "0".to_string()));

    let (_, two) = create(&calls, 2, 3);
    assert_eq!(ask_list(&calls, &[two], ANY, Some(NOW)), Status::SUCCESS);
    assert_eq!(now(&calls, two).0, 1);
}

/// 有名字的：同一个名字再建拿到原来的那个（C0000035 以外的 40000035），名字是别的类型的答 C0000024
/// （文档「CreateSemaphoreW」：已经有了就给原来的，名字是事件、互斥体这些的就失败）
#[test]
fn named_semaphores_share_the_namespace() {
    let calls = calls();
    let name = |flags| Name::absolute("\\BaseNamedObjects\\keainie-semaphore-test", OBJ_CASE_INSENSITIVE | flags);
    let semaphore = || Object::Semaphore(std::sync::Arc::new(base_nt::Semaphore::new(1, 2).unwrap()));
    let (first, status) =
        calls.names.insert(&calls.handles, &name(OBJ_OPENIF), semaphore(), SEMAPHORE_ALL_ACCESS).unwrap();
    assert_eq!(status, Status::SUCCESS);
    let (second, status) =
        calls.names.insert(&calls.handles, &name(OBJ_OPENIF), semaphore(), SEMAPHORE_ALL_ACCESS).unwrap();
    assert_eq!(status, Status::OBJECT_NAME_EXISTS);
    assert_eq!(release(&calls, first, 1, true), (Status::SUCCESS, 1));
    assert_eq!(now(&calls, second).0, 2, "两个句柄是同一个信号量");
    let event = Object::Event(std::sync::Arc::new(base_nt::Event::new(false, false)));
    let mismatch = calls.names.insert(&calls.handles, &name(OBJ_OPENIF), event, 0x1F_0003).err();
    assert_eq!(mismatch, Some(Status::OBJECT_TYPE_MISMATCH));
}
