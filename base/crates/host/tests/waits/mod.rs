// SPDX-License-Identifier: LGPL-2.1-or-later
//! 同步对象的测试共用的：测试用的 Host、建事件、从调用入口问一次。
#![allow(dead_code)]

use base_host::calls::{Arguments, Calls};
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_nt::handles::Handle;
use base_nt::process::{self, ThisProcess};
use base_nt::{Event, Host, Object, Status, EVENT_ALL_ACCESS};
use std::sync::Arc;

pub struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
pub enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
pub struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

pub fn pages() -> MacPages {
    #[cfg(target_arch = "x86_64")]
    return MacPages::new().unwrap();
    #[cfg(not(target_arch = "x86_64"))]
    MacPages::without_low()
}

pub const ALL: u32 = 0;
pub const ANY: u32 = 1;
/// ULONG、枚举的参数高 32 位放垃圾：只该看低 32 位
pub const JUNK: u64 = 0x5a5a_5a5a_0000_0000;
pub const SYNCHRONIZE: u32 = 0x10_0000;
pub const NOW: i64 = 0;

pub type TestCalls = Calls<TestHost, Alone>;

pub fn calls() -> Arc<TestCalls> {
    Arc::new(Calls::new(Alone, pages()))
}

/// ADR 0179、0247：按名字接到和程序一样的入口。号码只在这次造的表里用。
pub fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x60;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(arguments.len().max(8), 0);
    // 安全：同步题的参数在这次调用里一直在，不足八个的补零。
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// q_wait.h：0 是只看一眼，负数是相对时限，空指针是一直等。
pub fn wait_one(calls: &Arc<TestCalls>, handle: Handle, timeout: impl Into<Option<i64>>) -> Status {
    let timeout = timeout.into();
    let at = timeout.as_ref().map_or(0, |t| &raw const *t as u64);
    call(calls, "NtWaitForSingleObject", &[handle as u64, 0, at])
}

/// 照 spec 一个字一个事件：0 手动没触发、1 手动触发了、a 自动没触发、A 自动触发了
pub fn events(calls: &TestCalls, spec: &str) -> (Vec<Handle>, Vec<Arc<Event>>) {
    let made: Vec<Arc<Event>> =
        spec.chars().map(|c| Arc::new(Event::new(c == 'a' || c == 'A', c == '1' || c == 'A'))).collect();
    let handles = made.iter().map(|e| calls.handles.insert(Object::Event(e.clone()), EVENT_ALL_ACCESS)).collect();
    (handles, made)
}

/// 每个事件现在触发没有
pub fn after(made: &[Arc<Event>]) -> String {
    made.iter().map(|e| if e.is_set() { '1' } else { '0' }).collect()
}

/// 问一次：几个、句柄表在哪、等的方式、超时（`None` 是一直等）
pub fn ask(calls: &Arc<TestCalls>, count: u32, list: u64, kind: u32, timeout: Option<i64>) -> Status {
    let at = timeout.as_ref().map_or(0, |t| &raw const *t as u64);
    let arguments = [JUNK | u64::from(count), list, JUNK | u64::from(kind), JUNK, at];
    call(calls, "NtWaitForMultipleObjects", &arguments)
}

pub fn ask_list(calls: &Arc<TestCalls>, list: &[Handle], kind: u32, timeout: Option<i64>) -> Status {
    ask(calls, list.len() as u32, list.as_ptr() as u64, kind, timeout)
}
