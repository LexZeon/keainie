// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给线程排队的调用（文档「QueueUserAPC」「Asynchronous Procedure Calls」）：NtQueueApcThread、NtTestAlert，
//! 和能被叫醒的等待怎么跑排着的。队列、摆在栈上的样子在 [`base_nt::apc`]。答什么照真 Windows 的答案（`tools/nt-answers/w_async.h`）。
//!
//! 这里一个也不跑，只记下「回程序以前先跑」（[`AfterCall::apcs`]）：等这次系统调用答完、手里什么也没拿着了，线程才去跑（x86_64 的
//! `Thread`）。文档「Asynchronous Procedure Calls」：排着的在线程自己身上执行；函数里抛异常、`longjmp` 跳出去就再也不回来，
//! 要是在等待里头跑，等待手里的东西就永远放不掉。
//!
//! 还差一样：函数跳出去时后面还排着别的，真 Windows（2025 上问过）在回到接住的人以前就把它们跑了；借来的 ntdll 展开时不说，
//! 这里要到下一次能被叫醒的等待才跑。

use super::*;
use base_nt::apc::Apc;
use base_nt::thread::{Thread, THREAD_SET_CONTEXT};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 5 个参数：线程、函数、交给它的三个（Wine 的 winternl.h 是线索；文档「QueueUserAPC」：要 THREAD_SET_CONTEXT）。
    /// 结束了的线程答不成功（Window/apc_sleep 的 after_exit）；别的进程里的到那边去排（[`Calls::run_on_another`]）
    pub(super) fn queue_apc_thread(&self, a: &Arguments) -> Status {
        self.queue_apc(a.handle(0), 0, Apc { function: a.get(1), arguments: [a.get(2), a.get(3), a.get(4)] })
    }

    /// 比 [`Self::queue_apc_thread`] 在线程后面多一个：预留的内存，或者几个标志（文档「QueueUserAPC2」的 QUEUE_USER_APC_FLAGS）。
    /// 只做不给的；「特殊的」（不等到能被叫醒就跑）、别的进程里的还没做
    pub(super) fn queue_apc_thread_ex(&self, a: &Arguments) -> Status {
        // 1 不是句柄，是「马上打断它跑」（Wine 的 winternl.h 里 QueueUserAPC2 的特殊调用走的那个数），没做
        if a.get(1) == 1 {
            return Status::NOT_IMPLEMENTED;
        }
        self.queue_apc(a.handle(0), a.handle(1), Apc { function: a.get(2), arguments: [a.get(3), a.get(4), a.get(5)] })
    }

    /// 线程、预留的内存、标志、函数、三个参数（QueueUserAPC2 走它）
    pub(super) fn queue_apc_thread_ex2(&self, a: &Arguments) -> Status {
        if a.get(2) as u32 != 0 {
            return Status::NOT_IMPLEMENTED;
        }
        self.queue_apc(a.handle(0), a.handle(1), Apc { function: a.get(3), arguments: [a.get(4), a.get(5), a.get(6)] })
    }

    /// `reserve` 是装它的预留（[`base_nt::reserve`]），0 是没给（NtQueueApcThreadEx/reserve、/io_reserve、/bad_reserve）。
    /// 先看预留再看线程结束了没有（/busy_reserve_to_ended）
    fn queue_apc(&self, thread: Handle, reserve: Handle, apc: Apc) -> Status {
        let thread = match base_nt::thread::target(&self.handles, thread, THREAD_SET_CONTEXT) {
            Ok(thread) => thread,
            Err(status) => return status,
        };
        let held = match reserve {
            0 => None,
            handle => match self.claim(handle, base_nt::reserve::Kind::Apc) {
                Ok(held) => Some(held),
                Err(status) => return status,
            },
        };
        if thread.exit_code().is_some() {
            return Status::UNSUCCESSFUL;
        }
        if thread.process() != base_nt::process::this_id() {
            return Status::NOT_IMPLEMENTED;
        }
        // 刚看完就结束了的，队列自己不收
        match thread.apcs().push_with(apc, held) {
            true => Status::SUCCESS,
            false => Status::UNSUCCESSFUL,
        }
    }

    /// 没有参数：跑这条线程排着的，答 STATUS_SUCCESS（借来的 ntdll 从线程的入口、异常处理回去以前用）
    pub(super) fn test_alert(&self, _: &Arguments) -> Status {
        Self::run_apcs();
        Status::SUCCESS
    }

    /// 有排给这条线程的，这次系统调用答完、回程序以前把它们一个个跑完（跑的时候又排进来的也跑）；答有没有
    pub(super) fn run_apcs() -> bool {
        let waiting = Thread::current().is_some_and(|me| !me.apcs().is_empty());
        if waiting {
            AFTER_CALL.set(AfterCall { apcs: true, ..AFTER_CALL.get() });
        }
        waiting
    }

    /// 能被叫醒的等待（`alertable` 是系统调用给的 BOOLEAN）每回先看一眼：有排着的就不等了，答 STATUS_USER_APC，回去以前跑它们。
    /// 等的东西好没好都不看、超时是 0 也先跑（真 Windows 的 Window/apc_ready、apc_auto、apc_zero）
    pub(super) fn alerted(alertable: bool) -> Option<Status> {
        (alertable && Self::run_apcs()).then_some(Status::USER_APC)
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
            if let Some(status) = Self::alerted(true) {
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
    pub(super) fn with_apcs(alertable: bool, mut keys: Vec<usize>) -> Vec<usize> {
        if alertable && !keys.is_empty() {
            keys.extend(Thread::current().map(|me| me.apcs().key()));
        }
        keys
    }
}
