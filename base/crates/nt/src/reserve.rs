// SPDX-License-Identifier: LGPL-2.1-or-later
//! 预留（`NtAllocateReserveObject`）：先占好的一份内存，给完成端口放包（`NtSetIoCompletionEx`）、给线程排调用（`NtQueueApcThreadEx`）时用，
//! 内存不够也放得进去。底座放包、排队本来就不会因为内存不够失败，要照着做的只有看得见的规矩：一个预留一次只装一样，
//! 装着的被拿走（跑掉、端口关了）才能再用。
//!
//! 没有公开文档；参数照 Wine 的 winternl.h（LGPL，只取接口），行为照真 Windows 的答案（tools/nt-answers/q_dirs.h，题目名写在规则旁边）。

use crate::Status;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 对它能做的全部（NtAllocateReserveObject/io_completion 打开就是它）
pub const RESERVE_ALL_ACCESS: u32 = 0xF_0003;
/// 用它要的权限（NtSetIoCompletionEx/reserve_right_1 不行、reserve_right_2 行）
pub const RESERVE_USE: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 给线程排调用用的
    Apc,
    /// 给完成端口放包用的
    Packet,
}

impl Kind {
    /// 0 是排调用、1 是放包，别的 C000000D（NtAllocateReserveObject/kind_2）
    pub fn from_number(number: u32) -> Result<Kind, Status> {
        match number {
            0 => Ok(Kind::Apc),
            1 => Ok(Kind::Packet),
            _ => Err(Status::INVALID_PARAMETER),
        }
    }
    /// NtQueryObject 说的类型名（NtAllocateReserveObject/io_completion、/apc）
    pub fn name(self) -> &'static str {
        match self {
            Kind::Apc => "UserApcReserve",
            Kind::Packet => "IoCompletionReserve",
        }
    }
}

#[derive(Debug)]
pub struct Reserve {
    kind: Kind,
    busy: AtomicBool,
}

/// 预留装着一样东西。丢掉就空出来：包被拿走、调用开跑、端口或者线程没了
#[derive(Debug)]
pub struct InUse(Arc<Reserve>);

impl Drop for InUse {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

impl Reserve {
    pub fn new(kind: Kind) -> Reserve {
        Reserve { kind, busy: AtomicBool::new(false) }
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    /// 拿来装一样 `kind` 的：不是给它用的 C0000024（NtSetIoCompletionEx/apc_reserve、NtQueueApcThreadEx/io_reserve），
    /// 已经装着一样的 C00000F0（NtSetIoCompletionEx/reserve 的 again、NtQueueApcThreadEx/reserve 的 again）
    pub fn claim(self: &Arc<Self>, kind: Kind) -> Result<InUse, Status> {
        if self.kind != kind {
            return Err(Status::OBJECT_TYPE_MISMATCH);
        }
        match self.busy.swap(true, Ordering::AcqRel) {
            false => Ok(InUse(Arc::clone(self))),
            true => Err(Status::INVALID_PARAMETER_2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apc::{Apc, Queue};
    use crate::completion::{Packet, Port};

    #[test]
    fn a_reserve_holds_one_packet_at_a_time() {
        let reserve = Arc::new(Reserve::new(Kind::Packet));
        let packet = Packet { key: 1, value: 2, status: Status::SUCCESS, information: 4 };
        let port = Port::default();
        assert_eq!(reserve.claim(Kind::Apc).unwrap_err(), Status::OBJECT_TYPE_MISMATCH);
        port.post_with(packet, Some(reserve.claim(Kind::Packet).unwrap()));
        assert_eq!(reserve.claim(Kind::Packet).unwrap_err(), Status::INVALID_PARAMETER_2);
        assert_eq!(port.len(), 1);
        assert_eq!(port.take(1), [packet]);
        port.post_with(packet, Some(reserve.claim(Kind::Packet).unwrap()));
        // 端口没了，装在里头的包放开预留（NtSetIoCompletionEx/after_port_closed）
        drop(port);
        assert!(reserve.claim(Kind::Packet).is_ok());
    }

    /// 线程结束了、句柄还有人拿着（NtQueueApcThreadEx/reserve_thread_ended）：排着的不跑，预留放开；以后排给它的不收，也不占着预留
    #[test]
    fn a_thread_that_ended_lets_its_reserves_go() {
        let reserve = Arc::new(Reserve::new(Kind::Apc));
        let (thread, apc) = (crate::thread::Thread::new(0), Apc { function: 1, arguments: [2, 3, 4] });
        thread.started();
        assert!(thread.apcs().push_with(apc, Some(reserve.claim(Kind::Apc).unwrap())));
        thread.exit(7);
        assert!(thread.apcs().is_empty() && thread.apcs().pop().is_none());
        // 看退出码以后、排进去以前刚好结束的
        assert!(!thread.apcs().push_with(apc, Some(reserve.claim(Kind::Apc).unwrap())));
        assert!(thread.apcs().is_empty());
        assert!(reserve.claim(Kind::Apc).is_ok());
    }

    #[test]
    fn a_reserve_holds_one_call_at_a_time() {
        let reserve = Arc::new(Reserve::new(Kind::Apc));
        let (queue, apc) = (Queue::default(), Apc { function: 1, arguments: [2, 3, 4] });
        queue.push_with(apc, Some(reserve.claim(Kind::Apc).unwrap()));
        assert_eq!(reserve.claim(Kind::Apc).unwrap_err(), Status::INVALID_PARAMETER_2);
        assert_eq!(queue.pop(), Some(apc));
        assert!(reserve.claim(Kind::Apc).is_ok());
        assert_eq!(Kind::from_number(2), Err(Status::INVALID_PARAMETER));
    }
}
