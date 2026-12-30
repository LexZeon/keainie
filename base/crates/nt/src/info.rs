// SPDX-License-Identifier: LGPL-2.1-or-later
//! 查进程、查系统、查时间：`NtQueryInformationProcess`、`NtQuerySystemInformation`、`NtQuerySystemTime`（ADR 0149）。
//!
//! 文档写着「保留」的格子，装什么照真 Windows 上量出来的填（tools/nt-answers/q_info.h 的 `*_fields`、`*_layout`）。

use crate::handles::{Handle, Handles};
use crate::process::{which, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION};
use crate::{Host, Object, Status};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 看时间的频率（`QueryPerformanceFrequency`、`NtQueryPerformanceCounter` 的第二个参数）：10 MHz，
/// 计数器的单位就是 100 纳秒（第三十九批 NtQueryPerformanceCounter/basic，ADR 0204）。
pub const PERFORMANCE_FREQUENCY: u64 = 10_000_000;

/// `NtQueryPerformanceCounter` 的两个参数：计数器放在哪、频率放在哪（0 是不要频率）；`now` 是计数器现在的值（ADR 0204）。
/// 第三十九批真 Windows 答的：两个指针都要按 4 对齐，有一个不对就答 DATATYPE_MISALIGNMENT、什么都不写（差 4 个字节可以，差 1、2 个不行）；
/// 对齐了再看两个是不是都能写，有一个不能就答 ACCESS_VIOLATION、也什么都不写；都能写才写。
pub fn performance_counter(memory: &impl crate::Memory, counter_at: u64, frequency_at: u64, now: u64) -> Status {
    if !counter_at.is_multiple_of(4) || !frequency_at.is_multiple_of(4) {
        return Status::DATATYPE_MISALIGNMENT;
    }
    if !memory.can_write(counter_at, 8) || (frequency_at != 0 && !memory.can_write(frequency_at, 8)) {
        return Status::ACCESS_VIOLATION;
    }
    let wrote = memory.write(counter_at, &now.to_le_bytes())
        && (frequency_at == 0 || memory.write(frequency_at, &PERFORMANCE_FREQUENCY.to_le_bytes()));
    if wrote {
        Status::SUCCESS
    } else {
        Status::ACCESS_VIOLATION
    }
}

/// 1601 年到 1970 年是 11644473600 秒，这么多个 100 纳秒
const FROM_1601: u64 = 11_644_473_600 * 10_000_000;

/// 文档「FILETIME structure」：从 1601 年 1 月 1 日（UTC）起的 100 纳秒数。
pub fn system_time(now: SystemTime) -> u64 {
    match now.duration_since(UNIX_EPOCH) {
        Ok(after) => FROM_1601.saturating_add(ticks(after)),
        Err(before) => FROM_1601.saturating_sub(ticks(before.duration())),
    }
}

/// 同 [`system_time`]，时间是 `clock_gettime` 那样的 1970 年起的秒和纳秒。底座每次看时间都用它：不经 `SystemTime`（ADR 0208）。
#[inline]
pub fn system_time_from_unix(seconds: i64, nanoseconds: i64) -> u64 {
    if let (Ok(seconds), Ok(nanoseconds @ 0..=999_999_999)) = (u64::try_from(seconds), u32::try_from(nanoseconds)) {
        return FROM_1601.saturating_add(ticks(Duration::new(seconds, nanoseconds)));
    }
    // 1970 年以前（或者纳秒不在一秒以内）几乎碰不到，照 SystemTime 算
    let whole = Duration::from_secs(seconds.unsigned_abs());
    let at = if seconds >= 0 { UNIX_EPOCH.checked_add(whole) } else { UNIX_EPOCH.checked_sub(whole) };
    let part = Duration::from_nanos(nanoseconds.unsigned_abs());
    let at = at.and_then(|at| if nanoseconds >= 0 { at.checked_add(part) } else { at.checked_sub(part) });
    at.map_or(0, system_time)
}

/// 一段时间有多少个 100 纳秒，往下取整。不用 `as_nanos() / 100`：那是 128 位的除法，在 Rosetta 里一次要十几纳秒（ADR 0208）。
/// 一秒正好 10000000 个，所以和先算总纳秒再除一样
fn ticks(span: Duration) -> u64 {
    span.as_secs().saturating_mul(10_000_000).saturating_add(u64::from(span.subsec_nanos() / 100))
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
    /// 谁开的它（[`crate::process::parent_id`]）
    pub parent: u32,
    /// 结束了的退出码（别的进程，ADR 0211）；还在跑是 `None`
    pub exit: Option<u32>,
    /// 优先级类别、处理器掩码这些，结束了的是最后的样子
    pub look: crate::tuning::Look,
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
    /// 照这些字节答，8 个一格
    pub fn bytes(all: &[u8]) -> Answer {
        let fields = all
            .chunks(8)
            .enumerate()
            .map(|(i, c)| {
                let mut word = [0u8; 8];
                word[..c.len()].copy_from_slice(c);
                (i * 8, u64::from_le_bytes(word), c.len())
            })
            .collect();
        Answer { size: all.len(), fields, need_when_wrong: true }
    }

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

/// 查进程要的权限，有一个就行（文档「Process Security and Access Rights」）
pub const QUERY_PROCESS: u32 = PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;

/// 句柄指着的进程能不能查。只给答案真的每个底座进程都一样的用（第几个处理器组、是不是 32 位的、CPU 集合）：
/// 各个进程自己的要么交到那边去答（[`crate::process::check_is_this`]），要么记在进程对象上（[`crate::process::Process::look`]）
pub fn check_process<H: Host>(handles: &Handles<Object<H>>, process: Handle) -> Result<(), Status> {
    which(handles, process, QUERY_PROCESS).map(drop)
}

/// 普通优先级类别的基本优先级（文档「Scheduling Priorities」）；别的类别见 [`crate::tuning`]
pub const NORMAL_PRIORITY: u64 = 8;

/// `NtQueryInformationProcess` 的第 18 类（优先级类别）和第 21 类（处理器掩码），ADR 0196：kernel32 的 GetPriorityClass、
/// GetProcessAffinityMask 用它们。文档「NtQueryInformationProcess」没写这两类，编号和结构照 Wine 的 include/winternl.h。
pub const PROCESS_PRIORITY_CLASS: u32 = 18;
pub const PROCESS_AFFINITY_MASK: u32 = 21;

/// 优先级类别：两个字节，是不是前台、类别（[`crate::tuning::Look`]）。长度要正好是 2，不对答 C0000004
/// （`priority_class_short`、`_long`）
pub fn process_priority_class(this: ProcessFacts) -> Answer {
    let look = this.look;
    Answer { size: 2, fields: vec![(0, look.foreground.into(), 1), (1, look.class.into(), 1)], need_when_wrong: false }
}

/// 处理器掩码，和第 0 类第三格一样（`affinity_mask` 的 right=1）。真 Windows 64 位认两种长度，别的答 C0000004、不写实际多大：
/// - 8：只有掩码；
/// - 16：掩码后面再写 2 个字节的 0，再后面 6 个不动（`affinity_mask_long`）。看着是文档「GROUP_AFFINITY structure」：
///   掩码、处理器组（底座只有第 0 组）、3 个保留的 WORD。
///
/// 实际多大写给的长度。32 位程序查这一类答 C0000003（`windows32/`），底座还不跑 32 位程序。
pub fn process_affinity_mask(this: ProcessFacts, machine: Machine, length: u64) -> Answer {
    let mut fields = vec![(0, this.look.affinity(machine.affinity()), 8)];
    if length == 16 {
        fields.push((8, 0, 2));
        return Answer { size: 16, fields, need_when_wrong: false };
    }
    Answer { size: 8, fields, need_when_wrong: false }
}

/// ProcessBasicInformation。长度不对时不写实际要多大（NtQueryInformationProcess/basic_short_need）
pub fn process_basic_information(this: ProcessFacts, machine: Machine) -> Answer {
    let fields = vec![
        // 第一格：还在跑的进程是 103（STATUS_PENDING），结束了是退出码（CreateProcess/after_exit）；
        // 只写 4 个字节，后面 4 个不动（NtQueryInformationProcess/basic_fields 的 untouched=4,1c）
        (0, this.exit.unwrap_or(0x103).into(), 4),
        (8, this.peb, 8),
        // 第三格是处理器掩码，第四格是优先级类别的基本优先级，也只写 4 个字节（同上）
        (0x10, this.look.affinity(machine.affinity()), 8),
        (0x18, this.look.base.into(), 4),
        (0x20, this.id.into(), 8),
        // InheritedFromUniqueProcessId：谁开的它（parent.c 的 `kid`、`suspended`）
        (0x28, this.parent.into(), 8),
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

impl Answer {
    /// 只要前 `length` 个字节：后面的格子不写，跨在边上的那格只写放得下的字节
    pub fn truncate(mut self, length: usize) -> Answer {
        self.fields.retain(|&(at, _, _)| at < length);
        for field in &mut self.fields {
            field.2 = field.2.min(length - field.0);
        }
        self.size = self.size.min(length);
        self
    }
}

/// `size` 个字节先全写 0（8 个字节一格），后面的格子再盖上去
fn zeros(size: usize) -> Vec<(usize, u64, usize)> {
    (0..size).step_by(8).map(|at| (at, 0, 8.min(size - at))).collect()
}

/// 进程用了多少内存，字节（ADR 0199）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// 占下的地址，和到现在最多的时候
    pub reserved: u64,
    pub reserved_peak: u64,
    /// 在内存里的（工作集），和到现在最多的时候
    pub resident: u64,
    pub resident_peak: u64,
    /// 缺页次数
    pub faults: u64,
}

/// 到现在一共用过多少：程序结束了、句柄还开着的，开它的那个照样查得到（tools/nt-answers/gonemem.c 的 `*_gone_*`）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    pub resident_peak: u64,
    pub faults: u64,
    /// [`crate::traffic::Traffic::counters`]
    pub traffic: [u64; 6],
}

impl Spent {
    pub fn to_words(self) -> [u64; 8] {
        let [a, b, c, d, e, f] = self.traffic;
        [self.resident_peak, self.faults, a, b, c, d, e, f]
    }
    pub fn from_words([resident_peak, faults, a, b, c, d, e, f]: [u64; 8]) -> Spent {
        Spent { resident_peak, faults, traffic: [a, b, c, d, e, f] }
    }
    /// 结束以后的内存计数：地址都还了，在内存里的只剩一点点（`*_gone_memory` 的 now=K），记成一页
    pub fn usage(self) -> Usage {
        let Spent { resident_peak, faults, .. } = self;
        Usage { reserved: 0, reserved_peak: 0, resident: PAGE, resident_peak, faults }
    }
}

/// 内存计数（第 3 类）：kernel32 的 GlobalMemoryStatusEx 用它（Wine 的 kernelbase），文档「NtQueryInformationProcess」没写。
/// 格子的次序照文档「PROCESS_MEMORY_COUNTERS structure」去掉开头的 cb（和 Wine 的 include/winternl.h 的 VM_COUNTERS 一样）：
/// 虚拟大小的峰值、虚拟大小、缺页次数（ULONG，后面空 4 个字节）、工作集的峰值、工作集、4 个内存池用量、
/// 提交的私有内存（PagefileUsage）和它的峰值；长一点的（文档「PROCESS_MEMORY_COUNTERS_EX」）再加一格 PrivateUsage。
///
/// 真 Windows 64 位只认 0x58、0x60 两种长度，别的答 C0000004、不写实际多大（`vm_counters_*`）。
/// 内存池底座没有，填 0；提交的私有内存用在内存里的算（Mac 不单独记）。
pub const PROCESS_VM_COUNTERS: u32 = 3;
pub const VM_COUNTERS: usize = 0x58;
pub const VM_COUNTERS_EX: usize = 0x60;
pub fn process_vm_counters(usage: Usage, length: u64) -> Answer {
    let size = if length == VM_COUNTERS_EX as u64 { VM_COUNTERS_EX } else { VM_COUNTERS };
    let mut fields = vec![
        (0, usage.reserved_peak, 8),
        (8, usage.reserved, 8),
        (0x10, usage.faults.min(u32::MAX.into()), 4),
        (0x18, usage.resident_peak, 8),
        (0x20, usage.resident, 8),
        (0x28, 0, 8),
        (0x30, 0, 8),
        (0x38, 0, 8),
        (0x40, 0, 8),
        (0x48, usage.resident, 8),
        (0x50, usage.resident_peak, 8),
    ];
    if size == VM_COUNTERS_EX {
        fields.push((0x58, usage.resident, 8));
    }
    Answer { size, fields, need_when_wrong: false }
}

/// 整台机器的内存，4 KB 一页（ADR 0199）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// 还能用的（空着的、能马上腾出来的）
    pub available: u64,
    /// 已经用掉的（物理内存加交换文件）、最多能用多少
    pub committed: u64,
    pub limit: u64,
}

/// 性能信息（第 2 类）：kernel32 的 GlobalMemoryStatusEx 拿它算可用内存和页面文件（Wine 的 kernelbase）。
/// 文档「NtQuerySystemInformation」说 SYSTEM_PERFORMANCE_INFORMATION 是不公开的结构，各版本大小不一样：
/// 真 Windows Server 2022 是 0x158，2025 是 0x178（`performance_zero` 的 need），底座照新的。
/// 格子的位置照 Wine 的 include/winternl.h：0x2c 可用页数、0x30 已提交页数、0x34 提交上限、0x38 提交的峰值，
/// 真 Windows 上可用的不比物理内存多、已提交的不比上限多（`performance` 的 avail_ok、commit_ok）。别的格子底座不记，填 0。
pub const SYSTEM_PERFORMANCE_INFORMATION: u32 = 2;
pub const PERFORMANCE: usize = 0x178;
/// 给得比整个结构少也行，只写放得下的、实际多大写给的长度；但至少要 0x138（Wine 的结构就这么大），再少答 C0000004、
/// 写整个结构多大（`performance_lengths`：0x100 不行，0x138、0x157 行）
pub const PERFORMANCE_AT_LEAST: u64 = 0x138;
pub fn system_performance_information(memory: Memory) -> Answer {
    let page = |n: u64| n.min(u32::MAX.into());
    let mut fields = zeros(PERFORMANCE);
    fields.extend([
        (0x2c, page(memory.available), 4),
        (0x30, page(memory.committed), 4),
        (0x34, page(memory.limit), 4),
        (0x38, page(memory.committed), 4),
    ]);
    Answer { size: PERFORMANCE, fields, need_when_wrong: true }
}

/// 时钟调整（第 28 类）：kernel32 的 GetSystemTimeAdjustment 用它（Wine 的 kernelbase），文档「NtQuerySystemInformation」没写。
/// 照文档「GetSystemTimeAdjustment」：调整量、两次时钟中断的间隔（100 纳秒为单位）、调整关没关。
/// 间隔和 SystemBasicInformation 第 4 个字节的一样（`time_adjustment` 的 increment_is_tick）。
/// Mac 自己同步时间，程序调不了：照文档，关了（TRUE）就是系统自己管，这时调整量没意义，填成和间隔一样。
/// 长度要正好是 12，不对答 C0000004、写实际多大（`time_adjustment_*`）；最后 3 个字节不写（after_untouched）。
pub const SYSTEM_TIME_ADJUSTMENT_INFORMATION: u32 = 28;
pub fn system_time_adjustment() -> Answer {
    Answer { size: 12, fields: vec![(0, TICK, 4), (4, TICK, 4), (8, 1, 1)], need_when_wrong: true }
}

/// 中断信息（第 23 类，SystemInterruptInformation）：每个处理器一份 6 个 ULONG，24 字节（ADR 0309）。
/// 借来的 Wine 的 cryptbase.dll 用它取随机数（RtlGenRandom、BCryptGenRandom 都到这里）：给的长度是 PEB 里的处理器个数乘 24，
/// Wine 的 ntdll 填的是随机数，不是计数器。这里照 Wine 的约定填 `random` 给的数，长度、状态照真 Windows（`interrupt*`）：
/// 给少了答 C0000004、写实际多大，给多了也成功、只写这么多。
/// 真 Windows 填的是各处理器的计数器，程序拿它当计数器用的少见；当随机数用的借来的 dll 少不了它。
pub const SYSTEM_INTERRUPT_INFORMATION: u32 = 23;
pub fn system_interrupt_information(processors: u32, mut random: impl FnMut() -> u64) -> Answer {
    let size = processors as usize * 24;
    Answer { size, fields: (0..size).step_by(8).map(|at| (at, random(), 8)).collect(), need_when_wrong: true }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    /// 测试用的内存：0x1000 起 64 个字节能写，0x2000 起 8 个字节只能读，别处没有。
    struct Page(RefCell<[u8; 64]>);
    impl Page {
        fn new() -> Page {
            Page(RefCell::new([0x99; 64]))
        }
        fn inside(at: u64, len: usize) -> bool {
            at >= 0x1000 && at + len as u64 <= 0x1040
        }
        fn at(&self, at: u64) -> u64 {
            let i = (at - 0x1000) as usize;
            u64::from_le_bytes(self.0.borrow()[i..i + 8].try_into().unwrap())
        }
        fn untouched(&self) -> bool {
            self.0.borrow().iter().all(|&b| b == 0x99)
        }
    }
    impl crate::Memory for Page {
        fn read_i64(&self, _: u64) -> Option<i64> {
            None
        }
        fn read(&self, _: u64, _: &mut [u8]) -> bool {
            false
        }
        fn can_read(&self, at: u64, len: usize) -> bool {
            Page::inside(at, len) || (at >= 0x2000 && at + len as u64 <= 0x2008)
        }
        fn can_write(&self, at: u64, len: usize) -> bool {
            Page::inside(at, len)
        }
        fn write(&self, at: u64, bytes: &[u8]) -> bool {
            if !Page::inside(at, bytes.len()) {
                return false;
            }
            let i = (at - 0x1000) as usize;
            self.0.borrow_mut()[i..i + bytes.len()].copy_from_slice(bytes);
            true
        }
    }

    /// 第三十九批 NtQueryPerformanceCounter 的题（ADR 0204）。
    #[test]
    fn performance_counter_checks_both_pointers_before_writing() {
        let page = Page::new();
        assert_eq!(performance_counter(&page, 0x1000, 0x1010, 42), Status::SUCCESS, "basic");
        assert_eq!((page.at(0x1000), page.at(0x1010)), (42, 10_000_000));
        let page = Page::new();
        assert_eq!(performance_counter(&page, 0x1000, 0, 42), Status::SUCCESS, "no_frequency");
        assert_eq!(page.at(0x1000), 42);
        for (counter, frequency, want, name) in [
            (0, 0x1010, Status::ACCESS_VIOLATION, "null_counter"),
            (0, 0, Status::ACCESS_VIOLATION, "both_null"),
            (1, 0x1010, Status::DATATYPE_MISALIGNMENT, "bad_counter"),
            (0x1000, 1, Status::DATATYPE_MISALIGNMENT, "bad_frequency"),
            (0x1001, 0, Status::DATATYPE_MISALIGNMENT, "counter_misaligned_by_1"),
            (0x1002, 0, Status::DATATYPE_MISALIGNMENT, "counter_misaligned_by_2"),
            (0x2000, 0x1010, Status::ACCESS_VIOLATION, "counter_readonly"),
            (0x1000, 0x2000, Status::ACCESS_VIOLATION, "frequency_readonly"),
            (0x1000, 8, Status::ACCESS_VIOLATION, "frequency_unmapped"),
        ] {
            let page = Page::new();
            assert_eq!(performance_counter(&page, counter, frequency, 42), want, "{name}");
            assert!(page.untouched(), "{name} 不该写");
        }
        let page = Page::new();
        assert_eq!(performance_counter(&page, 0x1004, 0x1014, 42), Status::SUCCESS, "misaligned_by_4");
        assert_eq!((page.at(0x1004), page.at(0x1014)), (42, 10_000_000));
    }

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

    /// 不经 128 位除法换算（ADR 0208）以后答案不变：1970 年以后照定义（1601 年起的纳秒数除以 100，往下取整）；
    /// clock_gettime 那样的秒和纳秒和 SystemTime 算的一样，1970 年以前、1601 年以前也一样
    #[test]
    fn system_time_without_128_bit_division() {
        let after =
            [(0, 0), (0, 99), (0, 100), (1, 999_999_999), (1_765_000_000, 123_456_789), (4_000_000_000, 999_999_901)];
        for (seconds, nanoseconds) in after {
            let at = UNIX_EPOCH + Duration::new(seconds, nanoseconds);
            let defined = (u128::from(seconds + 11_644_473_600) * 1_000_000_000 + u128::from(nanoseconds)) / 100;
            assert_eq!(u128::from(system_time(at)), defined, "{seconds} 秒 {nanoseconds} 纳秒");
            assert_eq!(system_time_from_unix(seconds as i64, i64::from(nanoseconds)), system_time(at));
        }
        let before: [(i64, u64); 6] =
            [(-1, 0), (-1, 500_000_000), (-1, 50), (-1, 999_999_999), (-11_644_473_600, 0), (-11_644_473_601, 0)];
        for (seconds, nanoseconds) in before {
            let at = UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs()) + Duration::from_nanos(nanoseconds);
            assert_eq!(
                system_time_from_unix(seconds, nanoseconds as i64),
                system_time(at),
                "{seconds} 秒 {nanoseconds} 纳秒"
            );
        }
        assert_eq!(system_time_from_unix(-11_644_473_601, 0), 0);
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

    fn laid_out(answer: &Answer, size: usize) -> Vec<u8> {
        let mut buffer = vec![0xa5; size];
        answer.lay_out(&mut buffer);
        buffer
    }

    /// 照 q_info.h 的 vm_counters：工作集在 0x20、峰值在 0x18，后面没写；长的多一格
    #[test]
    fn vm_counters_lay_out_like_process_memory_counters() {
        let usage =
            Usage { reserved: 0x5000, reserved_peak: 0x6000, resident: 0x3000, resident_peak: 0x4000, faults: 7 };
        let short = laid_out(&process_vm_counters(usage, 0x58), 0x70);
        let word = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        assert_eq!(
            (word(&short, 0), word(&short, 8), word(&short, 0x18), word(&short, 0x20)),
            (0x6000, 0x5000, 0x4000, 0x3000)
        );
        assert_eq!(&short[0x10..0x18], &[7, 0, 0, 0, 0xa5, 0xa5, 0xa5, 0xa5]);
        assert!(short[0x58..].iter().all(|&b| b == 0xa5));
        let long = laid_out(&process_vm_counters(usage, 0x60), 0x70);
        assert_eq!((process_vm_counters(usage, 0x60).size, word(&long, 0x58)), (0x60, 0x3000));
        assert!(long[0x60..].iter().all(|&b| b == 0xa5));
    }

    /// 给少了只写前面那些字节，跨在边上的那格只写一半
    #[test]
    fn truncated_answers_stop_at_the_length() {
        let memory = Memory { available: 0x100, committed: 0x200, limit: 0x300 };
        let full = system_performance_information(memory);
        assert_eq!(full.size, PERFORMANCE);
        let whole = laid_out(&full, PERFORMANCE + 8);
        assert_eq!(&whole[0x2c..0x3c], &[0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0]);
        assert!(whole[..0x2c].iter().all(|&b| b == 0) && whole[PERFORMANCE..].iter().all(|&b| b == 0xa5));
        let cut = system_performance_information(memory).truncate(0x2e);
        assert_eq!(cut.size, 0x2e);
        let part = laid_out(&cut, 0x40);
        assert_eq!(&part[0x2c..0x30], &[0, 1, 0xa5, 0xa5]);
        assert!(part[0x2e..].iter().all(|&b| b == 0xa5));
    }

    #[test]
    fn time_adjustment_leaves_the_padding() {
        let b = laid_out(&system_time_adjustment(), 16);
        assert_eq!(&b[..12], &[0x5a, 0x62, 0x02, 0, 0x5a, 0x62, 0x02, 0, 1, 0xa5, 0xa5, 0xa5]);
    }

    #[test]
    fn interrupt_information_is_one_block_per_processor_and_all_random() {
        let mut next = 0u64;
        let answer = system_interrupt_information(4, || {
            next += 1;
            next * 0x0101_0101_0101_0101
        });
        assert_eq!(answer.size, 4 * 24);
        let b = laid_out(&answer, 4 * 24 + 8);
        // 每个字节都是取来的随机数，后面不动
        for (i, chunk) in b[..96].chunks(8).enumerate() {
            assert_eq!(chunk, &[i as u8 + 1; 8]);
        }
        assert_eq!(&b[96..], &[0xa5; 8]);
    }
}
