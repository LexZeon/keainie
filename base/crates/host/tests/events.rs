// SPDX-License-Identifier: LGPL-2.1-or-later
//! 事件触发、复位、清掉（第五十批，`tools/nt-answers/q_sync.h` 的 `q_event_state`，ADR 0247）。
//! 照题目的样子问一遍，写成和题目一样的答案，逐道和真 Windows（Server 2022、2025）64 位的答案比；32 位的答案一字不差。
//! 文档「ZwSetEvent」「ZwClearEvent」「SetEvent」「ResetEvent」。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::Status;
use std::path::Path;
use waits::*;

/// 没写回时留着的（题目里打成 1515870810）
const MARK: u32 = 0x5A5A_5A5A;
const MODIFY: u32 = 2;
const QUERY: u32 = 1;

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Set,
    Reset,
    Clear,
}

impl Op {
    fn call(self) -> &'static str {
        match self {
            Op::Set => "NtSetEvent",
            Op::Reset => "NtResetEvent",
            Op::Clear => "NtClearEvent",
        }
    }
}

/// 原来触发了没有放哪：给空的、给坏地址（8）、给好的
#[derive(Clone, Copy)]
enum Previous {
    Null,
    Bad,
    Good,
}

/// 64 位程序的答案，2022 和 2025 两个版本要一样
fn answer(id: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers/windows");
    let [a, b] = ["windows-2022.tsv", "windows-2025.tsv"].map(|file| {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let line = text.lines().find(|line| line.split('\t').next() == Some(id));
        line.unwrap_or_else(|| panic!("{file} 里没有 {id}")).split_once('\t').unwrap().1.to_string()
    });
    assert_eq!(a, b, "{id}：两个版本的答案不一样");
    a
}

/// 按名字问一次
fn call(calls: &std::sync::Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x60;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// 用这个句柄做一次，写成题目的样子：状态、原来触发了没有（清掉没有这个参数，不写）
fn change(calls: &std::sync::Arc<TestCalls>, op: Op, handle: Handle, previous: Previous) -> String {
    let mut was = MARK;
    let at = match previous {
        Previous::Null => 0,
        Previous::Bad => 8,
        Previous::Good => &raw mut was as u64,
    };
    let status = call(calls, op.call(), &[handle as u64, at]);
    if op == Op::Clear {
        format!("{:08X}", status.0)
    } else {
        format!("{:08X} prev={}", status.0, was as i32)
    }
}

/// 题目的 event_state：建一个事件（spec 见 [`events`]），用只准 access 的句柄做一次，再看触发没有
fn event_state(id: &str, op: Op, spec: &str, access: u32, previous: Previous) {
    let calls = calls();
    let (handles, made) = events(&calls, spec);
    let handle = if access == 0x1F_0003 {
        handles[0]
    } else {
        calls.handles.insert(calls.handles.get(handles[0]).unwrap().object, access)
    };
    let got = format!("{} set={}", change(&calls, op, handle, previous), after(&made));
    assert_eq!(got, answer(id), "{id}");
}

/// 题目的 event_state_wrong：信号量、这个进程（-1）、不存在的句柄
fn event_state_wrong(id: &str, op: Op, which: u32) {
    let calls = calls();
    let handle = match which {
        0 => {
            let semaphore = base_nt::Semaphore::new(1, 2).unwrap();
            calls.handles.insert(base_nt::Object::Semaphore(std::sync::Arc::new(semaphore)), 0x1F_0003)
        }
        1 => -1i64 as Handle,
        _ => 0x7FF0,
    };
    assert_eq!(change(&calls, op, handle, Previous::Good), answer(id), "{id}");
}

#[test]
fn set_reset_and_clear_answer_like_windows() {
    const ALL: u32 = 0x1F_0003;
    use Op::*;
    use Previous::*;
    let weak = QUERY | SYNCHRONIZE;
    for (op, call) in [(Set, "NtSetEvent"), (Reset, "NtResetEvent"), (Clear, "NtClearEvent")] {
        let previous = if op == Clear { Null } else { Good };
        // 手动没触发、手动触发了、自动的：设的从没触发的开始，复位、清掉的从触发了的开始
        let (from, auto) = if op == Set { ("0", "a") } else { ("1", "A") };
        let id = |name: &str| format!("{call}/{name}");
        if op == Set {
            event_state(&id("manual_unset"), op, "0", ALL, previous);
            event_state(&id("manual_set"), op, "1", ALL, previous);
            event_state(&id("auto_unset"), op, auto, ALL, previous);
        } else {
            event_state(&id("manual_set"), op, "1", ALL, previous);
            event_state(&id("manual_unset"), op, "0", ALL, previous);
            event_state(&id("auto_set"), op, auto, ALL, previous);
        }
        if op != Clear {
            event_state(&id("no_previous"), op, from, ALL, Null);
            // 放的地方不能写：事件不动，C0000005
            event_state(&id("bad_previous"), op, from, ALL, Bad);
        }
        event_state(&id("modify_only"), op, from, MODIFY, previous);
        event_state(&id("query_only"), op, from, weak, previous);
        event_state_wrong(&id("semaphore"), op, 0);
        event_state_wrong(&id("current_process"), op, 1);
        event_state_wrong(&id("no_such_handle"), op, 2);
    }
}
