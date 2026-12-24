// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给线程排队的调用（文档「QueueUserAPC」「Asynchronous Procedure Calls」）：NtQueueApcThread、NtTestAlert，
//! 和能被叫醒的等待怎么跑排着的。队列、摆在栈上的样子在 [`base_nt::apc`]，跑一个在 [`crate::callback::run_apc`]。
//! 答什么照真 Windows 的答案（`tools/nt-answers/w_async.h`）。

use super::*;
use base_nt::apc::Apc;
use base_nt::thread::{Thread, THREAD_SET_CONTEXT};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 5 个参数：线程、函数、交给它的三个（Wine 的 winternl.h 是线索；文档「QueueUserAPC」：要 THREAD_SET_CONTEXT）。
    /// 结束了的线程答不成功（Window/apc_sleep 的 after_exit）；别的进程里的还做不了
    pub(super) fn queue_apc_thread(&self, a: &Arguments) -> Status {
        self.queue_apc(a.handle(0), Apc { function: a.get(1), arguments: [a.get(2), a.get(3), a.get(4)] })
    }

    /// 比 [`Self::queue_apc_thread`] 在线程后面多一个：预留的内存，或者几个标志（文档「QueueUserAPC2」的 QUEUE_USER_APC_FLAGS）。
    /// 只做不给的；「特殊的」（不等到能被叫醒就跑）还没做
    pub(super) fn queue_apc_thread_ex(&self, a: &Arguments) -> Status {
        if a.get(1) != 0 {
            return Status::NOT_IMPLEMENTED;
        }
        self.queue_apc(a.handle(0), Apc { function: a.get(2), arguments: [a.get(3), a.get(4), a.get(5)] })
    }

    /// 线程、预留的内存、标志、函数、三个参数（QueueUserAPC2 走它）
    pub(super) fn queue_apc_thread_ex2(&self, a: &Arguments) -> Status {
        if a.get(1) != 0 || a.get(2) as u32 != 0 {
            return Status::NOT_IMPLEMENTED;
        }
        self.queue_apc(a.handle(0), Apc { function: a.get(3), arguments: [a.get(4), a.get(5), a.get(6)] })
    }

    fn queue_apc(&self, thread: base_nt::handles::Handle, apc: Apc) -> Status {
        let thread = match base_nt::thread::target(&self.handles, thread, THREAD_SET_CONTEXT) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        if thread.exit_code().is_some() {
            return Status::UNSUCCESSFUL;
        }
        if thread.process() != base_nt::process::this_id() {
            return Status::NOT_IMPLEMENTED;
        }
        thread.apcs().push(apc);
        Status::SUCCESS
    }

    /// 没有参数：跑这条线程排着的，答 STATUS_SUCCESS（借来的 ntdll 从线程的入口、异常处理回去以前用）
    pub(super) fn test_alert(&self, _: &Arguments) -> Status {
        Self::run_apcs();
        Status::SUCCESS
    }

    /// 把排给这条线程的一个个跑完（跑的时候又排进来的也跑），答跑了没有。不能拿着锁叫
    pub(super) fn run_apcs() -> bool {
        let Some(me) = Thread::current() else { return false };
        let mut ran = false;
        while let Some(apc) = me.apcs().pop() {
            ran = true;
            // 跑不了（栈放不下、线程在里面结束了）：别的也不跑了，照常从这次系统调用回去
            if let Err(status) = crate::callback::run_apc(&apc) {
                if status != Status::THREAD_IS_TERMINATING {
                    eprintln!("底座：排给线程的调用没跑成，答 {:08X}", status.0);
                }
                break;
            }
        }
        ran
    }

    /// 能被叫醒的等待（`alertable` 是系统调用给的 BOOLEAN）每回先看一眼：有排着的就跑完，答 STATUS_USER_APC，等的东西好没好
    /// 都不看、超时是 0 也先跑（真 Windows 的 Window/apc_ready、apc_auto、apc_zero）
    pub(super) fn alerted(alertable: u64) -> Option<Status> {
        (alertable as u8 != 0 && Self::run_apcs()).then_some(Status::USER_APC)
    }

    /// 能被叫醒地睡（SleepEx 第二个参数是真）：排着的先跑，不管睡多久；睡着时排进来的叫得醒。
    /// 真到了时间答的和不能被叫醒的一样（[`Delay`]）
    pub(super) fn alertable_delay(delay: Delay) -> Status {
        let until = match delay {
            Delay::Yield => None,
            Delay::Sleep(time) => Some(std::time::Instant::now() + time),
        };
        let key = Thread::current().map(|me| me.apcs().key());
        loop {
            let seen = wait::generation();
            if let Some(status) = Self::alerted(1) {
                return status;
            }
            let Some(until) = until else {
                std::thread::yield_now();
                return Status::NO_YIELD_PERFORMED;
            };
            if std::time::Instant::now() >= until {
                return Status::SUCCESS;
            }
            wait::wait_for_change_on(seen, Some(until), key.as_slice());
        }
    }

    /// 睡着时除了 `keys` 还等排给这条线程的调用；`keys` 空的本来就什么变了都醒
    pub(super) fn with_apcs(alertable: u64, mut keys: Vec<usize>) -> Vec<usize> {
        if alertable as u8 != 0 && !keys.is_empty() {
            keys.extend(Thread::current().map(|me| me.apcs().key()));
        }
        keys
    }
}
