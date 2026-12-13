// SPDX-License-Identifier: LGPL-2.1-or-later
//! 查进程、查系统、查时间：`NtQueryInformationProcess`、`NtQuerySystemInformation`、`NtQuerySystemTime`（ADR 0149）。
//!
//! 文档写着「保留」的格子，装什么照真 Windows 上量出来的填（tools/nt-answers/q_info.h 的 `*_fields`、`*_layout`）。

use crate::handles::{Handle, Handles};
use crate::process::{check_is_this, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION};
use crate::{Host, Object, Status};
use std::time::{SystemTime, UNIX_EPOCH};

/// 文档「FILETIME structure」：从 1601 年 1 月 1 日（UTC）起的 100 纳秒数。1601 年到 1970 年是 11644473600 秒。
pub fn system_time(now: SystemTime) -> u64 {
    const FROM_1601: u64 = 11_644_473_600 * 10_000_000;
    match now.duration_since(UNIX_EPOCH) {
        Ok(after) => FROM_1601 + (after.as_nanos() / 100) as u64,
        Err(before) => FROM_1601.saturating_sub((before.duration().as_nanos() / 100) as u64),
    }
}

/// 这台机器。Windows 程序看到的页大小、分配粒度、地址范围是固定的，处理器和内存照 Mac 的。
#[derive(Clone, Copy, Debug)]
pub struct Machine {
    pub processors: u32,
    /// 物理内存有几页（一页 4 KB）
    pub physical_pages: u64,
}

/// 文档「SYSTEM_INFO structure」：x86_64 上一页 4 KB，分配粒度 64 KB；程序能用的地址从 64 KB 起
pub const PAGE: u64 = 0x1000;
pub const GRANULARITY: u64 = 0x1_0000;
pub const LOWEST: u64 = 0x1_0000;
/// 时钟中断间隔，100 纳秒为单位（文档「GetSystemTimeAdjustment」），放在 SystemBasicInformation 的第 4 个字节（basic_layout 的 tick）。
/// 取 15.625 毫秒：文档「Timers, Timer Resolution, and Development of Efficient Code」说的默认值
pub const TICK: u64 = 156_250;

impl Machine {
    /// 能用哪些处理器：一个处理器一位
    pub fn affinity(&self) -> u64 {
        match self.processors {
            64.. => u64::MAX,
            n => (1 << n) - 1,
        }
    }
}

/// 这个进程的几样东西。
#[derive(Clone, Copy, Debug)]
pub struct ProcessFacts {
    pub peb: u64,
    pub id: u32,
}

/// 查到的东西：一共多大，和要写的那几格（从哪个字节起、值、几个字节）。别的字节不动：真 Windows 也不写（q_info.h 的 untouched）。
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub size: usize,
    pub fields: Vec<(usize, u64, usize)>,
    /// 长度不对时，实际要多大也写出来
    pub need_when_wrong: bool,
}

impl Answer {
    /// 摆进 `buffer`，没写的字节不动。测试用
    pub fn lay_out(&self, buffer: &mut [u8]) {
        for &(at, value, width) in &self.fields {
            buffer[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
        }
    }
}

/// `NtQueryInformationProcess` 的 ProcessBasicInformation（文档「NtQueryInformationProcess」）：6 格指针宽的。
pub const PROCESS_BASIC_INFORMATION: u32 = 0;

/// `NtQuerySystemInformation` 的 SystemBasicInformation（文档「NtQuerySystemInformation」）。
pub const SYSTEM_BASIC_INFORMATION: u32 = 0;

/// 句柄指着的进程能不能查（文档：要 PROCESS_QUERY_INFORMATION 或 PROCESS_QUERY_LIMITED_INFORMATION）。
pub fn check_process<H: Host>(handles: &Handles<Object<H>>, process: Handle) -> Result<(), Status> {
    check_is_this(handles, process, PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)
}

/// 普通优先级类别的基本优先级（文档「Scheduling Priorities」）。底座还没有别的优先级类别
pub const NORMAL_PRIORITY: u64 = 8;

/// ProcessBasicInformation。长度不对时不写实际要多大（NtQueryInformationProcess/basic_short_need）
pub fn process_basic_information(this: ProcessFacts, machine: Machine) -> Answer {
    let fields = vec![
        // 第一格：还在跑的进程是 103（STATUS_PENDING），只写 4 个字节，后面 4 个不动（NtQueryInformationProcess/basic_fields 的 untouched=4,1c）
        (0, 0x103, 4),
        (8, this.peb, 8),
        // 第三格是处理器掩码，第四格是优先级类别的基本优先级，也只写 4 个字节（同上）
        (0x10, machine.affinity(), 8),
        (0x18, NORMAL_PRIORITY, 4),
        (0x20, this.id.into(), 8),
        // 最后一格没问过
        (0x28, 0, 8),
    ];
    Answer { size: 6 * 8, fields, need_when_wrong: false }
}

/// SystemBasicInformation。格子在哪是量出来的（NtQuerySystemInformation/basic_layout）；处理器个数照文档。
/// 长度不对时也写实际要多大（/basic_short、/basic_long）
pub fn system_basic_information(machine: Machine) -> Answer {
    let fields = vec![
        // 第一格真 Windows 写了，是什么没问过
        (0, 0, 4),
        (4, TICK, 4),
        (8, PAGE, 4),
        (0xc, machine.physical_pages, 4),
        // 这两格真 Windows 也写了，是什么没问过
        (0x10, 0, 4),
        (0x14, 0, 4),
        // 这两格都是 0x10000：分配粒度和最低地址都是这个数，哪格是哪个从数值分不出，两格照量到的填。
        // 0x18 只写 4 个字节，后面 4 个不动（untouched=1c）
        (0x18, GRANULARITY, 4),
        (0x20, LOWEST, 8),
        (0x28, crate::space::HIGHEST, 8),
        (0x30, machine.affinity(), 8),
        // 文档：24 字节保留、4 个指针保留，然后是处理器个数（一个字节）
        (24 + 4 * 8, machine.processors.into(), 1),
    ];
    Answer { size: 64, fields, need_when_wrong: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// 题目拿来比的 GetSystemTimeAsFileTime 在底座的测试里也是这个函数算的，所以起点要单独看：
    /// 文档「Converting a time_t value to a FILETIME」：1970 年 1 月 1 日是 116444736000000000
    #[test]
    fn time_counts_from_1601_in_100_nanoseconds() {
        assert_eq!(system_time(UNIX_EPOCH), 116_444_736_000_000_000);
        assert_eq!(system_time(UNIX_EPOCH + Duration::from_micros(1)), 116_444_736_000_000_010);
        assert_eq!(system_time(UNIX_EPOCH - Duration::from_secs(1)), 116_444_735_990_000_000);
    }

    #[test]
    fn one_bit_per_processor() {
        let machine = |processors| Machine { processors, physical_pages: 0 };
        assert_eq!(machine(1).affinity(), 1);
        assert_eq!(machine(10).affinity(), 0x3ff);
        assert_eq!(machine(64).affinity(), u64::MAX);
        assert_eq!(machine(100).affinity(), u64::MAX);
    }
}
