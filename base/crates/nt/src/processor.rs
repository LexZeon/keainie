// SPDX-License-Identifier: LGPL-2.1-or-later
//! 处理器特性（ADR 0264）：共享数据页里 `ProcessorFeatures` 那 64 格，文档「IsProcessorFeaturePresent」的 PF_ 各项。
//! 程序不进系统调用、直接读（借来的 kernelbase、ntdll 也是），FAudio 照它挑 SSE2 的转换函数：一格都不填，
//! x86_64 上那几个函数指针就空着，放声音时调到 0（小游戏题，ADR 0263 后来）。
//!
//! 和 CPU 有关的照 cpuid 填：哪一位是什么照 Intel、AMD 公开的说明（Intel SDM 第 2 卷 CPUID、AMD APM 第 3 卷），
//! AVX 这些还要系统开了寄存器状态（OSXSAVE、XCR0）。Mac 上的底座问的是 Rosetta 给这个进程看的 CPU，和程序自己执行
//! cpuid 看到的一样。和 CPU 无关的照 64 位 Windows 的实测（tools/nt-answers/q_processor.h）。

/// 一共几格（`PROCESSOR_FEATURE_MAX`）
pub const COUNT: usize = 64;

/// cpuid 的一位：页、子页、寄存器（0..3 是 eax、ebx、ecx、edx）、第几位
type Bit = (u32, u32, usize, u32);

/// 只看 cpuid 一位的：PF 编号和那一位
const PLAIN: [(usize, Bit); 19] = [
    (2, (1, 0, 3, 8)),             // PF_COMPARE_EXCHANGE_DOUBLE：CMPXCHG8B
    (3, (1, 0, 3, 23)),            // PF_MMX_INSTRUCTIONS_AVAILABLE
    (6, (1, 0, 3, 25)),            // PF_XMMI_INSTRUCTIONS_AVAILABLE：SSE
    (7, (0x8000_0001, 0, 3, 31)),  // PF_3DNOW_INSTRUCTIONS_AVAILABLE
    (8, (1, 0, 3, 4)),             // PF_RDTSC_INSTRUCTION_AVAILABLE
    (10, (1, 0, 3, 26)),           // PF_XMMI64_INSTRUCTIONS_AVAILABLE：SSE2
    (13, (1, 0, 2, 0)),            // PF_SSE3_INSTRUCTIONS_AVAILABLE
    (14, (1, 0, 2, 13)),           // PF_COMPARE_EXCHANGE128：CMPXCHG16B
    (17, (1, 0, 2, 27)),           // PF_XSAVE_ENABLED：OSXSAVE，系统开了 XSAVE
    (22, (7, 0, 1, 0)),            // PF_RDWRFSGSBASE_AVAILABLE
    (28, (1, 0, 2, 30)),           // PF_RDRAND_INSTRUCTION_AVAILABLE
    (32, (0x8000_0001, 0, 3, 27)), // PF_RDTSCP_INSTRUCTION_AVAILABLE
    (33, (7, 0, 2, 22)),           // PF_RDPID_INSTRUCTION_AVAILABLE
    (35, (0x8000_0001, 0, 2, 29)), // PF_MONITORX_INSTRUCTION_AVAILABLE
    (36, (1, 0, 2, 9)),            // PF_SSSE3_INSTRUCTIONS_AVAILABLE
    (37, (1, 0, 2, 19)),           // PF_SSE4_1_INSTRUCTIONS_AVAILABLE
    (38, (1, 0, 2, 20)),           // PF_SSE4_2_INSTRUCTIONS_AVAILABLE
    (42, (7, 0, 1, 9)),            // PF_ERMS_AVAILABLE
    (60, (7, 0, 1, 8)),            // PF_BMI2_INSTRUCTIONS_AVAILABLE
];
/// PF_MOVDIR64B_INSTRUCTION_AVAILABLE（61）：cpuid 7 页 ecx 第 28 位
const MOVDIR64B: (usize, Bit) = (61, (7, 0, 2, 28));

/// 64 位 Windows 一定开着的：PF_PAE_ENABLED（长模式要 PAE）、PF_NX_ENABLED（64 位程序的 DEP 关不掉）。
/// PF_FASTFAIL_AVAILABLE（23）真 Windows 是 1，可底座还不会照 fail-fast 结束 `int 0x29`：答了 1，运行库出错时就会走那条路，
/// 先答 0（运行库照文档改用 TerminateProcess），会了再改（ADR 0264「还没做」）。
/// PF_SSE_DAZ_MODE_AVAILABLE（11）真 Windows 2022、2025 都答 0，哪怕 CPU 有 DAZ（FXSAVE 的 MXCSR_MASK 第 6 位是 1），照答 0
const ALWAYS: [usize; 2] = [9, 12];

/// 照 cpuid（`cpuid(页, 子页)` 答 eax、ebx、ecx、edx）、XCR0（系统开了哪些寄存器状态，没开 OSXSAVE 时给 0）算出 64 格。
pub fn features(cpuid: impl Fn(u32, u32) -> [u32; 4], xcr0: u64) -> [u8; COUNT] {
    let highest = cpuid(0, 0)[0];
    let highest_extended = cpuid(0x8000_0000, 0)[0];
    let bit = |(page, sub, register, at): Bit| {
        let there = if page >= 0x8000_0000 { page <= highest_extended } else { page <= highest };
        there && cpuid(page, sub)[register] >> at & 1 == 1
    };
    let mut table = [0u8; COUNT];
    for (pf, which) in PLAIN.into_iter().chain([MOVDIR64B]) {
        table[pf] = u8::from(bit(which));
    }
    for pf in ALWAYS {
        table[pf] = 1;
    }
    // PF_AVX：还要系统存 YMM（XCR0 第 1、2 位）；PF_AVX2 在它上面；PF_AVX512F 还要存掩码寄存器和 ZMM（第 5、6、7 位）
    let avx = bit((1, 0, 2, 28)) && bit((1, 0, 2, 27)) && xcr0 & 0b110 == 0b110;
    table[39] = u8::from(avx);
    table[40] = u8::from(avx && bit((7, 0, 1, 5)));
    table[41] = u8::from(avx && bit((7, 0, 1, 16)) && xcr0 & 0xe0 == 0xe0);
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// 照几页 cpuid 答；没写的页答 0
    fn cpu(pages: &[((u32, u32), [u32; 4])]) -> impl Fn(u32, u32) -> [u32; 4] {
        let pages: HashMap<_, _> = pages.iter().copied().collect();
        move |page, sub| pages.get(&(page, sub)).copied().unwrap_or_default()
    }

    fn present(table: &[u8; COUNT]) -> Vec<usize> {
        (0..COUNT).filter(|&pf| table[pf] != 0).collect()
    }

    /// Rosetta 给 x86_64 进程看的那种：SSE 到 SSE4.2、CX16、RDTSCP，没有 AVX、XSAVE（machdep.cpu.features）
    #[test]
    fn a_cpu_without_avx() {
        let edx1 = 1 << 4 | 1 << 8 | 1 << 23 | 1 << 24 | 1 << 25 | 1 << 26;
        let ecx1 = 1 << 0 | 1 << 9 | 1 << 13 | 1 << 19 | 1 << 20;
        let table = features(
            cpu(&[
                ((0, 0), [7, 0, 0, 0]),
                ((1, 0), [0, 0, ecx1, edx1]),
                ((0x8000_0000, 0), [0x8000_0008, 0, 0, 0]),
                ((0x8000_0001, 0), [0, 0, 0, 1 << 27]),
            ]),
            0,
        );
        assert_eq!(present(&table), [2, 3, 6, 8, 9, 10, 12, 13, 14, 32, 36, 37, 38]);
    }

    /// AVX 要系统开了 YMM 才算：CPU 有、系统没开（XCR0 没有那两位）不算；AVX2 跟着 AVX；AVX-512 还要 ZMM
    #[test]
    fn avx_needs_the_system_to_save_registers() {
        let ecx1 = 1 << 26 | 1 << 27 | 1 << 28;
        let pages = [((0, 0), [7, 0, 0, 0]), ((1, 0), [0, 0, ecx1, 0]), ((7, 0), [0, 1 << 5 | 1 << 16, 0, 0])];
        let without = features(cpu(&pages), 0b11);
        assert_eq!((without[17], without[39], without[40], without[41]), (1, 0, 0, 0));
        let with = features(cpu(&pages), 0b111);
        assert_eq!((with[39], with[40], with[41]), (1, 1, 0));
        let wide = features(cpu(&pages), 0xe7);
        assert_eq!((wide[39], wide[40], wide[41]), (1, 1, 1));
        // 没有 OSXSAVE：XCR0 读不了，也不算
        let pages = [((0, 0), [7, 0, 0, 0]), ((1, 0), [0, 0, 1 << 28, 0]), ((7, 0), [0, 1 << 5, 0, 0])];
        assert_eq!(features(cpu(&pages), 0b111)[39], 0);
    }

    /// 最高页不到 7、扩展页不到 0x80000001：那几页的答案不算（老 CPU 上那里是别的东西）
    #[test]
    fn pages_past_the_highest_do_not_count() {
        let pages = [
            ((0, 0), [1, 0, 0, 0]),
            ((7, 0), [0, u32::MAX, u32::MAX, 0]),
            ((0x8000_0000, 0), [0x8000_0000, 0, 0, 0]),
            ((0x8000_0001, 0), [0, 0, u32::MAX, u32::MAX]),
        ];
        assert_eq!(present(&features(cpu(&pages), 0)), [9, 12]);
    }

    /// cpuid 每一位都开着也是 0 的：DAZ（真 Windows 不报）、ARM 的、64 位 Windows 上没有的、虚拟化的、还没做的 fail-fast
    #[test]
    fn the_rest() {
        let all = [((0, 0), [7, 0, 0, 0]), ((1, 0), [u32::MAX; 4]), ((7, 0), [u32::MAX; 4])];
        let table = features(cpu(&all), u64::MAX);
        for pf in [0, 1, 4, 5, 11, 15, 16, 18, 19, 20, 21, 23, 24, 25, 26, 27, 29, 30, 31, 34, 43, 50, 59, 62, 63] {
            assert_eq!(table[pf], 0, "{pf}");
        }
    }
}
