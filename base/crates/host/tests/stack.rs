// SPDX-License-Identifier: LGPL-2.1-or-later
//! 线程的栈在内存表里（ADR 0143），Windows 代码真的在它上面跑（ADR 0144）：碰到保护页往下长一页，程序收不到异常，
//! TEB 里的 StackLimit 跟着改。照的是真 Windows 的那道题（tools/nt-answers 的 `NtQueryVirtualMemory/start_stack_grow`）。
//! 最下面 64 KB 以上建线程时就提交了（ADR 0241），往下长只在最下面那一段。
#![cfg(target_arch = "x86_64")]

mod common;

use base_host::calls::Calls;
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_host::{Module, Process, Thread};
use base_nt::process::{self, ThisProcess};
use base_nt::space::{MEM_FREE, PAGE_GUARD, PAGE_READWRITE};
use base_nt::start::Start;
use base_nt::{Host, Status};
use common::{fixture, function};
use std::sync::Arc;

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

const PAGE: u64 = 0x1000;

#[test]
fn the_stack_grows_when_windows_code_touches_its_guard_page() {
    let Some(file) = fixture("grow") else { return };
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, MacPages::new().unwrap()));
    calls.watch_faults();
    let mut process =
        Process::in_table(|number, _| panic!("没想到有系统调用 {number:#x}"), Arc::clone(&calls) as _).unwrap();
    let start = Start {
        image: "C:\\a.exe",
        directory: "C:\\",
        command_line: "a",
        environment: &[],
        input: 0,
        output: 0,
        error: 0,
        startup: &base_nt::start::Startup::default(),
    };
    // 和出题的 exe 一样：预留 2 MB，提交一页
    process.set_start(&start, 0x1_4000_0000 as *const u8, (0x20_0000, 0x1000)).unwrap();
    let module = Module::map(&file).unwrap();
    let grows: unsafe extern "win64" fn(i32) -> u64 = unsafe { std::mem::transmute(function(&module, "stack_grows")) };

    let thread = Thread::new(&process).unwrap();
    // 文档「NT_TIB」：第 2、3 项是栈的最高处和最低处
    let teb = thread.teb().cast::<u64>();
    let (base, limit) = unsafe { (*teb.add(1), *teb.add(2)) };
    // 文件头只要提交一页；底座把最下面 64 KB 以上的一开始就提交了（ADR 0241：Rosetta 碰到 push 中途缺页交不出异常）
    assert_eq!(base - limit, 0x20_0000 - base_host::blocks::STACK_GROWS_BELOW, "最下面 64 KB 以上一开始就提交");
    assert_eq!(calls.space.query(limit - PAGE).unwrap().protect, PAGE_READWRITE | PAGE_GUARD);
    assert_eq!(base - calls.space.query(limit).unwrap().allocation_base, 0x20_0000, "预留的是文件头里写的");

    // 程序收不到异常：要是交给程序了，现在还不会，这条线程就崩了
    assert_eq!(thread.windows(|| unsafe { grows(3) }), 3 * PAGE);
    let now = unsafe { *teb.add(2) };
    assert!(limit - now >= 3 * PAGE, "TEB 里的 StackLimit 跟着往下：{limit:x} → {now:x}");
    let used = calls.space.query(now).unwrap();
    assert_eq!((used.base, used.base + used.size, used.protect), (now, base, PAGE_READWRITE), "连成一整块");
    assert_eq!(calls.space.query(now - PAGE).unwrap().protect, PAGE_READWRITE | PAGE_GUARD, "保护页移到新的下面");

    // 再进一次，接着长
    assert_eq!(thread.windows(|| unsafe { grows(2) }), 2 * PAGE);

    // 线程结束，栈还回去
    drop(thread);
    assert_eq!(calls.space.query(limit).unwrap().state, MEM_FREE);
}
