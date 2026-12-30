// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给线程排队的调用（文档「Asynchronous Procedure Calls」「QueueUserAPC」）：别的线程（或者自己）把一个函数排给一条线程，
//! 那条线程能被叫醒地等着时（SleepEx、WaitForSingleObjectEx、MsgWaitForMultipleObjectsEx 带 MWMO_ALERTABLE……）按先后一个个跑，
//! 都跑完那次等待答 STATUS_USER_APC；还没开跑的线程先跑排着的再进入口。答什么照真 Windows 的答案（`tools/nt-answers/w_async.h`）。
//!
//! 排队的一方先放进去再说「变了」（[`wait::changed_at`]），等的一方先记下代数再看队列（[`wait::generation`]）：不会漏。

use crate::timer::Alarm;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime};

use crate::context::{rip_of, rsp_of, RIP, RSP, SIZE};
use crate::reserve::InUse;
use crate::wait;

/// 排着的一个：NtQueueApcThread 给的函数和三个参数（QueueUserAPC 给的是 kernelbase 自己的一个函数，再由它调程序的）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Apc {
    pub function: u64,
    pub arguments: [u64; 3],
}

/// 一条线程排着的
#[derive(Debug, Default)]
pub struct Queue {
    waiting: Mutex<Waiting>,
    /// 排着几个：每次能被叫醒的等待都要看一眼，不拿锁
    count: AtomicUsize,
}

#[derive(Debug, Default)]
struct Waiting {
    /// 带着的是装它的预留（[`crate::reserve`]），拿走时放开
    calls: VecDeque<(Apc, bool, Option<InUse>, usize)>,
    timers: Vec<Alarm>,
    /// 线程结束了，不再收
    closed: bool,
}

impl Waiting {
    /// 文档「SetWaitableTimer」：同一计时器最多排一个。普通调用进队前也结算，保留先后次序。
    fn expire(&mut self) {
        if self.timers.is_empty() {
            return;
        }
        let now = Instant::now();
        let wall = SystemTime::now();
        self.timers.sort_unstable_by_key(Alarm::due);
        for alarm in &mut self.timers {
            if let Some(apc) = alarm.expire(now, wall) {
                let key = alarm.key();
                if !self.calls.iter().any(|entry| entry.3 == key) {
                    self.calls.push_back((apc, false, None, key));
                }
            }
        }
    }
}

impl Queue {
    /// 没设带完成例程的计时器时，仍然只读原来的计数。
    fn publish(&self, waiting: &Waiting) {
        self.count.store(if waiting.timers.is_empty() { waiting.calls.len() } else { usize::MAX }, Ordering::Release);
    }

    pub(crate) fn arm(&self, alarm: Alarm) -> bool {
        let mut waiting = self.lock();
        if waiting.closed {
            return false;
        }
        waiting.timers.push(alarm);
        self.publish(&waiting);
        true
    }

    pub(crate) fn withdraw(&self, key: usize) {
        let mut waiting = self.lock();
        waiting.timers.retain(|alarm| alarm.key() != key);
        waiting.calls.retain(|entry| entry.3 != key);
        self.publish(&waiting);
    }

    /// 有调用要跑吗，下一回最晚何时醒。只在可警醒的等待里问。
    #[inline]
    pub fn check(&self) -> (bool, Option<Instant>) {
        match self.count.load(Ordering::Acquire) {
            usize::MAX => self.check_timers(),
            count => (count != 0, None),
        }
    }

    #[cold]
    fn check_timers(&self) -> (bool, Option<Instant>) {
        let mut waiting = self.lock();
        waiting.expire();
        (!waiting.calls.is_empty(), waiting.timers.iter().filter_map(Alarm::due).min())
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 排在最后，叫醒正在能被叫醒地等着的这条线程。线程结束了的没有谁来跑，扔掉
    pub fn push(&self, apc: Apc) {
        self.push_with(apc, None);
    }

    /// 同上，装在一个预留里。答收没收：线程结束了的不收，预留放开（NtQueueApcThreadEx/reserve_to_ended）
    pub fn push_with(&self, apc: Apc, reserve: Option<InUse>) -> bool {
        self.push_user(apc, false, reserve)
    }

    /// 文档「QUEUE_USER_APC_FLAGS」：还可以要求把被打断的寄存器交给函数。
    pub fn push_user(&self, apc: Apc, data: bool, reserve: Option<InUse>) -> bool {
        let mut waiting = self.lock();
        if waiting.closed {
            return false;
        }
        waiting.expire();
        waiting.calls.push_back((apc, data, reserve, 0));
        self.publish(&waiting);
        drop(waiting);
        wait::changed_at(self.key());
        true
    }

    /// 线程结束了：排着的一个也不跑，装着它们的预留放开，以后也不再收
    /// （NtQueueApcThreadEx/reserve_thread_ended：句柄还开着，预留已经能再用）
    pub fn close(&self) {
        let mut waiting = self.lock();
        waiting.closed = true;
        waiting.calls.clear();
        let timers = std::mem::take(&mut waiting.timers);
        self.count.store(0, Ordering::Release);
        drop(waiting);
        for timer in timers {
            timer.thread_gone();
        }
    }

    /// 拿走最前面的
    pub fn pop(&self) -> Option<Apc> {
        self.pop_user().map(|(apc, _)| apc)
    }

    pub fn pop_user(&self) -> Option<(Apc, bool)> {
        if self.is_empty() {
            return None;
        }
        let mut waiting = self.lock();
        let (apc, data, _, key) = waiting.calls.pop_front()?;
        if key != 0 {
            waiting.timers.retain(|timer| timer.key() != key || timer.due().is_some());
        }
        self.publish(&waiting);
        Some((apc, data))
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        !self.check().0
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
/// 回去时的栈顶下面空着的：系统调用的入口（host 的 entry.rs）在那里压着返回地址和 rbp，别的线程这时来读这条线程的寄存器要看
const GAP: u64 = 0x10;
/// 文档没有公开的 KCONTINUE_ARGUMENT：种类 KCONTINUE_RESUME，标志是「回去以前再看看还有没有排着的」和「有就接着跑」（Wine 的 winternl.h）
const KCONTINUE_RESUME: u32 = 1;
const TEST_ALERT_AND_DELIVER: u32 = 3;

/// 照 `back` 回程序以前先跑一个：那一整块摆在程序栈上哪里——回去时的栈顶下面（CONTEXT 要 16 字节对齐）。
/// 跑完一个再跑下一个时回去的地方没变，所以都摆在同一个地方，排着多少个也不越摆越低。放不下是 None
pub fn place(back: &[u8; SIZE]) -> Option<u64> {
    Some(rsp_of(back).checked_sub(FRAME_SIZE as u64 + GAP)? & !15)
}

/// 跑 `apc` 时摆的那一整块：开头是跑完以后照着接着执行的寄存器 `back`（系统调用回去时的、NtContinue 给的），只有前四格
/// （P1Home～P4Home，本来就是留给被调的函数存参数的）换成三个参数和函数。函数里抛出来的异常往外找谁接时
/// （真 Windows 上外面接得住，该留着的寄存器都在，2025 上问过），借来的 `KiUserApcDispatcher` 的展开说明也从这一份里取寄存器
pub fn frame(apc: &Apc, back: &[u8; SIZE]) -> [u8; FRAME_SIZE] {
    let mut frame = [0u8; FRAME_SIZE];
    frame[..SIZE].copy_from_slice(back);
    let mut put = |at: usize, value: u64| frame[at..at + 8].copy_from_slice(&value.to_le_bytes());
    for (i, value) in apc.arguments.into_iter().chain([apc.function]).enumerate() {
        put(i * 8, value);
    }
    put(CONTINUE_ARGUMENT, u64::from(TEST_ALERT_AND_DELIVER) << 32 | u64::from(KCONTINUE_RESUME));
    put(MACHINE_FRAME, rip_of(back));
    put(MACHINE_FRAME + 0x18, rsp_of(back));
    frame
}

/// 文档「QUEUE_USER_APC_FLAGS」的 APC_CALLBACK_DATA。Wine 的 kernelbase/thread.c 里 call_user_apc
/// 把第二个参数交给程序。把四格放在 Wine 的 KCONTINUE_ARGUMENT 和机器帧之间，ContextRecord 指着栈上的原现场。
/// 特殊调用结束不能顺带跑普通队列（文档「QueueUserAPC2」）。
pub fn user_frame(apc: &Apc, back: &[u8; SIZE], at: u64, data: bool, special: bool) -> [u8; FRAME_SIZE] {
    let mut bytes = frame(apc, back);
    if special {
        bytes[CONTINUE_ARGUMENT + 4..CONTINUE_ARGUMENT + 8].fill(0);
    }
    if data {
        const DATA: usize = MACHINE_FRAME - 32;
        bytes[8..16].copy_from_slice(&at.wrapping_add(DATA as u64).to_le_bytes());
        bytes[DATA..DATA + 8].copy_from_slice(&apc.arguments[1].to_le_bytes());
        bytes[DATA + 8..DATA + 16].copy_from_slice(&at.to_le_bytes());
    }
    bytes
}

/// 开始跑时的寄存器：从 `dispatcher` 起，栈顶是摆好的那一整块（`place`），别的和 `back` 一样——该留着的寄存器、
/// 浮点的控制字，函数进去时和系统调用那一刻的一样
pub fn start(back: &[u8; SIZE], dispatcher: u64, place: u64) -> [u8; SIZE] {
    let mut start = *back;
    start[RIP..RIP + 8].copy_from_slice(&dispatcher.to_le_bytes());
    start[RSP..RSP + 8].copy_from_slice(&place.to_le_bytes());
    start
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

    /// 每一格都不一样的一份寄存器，回到 `rip`、`rsp`
    fn back(rip: u64, rsp: u64) -> [u8; SIZE] {
        let mut back = std::array::from_fn(|i| (i / 8) as u8 ^ (i as u8).rotate_left(3));
        back[RIP..RIP + 8].copy_from_slice(&rip.to_le_bytes());
        back[RSP..RSP + 8].copy_from_slice(&rsp.to_le_bytes());
        back
    }

    #[test]
    fn the_frame_carries_the_call_and_the_way_back() {
        let back = back(0x7000, 0x8008);
        let frame = frame(&one(0x100), &back);
        let at = |at: usize| u64::from_le_bytes(frame[at..at + 8].try_into().unwrap());
        assert_eq!([at(0), at(8), at(0x10), at(0x18)], [0x101, 0x102, 0x103, 0x100]);
        assert_eq!((at(MACHINE_FRAME), at(MACHINE_FRAME + 0x18)), (0x7000, 0x8008));
        assert_eq!(at(CONTINUE_ARGUMENT), 3 << 32 | 1);
        // 前四格以外，回去时的寄存器一个字节也不差：整数的、浮点的都在里面
        assert!(frame[0x20..SIZE] == back[0x20..]);
    }

    // 文档「QUEUE_USER_APC_FLAGS」：参数和现场都在程序自己的栈上，普通队列不跟着跑。
    #[test]
    fn special_callback_data_points_back_into_the_frame() {
        let back = back(0x7000, 0x8008);
        let at = place(&back).unwrap();
        let apc = one(10);
        let bytes = user_frame(&apc, &back, at, true, true);
        let word = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let data = (word(8) - at) as usize;
        assert_eq!((word(data), word(data + 8), word(data + 16), word(data + 24)), (12, at, 0, 0));
        assert_eq!(word(CONTINUE_ARGUMENT) >> 32, 0);
        assert_eq!(word(MACHINE_FRAME), 0x7000);
        assert_eq!(user_frame(&apc, &back, at, false, false), frame(&apc, &back));
    }

    /// 只换了从哪起、栈顶在哪
    #[test]
    fn it_starts_with_the_registers_it_goes_back_to() {
        let back = back(0x7000, 0x8008);
        let start = start(&back, 0x1234_5678, 0x7a00);
        assert_eq!((rip_of(&start), rsp_of(&start)), (0x1234_5678, 0x7a00));
        let differ: Vec<usize> = (0..SIZE).filter(|&i| start[i] != back[i]).collect();
        assert!(differ.iter().all(|i| (RIP..RIP + 8).contains(i) || (RSP..RSP + 8).contains(i)), "{differ:x?}");
    }

    /// 在回去时的栈顶下面，不盖紧挨着的两格（入口压的返回地址、rbp），按 16 对齐；放不下的说放不下
    #[test]
    fn the_frame_goes_below_the_stack_it_goes_back_to() {
        for rsp in [0x8000u64, 0x8008, 0x8001] {
            let place = place(&back(1, rsp)).unwrap();
            assert_eq!(place % 16, 0);
            assert!(
                place + FRAME_SIZE as u64 <= rsp - 0x10 && place + FRAME_SIZE as u64 + 0x20 > rsp,
                "{rsp:x} {place:x}"
            );
        }
        assert_eq!(place(&back(1, 0x500)), None);
    }
}
