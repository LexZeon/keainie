// SPDX-License-Identifier: LGPL-2.1-or-later
//! 还没做的窗口调用答什么（ADR 0226，ADR 0225「决定」1）：答的不是状态码的（类的原子、窗口句柄、BOOL……）答 0，
//! 公开文档里这些函数失败都是 0 / NULL / FALSE；答状态码的照旧答 STATUS_NOT_IMPLEMENTED。
//! 哪些答状态码是 Wine 的 win32u 原型定的，借来的 win32u.dll 核过（ADR 0218）才照这个分；没核过的一律答 STATUS_NOT_IMPLEMENTED。
#![cfg(target_os = "macos")]

mod waits;

use std::sync::Arc;

use base_host::calls::Arguments;
use base_host::wine::{self, ONE_PARAM};
use waits::*;

const NOT_IMPLEMENTED: u32 = 0xC000_0002;

/// 按名字问一次，答原样的 32 位
fn ask(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> u32 {
    const NUMBER: u32 = 0x1400;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })
}

fn checked() -> Arc<TestCalls> {
    let calls = calls();
    calls.set_wine_checked(true);
    calls
}

/// 底座上 window.exe 最先缺的那几个（ADR 0225 的表）：核过了答 0，RegisterClassExW、CreateWindowExW 才会说失败，不再拿状态码当原子、句柄
#[test]
fn missing_window_calls_answer_zero() {
    let calls = checked();
    for name in [
        "NtUserRegisterClassExWOW",
        "NtUserCreateWindowEx",
        "NtUserGetDC",
        "NtUserReleaseDC",
        "NtUserShowWindow",
        "NtUserPeekMessage",
        "NtUserMessageCall",
        "NtGdiOpenDCW",
        "NtGdiGetDCObject",
    ] {
        assert_eq!(ask(&calls, name, &[1, 2, 3, 4]), 0, "{name}");
    }
}

/// 答状态码的照旧：Wine 的原型答 NTSTATUS 的（D3DKMT 那一组、列表这一类），不是 NtUser、NtGdi 开头的（合成那一组）也不知道答什么，照旧
#[test]
fn calls_that_answer_a_status_keep_not_implemented() {
    let calls = checked();
    for name in ["NtGdiDdDDICheckOcclusion", "NtGdiDdDDIQueryStatistics", "NtBindCompositionSurface"] {
        assert_eq!(ask(&calls, name, &[1, 2, 3, 4]), NOT_IMPLEMENTED, "{name}");
    }
    // NtUserInitializeClientPfnArrays（答成功）、NtUserBuildHwndList（ADR 0286）和别的 NtUserBuild*List、显示设备和 D3DKMT 开显卡那几个（ADR 0296）底座做了，不算
    let done = [
        "NtUserInitializeClientPfnArrays",
        "NtUserBuildHwndList",
        "NtUserBuildHimcList", // 列输入法上下文（ImmEnumInputContext）
        "NtUserBuildPropList", // 列窗口的属性（EnumPropsExW）
        "NtUserEnumDisplayDevices",
        "NtUserDisplayConfigGetDeviceInfo",
        "NtGdiDdDDIOpenAdapterFromLuid",
        "NtGdiDdDDICloseAdapter",
        // 列显卡、从 DC 开显卡、问显卡（adapterinfo.c）
        "NtGdiDdDDIEnumAdapters",
        "NtGdiDdDDIEnumAdapters2",
        "NtGdiDdDDIOpenAdapterFromHdc",
        "NtGdiDdDDIQueryAdapterInfo",
        // 拿程序的内存建 DC、开显卡设备（dcmem.c、kmt.c）
        "NtGdiDdDDICreateDCFromMemory",
        "NtGdiDdDDIDestroyDCFromMemory",
        "NtGdiDdDDICreateDevice",
        "NtGdiDdDDIDestroyDevice",
        "NtGdiDdDDISetVidPnSourceOwner",
        // 共享的资源、键控互斥、同步对象（kmtkey.c）
        "NtGdiDdDDICreateAllocation",
        "NtGdiDdDDICreateAllocation2",
        "NtGdiDdDDIDestroyAllocation",
        "NtGdiDdDDIDestroyAllocation2",
        "NtGdiDdDDIOpenResource",
        "NtGdiDdDDIOpenResource2",
        "NtGdiDdDDIOpenResourceFromNtHandle",
        "NtGdiDdDDIQueryResourceInfo",
        "NtGdiDdDDIQueryResourceInfoFromNtHandle",
        "NtGdiDdDDIShareObjects",
        "NtGdiDdDDIOpenNtHandleFromName",
        "NtGdiDdDDIOpenSyncObjectNtHandleFromName",
        "NtGdiDdDDICreateKeyedMutex",
        "NtGdiDdDDICreateKeyedMutex2",
        "NtGdiDdDDIOpenKeyedMutex",
        "NtGdiDdDDIOpenKeyedMutex2",
        "NtGdiDdDDIOpenKeyedMutexFromNtHandle",
        "NtGdiDdDDIDestroyKeyedMutex",
        "NtGdiDdDDIAcquireKeyedMutex",
        "NtGdiDdDDIAcquireKeyedMutex2",
        "NtGdiDdDDIReleaseKeyedMutex",
        "NtGdiDdDDIReleaseKeyedMutex2",
        "NtGdiDdDDICreateSynchronizationObject2",
        "NtGdiDdDDIOpenSyncObjectFromNtHandle2",
        "NtGdiDdDDIDestroySynchronizationObject",
        "NtGdiDdDDIEscape",
        "NtUserSetClipboardData",
        "NtUserBuildNameList", // 列窗口站、桌面的名字（firefox/xsta.c）
    ];
    for name in wine::STATUS_CALLS.into_iter().filter(|n| !done.contains(n)) {
        assert_eq!(ask(&calls, name, &[]), NOT_IMPLEMENTED, "{name}");
    }
}

/// 做了的调用里没做的那种用法也一样：NtUserCallOneParam 认不得的子号答 0
#[test]
fn unknown_one_param_codes_answer_zero() {
    let calls = checked();
    let code = ONE_PARAM.len() as u64;
    assert_eq!(ask(&calls, "NtUserCallOneParam", &[0, JUNK | code]), 0);
}

/// 借来的 win32u.dll 没核过：分不清哪些答状态码，一律照旧
#[test]
fn unchecked_win32u_keeps_not_implemented() {
    let calls = calls();
    for name in ["NtUserRegisterClassExWOW", "NtUserCreateWindowEx", "NtGdiDdDDICheckOcclusion"] {
        assert_eq!(ask(&calls, name, &[]), NOT_IMPLEMENTED, "{name}");
    }
}

/// ntdll 的调用不归这里管：没做的照旧答状态码
#[test]
fn ntdll_calls_are_untouched() {
    let calls = checked();
    assert_eq!(ask(&calls, "NtCreateProfile", &[]), NOT_IMPLEMENTED);
}
