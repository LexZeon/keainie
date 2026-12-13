// SPDX-License-Identifier: LGPL-2.1-or-later
//! `NtContinue` 怎么查程序给的 CONTEXT（ADR 0167）。只查、记下要接着执行的那一份，不执行，arm64 上也能测；
//! 真的换寄存器、接着执行在 `resume_run.rs`（只有 x86_64）。
#![cfg(target_os = "macos")]

use base_host::calls::{Arguments, Calls};
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_host::resume;
use base_nt::context::{self, SIZE};
use base_nt::process::{self, ThisProcess};
use base_nt::{Host, Status};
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

fn pages() -> MacPages {
    #[cfg(target_arch = "x86_64")]
    return MacPages::new().unwrap();
    #[cfg(not(target_arch = "x86_64"))]
    MacPages::without_low()
}

const CONTINUE: u32 = 0x43;

fn ask(context: u64) -> Status {
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, pages()));
    let answer = calls.by_number([(CONTINUE, "NtContinue".to_string())].into());
    let arguments = [context, 1];
    // 安全：参数在这次调用里一直在
    Status(answer(CONTINUE, unsafe { Arguments::new(arguments.as_ptr()) }))
}

#[repr(C, align(16))]
struct Aligned([u8; SIZE]);

fn with_flags(flags: u32) -> Box<Aligned> {
    let mut c = Box::new(Aligned([0; SIZE]));
    c.0[0x30..0x34].copy_from_slice(&flags.to_le_bytes());
    for (i, b) in c.0[0x78..0x100].iter_mut().enumerate() {
        *b = i as u8 ^ 0x5a;
    }
    c
}

#[test]
fn a_full_context_is_kept_to_continue_from() {
    let c = with_flags(context::FULL);
    assert_eq!(ask(c.0.as_ptr() as u64), Status::SUCCESS);
    let wanted = resume::take().expect("记下了要接着执行的 CONTEXT");
    assert!(wanted.0 == c.0);
    assert!(resume::take().is_none(), "只接着执行一次");
}

#[test]
fn an_unreadable_context_is_an_access_violation() {
    for at in [0, 8, u64::MAX - 0x100] {
        assert_eq!(ask(at), Status::ACCESS_VIOLATION, "{at:#x}");
        assert!(resume::take().is_none());
    }
}

/// 只给了一部分寄存器的：底座还不知道没给的那些该是什么，先明说没做（ADR 0167）
#[test]
fn a_partial_context_is_not_done_yet() {
    for flags in [0x10_0001, 0x10_0002, 0x10_0008, 0x0000_000b, 0] {
        let c = with_flags(flags);
        assert_eq!(ask(c.0.as_ptr() as u64), Status::NOT_IMPLEMENTED, "{flags:#x}");
        assert!(resume::take().is_none());
    }
    // 控制、整数两组都有就行，浮点那组可以不给
    let c = with_flags(0x10_0003);
    assert_eq!(ask(c.0.as_ptr() as u64), Status::SUCCESS);
    assert!(resume::take().is_some());
}

/// MXCSR 的高 16 位是保留的，换进去会出错：只留低 16 位，FltSave 里那一份跟着 CONTEXT 里的
#[test]
fn reserved_mxcsr_bits_are_dropped() {
    let mut c = with_flags(context::FULL);
    c.0[0x34..0x38].copy_from_slice(&0xdead_9fc0u32.to_le_bytes());
    assert_eq!(ask(c.0.as_ptr() as u64), Status::SUCCESS);
    let wanted = resume::take().unwrap();
    let mxcsr = |at: usize| u32::from_le_bytes(wanted.0[at..at + 4].try_into().unwrap());
    assert_eq!((mxcsr(0x34), mxcsr(0x100 + 0x18)), (0x9fc0, 0x9fc0));
}
