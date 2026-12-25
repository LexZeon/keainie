// SPDX-License-Identifier: LGPL-2.1-or-later
//! 处理器拓扑（`NtQuerySystemInformationEx` 第 107 类，`GetLogicalProcessorInformationEx` 用它；手册轮次账 v5-3）。
//!
//! 记录的排法照文档「SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX」「PROCESSOR_RELATIONSHIP」「NUMA_NODE_RELATIONSHIP」
//! 「CACHE_RELATIONSHIP」「GROUP_RELATIONSHIP」「PROCESSOR_GROUP_INFO」「GROUP_AFFINITY」：每条先是关系和整条多大（各 4 字节），
//! 后面是那种关系的结构。处理器掩码（KAFFINITY）和指针一样宽：64 位程序 8 字节，32 位程序 4 字节。
//! 几个核、多大缓存由宿主从这台 Mac 读来（[`Topology`]），这里只管排。

/// 文档「LOGICAL_PROCESSOR_RELATIONSHIP」
pub const RELATION_PROCESSOR_CORE: u32 = 0;
pub const RELATION_NUMA_NODE: u32 = 1;
pub const RELATION_CACHE: u32 = 2;
pub const RELATION_PROCESSOR_PACKAGE: u32 = 3;
pub const RELATION_GROUP: u32 = 4;
pub const RELATION_ALL: u32 = 0xffff;

/// 文档「PROCESSOR_CACHE_TYPE」
const CACHE_UNIFIED: u32 = 0;
const CACHE_INSTRUCTION: u32 = 1;
const CACHE_DATA: u32 = 2;
/// Mac 不说缓存几路，填常见的 8（文档：0xFF 才是全相联）。程序拿它估算，不影响对错
const ASSOCIATIVITY: u8 = 8;

/// 一档核（Mac 的 perflevel）：几个核、每核几个逻辑处理器、各级缓存多大、几个核共用一块二级缓存
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    pub cores: u32,
    pub threads_per_core: u32,
    pub l1_data: u32,
    pub l1_instruction: u32,
    pub l2: u32,
    pub cores_per_l2: u32,
}

/// 整台机器：几档核，从慢到快排（处理器编号也照这个次序，慢的在前）；缓存行多大；三级缓存多大（0 是没有）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topology {
    pub levels: Vec<Level>,
    pub line: u16,
    pub l3: u32,
}

impl Topology {
    /// 一共几个逻辑处理器（一组最多 64 个，多的不报）
    pub fn processors(&self) -> u32 {
        self.levels.iter().map(|l| l.cores * l.threads_per_core.max(1)).sum::<u32>().min(64)
    }
}

/// 排 `relationship` 那种关系的记录；不认的关系答 None。`wide` 是 64 位程序（掩码 8 字节）。
pub fn records(topology: &Topology, relationship: u32, wide: bool) -> Option<Vec<u8>> {
    let mut out = Records { bytes: Vec::new(), wide };
    let all = topology.processors();
    let want = |r: u32| relationship == r || relationship == RELATION_ALL;
    if !matches!(
        relationship,
        RELATION_PROCESSOR_CORE
            | RELATION_NUMA_NODE
            | RELATION_CACHE
            | RELATION_PROCESSOR_PACKAGE
            | RELATION_GROUP
            | RELATION_ALL
    ) {
        return None;
    }
    // 每档核：(第一个处理器编号, 档)，编号照档的次序往上排
    let mut first = 0;
    let levels: Vec<(u32, u32, &Level)> = topology
        .levels
        .iter()
        .enumerate()
        .map(|(class, level)| {
            let at = first;
            first += level.cores * level.threads_per_core.max(1);
            (at, class as u32, level)
        })
        .collect();
    if want(RELATION_PROCESSOR_CORE) {
        // 每个核一条：一个核上不止一个逻辑处理器时 Flags 是 LTP_PC_SMT（1）；EfficiencyClass 越大越快（文档「PROCESSOR_RELATIONSHIP」）
        for &(at, class, level) in &levels {
            let per = level.threads_per_core.max(1);
            for core in 0..level.cores {
                out.processor(RELATION_PROCESSOR_CORE, u8::from(per > 1), class as u8, mask(at + core * per, per));
            }
        }
    }
    if want(RELATION_CACHE) {
        // 每个核的一级数据、一级指令；几个核共用的二级；整台的三级
        for &(at, _, level) in &levels {
            let per = level.threads_per_core.max(1);
            for core in 0..level.cores {
                let m = mask(at + core * per, per);
                out.cache(1, topology.line, level.l1_data, CACHE_DATA, m);
                out.cache(1, topology.line, level.l1_instruction, CACHE_INSTRUCTION, m);
            }
            let share = level.cores_per_l2.clamp(1, level.cores.max(1));
            let mut core = 0;
            while core < level.cores {
                let n = share.min(level.cores - core);
                out.cache(2, topology.line, level.l2, CACHE_UNIFIED, mask(at + core * per, n * per));
                core += n;
            }
        }
        if topology.l3 != 0 {
            out.cache(3, topology.line, topology.l3, CACHE_UNIFIED, mask(0, all));
        }
    }
    if want(RELATION_PROCESSOR_PACKAGE) {
        out.processor(RELATION_PROCESSOR_PACKAGE, 0, 0, mask(0, all));
    }
    if want(RELATION_NUMA_NODE) {
        out.numa(mask(0, all));
    }
    if want(RELATION_GROUP) {
        out.group(all as u8, mask(0, all));
    }
    Some(out.bytes)
}

/// 查系统信息第 73 类（文档「GetLogicalProcessorInformation」「SYSTEM_LOGICAL_PROCESSOR_INFORMATION」），64 位一条 32 字节：
/// 掩码、关系、空 4 个字节、16 字节的内容（核是 Flags，节点是号，缓存是 CACHE_DESCRIPTOR：级、几路、行多大、多大、种类）。
/// 只有核、节点、缓存、封装四种关系；头一条是核（真 Windows 的 NtQuerySystemInformation/processors 的 first_relation=0）
pub fn old_records(topology: &Topology) -> Vec<u8> {
    let mut out = Vec::new();
    for relationship in [RELATION_PROCESSOR_CORE, RELATION_CACHE, RELATION_NUMA_NODE, RELATION_PROCESSOR_PACKAGE] {
        let all = records(topology, relationship, true).unwrap_or_default();
        let mut rest = &all[..];
        // 从新格式的记录里拿：开头是关系、整条多大，内容的末尾是 GROUP_AFFINITY（掩码在倒数第 16 字节）
        while let Some((head, _)) = rest.split_first_chunk::<8>() {
            let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            if size < 24 || size > rest.len() {
                break;
            }
            let (record, after) = rest.split_at(size);
            rest = after;
            out.extend_from_slice(&record[size - 16..size - 8]);
            out.extend_from_slice(&relationship.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            let mut body = [0u8; 16];
            match relationship {
                RELATION_PROCESSOR_CORE => body[0] = record[8],
                RELATION_CACHE => body[..12].copy_from_slice(&record[8..20]),
                _ => {}
            }
            out.extend_from_slice(&body);
        }
    }
    out
}

/// 查系统信息 Ex 第 175 类（文档「GetSystemCpuSetInformation」「SYSTEM_CPU_SET_INFORMATION」），一个处理器 32 字节：多大、种类 0、
/// 号（从 0x100 起，真 Windows 的 NtQuerySystemInformationEx/cpu_sets：id0=100 id1=101）、组、在组里第几个、在哪个核、和谁共用最外层缓存
/// （都用那一伙里头一个处理器的号）、节点、多快的一档（越大越快）、几个标志（没有）、保留、标签
pub fn cpu_sets(topology: &Topology) -> Vec<u8> {
    const FIRST_ID: u32 = 0x100;
    let (mut out, mut first) = (Vec::new(), 0);
    for (class, level) in topology.levels.iter().enumerate() {
        let per = level.threads_per_core.max(1);
        let share = level.cores_per_l2.clamp(1, level.cores.max(1)) * per;
        for i in 0..level.cores * per {
            let processor = first + i;
            if processor >= 64 {
                return out;
            }
            let cache = if topology.l3 != 0 { 0 } else { first + i / share * share };
            for word in [0x20u32, 0, FIRST_ID + processor] {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out.extend_from_slice(&[
                0,
                0,
                processor as u8,
                (first + i / per * per) as u8,
                cache as u8,
                0,
                class as u8,
                0,
            ]);
            // 调度的档（文档：同一伙里越大越先用）和快慢的档一样
            out.extend_from_slice(&u32::from(class as u8).to_le_bytes());
            out.extend_from_slice(&[0; 8]);
        }
        first += level.cores * per;
    }
    out
}

/// 从 `first` 起连着 `n` 个处理器的掩码
fn mask(first: u32, n: u32) -> u64 {
    let ones = if n >= 64 { u64::MAX } else { (1u64 << n) - 1 };
    ones.checked_shl(first).unwrap_or(0)
}

struct Records {
    bytes: Vec<u8>,
    wide: bool,
}

impl Records {
    /// 一条记录：关系、整条多大、内容
    fn push(&mut self, relationship: u32, body: &[u8]) {
        self.bytes.extend_from_slice(&relationship.to_le_bytes());
        self.bytes.extend_from_slice(&(8 + body.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(body);
    }
    /// KAFFINITY：和指针一样宽
    fn affinity(&self, mask: u64) -> Vec<u8> {
        if self.wide {
            mask.to_le_bytes().to_vec()
        } else {
            (mask as u32).to_le_bytes().to_vec()
        }
    }
    /// GROUP_AFFINITY：掩码、组号（2 字节）、保留 3 个 WORD
    fn group_affinity(&self, mask: u64) -> Vec<u8> {
        let mut out = self.affinity(mask);
        out.extend_from_slice(&[0; 8]);
        out
    }
    /// PROCESSOR_RELATIONSHIP：Flags、EfficiencyClass、保留 20 字节、GroupCount、GROUP_AFFINITY
    fn processor(&mut self, relationship: u32, flags: u8, class: u8, mask: u64) {
        let mut body = vec![flags, class];
        body.extend_from_slice(&[0; 20]);
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend(self.group_affinity(mask));
        self.push(relationship, &body);
    }
    /// CACHE_RELATIONSHIP：级、几路、行多大、多大、种类、保留 18 字节、GroupCount、GROUP_AFFINITY
    fn cache(&mut self, level: u8, line: u16, size: u32, kind: u32, mask: u64) {
        let mut body = vec![level, ASSOCIATIVITY];
        body.extend_from_slice(&line.to_le_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&kind.to_le_bytes());
        body.extend_from_slice(&[0; 18]);
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend(self.group_affinity(mask));
        self.push(RELATION_CACHE, &body);
    }
    /// NUMA_NODE_RELATIONSHIP：节点号、保留 18 字节、GroupCount、GROUP_AFFINITY
    fn numa(&mut self, mask: u64) {
        let mut body = 0u32.to_le_bytes().to_vec();
        body.extend_from_slice(&[0; 18]);
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend(self.group_affinity(mask));
        self.push(RELATION_NUMA_NODE, &body);
    }
    /// GROUP_RELATIONSHIP：最多几组、有几组、保留 20 字节、一个 PROCESSOR_GROUP_INFO（最多几个、有几个、保留 38 字节、掩码）。
    /// 掩码在 PROCESSOR_GROUP_INFO 里按自己的宽度对齐：64 位从第 40 字节起，32 位也是（40 是 4 和 8 的倍数）
    fn group(&mut self, processors: u8, mask: u64) {
        let mut body = 1u16.to_le_bytes().to_vec();
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&[0; 20]);
        body.extend_from_slice(&[processors, processors]);
        body.extend_from_slice(&[0; 38]);
        body.extend(self.affinity(mask));
        self.push(RELATION_GROUP, &body);
    }
}

/// 底座跑不跑得了给这种处理器的程序（文档「IMAGE_FILE_MACHINE_*」）：x64，运行时里带着 32 位那一套 dll 的还有 32 位 x86
/// （[`crate::wow`]）。说能跑哪几种（[`machines`]）和开程序时收不收（`NtCreateUserProcess`）都照这里，两边不会对不上
pub fn runs(machine: u16) -> bool {
    machine == base_pe::MACHINE_AMD64 || (machine == base_pe::MACHINE_I386 && crate::wow::is_here())
}

/// 支持哪些处理器的程序：每种 4 个字节，低 16 位是文档「IMAGE_FILE_MACHINE_*」，往上依次是内核能跑、程序能跑、
/// 是这台机器自己的、问的那个进程就是它，最后 4 个 0（tools/nt-answers/chromium/objtype.c 的 OT/machines_40：x64 是 F8664；
/// 没说哪个进程的少最后那一位，machines_null_process）。真 Windows 还有一条 12014C（32 位程序，经 WOW64），跑得了
/// （[`runs`]）才说：程序照它挑装 32 位还是 64 位的（文档「IsWow64GuestMachineSupported」）。
/// `process` 是问的那个进程跑的哪一种
pub fn machines(process: Option<u16>) -> Vec<u8> {
    let own = |machine: u16| if process == Some(machine) { 1 << 19 } else { 0 };
    let amd64 = 0x7_8664 | own(base_pe::MACHINE_AMD64);
    let x86 = runs(base_pe::MACHINE_I386).then_some(0x12_014C | own(base_pe::MACHINE_I386));
    [Some(amd64), x86, Some(0u32)].iter().flatten().flat_map(|m| m.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 说能跑的，就是真开得起来的那几种；x64 那条和真 Windows 一样（`OT/machines_40`、`/machines_no_process`）
    #[test]
    fn only_programs_that_really_run_are_listed() {
        let listed = |process| -> Vec<u32> {
            machines(process).as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
        };
        let x64 = Some(base_pe::MACHINE_AMD64);
        assert_eq!((listed(x64), listed(None)), (vec![0xF_8664, 0], vec![0x7_8664, 0]));
        for machine in [base_pe::MACHINE_I386, base_pe::MACHINE_AMD64, base_pe::MACHINE_ARM64, 0x1C4] {
            assert_eq!(listed(x64).iter().any(|&m| m as u16 == machine), runs(machine), "{machine:x}");
        }
    }

    /// 两档：4 个慢核共用一块二级缓存，8 个快核每 4 个共用一块
    fn two_levels() -> Topology {
        let slow = Level {
            cores: 4,
            threads_per_core: 1,
            l1_data: 64 << 10,
            l1_instruction: 128 << 10,
            l2: 4 << 20,
            cores_per_l2: 4,
        };
        let fast = Level {
            cores: 8,
            threads_per_core: 1,
            l1_data: 128 << 10,
            l1_instruction: 192 << 10,
            l2: 16 << 20,
            cores_per_l2: 4,
        };
        Topology { levels: vec![slow, fast], line: 64, l3: 0 }
    }

    /// 走一遍：(关系, 整条多大, 内容)
    fn walk(bytes: &[u8]) -> Vec<(u32, usize, &[u8])> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let r = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
            let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            assert!(size >= 8 && at + size <= bytes.len(), "第 {at} 字节起那条的大小不对");
            out.push((r, size, &bytes[at + 8..at + size]));
            at += size;
        }
        out
    }

    #[test]
    fn records_are_laid_out_like_the_documented_structures() {
        let t = two_levels();
        let group = records(&t, RELATION_GROUP, true).unwrap();
        let g = walk(&group);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].1, 80, "GROUP_RELATIONSHIP 加一个 PROCESSOR_GROUP_INFO，64 位");
        assert_eq!(&g[0].2[..4], &[1, 0, 1, 0], "最多 1 组、有 1 组");
        assert_eq!(&g[0].2[24..26], &[12, 12]);
        assert_eq!(u64::from_le_bytes(g[0].2[64..72].try_into().unwrap()), 0xfff);
        assert_eq!(walk(&records(&t, RELATION_GROUP, false).unwrap())[0].1, 76, "32 位的掩码 4 字节");
        let cores = records(&t, RELATION_PROCESSOR_CORE, true).unwrap();
        let c = walk(&cores);
        assert_eq!(c.len(), 12);
        assert!(c.iter().all(|r| r.0 == RELATION_PROCESSOR_CORE && r.1 == 48));
        assert_eq!(c[0].2[1], 0, "慢核的 EfficiencyClass 小");
        assert_eq!(c[11].2[1], 1);
        assert_eq!(u64::from_le_bytes(c[11].2[24..32].try_into().unwrap()), 1 << 11, "快核排在后面");
        assert_eq!(walk(&records(&t, RELATION_PROCESSOR_CORE, false).unwrap())[0].1, 44);
    }

    #[test]
    fn caches_follow_the_cores_that_share_them() {
        let c = records(&two_levels(), RELATION_CACHE, true).unwrap();
        let c = walk(&c);
        // 每核两块一级，慢核 1 块二级，快核 2 块二级
        assert_eq!(c.len(), 12 * 2 + 1 + 2);
        assert!(c.iter().all(|r| r.1 == 56));
        let l2: Vec<u64> =
            c.iter().filter(|r| r.2[0] == 2).map(|r| u64::from_le_bytes(r.2[32..40].try_into().unwrap())).collect();
        assert_eq!(l2, vec![0xf, 0xf0, 0xf00]);
        assert_eq!(u32::from_le_bytes(c[0].2[4..8].try_into().unwrap()), 64 << 10, "头一块是慢核的一级数据");
        assert_eq!(u32::from_le_bytes(c[0].2[8..12].try_into().unwrap()), CACHE_DATA);
    }

    #[test]
    fn the_old_records_and_the_cpu_sets_cover_every_processor() {
        let t = two_levels();
        let old = old_records(&t);
        assert_eq!(old.len(), 32 * (12 + 27 + 1 + 1));
        let field = |i: usize, at: usize| u64::from_le_bytes(old[i * 32 + at..i * 32 + at + 8].try_into().unwrap());
        assert_eq!((field(0, 0), field(0, 8)), (1, 0), "头一条是第 0 个核");
        assert_eq!(field(12, 8), u64::from(RELATION_CACHE));
        assert_eq!(
            old[12 * 32 + 16..12 * 32 + 28],
            [1, ASSOCIATIVITY, 64, 0, 0, 0, 1, 0, 2, 0, 0, 0],
            "慢核的一级数据 64 KB"
        );
        assert_eq!((field(39, 0), field(39, 8)), (0xfff, u64::from(RELATION_NUMA_NODE)));
        assert_eq!((field(40, 0), field(40, 8)), (0xfff, u64::from(RELATION_PROCESSOR_PACKAGE)));
        let sets = cpu_sets(&t);
        assert_eq!(sets.len(), 12 * 32);
        assert_eq!(sets[..16], [0x20, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        // 第 9 个：第二伙快核里的（从 8 起共用二级缓存），快的那一档
        assert_eq!(sets[9 * 32 + 8..9 * 32 + 20], [9, 1, 0, 0, 0, 0, 9, 9, 8, 0, 1, 0]);
    }

    #[test]
    fn all_is_every_kind_and_unknown_relationships_are_refused() {
        let t = two_levels();
        let all = records(&t, RELATION_ALL, true).unwrap();
        let kinds: Vec<u32> = walk(&all).iter().map(|r| r.0).collect();
        let total: usize = [0, 1, 2, 3, 4].iter().map(|&r| records(&t, r, true).unwrap().len()).sum();
        assert_eq!(all.len(), total);
        for r in 0..5 {
            assert!(kinds.contains(&r));
        }
        assert_eq!(records(&t, 0x77, true), None);
    }
}
