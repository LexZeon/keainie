// SPDX-License-Identifier: LGPL-2.1-or-later
//! 用户态回调（ADR 0229）：回答系统调用的时候回到程序那一侧执行一段代码，程序用 `NtCallbackReturn` 把状态和数据带回来，
//! 系统调用再接着回答。借来的 user32 靠它调窗口过程：建窗口、显示窗口、发消息时，win32u 那一侧要问程序（ADR 0225）。
//!
//! 和 `NtContinue` 一样（[`crate::resume`]），`NtCallbackReturn` 不回到调用的地方。处理时只记下带回去的东西；
//! 这次系统调用的几层在 Mac 那一侧都结束、什么也没拿着以后，线程再跳回开回调的那一层（x86_64 的 `Thread`）。
//! 所以开回调的人也不能拿着锁：回调里程序会再进系统调用。

use base_nt::Status;
use std::cell::Cell;

thread_local! {
    /// 回调里调了 `NtCallbackReturn`：带回去的状态、数据
    static RETURNING: Cell<Option<(u32, Vec<u8>)>> = const { Cell::new(None) };
    /// 现在开的回调算不算进 [`base_nt::window::CALLBACKS_MOST`]（[`uncounted`]）
    static UNCOUNTED: Cell<bool> = const { Cell::new(false) };
}

/// 在回答系统调用的时候开 `id` 号回调：从 ntdll.dll 的 `KiUserCallbackDispatcher` 开始执行，交给它 `arguments`，
/// 等程序带回状态和数据。不在回答系统调用、底座没有接 ntdll.dll 的回调入口、或者在 arm64 上，答 `STATUS_NOT_IMPLEMENTED`；
/// 程序的栈放不下、已经套到顶了（[`base_nt::window::CALLBACKS_MOST`]），答 `STATUS_STACK_OVERFLOW`。
/// 线程在回调里结束了（或者已经在结束），答 `STATUS_THREAD_IS_TERMINATING`：照常收尾、放掉拿着的东西，从这次系统调用回去，
/// 不要再开回调；最外面那次系统调用回答完线程才结束（ADR 0229 后来）。
///
/// 回调里程序会再进系统调用：叫这个以前要放掉所有的锁。
pub fn user_callback(id: u32, arguments: &[u8]) -> Result<(u32, Vec<u8>), Status> {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::call_back(id, arguments);
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (id, arguments);
        Err(Status::NOT_IMPLEMENTED)
    }
}

/// 这条线程现在有没有开着的回调。
pub fn active() -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::in_callback();
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// 这条线程开着的回调套到顶了（[`base_nt::window::CALLBACKS_MOST`]）：再开一个开不了
pub fn full() -> bool {
    #[cfg(target_arch = "x86_64")]
    return !UNCOUNTED.get() && crate::thread::callbacks_open() >= base_nt::window::CALLBACKS_MOST;
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// `work` 里开的回调不算进最多几个里（真 Windows 在程序那一侧直接调窗口过程、不经过系统的那几样）；回调里程序再进来的照样算
pub fn uncounted<R>(work: impl FnOnce() -> R) -> R {
    let before = UNCOUNTED.replace(true);
    let result = work();
    UNCOUNTED.set(before);
    result
}

/// 要开一个回调了：算不算。先记回「算」，回调里程序再进系统调用从头来；回来以后照原样放回去
#[cfg(target_arch = "x86_64")]
pub(crate) fn count_from_here() -> bool {
    !UNCOUNTED.replace(false)
}

/// 见 [`count_from_here`]
#[cfg(target_arch = "x86_64")]
pub(crate) fn counted_again(counted: bool) {
    UNCOUNTED.set(!counted);
}

/// 这条线程在回调里结束了自己（ExitThread），正一层层往回走（ADR 0232）：最外面那次系统调用回答完才真的结束，
/// 所以等消息的不能再等下去，做到哪里都马上回去
pub fn ending() -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::thread::ending();
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// `NtCallbackReturn`：这次系统调用回去时，带着 `status`、`data` 回到最里面那一层开回调的地方。
/// 没有开着的回调答 `STATUS_NO_CALLBACK_ACTIVE`，照常回去。
pub fn callback_return(status: u32, data: Vec<u8>) -> Status {
    if !active() {
        return Status::NO_CALLBACK_ACTIVE;
    }
    RETURNING.set(Some((status, data)));
    Status::SUCCESS
}

/// 拿走要带回去的；没有就是 None。在 Mac 那一侧用。
pub fn take_return() -> Option<(u32, Vec<u8>)> {
    RETURNING.take()
}
