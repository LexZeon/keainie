// SPDX-License-Identifier: LGPL-2.1-or-later
//! 互斥体（第四十六批，`tools/nt-answers/q_sync.h`）：拥有者、递归、被放弃，和信号量、事件一起等。
//! 期望的答案照真 Windows（Server 2022、2025，64 位、32 位四份一模一样）；文档「Mutex Objects」「ReleaseMutex」「WaitForMultipleObjects」。
#![cfg(target_os = "macos")]

mod waits;

use std::sync::Arc;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::names::{Name, OBJ_CASE_INSENSITIVE, OBJ_OPENIF};
use base_nt::thread::Thread;
use base_nt::{Object, Status};
use waits::*;

const MUTANT_ALL_ACCESS: u32 = 0x1F_0001;
const SEMAPHORE_ALL_ACCESS: u32 = 0x1F_0003;
const MARK: u32 = 0x5A5A_5A5A;
const ABANDONED: Status = Status(0x80);

/// 按名字问一次
fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x61;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// 这条测试线程当一个 Windows 线程（拥有者认的是它）
fn as_thread() -> (Arc<Thread>, base_nt::thread::Entered) {
    let thread = Arc::new(Thread::new(0));
    let entered = thread.enter();
    (thread, entered)
}

/// 建一个无名的，`owner` 是 BOOLEAN 那个字节（高位放垃圾）
fn create(calls: &Arc<TestCalls>, owner: u8) -> Handle {
    let mut handle: Handle = 0;
    let arguments = [&raw mut handle as u64, JUNK | u64::from(MUTANT_ALL_ACCESS), 0, JUNK | u64::from(owner)];
    assert_eq!(call(calls, "NtCreateMutant", &arguments), Status::SUCCESS);
    handle
}

/// 查：答案、写了几个字节，和「计数/是不是我的/被放弃了没有」（没写的照 q_sync.h 记成 MARK、90）
fn query_with(calls: &Arc<TestCalls>, handle: Handle, class: u32, length: u32) -> String {
    let mut buffer = [0x5Au8; 16];
    let mut size = MARK;
    let arguments = [
        handle as u64,
        JUNK | u64::from(class),
        buffer.as_mut_ptr() as u64,
        JUNK | u64::from(length),
        &raw mut size as u64,
    ];
    let status = call(calls, "NtQueryMutant", &arguments);
    let count = i32::from_le_bytes(buffer[..4].try_into().unwrap());
    let shown = if status == Status::SUCCESS { format!("{size}") } else { format!("{size:x}") };
    format!("{:08X}/{shown}/{count}/{}/{}", status.0, buffer[4], buffer[5])
}

fn query(calls: &Arc<TestCalls>, handle: Handle) -> String {
    query_with(calls, handle, 0, 8)
}

/// 放一次：答案和写回的原来的计数（没写是 MARK）
fn release(calls: &Arc<TestCalls>, handle: Handle) -> (Status, i32) {
    let mut previous = MARK as i32;
    let status = call(calls, "NtReleaseMutant", &[handle as u64, &raw mut previous as u64]);
    (status, previous)
}

fn wait_one(calls: &Arc<TestCalls>, handle: Handle, timeout: i64) -> Status {
    let timeout = Box::new(timeout);
    call(calls, "NtWaitForSingleObject", &[handle as u64, 0, &*timeout as *const i64 as u64])
}

fn semaphore(calls: &Arc<TestCalls>, initial: u32) -> Handle {
    let mut handle: Handle = 0;
    let arguments = [&raw mut handle as u64, u64::from(SEMAPHORE_ALL_ACCESS), 0, u64::from(initial), 3];
    assert_eq!(call(calls, "NtCreateSemaphore", &arguments), Status::SUCCESS);
    handle
}

fn semaphore_count(calls: &Arc<TestCalls>, handle: Handle) -> u32 {
    let mut buffer = [0u32; 2];
    let arguments = [handle as u64, 0, buffer.as_mut_ptr() as u64, 8, 0];
    assert_eq!(call(calls, "NtQuerySemaphore", &arguments), Status::SUCCESS);
    buffer[0]
}

/// 另一条 Windows 线程：拿到 `handle` 以后结束，不放（被放弃）；`release_first` 时先放了再结束
fn take_and_leave(calls: &Arc<TestCalls>, handle: Handle) {
    let calls = calls.clone();
    std::thread::spawn(move || {
        let (thread, _entered) = as_thread();
        thread.started();
        assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
        thread.exit(0);
    })
    .join()
    .unwrap();
}

/// /free、/owned、/owner_two：BOOLEAN 只看那一个字节，不是 0 就是建的线程拥有
#[test]
fn create_with_or_without_an_owner() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    assert_eq!(query(&calls, create(&calls, 0)), "00000000/8/1/0/0");
    assert_eq!(query(&calls, create(&calls, 1)), "00000000/8/0/1/0");
    assert_eq!(query(&calls, create(&calls, 2)), "00000000/8/0/1/0");
}

/// /basic、/short、/long、/other_class、/sync_only：失败时什么都不写
#[test]
fn query_wants_class_zero_eight_bytes_and_query_state() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 0);
    assert_eq!(query_with(&calls, handle, 0, 8), "00000000/8/1/0/0");
    assert_eq!(query_with(&calls, handle, 0, 7), "C0000004/5a5a5a5a/1515870810/90/90");
    assert_eq!(query_with(&calls, handle, 0, 9), "C0000004/5a5a5a5a/1515870810/90/90");
    assert_eq!(query_with(&calls, handle, 1, 8), "C0000003/5a5a5a5a/1515870810/90/90");
    let weak = calls.handles.insert(calls.handles.get(handle).unwrap().object, SYNCHRONIZE);
    assert_eq!(query_with(&calls, weak, 0, 8), "C0000022/5a5a5a5a/1515870810/90/90");
}

/// /mutant_recursive、/mutant_owned_recursive、/twice、/free、/no_previous：拥有者再等一次计数再减一，放一次加一，
/// 回到 1 就没人拥有了；不是自己拥有的放是 C0000046，原来的计数不写（Wine 写）
#[test]
fn the_owner_takes_it_again_and_releases_as_many_times() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 1);
    assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
    assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
    assert_eq!(query(&calls, handle), "00000000/8/-2/1/0");
    assert_eq!(release(&calls, handle), (Status::SUCCESS, -2));
    assert_eq!(release(&calls, handle), (Status::SUCCESS, -1));
    assert_eq!(release(&calls, handle), (Status::SUCCESS, 0));
    assert_eq!(query(&calls, handle), "00000000/8/1/0/0");
    assert_eq!(release(&calls, handle), (Status::MUTANT_NOT_OWNED, MARK as i32));
    // 不要原来的计数
    let other = create(&calls, 1);
    assert_eq!(call(&calls, "NtReleaseMutant", &[other as u64, 0]), Status::SUCCESS);
    assert_eq!(query(&calls, other), "00000000/8/1/0/0");
}

/// /mutant_held_elsewhere、/other_thread：别的线程拥有时等不到、放不了，查到计数 0、不是我的；它放了以后等得到
#[test]
fn held_by_another_thread() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 0);
    let (took, go) = (Arc::new(std::sync::Barrier::new(2)), Arc::new(std::sync::Barrier::new(2)));
    let holder = {
        let (calls, took, go) = (calls.clone(), took.clone(), go.clone());
        std::thread::spawn(move || {
            let (_thread, _entered) = as_thread();
            assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
            took.wait();
            go.wait();
            release(&calls, handle)
        })
    };
    took.wait();
    assert_eq!(wait_one(&calls, handle, NOW), Status::TIMEOUT);
    assert_eq!(query(&calls, handle), "00000000/8/0/0/0");
    assert_eq!(release(&calls, handle), (Status::MUTANT_NOT_OWNED, MARK as i32));
    go.wait();
    assert_eq!(holder.join().unwrap(), (Status::SUCCESS, 0));
    assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
    assert_eq!(query(&calls, handle), "00000000/8/0/1/0");
}

/// 拥有者在等的时候别的线程放：等着的线程醒过来拿到（文档「ReleaseMutex」）
#[test]
fn release_wakes_a_waiter() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 1);
    let waiter = {
        let calls = calls.clone();
        std::thread::spawn(move || {
            let (_thread, _entered) = as_thread();
            let got = wait_one(&calls, handle, -50_000_000);
            (got, query(&calls, handle))
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(release(&calls, handle), (Status::SUCCESS, 0));
    assert_eq!(waiter.join().unwrap(), (Status::SUCCESS, "00000000/8/0/1/0".to_string()));
}

/// /mutant_abandoned、/mutant_abandoned_twice：拥有的线程结束了没放，查到计数 1、被放弃了；下一个等的答 0x80 并拥有它，
/// 被放弃的标记清掉；放了以后再等就是普通的
#[test]
fn a_thread_that_ends_abandons_what_it_owns() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 0);
    take_and_leave(&calls, handle);
    assert_eq!(query(&calls, handle), "00000000/8/1/0/1");
    assert_eq!(wait_one(&calls, handle, NOW), ABANDONED);
    assert_eq!(query(&calls, handle), "00000000/8/0/1/0");
    assert_eq!(release(&calls, handle), (Status::SUCCESS, 0));
    assert_eq!(query(&calls, handle), "00000000/8/1/0/0");
    assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
}

/// 递归拿了几次再结束，也是整个放弃（文档「Mutex Objects」：拥有的线程结束时互斥体被放弃）
#[test]
fn abandoning_drops_every_recursion() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 0);
    let worker = {
        let calls = calls.clone();
        std::thread::spawn(move || {
            let (thread, _entered) = as_thread();
            thread.started();
            for _ in 0..3 {
                assert_eq!(wait_one(&calls, handle, NOW), Status::SUCCESS);
            }
            thread.exit(0);
        })
    };
    worker.join().unwrap();
    assert_eq!(query(&calls, handle), "00000000/8/1/0/1");
    assert_eq!(wait_one(&calls, handle, NOW), ABANDONED);
    assert_eq!(release(&calls, handle), (Status::SUCCESS, 0));
}

/// /all_partial_abandoned：被放弃又没人拥有的，放一次答 0x80（Wine 答 C0000046）
#[test]
fn releasing_an_abandoned_free_mutex() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let handle = create(&calls, 0);
    take_and_leave(&calls, handle);
    assert_eq!(release(&calls, handle).0, ABANDONED);
}

/// /any_abandoned_second、/all_abandoned_second、/all_partial_abandoned：被放弃的放在第二个，和一个手动事件一起等。
/// 任意一个答 0x81，全都要的答 0x80；全都要差一个时一个也不拿，被放弃的照旧
#[test]
fn abandoned_in_a_list() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    for (kind, event, want, after) in [
        (ANY, "1", Status(0x81), "00000000/8/0/1/0"),
        (ALL, "1", ABANDONED, "00000000/8/0/1/0"),
        (ALL, "0", Status::TIMEOUT, "00000000/8/1/0/1"),
    ] {
        let handle = create(&calls, 0);
        take_and_leave(&calls, handle);
        let (list, _) = events(&calls, event);
        let got = ask_list(&calls, &[list[0], handle], kind, Some(NOW));
        // 任意一个时第一个（手动事件）触发了就答 0，所以任意一个时事件要放在后面才轮到互斥体：照 q_sync.h 只问「任意一个、事件触发了」
        if kind == ANY {
            assert_eq!(got, Status::SUCCESS, "任意一个时触发了的事件在前面");
            assert_eq!(ask_list(&calls, &[handle, list[0]], kind, Some(NOW)), ABANDONED);
            assert_eq!(query(&calls, handle), after);
            continue;
        }
        assert_eq!((got, query(&calls, handle)), (want, after.to_string()), "{kind} {event}");
    }
}

/// /any_mutant_sem、/any_sem_mutant、/any_empty_then_mutant、/all_mutant_sem、/all_sem_owned、/all_mutant_empty、/all_owned_empty：
/// 和信号量一起等。任意一个只拿答的那个；全都要的一起拿（自己拥有的再拿一次是递归），差一个就一个也不拿
#[test]
fn mutexes_wait_together_with_semaphores() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let state = |m: Handle, s: Handle| format!("{} {}", query(&calls, m), semaphore_count(&calls, s));

    let (m, s) = (create(&calls, 0), semaphore(&calls, 1));
    assert_eq!(ask_list(&calls, &[m, s], ANY, Some(NOW)), Status::SUCCESS);
    assert_eq!(state(m, s), "00000000/8/0/1/0 1");

    let (m, s) = (create(&calls, 0), semaphore(&calls, 1));
    assert_eq!(ask_list(&calls, &[s, m], ANY, Some(NOW)), Status::SUCCESS);
    assert_eq!(state(m, s), "00000000/8/1/0/0 0");

    let (m, s) = (create(&calls, 0), semaphore(&calls, 0));
    assert_eq!(ask_list(&calls, &[s, m], ANY, Some(NOW)), Status(1));
    assert_eq!(state(m, s), "00000000/8/0/1/0 0");

    let (m, s) = (create(&calls, 0), semaphore(&calls, 2));
    assert_eq!(ask_list(&calls, &[m, s], ALL, Some(NOW)), Status::SUCCESS);
    assert_eq!(state(m, s), "00000000/8/0/1/0 1");

    let (m, s) = (create(&calls, 1), semaphore(&calls, 1));
    assert_eq!(ask_list(&calls, &[s, m], ALL, Some(NOW)), Status::SUCCESS);
    assert_eq!(state(m, s), "00000000/8/-1/1/0 0");

    let (m, s) = (create(&calls, 0), semaphore(&calls, 0));
    assert_eq!(ask_list(&calls, &[m, s], ALL, Some(NOW)), Status::TIMEOUT);
    assert_eq!(state(m, s), "00000000/8/1/0/0 0");

    let (m, s) = (create(&calls, 1), semaphore(&calls, 0));
    assert_eq!(ask_list(&calls, &[m, s], ALL, Some(NOW)), Status::TIMEOUT);
    assert_eq!(state(m, s), "00000000/8/0/1/0 0");
}

/// 别的线程拥有的放在全都要里：等不到，信号量也不拿
#[test]
fn all_waits_skip_a_mutex_held_elsewhere() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let (m, s) = (create(&calls, 0), semaphore(&calls, 1));
    let (took, go) = (Arc::new(std::sync::Barrier::new(2)), Arc::new(std::sync::Barrier::new(2)));
    let holder = {
        let (calls, took, go) = (calls.clone(), took.clone(), go.clone());
        std::thread::spawn(move || {
            let (_thread, _entered) = as_thread();
            assert_eq!(wait_one(&calls, m, NOW), Status::SUCCESS);
            took.wait();
            go.wait();
            release(&calls, m).0
        })
    };
    took.wait();
    assert_eq!(ask_list(&calls, &[s, m], ALL, Some(NOW)), Status::TIMEOUT);
    assert_eq!(semaphore_count(&calls, s), 1);
    go.wait();
    assert_eq!(holder.join().unwrap(), Status::SUCCESS);
    assert_eq!(ask_list(&calls, &[s, m], ALL, Some(NOW)), Status::SUCCESS);
}

/// 有名字的：和事件、信号量在同一个名字空间，名字是别的类型的 C0000024
#[test]
fn named_mutexes_share_the_namespace() {
    let (_me, _entered) = as_thread();
    let calls = calls();
    let name = Name::absolute("\\BaseNamedObjects\\keainie-mutex-test", OBJ_CASE_INSENSITIVE | OBJ_OPENIF);
    let mutex = || Object::Mutant(base_nt::Mutant::new(false));
    let (first, status) = calls.names.insert(&calls.handles, &name, mutex(), MUTANT_ALL_ACCESS).unwrap();
    assert_eq!(status, Status::SUCCESS);
    let (second, status) = calls.names.insert(&calls.handles, &name, mutex(), MUTANT_ALL_ACCESS).unwrap();
    assert_eq!(status, Status::OBJECT_NAME_EXISTS);
    assert_eq!(wait_one(&calls, first, NOW), Status::SUCCESS);
    assert_eq!(query(&calls, second), "00000000/8/0/1/0", "两个句柄是同一个互斥体");
    let semaphore = Object::Semaphore(Arc::new(base_nt::Semaphore::new(1, 2).unwrap()));
    let mismatch = calls.names.insert(&calls.handles, &name, semaphore, SEMAPHORE_ALL_ACCESS).err();
    assert_eq!(mismatch, Some(Status::OBJECT_TYPE_MISMATCH));
}
