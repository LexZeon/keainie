// SPDX-License-Identifier: LGPL-2.1-or-later
//! `NtWaitForMultipleObjects`：同时等几个东西。从调用入口问，答案对的是真 Windows 的第四十五批
//! （`tools/nt-answers/q_waitmany.h`，Server 2022、2025，64 位、32 位四份一模一样），题名写在每条后面。
#![cfg(target_os = "macos")]

use base_host::calls::{Arguments, Calls};
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_nt::handles::{Handle, CURRENT_PROCESS, CURRENT_THREAD};
use base_nt::process::{self, ThisProcess};
use base_nt::{Event, Host, Object, Status, EVENT_ALL_ACCESS};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

fn pages() -> MacPages {
    #[cfg(target_arch = "x86_64")]
    return MacPages::new().unwrap();
    #[cfg(not(target_arch = "x86_64"))]
    MacPages::without_low()
}

const WAIT_MANY: u32 = 0x40;
const ALL: u32 = 0;
const ANY: u32 = 1;
/// ULONG、枚举的参数高 32 位放垃圾：只该看低 32 位
const JUNK: u64 = 0x5a5a_5a5a_0000_0000;
const SYNCHRONIZE: u32 = 0x10_0000;
const NOW: i64 = 0;

type TestCalls = Calls<TestHost, Alone>;

fn calls() -> Arc<TestCalls> {
    Arc::new(Calls::new(Alone, pages()))
}

/// 照 spec 一个字一个事件：0 手动没触发、1 手动触发了、a 自动没触发、A 自动触发了
fn events(calls: &TestCalls, spec: &str) -> (Vec<Handle>, Vec<Arc<Event>>) {
    let made: Vec<Arc<Event>> =
        spec.chars().map(|c| Arc::new(Event::new(c == 'a' || c == 'A', c == '1' || c == 'A'))).collect();
    let handles = made.iter().map(|e| calls.handles.insert(Object::Event(e.clone()), EVENT_ALL_ACCESS)).collect();
    (handles, made)
}

/// 每个事件现在触发没有
fn after(made: &[Arc<Event>]) -> String {
    made.iter().map(|e| if e.is_set() { '1' } else { '0' }).collect()
}

/// 问一次：几个、句柄表在哪、等的方式、超时（`None` 是一直等）
fn ask(calls: &Arc<TestCalls>, count: u32, list: u64, kind: u32, timeout: Option<i64>) -> Status {
    let answer = calls.clone().by_number([(WAIT_MANY, "NtWaitForMultipleObjects".to_string())].into());
    let timeout = timeout.map(Box::new);
    let timeout_at = timeout.as_ref().map_or(0, |t| &**t as *const i64 as u64);
    let arguments = [JUNK | u64::from(count), list, JUNK | u64::from(kind), JUNK, timeout_at];
    // 安全：参数、句柄表、超时在这次调用里一直在
    Status(answer(WAIT_MANY, unsafe { Arguments::new(arguments.as_ptr()) }))
}

fn ask_list(calls: &Arc<TestCalls>, list: &[Handle], kind: u32, timeout: Option<i64>) -> Status {
    ask(calls, list.len() as u32, list.as_ptr() as u64, kind, timeout)
}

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
