// SPDX-License-Identifier: LGPL-2.1-or-later
//! 这个进程和整台 Mac 用了多少内存（ADR 0199），给查进程内存计数、查系统性能信息用。
//!
//! 用的都是苹果公开的接口：`task_info` 的 MACH_TASK_BASIC_INFO、`host_statistics64` 的 HOST_VM_INFO64、`host_page_size`
//! （mach/task_info.h、mach/host_info.h、mach/mach_host.h），`getrusage`（man getrusage），`sysctl` 的 vm.swapusage（man sysctl）。

use base_nt::info::{Memory, Spent, PAGE};
use std::sync::OnceLock;

unsafe extern "C" {
    /// mach/mach_host.h：内核一页多大。Rosetta 里 `vm_page_size` 是 4 KB，`host_statistics64` 数的页却是内核的（Apple 芯片上 16 KB）
    fn host_page_size(host: libc::mach_port_t, size: *mut libc::vm_size_t) -> libc::kern_return_t;
}

/// mach_host_self 每调一次多一个引用，只调一次
fn host() -> libc::mach_port_t {
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    // 安全：没有参数
    #[allow(deprecated)] // libc 建议换 mach2，这里只用这几个
    *HOST.get_or_init(|| unsafe { libc::mach_host_self() })
}

/// 这个进程在内存里的字节数、到现在最多的时候、缺页次数。问不到是 0
pub fn this_process() -> (u64, u64, u64) {
    // 安全：全是整数的结构，0 是合法的值
    let mut task: libc::mach_task_basic_info = unsafe { std::mem::zeroed() };
    let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
    // 安全：给的是这个结构和它有几个 natural_t 大
    #[allow(deprecated)] // libc 建议换 mach2，这里只用这一个
    let ok = unsafe {
        libc::task_info(libc::mach_task_self(), libc::MACH_TASK_BASIC_INFO, (&raw mut task).cast(), &mut count)
    };
    // 安全：同上
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // 安全：给的是一个 rusage
    let faults = if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } == 0 {
        (usage.ru_minflt + usage.ru_majflt).max(0) as u64
    } else {
        0
    };
    if ok != libc::KERN_SUCCESS {
        return (0, 0, faults);
    }
    let (resident, peak) = (task.resident_size, task.resident_size_max);
    (resident, peak.max(resident), faults)
}

/// 这个进程的线程一共换上换下几回（man getrusage 的 ru_nvcsw、ru_nivcsw）
pub(crate) fn switches() -> u64 {
    // 安全：全是整数的结构，0 是合法的值
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // 安全：给的是一个 rusage
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return 0;
    }
    (usage.ru_nvcsw + usage.ru_nivcsw).max(0) as u64
}

/// 这个进程到现在一共用过多少，结束时交给拿着它句柄的。只问 Mac、读原子变量，信号处理里也能调
pub(crate) fn spent() -> Spent {
    let (_, resident_peak, faults) = this_process();
    Spent { resident_peak, faults, traffic: base_nt::traffic::TRAFFIC.counters() }
}

/// 整台机器的内存，4 KB 一页。`physical` 是物理内存有几页。
/// 还能用的见 [`available`]；已经用掉的：物理内存减去还能用的，加上交换文件用掉的；上限：物理内存加交换文件。
pub fn machine(physical: u64) -> Memory {
    let available = statistics().map_or(0, |(vm, page)| available(&vm, page));
    let (swap_total, swap_used) = swap();
    count(physical, available, swap_total / PAGE, swap_used / PAGE)
}

/// 还能用的（4 KB 页）：空着的和不活跃的（vm_statistics64 的 free、inactive，都能马上腾出来）。
/// 预读的不另加：SDK 的 `mach/vm_statistics.h` 写明 speculative 已经算在 free 里（Codex 审 7fc378f 找到的，桥上 T-207）。
fn available(vm: &libc::vm_statistics64, page: u64) -> u64 {
    (u64::from(vm.free_count) + u64::from(vm.inactive_count)) * page / PAGE
}

/// 页数算成 [`Memory`]。两次读之间页数在变，内核数的可用页可能比物理内存多一点：可用的不超过物理内存，
/// 已用的不会减成负的（顾问提醒），至少 1、不超过上限（上限也至少 1：问不到物理内存时已用的照样不比上限多）
fn count(physical: u64, available: u64, swap_total: u64, swap_used: u64) -> Memory {
    let available = available.min(physical);
    let limit = physical.saturating_add(swap_total).max(1);
    let committed = physical.saturating_sub(available).saturating_add(swap_used).clamp(1, limit);
    Memory { available, committed, limit }
}

/// 内核数的各种页，和内核一页多大（字节）
fn statistics() -> Option<(libc::vm_statistics64, u64)> {
    // 安全：全是整数的结构
    let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let mut page: libc::vm_size_t = 0;
    // 安全：给的是这个结构和它有几个 integer_t 大；一个 vm_size_t
    let ok = unsafe {
        libc::host_statistics64(host(), libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count) == libc::KERN_SUCCESS
            && host_page_size(host(), &mut page) == libc::KERN_SUCCESS
    };
    ok.then_some((vm, page as u64))
}

/// 交换文件一共多大、用了多少，字节
fn swap() -> (u64, u64) {
    // 安全：全是整数的结构
    let mut usage: libc::xsw_usage = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<libc::xsw_usage>();
    // 安全：给的是一个 xsw_usage 和它的大小
    let ok = unsafe {
        libc::sysctlbyname(c"vm.swapusage".as_ptr(), (&raw mut usage).cast(), &mut size, std::ptr::null_mut(), 0)
    };
    if ok == 0 {
        (usage.xsu_total, usage.xsu_used)
    } else {
        (0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 内核数的可用页比物理内存还多、什么都是 0、交换文件用掉的比上限多：都不会减成负的、不会回绕
    /// 100 页空着的（其中 25 页是预读的）、50 页不活跃的，内核页 16 KB：600 个 4 KB 页，不是 700（T-207）
    #[test]
    fn speculative_pages_are_already_free() {
        // 安全：全是整数的结构，全 0 是合法的值
        let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        (vm.free_count, vm.speculative_count, vm.inactive_count) = (100, 25, 50);
        assert_eq!(available(&vm, 16384), 600);
        assert_eq!(available(&vm, 4096), 150);
    }

    #[test]
    fn counting_never_wraps() {
        assert_eq!(count(100, 130, 0, 0), Memory { available: 100, committed: 1, limit: 100 });
        assert_eq!(count(0, 0, 0, 0), Memory { available: 0, committed: 1, limit: 1 });
        assert_eq!(count(100, 40, 10, 50), Memory { available: 40, committed: 110, limit: 110 });
        assert_eq!(count(u64::MAX, 0, u64::MAX, u64::MAX).committed, u64::MAX);
    }

    /// 数字要说得通：在内存里的不是 0、不比峰值大；可用的不比物理内存多，已用的不比上限多。
    /// x86_64（经 Rosetta）上也要对：页数是内核的页（`host_page_size`），不是 4 KB 的
    #[test]
    fn numbers_make_sense() {
        let (resident, peak, _) = this_process();
        assert!(resident > 0 && resident <= peak, "{resident} {peak}");
        let mut bytes = 0u64;
        let mut size = std::mem::size_of::<u64>();
        // 安全：一个 u64
        unsafe {
            libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &mut size, std::ptr::null_mut(), 0)
        };
        let physical = bytes / PAGE;
        let memory = machine(physical);
        assert!(memory.available > 0 && memory.available <= physical, "{memory:?}");
        assert!(memory.committed > 0 && memory.committed <= memory.limit && memory.limit >= physical, "{memory:?}");
        // 各种页加起来差不多是整个物理内存：用 4 KB 算会只有四分之一（预读的已经在空着的里，不另加）
        let (vm, page) = statistics().unwrap();
        let counted = [vm.free_count, vm.active_count, vm.inactive_count, vm.wire_count, vm.compressor_page_count]
            .map(u64::from)
            .iter()
            .sum::<u64>()
            * page
            / PAGE;
        assert!(counted * 2 > physical && counted <= physical, "{counted} {physical}");
    }
}
