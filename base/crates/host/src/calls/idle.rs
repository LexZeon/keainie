// SPDX-License-Identifier: LGPL-2.1-or-later
//! 等一个程序头一回闲下来（`NtUserWaitForInputIdle`，规矩在 [`base_nt::idle`]，真 Windows 的答案 tools/nt-answers/firefox/idle.c）。
//!
//! 问的是哪个进程就交到那边、用同一个处理函数等（ADR 0317），到时间也在那边算；这边等的时候别人发给这条线程的消息照样做（`sent`），
//! 投递的、排给它的 APC 不做（`apc`）。问自己也走这条路：开一条连接连自己。
//!
//! 和真 Windows 不一样的：等得比半秒长、又没等到的，真 Windows 会多等到半秒。

use super::*;
use base_nt::process::Process;
use base_nt::remote::Kind;
use std::time::{Duration, Instant};

pub(super) const NAME: &str = "NtUserWaitForInputIdle";
/// 交到那边时参数是什么样（[`abroad::arrives`] 照它核对）
pub(super) const SHAPE: &[Kind] = &[Kind::Value; 3];

/// 文档「WaitForInputIdle」的返回值
const DONE: Status = Status(0);
const WAIT_TIMEOUT: Status = Status(258);
const WAIT_FAILED: Status = Status(u32::MAX);
const INFINITE: u32 = u32::MAX;
/// 文档「PeekMessageW」：不让等着它闲下来的（WaitForInputIdle）往下走
pub(super) const PM_NOYIELD: u32 = 0x2;
/// 文档「System Error Codes」
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_GUI_PROCESS: u32 = 1471;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 这个进程闲下来过没有
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn idle(&self) -> &base_nt::idle::Idle {
        &self.idle
    }

    /// PeekMessage 看了一次：看没看到消息，`flags` 是它的 wRemoveMsg
    pub(super) fn looked_for_message(
        &self,
        queues: &mut std::collections::HashMap<u64, base_nt::queue::Queue>,
        found: bool,
        flags: u32,
        now: u64,
    ) {
        // 闲过一次的不用再数
        if self.idle.is_reached() {
            return;
        }
        let me = Self::thread_id();
        let Some(queue) = queues.get_mut(&me) else { return };
        if found {
            queue.spin.found();
        } else if flags & PM_NOYIELD == 0 && queue.spin.missed(now, self.idle.is_main(me)) {
            self.idle.reach();
        }
    }

    /// `NtUserWaitForInputIdle(进程, 毫秒, 没用上)`：等到了、等的时候它结束了答 0（`exit`），到时间答 258；控制台程序答 -1、
    /// 错误码 1471（`console`）；问以前就结束了的答 -1、错误码不动（`dead`）；句柄不对、没有查询的权限答 -1、错误码 6（`rights_*`）
    pub(super) fn wait_for_input_idle(&self, a: &Arguments) -> Status {
        const QUERY: u32 = process::PROCESS_QUERY_INFORMATION | process::PROCESS_QUERY_LIMITED_INFORMATION;
        let milliseconds = a.get(1) as u32;
        let longest = (milliseconds != INFINITE).then(|| Duration::from_millis(milliseconds.into()));
        if abroad::is_for_another() {
            if !self.idle.has_windows() {
                self.set_last_error(ERROR_NOT_GUI_PROCESS);
                return WAIT_FAILED;
            }
            let done = self.idle.wait(longest.map(|longest| Instant::now() + longest));
            return if done { DONE } else { WAIT_TIMEOUT };
        }
        let id = match process::which(&self.handles, a.handle(0), QUERY) {
            Ok(Some(other)) if other.exit_code().is_some() => return WAIT_FAILED,
            Ok(other) => other.map_or_else(process::this_id, |other| other.id()),
            Err(_) => {
                self.set_last_error(ERROR_INVALID_HANDLE);
                return WAIT_FAILED;
            }
        };
        // 控制台程序问自己，闲过以后答 -1、错误码不动（selfidle.c 的 idled、gone）；闲以前和别人问一样
        if id == process::this_id() && !self.idle.has_windows() && self.idle.is_reached() {
            return WAIT_FAILED;
        }
        let values = [base_nt::handles::CURRENT_PROCESS as u64, milliseconds.into(), 0];
        let patience = longest.map(|longest| (0, longest));
        // 从程序看到的进程号换回 Mac 的（[`process::this_id`]）
        match self.do_abroad(process::mac_from_id(id), NAME, SHAPE, &values, patience) {
            Ok(outcome) => {
                if let Some(code) = outcome.error {
                    self.set_last_error(code);
                }
                outcome.status
            }
            Err(Status::PROCESS_IS_TERMINATING) => DONE,
            Err(Status::TIMEOUT) => WAIT_TIMEOUT,
            Err(_) => {
                self.not_done(NAME, 0, Some("问不到那个进程"));
                WAIT_FAILED
            }
        }
    }
}
