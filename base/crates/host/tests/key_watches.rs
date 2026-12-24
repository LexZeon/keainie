// SPDX-License-Identifier: LGPL-2.1-or-later
//! 监看登记项（`NtNotifyChangeKey`）从调用入口走一遍：监看认是哪一次打开、哪条线程登记的，不认句柄的数，也不只认事件。
//! 期望的答案是问真 Windows（Server 2025，tools/ask-windows）得来的，和 `tools/nt-answers/w_again.h` 的 notify_ 一样的问法。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::{Handle, HandleFlags};
use base_nt::thread::Thread;
use base_nt::{Event, Object, Status, EVENT_ALL_ACCESS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use waits::*;

const KEY_ALL_ACCESS: u64 = 0xF_003F;
const NAME: u64 = 1;
const LAST_SET: u64 = 4;
const AGNOSTIC: u64 = 0x1000_0000;
const CLOSE_SOURCE: u64 = 1;
const THIS_PROCESS: u64 = -1i64 as u64;

fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x62;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(12, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// UNICODE_STRING：多长、最多多长、在哪
fn string(text: &[u16]) -> [u64; 2] {
    let bytes = text.len() as u64 * 2;
    [bytes | bytes << 16, text.as_ptr() as u64]
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// 打开、没有就建 `path`（整条，上一层要有）
fn key(calls: &Arc<TestCalls>, path: &str) -> Handle {
    let text = wide(path);
    let name = string(&text);
    const CASE_INSENSITIVE: u64 = 0x40;
    let attributes = [48, 0, name.as_ptr() as u64, CASE_INSENSITIVE, 0, 0];
    let mut handle: Handle = 0;
    let at = &raw mut handle as u64;
    let status = call(calls, "NtCreateKey", &[at, KEY_ALL_ACCESS, attributes.as_ptr() as u64, 0, 0, 0, 0]);
    assert_eq!(status, Status::SUCCESS, "{path}");
    handle
}

const PATH: &str = r"\Registry\Machine\Software\KeainieWatch";

fn set(calls: &Arc<TestCalls>, key: Handle, data: u32) {
    let text = wide("v");
    let name = string(&text);
    let status = call(calls, "NtSetValueKey", &[key as u64, name.as_ptr() as u64, 0, 4, &raw const data as u64, 4]);
    assert_eq!(status, Status::SUCCESS);
}

fn event(calls: &TestCalls) -> (Handle, Arc<Event>) {
    let event = Arc::new(Event::new(true, false));
    (calls.handles.insert(Object::Event(event.clone()), EVENT_ALL_ACCESS), event)
}

fn arm(calls: &Arc<TestCalls>, key: Handle, event: Handle, filter: u64, tree: bool) {
    let arguments = [key as u64, event as u64, 0, 0, 0, filter, tree.into(), 0, 0, 1];
    assert_eq!(call(calls, "NtNotifyChangeKey", &arguments), Status::PENDING);
}

fn close(calls: &Arc<TestCalls>, handle: Handle) -> Status {
    call(calls, "NtClose", &[handle as u64])
}

/// 复制时关掉原来的；`to` 是空的就只关
fn duplicate(calls: &Arc<TestCalls>, source: Handle, to: Option<&mut Handle>) {
    let (process, at) = to.map_or((0, 0), |to| (THIS_PROCESS, to as *mut Handle as u64));
    const SAME_ACCESS: u64 = 2;
    let arguments = [THIS_PROCESS, source as u64, process, at, 0, 0, CLOSE_SOURCE | SAME_ACCESS];
    assert_eq!(call(calls, "NtDuplicateObject", &arguments), Status::SUCCESS);
}

/// 句柄的低两位是程序做记号用的（NtClose/low_bits）：登记、关时带不带都是同一个。
/// 关了再打开（号常常是同一个）从头来，不接着上一次的条件
#[test]
fn a_tagged_handle_is_the_same_handle() {
    let calls = calls();
    let (e, rang) = event(&calls);
    let k = key(&calls, PATH);
    arm(&calls, k, e, LAST_SET, false);
    assert_eq!(close(&calls, k | 1), Status::SUCCESS);
    assert!(rang.take(), "带记号地关");

    let k = key(&calls, PATH);
    arm(&calls, k, e, NAME, false);
    set(&calls, k, 1);
    assert!(!rang.is_set(), "新打开的照新要的条件");
    let sub = key(&calls, &format!("{PATH}\\sub"));
    assert!(rang.take(), "多了一把子键");
    close(&calls, sub);

    arm(&calls, k | 2, e, NAME, false);
    assert_eq!(close(&calls, k), Status::SUCCESS);
    assert!(rang.take(), "带记号地登记");

    let k = key(&calls, PATH);
    arm(&calls, k, e, LAST_SET, false);
    duplicate(&calls, k | 3, None);
    assert!(rang.take(), "带记号地只关原来的");
}

/// 复制出来的句柄和原来的是同一次打开：条件、等着的、记着的变化都共用，最后一个关了才响；复制时关掉原来的也一样
#[test]
fn copies_share_one_watch_until_the_last_is_closed() {
    let calls = calls();
    let ((e, rang), (f, other)) = (event(&calls), event(&calls));
    let writer = key(&calls, PATH);
    let k = key(&calls, PATH);
    arm(&calls, k, e, LAST_SET, false);
    // 带记号地复制、关掉原来的：新句柄正好落在同一个号上，还等着
    let mut new = 0;
    duplicate(&calls, k | 1, Some(&mut new));
    assert!(!rang.is_set());
    // 从新句柄要别的条件：还是头一回的
    arm(&calls, new, f, NAME, false);
    set(&calls, writer, 1);
    assert!(rang.take() && other.take());
    // 没人等着时变的，两个句柄谁来等都马上响一次
    let mut copy = 0;
    call(&calls, "NtDuplicateObject", &[THIS_PROCESS, new as u64, THIS_PROCESS, &raw mut copy as u64, 0, 0, 2]);
    set(&calls, writer, 2);
    arm(&calls, copy, f, LAST_SET, false);
    assert!(other.take());
    arm(&calls, new, e, LAST_SET, false);
    assert!(!rang.is_set());
    // 登记的那个关了、复制的还开着：不响；最后一个关了才响
    close(&calls, new);
    assert!(!rang.is_set());
    close(&calls, copy);
    assert!(rang.is_set());
}

/// 同步等着的（不给事件、不马上回来）：别的线程把句柄关了，也算等到了
#[test]
fn a_synchronous_wait_ends_when_the_handle_closes() {
    let calls = calls();
    let k = key(&calls, PATH);
    let (tell, told) = std::sync::mpsc::channel();
    let waiter = calls.clone();
    std::thread::spawn(move || {
        let arguments = [k as u64, 0, 0, 0, 0, LAST_SET, 0, 0, 0, 0];
        tell.send(call(&waiter, "NtNotifyChangeKey", &arguments)).unwrap();
    });
    assert!(told.recv_timeout(Duration::from_millis(200)).is_err(), "没变就等着");
    close(&calls, k);
    assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(Status::SUCCESS));
}

/// 关不掉的源句柄（HANDLE_FLAG_PROTECT_FROM_CLOSE）还在：等着的不响，接着等
#[test]
fn a_protected_source_keeps_waiting() {
    let calls = calls();
    let (e, rang) = event(&calls);
    let k = key(&calls, PATH);
    arm(&calls, k, e, LAST_SET, false);
    calls.handles.set_flags(k, HandleFlags { inherit: false, protect: true }).unwrap();
    let mut new = 0;
    duplicate(&calls, k, Some(&mut new));
    duplicate(&calls, k, None);
    assert!(new != k && !rang.is_set());
    set(&calls, k, 1);
    assert!(rang.is_set());
}

/// 一条线程登记的那份响过了，别的线程（或者它自己带着 REG_NOTIFY_THREAD_AGNOSTIC）拿同一个事件接着登记：
/// 头一条线程结束和后来这份没关系。两份都还等着的，结束的只带走自己那份
#[test]
fn a_thread_takes_only_its_own_registration_along() {
    let calls = calls();
    let k = key(&calls, PATH);
    let mut data = 0;
    let mut change = || {
        data += 1;
        set(&calls, k, data);
    };
    let other = Arc::new(Thread::new(0));
    // 还有一条在跑，别的线程结束不是整个进程结束
    other.started();
    for (fired, flags) in [(true, 0), (true, AGNOSTIC), (false, 0), (false, AGNOSTIC)] {
        let what = format!("响过 {fired}，后来的 {flags:x}");
        let (e, rang) = event(&calls);
        let first = Arc::new(Thread::new(0));
        first.started();
        let entered = first.enter();
        arm(&calls, k, e, LAST_SET, false);
        if fired {
            change();
            assert!(rang.take(), "{what}");
        }
        drop(entered);
        let entered = other.enter();
        arm(&calls, k, e, LAST_SET | flags, false);
        assert!(!first.exit(0));
        assert_eq!(rang.take(), !fired, "{what}：头一条线程结束");
        change();
        assert!(rang.take(), "{what}：后来登记的还在等");
        drop(entered);
    }
    // 同一条线程：响过以后带着「跟线程没关系」再登记
    let (e, rang) = event(&calls);
    let me = Arc::new(Thread::new(0));
    me.started();
    let entered = me.enter();
    arm(&calls, k, e, LAST_SET, false);
    change();
    assert!(rang.take());
    arm(&calls, k, e, LAST_SET | AGNOSTIC, false);
    drop(entered);
    me.exit(0);
    assert!(!rang.is_set());
    change();
    assert!(rang.take());
    other.exit(0);
}

/// 头一回打开登记字体的键才往里填：没有谁写过注册表，连下面一起监看上一层的不响
#[test]
fn filling_the_fonts_key_is_not_a_change() {
    let calls = calls();
    let mut path = r"\Registry\Machine\Software".to_string();
    let mut above = 0;
    for part in ["Microsoft", "Windows NT", "CurrentVersion"] {
        path = format!("{path}\\{part}");
        above = key(&calls, &path);
    }
    let (e, rang) = event(&calls);
    arm(&calls, above, e, LAST_SET, true);
    let fonts = key(&calls, &format!("{path}\\Fonts"));
    assert!(!rang.is_set());
    // 真填了
    let mut answer = [0u32; 64];
    let mut need = 0u32;
    let arguments = [fonts as u64, 0, 0, answer.as_mut_ptr() as u64, size_of_val(&answer) as u64, &raw mut need as u64];
    let listed = call(&calls, "NtEnumerateValueKey", &arguments);
    assert!(need > 12 && listed != Status::NO_MORE_ENTRIES, "{listed:x?} {need}");
    set(&calls, fonts, 1);
    assert!(rang.is_set(), "真写了才响");
}

/// 别的线程不停地开、关句柄，空出来的号马上被拿走：复制时关掉的键，等着的每一回都要响
#[test]
fn closing_by_duplicate_always_rings() {
    let calls = calls();
    let (e, rang) = event(&calls);
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let (h, _) = event(&calls);
                    calls.handles.close(h);
                }
            });
        }
        let missed = (0..20_000)
            .filter(|_| {
                let k = key(&calls, PATH);
                arm(&calls, k, e, LAST_SET, false);
                duplicate(&calls, k, None);
                !rang.is_set()
            })
            .count();
        stop.store(true, Ordering::Relaxed);
        assert_eq!(missed, 0, "两万回里没响的");
    });
}

/// 别的线程不停地打开同一把键、登记、关掉：刚关的那一次打开和这边刚拿到同一个号的不是一回事，没人动过键就不响
#[test]
fn closing_never_rings_a_newer_opening() {
    let calls = calls();
    let (e, rang) = event(&calls);
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                let (mine, _) = event(&calls);
                while !stop.load(Ordering::Relaxed) {
                    let k = key(&calls, PATH);
                    arm(&calls, k, mine, LAST_SET, false);
                    close(&calls, k);
                }
            });
        }
        let wrong = (0..20_000)
            .filter(|_| {
                let k = key(&calls, PATH);
                arm(&calls, k, e, LAST_SET, false);
                std::thread::yield_now();
                let early = rang.is_set();
                close(&calls, k);
                early
            })
            .count();
        stop.store(true, Ordering::Relaxed);
        assert_eq!(wrong, 0, "两万回里没人动过却响了的");
    });
}
