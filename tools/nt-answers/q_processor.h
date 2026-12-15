/* SPDX-License-Identifier: MIT
 * 处理器特性（ADR 0264）：文档「IsProcessorFeaturePresent」的 PF_ 各项。程序不进系统调用、直接读共享数据页里的那 64 格
 * （借来的 kernelbase、ntdll 也是），只有「整卷」有。
 * 和 CPU 有关的不问值（真 Windows 的机器和 Mac 的不一样），问「和 cpuid 说的一样不一样」：cpuid 各位的意思照 Intel、AMD 公开的
 * 说明（Intel SDM 第 2 卷 CPUID、AMD APM 第 3 卷），AVX 这些还要看系统开没开（OSXSAVE、XGETBV 读 XCR0）。
 * 和 CPU 无关的（64 位 Windows 一定开的、别的处理器才有的）问值。跟虚拟化有关的两项只打出来，不比。 */
#include <cpuid.h>

/* cpuid 的一位：寄存器 0..3 是 eax、ebx、ecx、edx。这一页没有就是 0 */
static int processor_cpuid(unsigned leaf, unsigned sub, int reg, int bit)
{
    unsigned r[4] = {0, 0, 0, 0};
    if (__get_cpuid_max(leaf & 0x80000000u, NULL) < leaf) return 0;
    __cpuid_count(leaf, sub, r[0], r[1], r[2], r[3]);
    return (r[reg] >> bit) & 1;
}

/* 系统开了哪些寄存器状态（XCR0）：OSXSAVE 开着才能读 */
static unsigned long long processor_xcr0(void)
{
    unsigned lo, hi;
    if (!processor_cpuid(1, 0, 2, 27)) return 0;
    __asm__ volatile("xgetbv" : "=a"(lo), "=d"(hi) : "c"(0));
    return (unsigned long long)hi << 32 | lo;
}

/* SSE 的 DAZ 模式：FXSAVE 存下的 MXCSR_MASK 第 6 位（是 0 时按默认的 0xFFBF，没有 DAZ）。Intel SDM 第 1 卷 11.6.3 */
static int processor_daz(void)
{
    static unsigned char area[512 + 16];
    unsigned char *at = (unsigned char *)(((ULONG_PTR)area + 15) & ~(ULONG_PTR)15);
    unsigned mask;
    if (!processor_cpuid(1, 0, 3, 24)) return 0;
    memset(at, 0, 512);
    __asm__ volatile("fxsave %0" : "=m"(*(unsigned char (*)[512])at));
    memcpy(&mask, at + 28, 4);
    return mask ? !!(mask & 0x40) : 0;
}

static void q_processor(void)
{
    char id[64];
    unsigned long long xcr0 = processor_xcr0(), present = 0, expected = 0;
    int avx = processor_cpuid(1, 0, 2, 28) && (xcr0 & 6) == 6;
    /* 和 cpuid 对得上的：PF 编号、cpuid 算出来的 */
    struct { int pf; int want; } same[] = {
        {2, processor_cpuid(1, 0, 3, 8)},                 /* CMPXCHG8B */
        {3, processor_cpuid(1, 0, 3, 23)},                /* MMX */
        {6, processor_cpuid(1, 0, 3, 25)},                /* SSE */
        {7, processor_cpuid(0x80000001u, 0, 3, 31)},      /* 3DNow! */
        {8, processor_cpuid(1, 0, 3, 4)},                 /* RDTSC */
        {10, processor_cpuid(1, 0, 3, 26)},               /* SSE2 */
        {11, processor_daz()},                            /* DAZ：真 Windows 2022、2025 有也不报（这题答 0） */
        {13, processor_cpuid(1, 0, 2, 0)},                /* SSE3 */
        {14, processor_cpuid(1, 0, 2, 13)},               /* CMPXCHG16B */
        {17, processor_cpuid(1, 0, 2, 27)},               /* XSAVE，系统开了（OSXSAVE） */
        {22, processor_cpuid(7, 0, 1, 0)},                /* RDFSBASE 这些 */
        {28, processor_cpuid(1, 0, 2, 30)},               /* RDRAND */
        {32, processor_cpuid(0x80000001u, 0, 3, 27)},     /* RDTSCP */
        {33, processor_cpuid(7, 0, 2, 22)},               /* RDPID */
        {35, processor_cpuid(0x80000001u, 0, 2, 29)},     /* MONITORX */
        {36, processor_cpuid(1, 0, 2, 9)},                /* SSSE3 */
        {37, processor_cpuid(1, 0, 2, 19)},               /* SSE4.1 */
        {38, processor_cpuid(1, 0, 2, 20)},               /* SSE4.2 */
        {39, avx},                                        /* AVX：还要系统存 YMM */
        {40, avx && processor_cpuid(7, 0, 1, 5)},         /* AVX2 */
        {41, processor_cpuid(7, 0, 1, 16) && (xcr0 & 0xe6) == 0xe6}, /* AVX-512F：还要系统存 ZMM、掩码寄存器 */
        {42, processor_cpuid(7, 0, 1, 9)},                /* ERMS */
    };
    /* 新的几种：Windows 2022 不认识、CPU 有也不报，2025 照 cpuid 报，所以只问「没报 CPU 没有的」
     * （运行 49441777650：2022 那台 CPU 有 MOVDIR64B，这道「一样不一样」就从 1 变成了 0） */
    struct { int pf; int want; } newer[] = {
        {60, processor_cpuid(7, 0, 1, 8)},                /* BMI2 */
        {61, processor_cpuid(7, 0, 2, 28)},               /* MOVDIR64B */
    };
    /* 和 CPU 无关的：64 位 Windows 上的值 */
    struct { int pf; int value; } fixed[] = {
        {0, 0}, {1, 0}, {4, 0}, {5, 0}, {9, 1}, {12, 1}, {15, 0}, {16, 0}, {23, 1}, {63, 0},
    };
    /* 别的处理器（ARM）才有的：一项也不该有 */
    static const int arm[] = {18, 19, 24, 25, 26, 27, 29, 30, 31, 34, 43, 44, 45, 46, 47, 48, 49, 50,
                              51, 52, 53, 54, 55, 56, 57, 58, 59, 62};
    unsigned i;
    int any = 0;

    for (i = 0; i < 64; i++)
        if (IsProcessorFeaturePresent(i)) present |= 1ull << i;
    for (i = 0; i < sizeof(same) / sizeof(same[0]); i++)
    {
        int got = IsProcessorFeaturePresent(same[i].pf) ? 1 : 0;
        if (same[i].want) expected |= 1ull << same[i].pf;
        snprintf(id, sizeof(id), "Processor/pf_%d_matches_cpuid", same[i].pf);
        SAY(id, "%d", got == same[i].want);
    }
    for (i = 0; i < sizeof(newer) / sizeof(newer[0]); i++)
    {
        int got = IsProcessorFeaturePresent(newer[i].pf) ? 1 : 0;
        if (newer[i].want) expected |= 1ull << newer[i].pf;
        snprintf(id, sizeof(id), "Processor/pf_%d_not_beyond_cpuid", newer[i].pf);
        SAY(id, "%d", !(got && !newer[i].want));
    }
    for (i = 0; i < sizeof(fixed) / sizeof(fixed[0]); i++)
    {
        snprintf(id, sizeof(id), "Processor/pf_%d", fixed[i].pf);
        SAY(id, "%d", IsProcessorFeaturePresent(fixed[i].pf) ? 1 : 0);
    }
    for (i = 0; i < sizeof(arm) / sizeof(arm[0]); i++) any |= IsProcessorFeaturePresent(arm[i]) ? 1 : 0;
    SAY("Processor/arm_features", "%d", any);
    /* 64 以后没有格子了（也都是 ARM 的） */
    for (any = 0, i = 64; i < 128; i++) any |= IsProcessorFeaturePresent(i) ? 1 : 0;
    SAY("Processor/pf_64_and_up", "%d", any);
    /* 不比：虚拟化的两项，和整张表、cpuid 算出来的（看差在哪） */
    SAY("info_processor_slat_virt", "%d %d", IsProcessorFeaturePresent(20) ? 1 : 0, IsProcessorFeaturePresent(21) ? 1 : 0);
    SAY("info_processor_present", "%016llx", present);
    SAY("info_processor_expected", "%016llx xcr0=%llx", expected, xcr0);
}
