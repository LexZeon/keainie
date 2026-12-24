// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键控事件（v5-23，里程碑 M6：借来的 ntdll 的一次初始化 RtlRunOnce 有人在等时，用句柄 0 的键控事件睡、叫醒；
//! 底座没有，等的人马上回来，把自己又挂进链里，ntdll 读到乱的地址崩了）。
//!
//! 没有公开文档，参数照 Wine 的 winternl.h 当线索：NtWaitForKeyedEvent、NtReleaseKeyedEvent 都是（句柄、键、能不能被提醒、超时）。
//! 答什么照真 Windows（`tools/nt-answers/q_keyed.h`）：
//! - 等和放要碰头：先等的睡到有人用同一个键放，先放的也睡到有人来等（`wait_then_release`、`release_then_wait`）；
//! - 键不一样不算（`other_key`）；两个人等同一个键，放一次只醒一个（`one_of_two`），先来的先醒；
//! - 到时间没碰上答 102（`release_nobody`、`wait_nobody`），超时 0 是马上看一眼；
//! - 句柄 0 是系统那一个，进程里谁都能用（`handle_zero`）。

use crate::Status;
use std::sync::{Mutex, PoisonError};

/// Wine 的 winternl.h：KEYEDEVENT_WAIT、KEYEDEVENT_WAKE、KEYEDEVENT_ALL_ACCESS
pub const KEYEDEVENT_WAIT: u32 = 0x1;
pub const KEYEDEVENT_WAKE: u32 = 0x2;
pub const KEYEDEVENT_ALL_ACCESS: u32 = 0x1F_0003;

/// 来的是等的还是放的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Wait,
    Release,
}

/// 来了以后：马上碰上了另一边，或者排着队（号码牌）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    Met,
    Queued(u64),
}

struct Entry {
    ticket: u64,
    key: u64,
    side: Side,
    met: bool,
}

#[derive(Default)]
struct Queue {
    entries: Vec<Entry>,
    next: u64,
}

/// 一个键控事件：排着队的等和放
#[derive(Default)]
pub struct Keyed {
    queue: Mutex<Queue>,
    pub(crate) security: crate::security::Secured,
}

impl Keyed {
    /// 键的最低位不许是 1（真 Windows 答什么看 `odd_key_*`）
    pub fn check_key(key: u64) -> Result<(), Status> {
        if key & 1 != 0 {
            return Err(Status::INVALID_PARAMETER_1);
        }
        Ok(())
    }

    /// 来一个：有同一个键、另一边、还没碰上的，和最早来的那个碰上；没有就排队
    pub fn arrive(&self, key: u64, side: Side) -> Arrival {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(other) = queue.entries.iter_mut().find(|e| e.key == key && e.side != side && !e.met) {
            other.met = true;
            return Arrival::Met;
        }
        queue.next += 1;
        let ticket = queue.next;
        queue.entries.push(Entry { ticket, key, side, met: false });
        Arrival::Queued(ticket)
    }

    /// 排着的这个碰上了没有；碰上了就出队
    pub fn met(&self, ticket: u64) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        match queue.entries.iter().position(|e| e.ticket == ticket) {
            Some(at) if queue.entries[at].met => {
                queue.entries.remove(at);
                true
            }
            Some(_) => false,
            // 不在队里：已经拿走了，只会是碰上了
            None => true,
        }
    }

    /// 不等了（到时间）：出队。答它到底碰上了没有（和别人同时到时，碰上的算数）
    pub fn give_up(&self, ticket: u64) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        match queue.entries.iter().position(|e| e.ticket == ticket) {
            Some(at) => queue.entries.remove(at).met,
            None => true,
        }
    }

    /// 还排着几个（测试用）
    pub fn queued(&self) -> usize {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner).entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_then_release_meets() {
        let keyed = Keyed::default();
        let Arrival::Queued(ticket) = keyed.arrive(8, Side::Wait) else { panic!("没人放就碰上了") };
        assert!(!keyed.met(ticket));
        assert_eq!(keyed.arrive(8, Side::Release), Arrival::Met);
        assert!(keyed.met(ticket));
        assert_eq!(keyed.queued(), 0);
    }

    #[test]
    fn release_then_wait_meets() {
        let keyed = Keyed::default();
        let Arrival::Queued(ticket) = keyed.arrive(8, Side::Release) else { panic!("没人等就碰上了") };
        assert_eq!(keyed.arrive(8, Side::Wait), Arrival::Met);
        assert!(keyed.met(ticket));
    }

    #[test]
    fn same_side_or_other_key_does_not_meet() {
        let keyed = Keyed::default();
        let Arrival::Queued(first) = keyed.arrive(8, Side::Wait) else { panic!() };
        assert!(matches!(keyed.arrive(8, Side::Wait), Arrival::Queued(_)));
        assert!(matches!(keyed.arrive(16, Side::Release), Arrival::Queued(_)));
        assert!(!keyed.met(first));
        // 先来的先醒，只醒一个
        assert_eq!(keyed.arrive(8, Side::Release), Arrival::Met);
        assert!(keyed.met(first));
        assert_eq!(keyed.queued(), 2);
    }

    #[test]
    fn give_up_leaves_the_queue_unless_met() {
        let keyed = Keyed::default();
        let Arrival::Queued(ticket) = keyed.arrive(8, Side::Release) else { panic!() };
        assert!(!keyed.give_up(ticket));
        assert_eq!(keyed.queued(), 0);
        // 走了以后来等的不会碰上它
        assert!(matches!(keyed.arrive(8, Side::Wait), Arrival::Queued(_)));
        let Arrival::Queued(late) = keyed.arrive(24, Side::Wait) else { panic!() };
        assert_eq!(keyed.arrive(24, Side::Release), Arrival::Met);
        assert!(keyed.give_up(late));
    }

    #[test]
    fn odd_key_is_refused() {
        assert_eq!(Keyed::check_key(9), Err(Status::INVALID_PARAMETER_1));
        assert_eq!(Keyed::check_key(8), Ok(()));
    }
}
