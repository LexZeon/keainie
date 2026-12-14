// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口层的第一步（ADR 0214「后来」）：每个进程最先调的两个窗口调用。编号在 win32u.dll 里，这里随便给一个，按名字接。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use waits::*;

/// 按名字问一次，答原样的 32 位
fn ask(calls: &std::sync::Arc<TestCalls>, name: &str, arguments: [u64; 4]) -> u32 {
    const NUMBER: u32 = 0x1400;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    // 安全：参数在这次调用里一直在
    answer(NUMBER, unsafe { Arguments::new(arguments.as_ptr()) })
}

/// 系统 DPI：100% 缩放是 96（文档「GetDpiForSystem」、USER_DEFAULT_SCREEN_DPI）；自己这个进程用伪句柄问
#[test]
fn system_dpi_is_96() {
    let calls = calls();
    assert_eq!(ask(&calls, "NtUserGetSystemDpiForProcess", [u64::MAX, 0, 0, 0]), 96);
}

/// user32 交过来的回调表（A 版、W 版、worker 表、user32 自己的地址）记下来，以后回调 user32 用；答成功
#[test]
fn client_procedures_are_kept() {
    let calls = calls();
    assert_eq!(calls.client_procedures(), None);
    let given = [0x1000, 0x2000, 0x3000, 0x7ff0_0000];
    assert_eq!(ask(&calls, "NtUserInitializeClientPfnArrays", given), 0);
    assert_eq!(calls.client_procedures(), Some(given));
}
