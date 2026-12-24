// SPDX-License-Identifier: LGPL-2.1-or-later
//! ntdll.dll 的 unix 调用（ADR 0162）：底座自己回答的那几种。参数块放在测试自己的内存里，不执行 Windows 代码，arm64 上也能测。
#![cfg(target_os = "macos")]

use base_host::calls::Calls;
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_host::unix::HANDLE;
use base_nt::process::{self, ThisProcess};
use base_nt::{info, Host, Status};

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

fn calls() -> Calls<TestHost, Alone> {
    Calls::new(Alone, MacPages::without_low())
}

#[test]
fn ntdll_unix_calls_the_base_answers() {
    let calls = calls();

    // 7 号：精确的现在时间，和 NtQuerySystemTime 同一种数
    let mut time = 0u64;
    let before = info::system_time(std::time::SystemTime::now());
    assert_eq!(calls.unix_call(HANDLE, 7, (&raw mut time) as u64), Status::SUCCESS.0);
    let after = info::system_time(std::time::SystemTime::now());
    assert!((before..=after).contains(&time), "{before} {time} {after}");

    // 2 号：调试输出，返回写了几个字节
    let text = b"unix_calls test: debug output\n";
    let mut block = [0u8; 16];
    block[..8].copy_from_slice(&(text.as_ptr() as u64).to_le_bytes());
    block[8..12].copy_from_slice(&(text.len() as u32).to_le_bytes());
    assert_eq!(calls.unix_call(HANDLE, 2, block.as_ptr() as u64), text.len() as u32);

    // 1 号：展开时问一个地址是不是 unix 那一侧的函数。总答不是（C0000001），ntdll 才接着当叶函数展开；
    // 答别的错误它就停在半路，程序自己生成的代码里出的错谁也接不到（答案 threads/dynamic_leaf_handler）
    let nothing = [0u64; 3];
    assert_eq!(calls.unix_call(HANDLE, 1, nothing.as_ptr() as u64), Status::UNSUCCESSFUL.0);

    // 8 号：告诉 unix 侧装了一个模块，底座不用做什么
    let range = [0u64; 2];
    assert_eq!(calls.unix_call(HANDLE, 8, range.as_ptr() as u64), Status::SUCCESS.0);
}

#[test]
fn bad_blocks_and_unknown_calls_are_errors_not_crashes() {
    let calls = calls();
    // 参数块的地址不能用（arm64 和 x86_64 的低处都没有内存）
    assert_eq!(calls.unix_call(HANDLE, 7, 0x10), Status::ACCESS_VIOLATION.0);
    assert_eq!(calls.unix_call(HANDLE, 2, 0x10), Status::ACCESS_VIOLATION.0);
    // 块能读，里面指着的字不能读
    let mut block = [0u8; 16];
    block[..8].copy_from_slice(&0x10u64.to_le_bytes());
    block[8..12].copy_from_slice(&5u32.to_le_bytes());
    assert_eq!(calls.unix_call(HANDLE, 2, block.as_ptr() as u64), Status::ACCESS_VIOLATION.0);

    // 问 wineserver（3 号）、不认得的编号、别的库：都是没做
    for (handle, code) in [(HANDLE, 3), (HANDLE, 99), (HANDLE ^ 1, 7)] {
        assert_eq!(
            calls.unix_call(handle, code, block.as_ptr() as u64),
            Status::NOT_IMPLEMENTED.0,
            "{handle:#x} {code}"
        );
    }
}
