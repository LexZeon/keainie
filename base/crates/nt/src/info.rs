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
    /// 处理器签名：CPUID 第 1 叶的 EAX（Intel 手册卷 2「CPUID」）。不是 x86 的处理器上是 0
    pub signature: u32,
}

/// 文档「SYSTEM_INFO structure」：x86_64 上一页 4 KB，分配粒度 64 KB；程序能用的地址从 64 KB 起
pub const PAGE: u64 = 0x1000;
pub const GRANULARITY: u64 = 0x1_0000;
pub const LOWEST: u64 = 0x1_0000;
/// 时钟中断间隔，100 纳秒为单位（文档「GetSystemTimeAdjustment」），放在 SystemBasicInformation 的第 4 个字节（basic_layout 的 tick）。
/// 取 15.625 毫秒：文档「Timers, Timer Resolution, and Development of Efficient Code」说的默认值
pub const TICK: u64 = 156_250;

/// 文档「SYSTEM_INFO structure」：wProcessorArchitecture 是 9，x64（AMD 或 Intel）
pub const PROCESSOR_ARCHITECTURE_AMD64: u64 = 9;

impl Machine {
    /// 能用哪些处理器：一个处理器一位
    pub fn affinity(&self) -> u64 {
        match self.processors {
            64.. => u64::MAX,
            n => (1 << n) - 1,
        }
    }

    /// 处理器级别：显示用的家族号（Intel 手册卷 2「CPUID」：家族是 0xF 时加上扩展家族），
    /// 真 Windows 的 GetSystemInfo 就是它（cpu_from_cpuid 的 level_is_family）
    pub fn level(&self) -> u64 {
        let family = self.signature >> 8 & 0xf;
        let extended = if family == 0xf { self.signature >> 20 & 0xff } else { 0 };
        (family + extended).into()
    }

    /// 处理器修订号：高字节是显示用的型号（家族是 6 或 0xF 时加上扩展型号乘 16），低字节是步进
    /// （文档「SYSTEM_INFO structure」的 xxyy；真 Windows 上的 cpu_from_cpuid 的 revision_is_model_stepping）
    pub fn revision(&self) -> u64 {
        let family = self.signature >> 8 & 0xf;
        let mut model = self.signature >> 4 & 0xf;
        if family == 6 || family == 0xf {
            model += (self.signature >> 16 & 0xf) << 4;
        }
        (model << 8 | self.signature & 0xf).into()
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

/// `NtQueryInformationProcess` 的第 18 类（优先级类别）和第 21 类（处理器掩码），ADR 0196：kernel32 的 GetPriorityClass、
/// GetProcessAffinityMask 用它们。文档「NtQueryInformationProcess」没写这两类，编号和结构照 Wine 的 include/winternl.h。
pub const PROCESS_PRIORITY_CLASS: u32 = 18;
pub const PROCESS_AFFINITY_MASK: u32 = 21;
/// Wine 的 PROCESS_PRIOCLASS_NORMAL。和 [`NORMAL_PRIORITY`] 配：第 0 类的基本优先级是 8（文档「Scheduling Priorities」）
pub const PRIORITY_CLASS_NORMAL: u64 = 2;

/// 优先级类别：两个字节，是不是前台（0）、类别。长度要正好是 2，不对答 C0000004（`priority_class_short`、`_long`）
pub fn process_priority_class() -> Answer {
    Answer { size: 2, fields: vec![(0, 0, 1), (1, PRIORITY_CLASS_NORMAL, 1)], need_when_wrong: false }
}

/// 处理器掩码，和第 0 类第三格一样（`affinity_mask` 的 right=1）。真 Windows 64 位认两种长度，别的答 C0000004、不写实际多大：
/// - 8：只有掩码；
/// - 16：掩码后面再写 2 个字节的 0，再后面 6 个不动（`affinity_mask_long`）。看着是文档「GROUP_AFFINITY structure」：
///   掩码、处理器组（底座只有第 0 组）、3 个保留的 WORD。
///
/// 实际多大写给的长度。32 位程序查这一类答 C0000003（`windows32/`），底座还不跑 32 位程序。
pub fn process_affinity_mask(machine: Machine, length: u64) -> Answer {
    let mut fields = vec![(0, machine.affinity(), 8)];
    if length == 16 {
        fields.push((8, 0, 2));
        return Answer { size: 16, fields, need_when_wrong: false };
    }
    Answer { size: 8, fields, need_when_wrong: false }
}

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
/// 处理器信息（第 1 类，文档里没有）：kernel32 的 GetSystemInfo 拿它填架构、级别、修订号、处理器个数。
/// 真 Windows 的答案（q_info.h 的 cpu_*）：一共 12 字节，四个 2 字节的值依次在 0、2、4、6（cpu_layout），
/// 后面 4 个字节也写（没问是什么，底座填 0），再往后不动；给的地方大了也行（cpu_long），实际要多大照样写 12。
pub const SYSTEM_CPU_INFORMATION: u32 = 1;
pub fn system_cpu_information(machine: Machine) -> Answer {
    let fields = vec![
        (0, PROCESSOR_ARCHITECTURE_AMD64, 2),
        (2, machine.level(), 2),
        (4, machine.revision(), 2),
        (6, machine.processors.min(u16::MAX.into()).into(), 2),
        (8, 0, 4),
    ];
    Answer { size: 12, fields, need_when_wrong: true }
}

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

    /// 两种常见的服务器处理器的签名（Intel 手册卷 2「CPUID」的格式）：
    /// 家族 6、扩展型号 5、型号 5、步进 7；家族 0xF、扩展家族 0xA、型号 1、步进 1
    #[test]
    fn level_and_revision_come_from_the_signature() {
        let machine = |signature| Machine { processors: 4, physical_pages: 0, signature };
        assert_eq!((machine(0x0005_0657).level(), machine(0x0005_0657).revision()), (6, 0x5507));
        assert_eq!((machine(0x00a0_0f11).level(), machine(0x00a0_0f11).revision()), (0x19, 0x0101));
        // 家族不是 6 也不是 0xF：扩展的两项都不算
        assert_eq!((machine(0x00ff_0543).level(), machine(0x00ff_0543).revision()), (5, 0x0403));
        assert_eq!((machine(0).level(), machine(0).revision()), (0, 0));
    }

    #[test]
    fn one_bit_per_processor() {
        let machine = |processors| Machine { processors, physical_pages: 0, signature: 0 };
        assert_eq!(machine(1).affinity(), 1);
        assert_eq!(machine(10).affinity(), 0x3ff);
        assert_eq!(machine(64).affinity(), u64::MAX);
        assert_eq!(machine(100).affinity(), u64::MAX);
    }
}
