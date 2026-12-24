// SPDX-License-Identifier: LGPL-2.1-or-later
//! 不重复的号：LUID（文档「AllocateLocallyUniqueId」）和按时间排的 UUID 的原料（文档「UuidCreateSequential」，
//! RFC 9562 的第 1 版 UUID）。答的样子照真 Windows（tools/nt-answers/q_calls.h 的 NtAllocateLocallyUniqueId、NtAllocateUuids）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// 上一次发到哪
static LUID: AtomicU64 = AtomicU64::new(0);

/// 发一个 LUID：一直往大走。文档只要这次开机以来不重；几个底座进程各发各的，所以拿系统时间（100 纳秒）当起点，
/// 不会撞上系统定好的那几个（到 0x3e7，文档「Well-known LUIDs」那一类）
pub fn next_luid(now: u64) -> u64 {
    let mut last = LUID.load(Ordering::Acquire);
    loop {
        let next = now.max(last + 1);
        match LUID.compare_exchange_weak(last, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return next,
            Err(now) => last = now,
        }
    }
}

/// 一次发多少个（100 纳秒一个）：真 Windows 一次给 1 毫秒（info_uuids 的 r=2710）
pub const RANGE: u32 = 10_000;
/// 从现在往前多少起：真 Windows 头一次给的比现在早一秒（info_uuids 的 gap）
const BACK: u64 = 10_000_000;

/// `NtAllocateUuids` 答的四样
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uuids {
    /// 从哪个时刻起（1601 年起的 100 纳秒，后面 [`RANGE`] 个都归它）
    pub time: u64,
    pub range: u32,
    /// 时钟序列
    pub sequence: u32,
    /// 节点号。不拿网卡的地址（那样每个 UUID 都带着这台机器是谁）：照 RFC 9562 第 6.10 节用随机数，头一个字节最低位设 1
    pub node: [u8; 6],
}

static UUIDS: Mutex<Option<Uuids>> = Mutex::new(None);

/// 取一段：两次取的不会重叠，时间回头了也接着往后发；时钟序列和节点号这个进程里不变（`two` 的 seq_same）
pub fn take(now: u64, random: impl FnOnce() -> u64) -> Uuids {
    let mut last = UUIDS.lock().unwrap_or_else(PoisonError::into_inner);
    let from = now.saturating_sub(BACK);
    let next = match *last {
        Some(last) => Uuids { time: from.max(last.time + u64::from(RANGE)), ..last },
        None => {
            let random = random().to_le_bytes();
            let sequence = u32::from(u16::from_le_bytes([random[6], random[7]]) & 0x3fff);
            let mut node = [0; 6];
            node.copy_from_slice(&random[..6]);
            node[0] |= 1;
            Uuids { time: from, range: RANGE, sequence, node }
        }
    };
    *last = Some(next);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luids_never_go_back() {
        let first = next_luid(5_000);
        let second = next_luid(1);
        assert!(first >= 5_000 && second > first);
    }

    /// 一段 1 毫秒，接连取的接着往后，时间回头也不重；节点号不是哪块网卡的
    #[test]
    fn uuid_ranges_do_not_overlap() {
        let now = 0x1dc_0000_0000_0000;
        let first = take(now, || 0x1234_5678_9abc_def0);
        let second = take(now - 77, || unreachable!());
        assert_eq!(first.time, now - 10_000_000);
        assert!(second.time >= first.time + u64::from(first.range));
        assert_eq!((first.sequence, first.node), (second.sequence, second.node));
        assert_eq!(first.node[0] & 1, 1);
        assert!(take(now + 20_000_000, || unreachable!()).time >= now + 10_000_000);
    }
}
