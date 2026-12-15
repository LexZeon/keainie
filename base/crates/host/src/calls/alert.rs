// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按线程号等提醒的系统调用（ADR 0293）：NtWaitForAlertByThreadId、NtAlertThreadByThreadId。提醒本身在 [`base_nt::alert`]。
//! 没有公开文档，参数照 Wine 的 winternl.h（线索），答什么照真 Windows 的答案（`tools/nt-answers/q_alert.h`）。

use super::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 2 个参数：地址（只是个记号，不看）、超时（LARGE_INTEGER*，空的是一直等）。被提醒了答 STATUS_ALERTED，到时间答超时
    pub(super) fn wait_for_alert_by_thread_id(&self, a: &Arguments) -> Status {
        let until = match a.get(1) {
            0 => None,
            at => match self.memory.read_i64(at) {
                Some(value) => {
                    let instant = std::time::Instant::now();
                    Some(wait::left(value, now).map_or(instant, |left| instant + left))
                }
                None => return Status::ACCESS_VIOLATION,
            },
        };
        let Some(me) = base_nt::thread::Thread::current() else { return Status::NOT_IMPLEMENTED };
        if me.alert().wait(until) {
            Status::ALERTED
        } else {
            Status::TIMEOUT
        }
    }

    /// 1 个参数：线程号。这个进程里底座开的线程才找得到
    pub(super) fn alert_thread_by_thread_id(&self, a: &Arguments) -> Status {
        Self::alert_one(a.get(0))
    }

    fn alert_one(id: u64) -> Status {
        match base_nt::thread::Thread::by_id(id) {
            Some(thread) => {
                thread.alert().raise();
                Status::SUCCESS
            }
            None => Status::INVALID_CID,
        }
    }

    /// 一次提醒好几条（借来的 ntdll 的 WakeByAddressAll、RtlWakeAddressAll 用它）：参数照 Wine 的 winternl.h，线程号的表（每个 8 字节）、
    /// 几个，后两个不用。表读不了 C0000005；有找不到的照样提醒找得到的，答 STATUS_INVALID_CID（没问过真 Windows，照单个的）
    pub(super) fn alert_multiple_thread_by_thread_id(&self, a: &Arguments) -> Status {
        let count = a.get(1) as u32 as usize;
        let mut ids = vec![0u8; count * 8];
        if !self.memory.read(a.get(0), &mut ids) {
            return Status::ACCESS_VIOLATION;
        }
        let mut status = Status::SUCCESS;
        for id in ids.as_chunks::<8>().0 {
            if Self::alert_one(u64::from_le_bytes(*id)) != Status::SUCCESS {
                status = Status::INVALID_CID;
            }
        }
        status
    }
}
