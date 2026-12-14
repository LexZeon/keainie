// SPDX-License-Identifier: LGPL-2.1-or-later
//! 同时等几个东西的测试共用的：测试用的 Host、建事件、从调用入口问 `NtWaitForMultipleObjects`。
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

pub const WAIT_MANY: u32 = 0x40;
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
    let answer = calls.clone().by_number([(WAIT_MANY, "NtWaitForMultipleObjects".to_string())].into());
    let timeout = timeout.map(Box::new);
    let timeout_at = timeout.as_ref().map_or(0, |t| &**t as *const i64 as u64);
    let arguments = [JUNK | u64::from(count), list, JUNK | u64::from(kind), JUNK, timeout_at];
    // 安全：参数、句柄表、超时在这次调用里一直在
    Status(answer(WAIT_MANY, unsafe { Arguments::new(arguments.as_ptr()) }))
}

pub fn ask_list(calls: &Arc<TestCalls>, list: &[Handle], kind: u32, timeout: Option<i64>) -> Status {
    ask(calls, list.len() as u32, list.as_ptr() as u64, kind, timeout)
}
