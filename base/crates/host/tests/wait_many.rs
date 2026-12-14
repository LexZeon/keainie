// SPDX-License-Identifier: LGPL-2.1-or-later
//! `NtWaitForMultipleObjects`：同时等几个东西。从调用入口问，答案对的是真 Windows 的第四十五批
//! （`tools/nt-answers/q_waitmany.h`，Server 2022、2025，64 位、32 位四份一模一样），题名写在每条后面。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::{CURRENT_PROCESS, CURRENT_THREAD};
use base_nt::{Object, Status};
use std::sync::Arc;
use std::time::{Duration, Instant};
use waits::*;

/// 照 spec 建事件、马上问，答案和之后的样子
fn spec(kind: u32, spec: &str) -> (Status, String) {
    let calls = calls();
    let (list, made) = events(&calls, spec);
    (ask_list(&calls, &list, kind, Some(NOW)), after(&made))
}

#[test]
fn any_answers_the_first_signaled_and_takes_only_that_one() {
    assert_eq!(spec(ANY, "01"), (Status(1), "01".into())); // any_second_set
    assert_eq!(spec(ANY, "11"), (Status(0), "11".into())); // any_both_set
    assert_eq!(spec(ANY, "00"), (Status::TIMEOUT, "00".into())); // any_none_set
    assert_eq!(spec(ANY, "1"), (Status(0), "1".into())); // count_one_any
                                                         // 自动重置的：只拿走答的那一个
    assert_eq!(spec(ANY, "AA"), (Status(0), "01".into())); // any_auto_both
    assert_eq!(spec(ANY, "aA"), (Status(1), "00".into())); // any_auto_second
}

#[test]
fn all_waits_for_every_one_and_takes_nothing_until_then() {
    assert_eq!(spec(ALL, "01"), (Status::TIMEOUT, "01".into())); // all_one_set
    assert_eq!(spec(ALL, "11"), (Status(0), "11".into())); // all_both_set
    assert_eq!(spec(ALL, "1"), (Status(0), "1".into())); // count_one_all
    assert_eq!(spec(ALL, "AA"), (Status(0), "00".into())); // all_auto_both
                                                           // 没全触发：自动重置的一个也不拿
    assert_eq!(spec(ALL, "A0"), (Status::TIMEOUT, "10".into())); // all_auto_partial
    assert_eq!(spec(ALL, "A1"), (Status(0), "01".into())); // all_auto_mixed
}

#[test]
fn a_short_timeout_still_times_out() {
    let calls = calls();
    let (list, _made) = events(&calls, "00");
    let started = Instant::now();
    assert_eq!(ask_list(&calls, &list, ANY, Some(-10_000)), Status::TIMEOUT); // any_one_millisecond
    assert!(started.elapsed() >= Duration::from_millis(1));
}

#[test]
fn at_most_64() {
    let calls = calls();
    let last: String = (0..64).map(|i| if i == 63 { '1' } else { '0' }).collect();
    let (list, _made) = events(&calls, &last);
    assert_eq!(ask_list(&calls, &list, ANY, Some(NOW)), Status(0x3f)); // count_64_last_set
    let (list, made) = events(&calls, &"1".repeat(65));
    assert_eq!(ask_list(&calls, &list[..64], ALL, Some(NOW)), Status::SUCCESS); // count_64_all
    assert_eq!(ask_list(&calls, &list, ANY, Some(NOW)), Status::INVALID_PARAMETER_1); // count_65
    assert_eq!(after(&made), "1".repeat(65));
    assert_eq!(ask_list(&calls, &[], ANY, Some(NOW)), Status::INVALID_PARAMETER_1);
    // count_zero
}

#[test]
fn bad_arguments() {
    let calls = calls();
    let (list, _made) = events(&calls, "1");
    assert_eq!(ask(&calls, 1, 0, ANY, Some(NOW)), Status::ACCESS_VIOLATION); // null_list
    assert_eq!(ask_list(&calls, &list, 2, Some(NOW)), Status::INVALID_PARAMETER_3); // bad_type
                                                                                    // 放超时的地方读不了
    let answer = calls.clone().by_number([(WAIT_MANY, "NtWaitForMultipleObjects".to_string())].into());
    let arguments = [1, list.as_ptr() as u64, u64::from(ANY), 0, 1];
    // 安全：参数在这次调用里一直在
    let status = Status(answer(WAIT_MANY, unsafe { Arguments::new(arguments.as_ptr()) }));
    assert_eq!(status, Status::ACCESS_VIOLATION); // bad_timeout
}

/// 表里有一个不对的：前面的触发了也答 C0000008；伪句柄在这里也不认
#[test]
fn every_handle_must_be_good() {
    let calls = calls();
    let (list, _made) = events(&calls, "1");
    for second in [0x7fff_fff0, 0, CURRENT_PROCESS, CURRENT_THREAD] {
        for kind in [ANY, ALL] {
            assert_eq!(ask_list(&calls, &[list[0], second], kind, Some(NOW)), Status::INVALID_HANDLE, "{second:#x}");
        }
    }
    // 没有 SYNCHRONIZE
    let Object::Event(event) = calls.handles.get(list[0]).unwrap().object else { unreachable!() };
    let weak = calls.handles.insert(Object::Event(event), 1);
    assert_eq!(ask_list(&calls, &[weak], ANY, Some(NOW)), Status::ACCESS_DENIED);
    // no_synchronize
}

/// 同一个句柄、同一个东西的两个句柄：任意一个照样等，全都要的答 C0000030
#[test]
fn the_same_thing_twice() {
    let calls = calls();
    let (list, made) = events(&calls, "1");
    let again = calls.handles.insert(Object::Event(made[0].clone()), SYNCHRONIZE);
    for second in [list[0], again] {
        assert_eq!(ask_list(&calls, &[list[0], second], ANY, Some(NOW)), Status(0)); // same_handle_any、same_object_any
        assert_eq!(ask_list(&calls, &[list[0], second], ALL, Some(NOW)), Status::INVALID_PARAMETER_MIX);
        // _all
    }
}

/// 另一条线程隔 30 毫秒触发：真的等到
#[test]
fn another_thread_wakes_the_wait() {
    for (kind, spec, both, answer, left) in [
        (ANY, "00", false, Status(1), "01"),
        (ALL, "00", true, Status(0), "11"),
        (ALL, "aa", true, Status(0), "00"),
        (ANY, "aa", false, Status(1), "00"),
    ] {
        let calls = calls();
        let (list, made) = events(&calls, spec);
        let setter = {
            let made = made.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(30));
                if both {
                    made[0].set();
                }
                std::thread::sleep(Duration::from_millis(30));
                made[1].set();
            })
        };
        let started = Instant::now();
        assert_eq!(ask_list(&calls, &list, kind, Some(-50_000_000)), answer, "{spec} {kind}");
        assert!(started.elapsed() < Duration::from_secs(4), "等到了就回来，不是等到超时");
        setter.join().unwrap();
        assert_eq!(after(&made), left, "{spec} {kind}"); // woken_any、woken_all、woken_all_auto、woken_any_auto
    }
}

/// 全都要的：查完都触发了、拿的时候有一个被别人先拿走了，已经拿的放回去，接着等
#[test]
fn all_takes_every_one_or_none_even_when_raced() {
    let calls = calls();
    let (list, made) = events(&calls, "AA");
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let thief = {
        let (made, stop) = (made.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut stolen = 0;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                if made[1].take() {
                    stolen += 1;
                    made[1].set();
                }
            }
            stolen
        })
    };
    for _ in 0..2000 {
        let status = ask_list(&calls, &list, ALL, Some(NOW));
        if status == Status::SUCCESS {
            // 两个都拿走了：放回去再来
            assert!(!made[0].is_set());
            made[0].set();
            made[1].set();
        } else {
            assert_eq!(status, Status::TIMEOUT);
            assert!(made[0].is_set(), "没等到时第一个不能被拿走");
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    thief.join().unwrap();
}

/// 两条线程反着次序全都要同一对自动重置的事件：一轮触发一次，500 轮每轮都有一条等到，最后两个都拿走了
/// （/all_reverse_rounds；顾问审 4ed0b0a 说拿了又放回去时反着次序会互相让，ADR 0179「后来」）
#[test]
fn reverse_all_waiters_get_every_round() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    let calls = calls();
    let (list, made) = events(&calls, "aa");
    let (done, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    let orders = [list.clone(), list.iter().rev().copied().collect::<Vec<_>>()];
    let waiters: Vec<_> = orders
        .into_iter()
        .map(|order| {
            let (calls, done, stop) = (calls.clone(), done.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    // 100 毫秒醒一次看要不要停
                    if ask_list(&calls, &order, ALL, Some(-1_000_000)) == Status::SUCCESS {
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })
        })
        .collect();
    let start = Instant::now();
    for round in 1..=500 {
        made[0].set();
        made[1].set();
        while done.load(Ordering::Relaxed) < round {
            assert!(start.elapsed() < Duration::from_secs(20), "第 {round} 轮没有一条等到");
            std::thread::yield_now();
        }
    }
    stop.store(true, Ordering::Relaxed);
    for waiter in waiters {
        waiter.join().unwrap();
    }
    assert_eq!(done.load(Ordering::Relaxed), 500);
    assert_eq!(after(&made), "00");
}
