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

/// 文档「ZwCreateKey」的 Disposition 可省，「OBJECT_ATTRIBUTES」的 SecurityDescriptor
/// 只给新对象。用受保护的空 DACL 建键，再给不同的 DACL 开同一把，两次都应读回第一份。
#[test]
fn key_descriptor_does_not_depend_on_disposition() {
    let calls = calls();
    let parent = key(&calls, PATH);
    let (e, rang) = event(&calls);
    // 文档「SECURITY_DESCRIPTOR_RELATIVE」「ACL」：DACL 在第 20 字节，长 8，无 ACE。
    const READ_CONTROL: u64 = 0x2_0000;
    let empty = [0x9004_0001u32, 0, 0, 0, 20, 0x0008_0002, 0];
    let null = [0x9004_0001u32, 0, 0, 0, 0];
    for (part, report) in [("有", true), ("无", false)] {
        let text = wide(part);
        let name = string(&text);
        arm(&calls, parent, e, NAME, false);
        for (descriptor, expected) in [(&empty[..], 1), (&null[..], 2)] {
            let attributes = [48, parent as u64, name.as_ptr() as u64, 0x40, descriptor.as_ptr() as u64, 0];
            let mut handle: Handle = 0;
            let mut disposition = 0u32;
            let at = if report { &raw mut disposition as u64 } else { 0 };
            let args = [&raw mut handle as u64, READ_CONTROL, attributes.as_ptr() as u64, 0, 0, 0, at];
            assert_eq!(call(&calls, "NtCreateKey", &args), Status::SUCCESS);
            assert_eq!(disposition, if report { expected } else { 0 });
            assert_eq!(rang.take(), expected == 1);
            let mut got = [0u32; 128];
            let mut size = 0u32;
            let args = [handle as u64, 4, got.as_mut_ptr() as u64, size_of_val(&got) as u64, &raw mut size as u64];
            assert_eq!(call(&calls, "NtQuerySecurityObject", &args), Status::SUCCESS);
            assert_eq!(size as usize, size_of_val(&empty), "要求返回处置={report}，第 {expected} 次");
            assert_eq!(got[..empty.len()], empty);
            assert_eq!(close(&calls, handle), Status::SUCCESS);
        }
    }
    close(&calls, parent);
    close(&calls, e);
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

/// ADR 0198、0200 和 Server 2025 的 NtQueryValueKey、NtEnumerateValueKey：
/// 三种摆法都先报全长。逐字节缩短缓冲区，核对原来只交固定头的界限和末尾哨兵。
#[test]
fn value_buffers_keep_the_full_length() {
    let calls = calls();
    let k = key(&calls, PATH);
    set(&calls, k, 0x1234_5678);
    let text = wide("V");
    let name = string(&text);
    for (op, which) in [("NtQueryValueKey", name.as_ptr() as u64), ("NtEnumerateValueKey", 0)] {
        for (class, fixed, total) in [(0, 12, 14), (1, 20, 28), (2, 12, 16)] {
            let mut full = [0u8; 32];
            full[4] = 4;
            match class {
                0 => full[8..14].copy_from_slice(&[2, 0, 0, 0, b'v', 0]),
                1 => {
                    full[8] = 24;
                    full[12] = 4;
                    full[16] = 2;
                    full[20] = b'v';
                    full[24..28].copy_from_slice(&0x1234_5678u32.to_le_bytes());
                }
                _ => {
                    full[8] = 4;
                    full[12..16].copy_from_slice(&0x1234_5678u32.to_le_bytes());
                }
            }
            for size in 0..=total + 1 {
                let mut need = 99u32;
                let mut output = [0xccu8; 32];
                let buffer = if size == 0 { 0 } else { output.as_mut_ptr() as u64 };
                let args = [k as u64, which, class, buffer, JUNK | size as u64, &raw mut need as u64];
                let (status, written) = if size < fixed {
                    (Status::BUFFER_TOO_SMALL, 0)
                } else if size < total {
                    (Status::BUFFER_OVERFLOW, fixed)
                } else {
                    (Status::SUCCESS, total)
                };
                assert_eq!(call(&calls, op, &args), status, "{op} {class} {size}");
                assert_eq!(need as usize, total);
                assert_eq!(output[..written], full[..written]);
                assert!(output[written..].iter().all(|&b| b == 0xcc));
            }
        }
    }
}

/// 从底座入口量，不计建键、写值、准备参数和预热。单线程，输出每次调用的纳秒数。
#[test]
#[ignore = "手动量注册表短答和完整读取，用 --release"]
fn value_buffer_cost() {
    let calls = calls();
    let k = key(&calls, PATH);
    let text = wide("v");
    let name = string(&text);
    let at = name.as_ptr() as u64;
    let ask = calls.clone().by_number([(1, "NtQueryValueKey".into()), (2, "NtEnumerateValueKey".into())].into());
    for (size, count) in [(4, 50000), (65536, 4000), (1048576, 256)] {
        let data = vec![0x5au8; size];
        let args = [k as u64, at, 0, 3, data.as_ptr() as u64, size as u64];
        assert_eq!(call(&calls, "NtSetValueKey", &args), Status::SUCCESS);
        let mut out = vec![0u8; size + 24];
        for (id, class, capacity, expected) in [
            (1, 2, 0, Status::BUFFER_TOO_SMALL),
            (1, 2, 12, Status::BUFFER_OVERFLOW),
            (1, 2, size + 12, Status::SUCCESS),
            (2, 1, 20, Status::BUFFER_OVERFLOW),
            (2, 1, size + 24, Status::SUCCESS),
        ] {
            let mut need = 0u32;
            let which = if id == 1 { at } else { 0 };
            let args = [k as u64, which, class, out.as_mut_ptr() as u64, capacity as u64, &raw mut need as u64];
            // 安全：六个参数和指向的缓冲区始终有效，问完才读。
            let run = || Status(ask(id, unsafe { Arguments::new(args.as_ptr()) }));
            for _ in 0..32 {
                assert_eq!(run(), expected);
            }
            let start = std::time::Instant::now();
            for _ in 0..count {
                assert_eq!(run(), expected);
            }
            let ns = start.elapsed().as_nanos() / count;
            assert_eq!(need as usize, size + if class == 2 { 12 } else { 24 });
            println!("value {size} {id} {capacity} {ns}");
        }
    }
}

/// 共用写回规则的另两个入口。Server 2025 的 NtEnumerateKey/basic_short、basic_header_only、
/// NtQueryKey/basic_header_only 和 NtEnumerateValueKey/no_values（没找到不写所需长度）。
#[test]
fn key_buffers_still_return_the_whole_length() {
    let calls = calls();
    let parent = key(&calls, PATH) as u64;
    let child = key(&calls, &format!(r"{PATH}\A")) as u64;
    let mut output = [0xccu8; 20];
    let buffer = output.as_mut_ptr() as u64;
    let mut need = 0x99u32;
    let at = &raw mut need as u64;
    assert_eq!(call(&calls, "NtEnumerateValueKey", &[child, 0, 0, buffer, 16, at]), Status::NO_MORE_ENTRIES);
    assert_eq!(need, 0x99);
    assert_eq!(call(&calls, "NtEnumerateKey", &[parent, 0, 0, buffer, 15, at]), Status::BUFFER_TOO_SMALL);
    assert_eq!(need, 18);
    assert_eq!(output, [0xcc; 20]);
    for (op, args) in
        [("NtEnumerateKey", &[parent, 0, 0, buffer, 16, at][..]), ("NtQueryKey", &[child, 0, buffer, 16, at][..])]
    {
        need = 0x99;
        output.fill(0xcc);
        assert_eq!(call(&calls, op, args), Status::BUFFER_OVERFLOW);
        assert_eq!(need, 18);
        assert_eq!(output[12..], [2, 0, 0, 0, 0xcc, 0xcc, 0xcc, 0xcc]);
    }
}

/// q_regenum.h 的 full、full_short、cached：从另一个句柄改最长的值，原句柄和上级列举要一起跟着变。
#[test]
fn value_sizes_across_handles() {
    let calls = calls();
    let parent = key(&calls, PATH) as u64;
    let path = format!(r"{PATH}\Sizes");
    let read = key(&calls, &path) as u64;
    let write = key(&calls, &path) as u64;
    let put = |name: &str, data: &[u8]| {
        let text = wide(name);
        let name = string(&text);
        let args = [write, name.as_ptr() as u64, 0, 3, data.as_ptr() as u64, data.len() as u64];
        assert_eq!(call(&calls, "NtSetValueKey", &args), Status::SUCCESS);
    };
    for i in 0..64 {
        put(&format!("v{i:02}"), &[1; 3]);
    }
    let check = |expected: [u32; 3]| {
        let mut out = [0xcccc_ccccu32; 12];
        let buf = out.as_mut_ptr() as u64;
        let mut need = 0u32;
        let at = &raw mut need as u64;
        assert_eq!(call(&calls, "NtQueryKey", &[read, 2, buf, 43, at]), Status::BUFFER_TOO_SMALL);
        assert_eq!(need, 44);
        assert_eq!(out, [0xcccc_cccc; 12]);
        assert_eq!(call(&calls, "NtQueryKey", &[read, 4, buf, 48, at]), Status::SUCCESS);
        assert_eq!(need, 40);
        assert_eq!(out[5..8], expected);
        assert_eq!(call(&calls, "NtEnumerateKey", &[parent, 0, 2, buf, 48, at]), Status::SUCCESS);
        assert_eq!(need, 44);
        assert_eq!(out[8..11], expected);
        assert_eq!(out[11], 0xcccc_cccc);
    };
    check([64, 6, 3]);
    put("Longer", &[0; 37]);
    check([65, 12, 37]);
    put("longer", &[2]);
    check([65, 12, 3]);
    let text = wide("LONGER");
    let name = string(&text);
    assert_eq!(call(&calls, "NtDeleteValueKey", &[write, name.as_ptr() as u64]), Status::SUCCESS);
    check([64, 6, 3]);
}

fn child_with_class(calls: &Arc<TestCalls>, parent: u64, letter: &str, kind: &str) -> Handle {
    let (letter, kind) = (wide(letter), wide(kind));
    let (name, class) = (string(&letter), string(&kind));
    let attributes = [48, parent, name.as_ptr() as u64, 0x40, 0, 0];
    let mut child: Handle = 0;
    let args = [&raw mut child as u64, KEY_ALL_ACCESS, attributes.as_ptr() as u64, 0, class.as_ptr() as u64, 0, 0];
    assert_eq!(call(calls, "NtCreateKey", &args), Status::SUCCESS);
    child
}

/// q_regenum.h 的 cached、full、full_short 和 regshare.c 的 renamed_*：
/// 一把句柄查，另一把建子键。改名和删除后先查第 4 类，再从上级列第 2 类。
#[test]
fn child_sizes_across_handles() {
    let calls = calls();
    let top = key(&calls, PATH) as u64;
    let path = format!(r"{PATH}\Sizes");
    let read = key(&calls, &path) as u64;
    let write = key(&calls, &path) as u64;
    let check = |count, name, class| {
        let mut out = [0xcccc_ccccu32; 12];
        let buf = out.as_mut_ptr() as u64;
        let mut need = 0u32;
        let at = &raw mut need as u64;
        assert_eq!(call(&calls, "NtQueryKey", &[read, 4, buf, 40, at]), Status::SUCCESS);
        assert_eq!(need, 40);
        assert_eq!(out[3..5], [count, name]);
        let before = out;
        assert_eq!(call(&calls, "NtEnumerateKey", &[top, 0, 2, buf, 43, at]), Status::BUFFER_TOO_SMALL);
        assert_eq!(need, 44);
        assert_eq!(out, before);
        assert_eq!(call(&calls, "NtEnumerateKey", &[top, 0, 2, buf, 48, at]), Status::SUCCESS);
        assert_eq!(need, 44);
        assert_eq!(out[5..8], [count, name, class]);
        assert_eq!(out[11], 0xcccc_cccc);
    };
    check(0, 0, 0);
    let a = child_with_class(&calls, write, "abcd", "K") as u64;
    let b = child_with_class(&calls, write, "B", "类😀") as u64;
    check(2, 8, 6);
    let text = wide("字");
    let name = string(&text);
    assert_eq!(call(&calls, "NtRenameKey", &[a, name.as_ptr() as u64]), Status::SUCCESS);
    check(2, 2, 6);
    assert_eq!(call(&calls, "NtDeleteKey", &[b]), Status::SUCCESS);
    check(1, 2, 2);
    assert_eq!(call(&calls, "NtDeleteKey", &[a]), Status::SUCCESS);
    check(0, 0, 0);
}

/// ADR 0200、Server 2025 的 basic、node、node_name_cut。两入口逐字节挪动边界，
/// 核对名字、类名、对齐空隙和没写的尾巴。另用原实现对照无类名和非 ASCII 的摆法。
#[test]
fn key_name_buffers() {
    for (letter, kind) in [("A", "Kc"), ("子键", "类"), ("甲乙丙", "")] {
        let calls = calls();
        let parent = key(&calls, PATH) as u64;
        let child = child_with_class(&calls, parent, letter, kind) as u64;
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let name = utf16(letter);
        let class = utf16(kind);
        let mut time = None;
        for (info, fixed) in [(0, 16), (1, 24)] {
            let mut expected = vec![0u8; fixed];
            if info == 1 {
                let offset = if class.is_empty() { u32::MAX } else { 28 };
                expected[12..16].copy_from_slice(&offset.to_le_bytes());
                expected[16..20].copy_from_slice(&(class.len() as u32).to_le_bytes());
            }
            expected[fixed - 4..].copy_from_slice(&(name.len() as u32).to_le_bytes());
            expected.extend_from_slice(&name);
            if info == 1 && !class.is_empty() {
                expected.resize(28, 0);
                expected.extend_from_slice(&class);
            }
            for size in 0..=expected.len() + 1 {
                let (status, written) = if size < fixed {
                    (Status::BUFFER_TOO_SMALL, 0)
                } else if size < expected.len() {
                    (Status::BUFFER_OVERFLOW, fixed)
                } else {
                    (Status::SUCCESS, expected.len())
                };
                let mut output = [0x99u8; 40];
                let buffer = output.as_mut_ptr() as u64;
                let mut need = 0x99u32;
                let at = &raw mut need as u64;
                let length = JUNK | size as u64;
                for (op, args) in [
                    ("NtQueryKey", &[child, info, buffer, length, at][..]),
                    ("NtEnumerateKey", &[parent, 0, info, buffer, length, at][..]),
                ] {
                    output.fill(0x99);
                    need = 0x99;
                    assert_eq!(call(&calls, op, args), status, "{op} {info} {size}");
                    assert_eq!(need as usize, expected.len());
                    if written > 0 {
                        assert_eq!(&output[..8], time.get_or_insert_with(|| output[..8].to_vec()));
                        assert_eq!(output[8..written], expected[8..written]);
                    }
                    assert!(output[written..].iter().all(|&b| b == 0x99));
                }
            }
        }
    }
}

/// ADR 0200。计入分派、查句柄、拼答案和写回。建键、准备参数和预热在计时外。
#[test]
#[ignore = "手动量查键名和列子键，用 --release"]
fn key_name_cost() {
    let calls = calls();
    let parent = key(&calls, PATH) as u64;
    let ask = calls.clone().by_number([(1, "NtQueryKey".into()), (2, "NtEnumerateKey".into())].into());
    for (index, name, class) in [(0, "Components".to_string(), ""), (1, "插件".repeat(63) + "甲", "类别")] {
        let child = child_with_class(&calls, parent, &name, class) as u64;
        let bytes: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for (info, fixed) in [(0, 16usize), (1, 24)] {
            let mut total = fixed + bytes.len();
            if info == 1 && !class.is_empty() {
                total = total.next_multiple_of(4) + wide(class).len() * 2;
            }
            for (size, expected) in [(0, Status::BUFFER_TOO_SMALL), (total, Status::SUCCESS)] {
                let mut output = [0x99u8; 320];
                let buffer = output.as_mut_ptr() as u64;
                let mut need = 0x99u32;
                let at = &raw mut need as u64;
                for (op, args) in [
                    (1, &[child, info, buffer, size as u64, at][..]),
                    (2, &[parent, index, info, buffer, size as u64, at][..]),
                ] {
                    output.fill(0x99);
                    need = 0x99;
                    // 安全：完整参数和两块输出在调用期间都有效。
                    let run = || Status(ask(op, unsafe { Arguments::new(args.as_ptr()) }));
                    for _ in 0..32 {
                        assert_eq!(run(), expected);
                    }
                    let start = std::time::Instant::now();
                    for _ in 0..50000 {
                        assert_eq!(run(), expected);
                    }
                    let ns = start.elapsed().as_nanos() / 50000;
                    assert_eq!(need as usize, total);
                    if size != 0 {
                        assert_eq!(&output[fixed..fixed + bytes.len()], bytes);
                    }
                    assert!(output[size..].iter().all(|&b| b == 0x99));
                    println!("keyname {index} {op} {info} {size} {ns}");
                }
            }
        }
    }
}

/// q_regenum.h 的 NtQueryKey/name 和 name_header_only：第 3 类要从根起的名字，头占四字节。
/// 也和原实现逐字节对照奇数容量、代理对和超过 256 个 UTF-16 单元的路径。
#[test]
fn key_path_buffers() {
    let calls = calls();
    let mut handle = key(&calls, PATH);
    let mut path = String::from(r"\REGISTRY\MACHINE\SOFTWARE\KeainieWatch");
    for part in ["组件📁", &"甲".repeat(127), &"乙".repeat(127)] {
        handle = child_with_class(&calls, handle as u64, part, "");
        path.push('\\');
        path.push_str(part);
        let name: Vec<_> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut expected = (name.len() as u32).to_le_bytes().to_vec();
        expected.extend_from_slice(&name);
        for size in 0..=expected.len() + 1 {
            let (status, written) = if size < 4 {
                (Status::BUFFER_TOO_SMALL, 0)
            } else if size < expected.len() {
                (Status::BUFFER_OVERFLOW, 4)
            } else {
                (Status::SUCCESS, expected.len())
            };
            let mut output = vec![0x99; expected.len() + 2];
            let mut need = 0x99u32;
            let args = [handle as u64, 3, output.as_mut_ptr() as u64, JUNK | size as u64, &raw mut need as u64];
            assert_eq!(call(&calls, "NtQueryKey", &args), status, "{size}");
            assert_eq!(need as usize, expected.len());
            assert_eq!(output[..written], expected[..written]);
            assert!(output[written..].iter().all(|&b| b == 0x99));
        }
    }
}

/// ADR 0200。和 key_name_cost 同一入口，另量只给第 3 类固定头、少一字节和跨多层的名字。
#[test]
#[ignore = "手动量查注册表整条路径，用 --release"]
fn key_path_cost() {
    let calls = calls();
    let ask = calls.clone().by_number([(1, "NtQueryKey".into())].into());
    let mut handle = key(&calls, PATH);
    let mut path = String::from(r"\REGISTRY\MACHINE\SOFTWARE\KeainieWatch");
    for part in ["Components", &"插件".repeat(60), &"类别".repeat(60), &"长名".repeat(120)] {
        handle = child_with_class(&calls, handle as u64, part, "");
        path.push('\\');
        path.push_str(part);
        let name: Vec<_> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let total = 4 + name.len();
        // 补丁 0020 的合并类注册表先给 512 个 WCHAR。
        for size in [0, 4, total - 1, total, 1024] {
            let mut output = vec![0x99u8; total.max(size) + 1];
            let mut need = 0u32;
            let args = [handle as u64, 3, output.as_mut_ptr() as u64, size as u64, &raw mut need as u64];
            let expected = match size {
                0 => Status::BUFFER_TOO_SMALL,
                n if n >= total => Status::SUCCESS,
                _ => Status::BUFFER_OVERFLOW,
            };
            // 安全：五个参数和两块输出在整个循环里都有效。
            let run = || Status(ask(1, unsafe { Arguments::new(args.as_ptr()) }));
            for _ in 0..32 {
                assert_eq!(run(), expected);
            }
            let start = std::time::Instant::now();
            for _ in 0..50000 {
                assert_eq!(run(), expected);
            }
            let ns = start.elapsed().as_nanos() / 50000;
            assert_eq!(need as usize, total);
            if size >= total {
                assert_eq!(output[4..total], name);
            }
            assert_eq!(output[total], 0x99);
            println!("keypath {total} {size} {ns}");
        }
    }
}
