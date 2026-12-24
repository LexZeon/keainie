// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给线程排队的调用（文档「Asynchronous Procedure Calls」「QueueUserAPC」）：别的线程（或者自己）把一个函数排给一条线程，
//! 那条线程能被叫醒地等着时（SleepEx、WaitForSingleObjectEx、MsgWaitForMultipleObjectsEx 带 MWMO_ALERTABLE……）按先后一个个跑，
//! 都跑完那次等待答 STATUS_USER_APC；还没开跑的线程先跑排着的再进入口。答什么照真 Windows 的答案（`tools/nt-answers/w_async.h`）。
//!
//! 排队的一方先放进去再说「变了」（[`wait::changed_at`]），等的一方先记下代数再看队列（[`wait::generation`]）：不会漏。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::context::{Segments, SIZE};
use crate::{wait, Status};

/// 排着的一个：NtQueueApcThread 给的函数和三个参数（QueueUserAPC 给的是 kernelbase 自己的一个函数，再由它调程序的）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Apc {
    pub function: u64,
    pub arguments: [u64; 3],
}

/// 一条线程排着的
#[derive(Debug, Default)]
pub struct Queue {
    waiting: Mutex<VecDeque<Apc>>,
    /// 排着几个：每次能被叫醒的等待都要看一眼，不拿锁
    count: AtomicUsize,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, VecDeque<Apc>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 排在最后，叫醒正在能被叫醒地等着的这条线程
    pub fn push(&self, apc: Apc) {
        let mut waiting = self.lock();
        waiting.push_back(apc);
        self.count.store(waiting.len(), Ordering::Release);
        drop(waiting);
        wait::changed_at(self.key());
    }

    /// 拿走最前面的
    pub fn pop(&self) -> Option<Apc> {
        if self.is_empty() {
            return None;
        }
        let mut waiting = self.lock();
        let first = waiting.pop_front();
        self.count.store(waiting.len(), Ordering::Release);
        first
    }

    pub fn is_empty(&self) -> bool {
        self.count.load(Ordering::Acquire) == 0
    }

    /// 睡着时等它变用的记号（[`wait::key_of`]）
    pub fn key(&self) -> usize {
        wait::key_of(self)
    }
}

/// 摆给 `KiUserApcDispatcher` 的一整块多大：CONTEXT、CONTEXT_EX（0x4d0）、接着执行用的参数（0x4f0）、机器帧（0x530），
/// 位置照 Wine 的 `dlls/ntdll/unix/signal_x86_64.c` 的 `struct apc_stack_layout`（只用了位置：借来的 ntdll 从这些地方取）
pub const FRAME_SIZE: usize = 0x560;
const CONTINUE_ARGUMENT: usize = 0x4f0;
const MACHINE_FRAME: usize = 0x530;
/// CONTEXT 里（winnt.h）rbx、rsi、rdi、r12～r15 在哪
const KEPT: [usize; 7] = [0x90, 0xa8, 0xb0, 0xd8, 0xe0, 0xe8, 0xf0];
/// 文档没有公开的 KCONTINUE_ARGUMENT：种类 KCONTINUE_RESUME，标志是「回去以前再看看还有没有排着的」和「有就接着跑」（Wine 的 winternl.h）
const KCONTINUE_RESUME: u32 = 1;
const TEST_ALERT_AND_DELIVER: u32 = 3;

/// 跑 `apc` 时摆在程序栈上的一整块：开头是回去时的寄存器（`rip`、`rsp` 是系统调用回到的地方，答的是 STATUS_USER_APC），
/// 前四格（P1Home～P4Home）是三个参数和函数。`kept` 是进系统调用时的 rbx、rsi、rdi、r12～r15：函数里抛出来的异常往外找谁接时，
/// 借来的 `KiUserApcDispatcher` 的展开说明从这里取（Window/apc_throw）
pub fn frame(apc: &Apc, rip: u64, rsp: u64, rbp: u64, kept: [u64; 7], segments: Segments) -> [u8; FRAME_SIZE] {
    let mut frame = [0u8; FRAME_SIZE];
    let context = crate::context::at_call(rip, rsp, rbp, segments);
    frame[..SIZE].copy_from_slice(&context);
    let mut put = |at: usize, value: u64| frame[at..at + 8].copy_from_slice(&value.to_le_bytes());
    for (i, value) in apc.arguments.into_iter().chain([apc.function]).enumerate() {
        put(i * 8, value);
    }
    for (at, value) in KEPT.into_iter().zip(kept) {
        put(at, value);
    }
    put(crate::context::RAX, u64::from(Status::USER_APC.0));
    put(CONTINUE_ARGUMENT, u64::from(TEST_ALERT_AND_DELIVER) << 32 | u64::from(KCONTINUE_RESUME));
    put(MACHINE_FRAME, rip);
    put(MACHINE_FRAME + 0x18, rsp);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(n: u64) -> Apc {
        Apc { function: n, arguments: [n + 1, n + 2, n + 3] }
    }

    #[test]
    fn they_come_out_in_order() {
        let queue = Queue::default();
        assert!(queue.is_empty() && queue.pop().is_none());
        for n in [10, 20, 30] {
            queue.push(one(n));
        }
        assert!(!queue.is_empty());
        assert_eq!(
            (queue.pop(), queue.pop(), queue.pop(), queue.pop()),
            (Some(one(10)), Some(one(20)), Some(one(30)), None)
        );
        assert!(queue.is_empty());
    }

    /// 排进去的叫醒正等着的
    #[test]
    fn queueing_wakes_the_waiting_thread() {
        let queue = std::sync::Arc::new(Queue::default());
        let theirs = queue.clone();
        let waiter = std::thread::spawn(move || loop {
            let seen = wait::generation();
            if let Some(apc) = theirs.pop() {
                return apc;
            }
            wait::wait_for_change_on(seen, None, &[theirs.key()]);
        });
        std::thread::sleep(std::time::Duration::from_millis(20));
        queue.push(one(7));
        assert_eq!(waiter.join().unwrap(), one(7));
    }

    /// 放进去以后一定说一声变了：别的测试也在说，所以多试几回
    #[test]
    fn queueing_always_announces_itself() {
        let queue = Queue::default();
        for n in 0..200 {
            let seen = wait::generation();
            queue.push(one(n));
            assert_ne!(wait::generation(), seen);
        }
    }

    #[test]
    fn the_frame_carries_the_call_and_the_way_back() {
        let segments = Segments { cs: 0x2b, ds: 0, es: 0, fs: 0, gs: 0, ss: 0x23 };
        let frame = frame(&one(0x100), 0x7000, 0x8000, 0x9000, [1, 2, 3, 4, 5, 6, 7], segments);
        let at = |at: usize| u64::from_le_bytes(frame[at..at + 8].try_into().unwrap());
        assert_eq!([at(0), at(8), at(0x10), at(0x18)], [0x101, 0x102, 0x103, 0x100]);
        assert_eq!(at(crate::context::RAX), 0xc0);
        assert_eq!([at(0x90), at(0xa0), at(0xa8), at(0xb0), at(0xd8), at(0xf0)], [1, 0x9000, 2, 3, 4, 7]);
        assert_eq!((at(MACHINE_FRAME), at(MACHINE_FRAME + 0x18)), (0x7000, 0x8000));
        let context: [u8; SIZE] = frame[..SIZE].try_into().unwrap();
        assert_eq!((crate::context::rip_of(&context), crate::context::rsp_of(&context)), (0x7000, 0x8000));
    }
}
