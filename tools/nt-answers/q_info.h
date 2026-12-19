/* SPDX-License-Identifier: MIT
 * 查进程、查系统、查时间（ADR 0149）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtQueryInformationProcess、pNtQuerySystemInformation、pNtQuerySystemTime 三个函数；
 * 准备动作 new_handle、weaker_handle，和从旁边看一眼的 process_facts、system_facts、file_time、wait_ms（host.h）。 */

#ifndef PROCESS_QUERY_INFORMATION
#define PROCESS_QUERY_INFORMATION 0x400
#endif
#ifndef PROCESS_QUERY_LIMITED_INFORMATION
#define PROCESS_QUERY_LIMITED_INFORMATION 0x1000
#endif
#ifndef PROCESS_TERMINATE
#define PROCESS_TERMINATE 0x1
#endif

/* 保留的格子里装的是什么：和从旁边看到的逐格比（4 字节一格），写出对得上的字节偏移（十六进制）；一格也对不上写 -。
 * 查之前先把放结果的地方全填成 INFO_FILL：没写到的字节（比如对齐空出来的）不会碰巧对上，也看得出哪几格系统没写（untouched） */
#define INFO_FILL 0xa5
#define INFO_UNTOUCHED 0xa5a5a5a5
static void info_fill(void *buf, ULONG size)
{
    BYTE *at = buf;
    while (size--) *at++ = INFO_FILL;
}
/* 这几个字节还是 info_fill 填的 */
static int info_untouched(const BYTE *at, ULONG size)
{
    while (size--) if (*at++ != INFO_FILL) return 0;
    return 1;
}
static int info_same(const BYTE *at, ULONG_PTR value, ULONG width)
{
    ULONG i;
    for (i = 0; i < width; i++, value >>= 8) if (at[i] != (BYTE)value) return 0;
    return 1;
}
static char *info_where(char *at, const char *what, const BYTE *buf, ULONG size, ULONG_PTR value, ULONG width)
{
    ULONG offset, found = 0, digits; char text[8];

    if (at[-1] != 0 && at[-1] != ' ') *at++ = ' ';
    while (*what) *at++ = *what++;
    *at++ = '=';
    for (offset = 0; offset + width <= size; offset += width < 4 ? width : 4) {
        if (!info_same(buf + offset, value, width)) continue;
        if (found++) *at++ = ',';
        digits = 0;
        do { text[digits] = "0123456789abcdef"[(offset >> (4 * digits)) & 15]; digits++; } while (offset >> (4 * digits));
        while (digits) *at++ = text[--digits];
    }
    if (!found) *at++ = '-';
    *at = 0;
    return at;
}

/* 文档「NtQueryInformationProcess」：ProcessBasicInformation 是 0，PROCESS_BASIC_INFORMATION 是 6 格指针宽的：
 * Reserved1、PebBaseAddress、Reserved2[2]、UniqueProcessId、Reserved3。要 PROCESS_QUERY_INFORMATION 或 PROCESS_QUERY_LIMITED_INFORMATION */
static void q_process_info(void)
{
    ULONG_PTR buf[16], facts[4]; ULONG need; NTS s; HANDLE h; char untouched[80];

    info_fill(buf, sizeof(buf));
    need = 0; s = pNtQueryInformationProcess(CUR, 0, buf, 6 * sizeof(void *), &need);
    SAY("NtQueryInformationProcess/basic", "%08lX need=%lx", CODE(s), (unsigned long)need);
    /* 文档写着保留的格子：第一格的低 4 字节写出来；第三格和 GetProcessAffinityMask 比，第四格的低 4 字节和优先级类别比；
     * 最后一格（Reserved3）没问。64 位上每格 8 字节，没写到的高 4 字节在 untouched 里 */
    process_facts(facts);
    untouched[0] = 0;
    info_where(untouched + 1, "untouched", (BYTE *)buf, 6 * sizeof(void *), INFO_UNTOUCHED, 4);
    SAY("NtQueryInformationProcess/basic_fields", "first=%lx peb_right=%d third_is_affinity=%d fourth_is_priority=%d pid_right=%d %s",
        (unsigned long)(ULONG)buf[0], buf[1] == facts[0], buf[2] == facts[2], (ULONG)buf[3] == facts[3], buf[4] == facts[1], untouched + 1);
    need = 0; s = pNtQueryInformationProcess(CUR, 0, buf, 4, &need);
    SAY("NtQueryInformationProcess/basic_short", "%08lX", CODE(s));
    SAY("NtQueryInformationProcess/basic_short_need", "%lx", (unsigned long)need);
    s = pNtQueryInformationProcess(CUR, 0, buf, 6 * sizeof(void *) + 8, &need);
    SAY("NtQueryInformationProcess/basic_long", "%08lX", CODE(s));
    st("NtQueryInformationProcess/basic_null_need", pNtQueryInformationProcess(CUR, 0, buf, 6 * sizeof(void *), NULL));
    st("NtQueryInformationProcess/bad_class", pNtQueryInformationProcess(CUR, 0x7fff, buf, 8, &need));
    st("NtQueryInformationProcess/bad_handle", pNtQueryInformationProcess((HANDLE)(ULONG_PTR)0x7ffffff0, 0, buf, 6 * sizeof(void *), &need));
    h = new_handle();
    st("NtQueryInformationProcess/not_a_process", pNtQueryInformationProcess(h, 0, buf, 6 * sizeof(void *), &need));
    pNtClose(h);
    h = weaker_handle(CUR, PROCESS_TERMINATE);
    st("NtQueryInformationProcess/no_query_access", pNtQueryInformationProcess(h, 0, buf, 6 * sizeof(void *), &need));
    pNtClose(h);
    h = weaker_handle(CUR, PROCESS_QUERY_LIMITED_INFORMATION);
    s = pNtQueryInformationProcess(h, 0, buf, 6 * sizeof(void *), &need);
    SAY("NtQueryInformationProcess/limited_access", "%08lX pid_right=%d", CODE(s), !s && buf[4] == facts[1]);
    pNtClose(h);
    /* 进程号不是 0、是 4 的倍数（ADR 0196） */
    SAY("NtQueryInformationProcess/pid_by_four", "nonzero=%d by_four=%d", facts[1] != 0, facts[1] % 4 == 0);

    /* 优先级类别（第 18 类）和处理器掩码（第 21 类），ADR 0196：kernel32 的 GetPriorityClass、GetProcessAffinityMask 用它们。
     * 文档「NtQueryInformationProcess」没写这两类，编号和结构照 Wine 的 include/winternl.h：PROCESS_PRIORITY_CLASS 是两个字节
     * （是不是前台、类别），掩码一个指针宽。权限照文档「GetPriorityClass」「GetProcessAffinityMask」：
     * PROCESS_QUERY_INFORMATION 或 PROCESS_QUERY_LIMITED_INFORMATION。
     * 实际多大先放 0x99，答 99 就是没写。类别本身看机器（GitHub 的机器是低于普通），只比它和第 0 类第四格的基本优先级对不对得上：
     * 类别的编号照 Wine 的 PROCESS_PRIOCLASS_*（空闲 1、普通 2、高 3、实时 4、低于普通 5、高于普通 6），
     * 基本优先级照文档「Scheduling Priorities」（配 THREAD_PRIORITY_NORMAL：4、8、13、24、6、10） */
    {
        static const ULONG base_of_class[7] = { 0, 4, 8, 13, 24, 6, 10 };
        ULONG_PTR basic[6] = { 0 };
        BYTE *b = (BYTE *)buf;
        pNtQueryInformationProcess(CUR, 0, basic, sizeof(basic), NULL);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 18, buf, 2, &need);
        SAY("NtQueryInformationProcess/priority_class", "%08lX need=%lx foreground=%x matches_basic=%d after=%x", CODE(s), (unsigned long)need, b[0],
            b[1] >= 1 && b[1] <= 6 && base_of_class[b[1]] == (ULONG)basic[3], b[2]);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 18, buf, 1, &need);
        SAY("NtQueryInformationProcess/priority_class_short", "%08lX need=%lx first=%x", CODE(s), (unsigned long)need, b[0]);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 18, buf, 4, &need);
        SAY("NtQueryInformationProcess/priority_class_long", "%08lX need=%lx first=%x", CODE(s), (unsigned long)need, b[0]);
        h = weaker_handle(CUR, PROCESS_QUERY_LIMITED_INFORMATION);
        st("NtQueryInformationProcess/priority_class_limited_access", pNtQueryInformationProcess(h, 18, buf, 2, NULL));
        pNtClose(h);
        h = weaker_handle(CUR, PROCESS_TERMINATE);
        st("NtQueryInformationProcess/priority_class_no_query_access", pNtQueryInformationProcess(h, 18, buf, 2, NULL));
        pNtClose(h);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 21, buf, sizeof(void *), &need);
        SAY("NtQueryInformationProcess/affinity_mask", "%08lX need=%lx right=%d", CODE(s), (unsigned long)need, buf[0] == facts[2]);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 21, buf, sizeof(void *) - 1, &need);
        SAY("NtQueryInformationProcess/affinity_mask_short", "%08lX need=%lx first=%x", CODE(s), (unsigned long)need, b[0]);
        /* 给两倍大也答成功（第一次问到的）：后面那一半写了什么、实际多大写多少；再看一倍半、三倍 */
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 21, buf, 2 * sizeof(void *), &need);
        SAY("NtQueryInformationProcess/affinity_mask_long", "%08lX need=%lx right=%d second_untouched=%d second=%llx", CODE(s), (unsigned long)need,
            buf[0] == facts[2], info_untouched(b + sizeof(void *), sizeof(void *)), (unsigned long long)buf[1]);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 21, buf, sizeof(void *) + sizeof(void *) / 2, &need);
        SAY("NtQueryInformationProcess/affinity_mask_one_and_half", "%08lX need=%lx right=%d", CODE(s), (unsigned long)need, buf[0] == facts[2]);
        info_fill(buf, sizeof(buf));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 21, buf, 3 * sizeof(void *), &need);
        SAY("NtQueryInformationProcess/affinity_mask_triple", "%08lX need=%lx right=%d rest_untouched=%d", CODE(s), (unsigned long)need,
            buf[0] == facts[2], info_untouched(b + 2 * sizeof(void *), sizeof(void *)));
        h = weaker_handle(CUR, PROCESS_QUERY_LIMITED_INFORMATION);
        st("NtQueryInformationProcess/affinity_mask_limited_access", pNtQueryInformationProcess(h, 21, buf, sizeof(void *), NULL));
        pNtClose(h);
        h = weaker_handle(CUR, PROCESS_TERMINATE);
        st("NtQueryInformationProcess/affinity_mask_no_query_access", pNtQueryInformationProcess(h, 21, buf, sizeof(void *), NULL));
        pNtClose(h);
    }

    /* 内存计数（第 3 类，ADR 0199）：kernel32 的 GlobalMemoryStatusEx 用它（Wine 的 kernelbase）。文档「NtQueryInformationProcess」没写，
     * 结构照 Wine 的 include/winternl.h：VM_COUNTERS 是 10 个 SIZE_T 加一个 ULONG（PageFaultCount，第三格），VM_COUNTERS_EX 再加 PrivateUsage。
     * 64 位 0x58、0x60，32 位 0x2c、0x30。数和机器有关，只问长度、写没写、几个数的关系 */
    {
        BYTE vm[256]; SIZE_T *z = (SIZE_T *)vm; ULONG plain = 11 * sizeof(SIZE_T), ex = 12 * sizeof(SIZE_T), i;
        static const char *names[4] = { "NtQueryInformationProcess/vm_counters_zero", "NtQueryInformationProcess/vm_counters_short",
                                        "NtQueryInformationProcess/vm_counters_between", "NtQueryInformationProcess/vm_counters_long" };
        info_fill(vm, sizeof(vm));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 3, vm, plain, &need);
        /* 工作集（第 5 格）不是 0、不比峰值（第 4 格）大；虚拟大小（第 2 格）不比峰值（第 1 格）大；后面没写 */
        SAY("NtQueryInformationProcess/vm_counters", "%08lX need=%lx working_set_ok=%d virtual_ok=%d after_untouched=%d", CODE(s), (unsigned long)need,
            z[4] != 0 && z[4] <= z[3], z[1] <= z[0], info_untouched(vm + plain, 8));
        info_fill(vm, sizeof(vm));
        need = 0x99; s = pNtQueryInformationProcess(CUR, 3, vm, ex, &need);
        SAY("NtQueryInformationProcess/vm_counters_ex", "%08lX need=%lx private_written=%d after_untouched=%d", CODE(s), (unsigned long)need,
            !info_untouched(vm + plain, sizeof(SIZE_T)), info_untouched(vm + ex, 8));
        /* 0、少一个字节、比短的多 4 个、比长的多 8 个 */
        for (i = 0; i < 4; i++)
        {
            ULONG len = i == 0 ? 0 : i == 1 ? plain - 1 : i == 2 ? plain + 4 : ex + 8;
            info_fill(vm, sizeof(vm));
            need = 0x99; s = pNtQueryInformationProcess(CUR, 3, vm, len, &need);
            SAY(names[i], "%08lX need=%lx written=%d", CODE(s), (unsigned long)need, !info_untouched(vm, sizeof(vm)));
        }
        h = weaker_handle(CUR, PROCESS_QUERY_LIMITED_INFORMATION);
        st("NtQueryInformationProcess/vm_counters_limited_access", pNtQueryInformationProcess(h, 3, vm, plain, NULL));
        pNtClose(h);
        h = weaker_handle(CUR, PROCESS_TERMINATE);
        st("NtQueryInformationProcess/vm_counters_no_query_access", pNtQueryInformationProcess(h, 3, vm, plain, NULL));
        pNtClose(h);
    }
}

/* 处理器信息（第 1 类）：文档「NtQuerySystemInformation」里没有这一类，kernel32 的 GetSystemInfo 拿它填架构、级别、修订号
 * （文档「SYSTEM_INFO structure」）。先给大一点的地方看要多大，再照它要的大小查，和从旁边 GetSystemInfo 看到的逐格比（2 字节一格），
 * 再少给一个字节、不给地方。
 * 最后一道看级别、修订号和 CPUID 第 1 叶的 EAX 是什么关系（Intel 手册卷 2「CPUID」的显示用家族、型号）。 */
static void q_system_cpu(const ULONG_PTR *facts)
{
    BYTE buf[32]; ULONG need, size, signature = (ULONG)facts[11], family, model; NTS s; char layout[240], *at = layout + 1;

    info_fill(buf, sizeof(buf));
    need = 0; s = pNtQuerySystemInformation(1, buf, sizeof(buf), &need);
    SAY("NtQuerySystemInformation/cpu_long", "%08lX need=%lx", CODE(s), (unsigned long)need);
    size = need && need <= sizeof(buf) ? need : sizeof(buf);
    info_fill(buf, sizeof(buf));
    need = 0; s = pNtQuerySystemInformation(1, buf, size, &need);
    SAY("NtQuerySystemInformation/cpu", "%08lX size=%lx need=%lx", CODE(s), (unsigned long)size, (unsigned long)need);
    layout[0] = 0;
    at = info_where(at, "architecture", buf, sizeof(buf), facts[8], 2);
    at = info_where(at, "level", buf, sizeof(buf), facts[9], 2);
    at = info_where(at, "revision", buf, sizeof(buf), facts[10], 2);
    at = info_where(at, "processors", buf, sizeof(buf), facts[4], 2);
    info_where(at, "untouched", buf, sizeof(buf), INFO_UNTOUCHED, 4);
    SAY("NtQuerySystemInformation/cpu_layout", "%s", layout + 1);
    need = 0; s = pNtQuerySystemInformation(1, buf, size - 1, &need);
    SAY("NtQuerySystemInformation/cpu_short", "%08lX need=%lx", CODE(s), (unsigned long)need);
    need = 0; s = pNtQuerySystemInformation(1, NULL, 0, &need);
    SAY("NtQuerySystemInformation/cpu_zero", "%08lX need=%lx", CODE(s), (unsigned long)need);
    st("NtQuerySystemInformation/cpu_null_need", pNtQuerySystemInformation(1, buf, size, NULL));
    model = signature >> 4 & 0xf;
    family = signature >> 8 & 0xf;
    if (family == 6 || family == 0xf) model += (signature >> 16 & 0xf) << 4;
    if (family == 0xf) family += signature >> 20 & 0xff;
    SAY("NtQuerySystemInformation/cpu_from_cpuid", "level_is_family=%d revision_is_model_stepping=%d", facts[9] == family,
        facts[10] == (model << 8 | (signature & 0xf)));
}

/* 性能信息（第 2 类）和时钟调整（第 28 类），ADR 0199：kernel32 的 GlobalMemoryStatusEx、GetSystemTimeAdjustment 用它们（Wine 的 kernelbase）。
 * 文档「NtQuerySystemInformation」说第 2 类是不公开的结构，第 28 类没写；字段的位置照 Wine 的 include/winternl.h：
 * 第 2 类 AvailablePages 在 0x2c、TotalCommittedPages 在 0x30、TotalCommitLimit 在 0x34；第 28 类是调整量、间隔两个 ULONG 加一个 BOOLEAN（关没关）。
 * 数和机器有关，只问长度、写没写、几个数的关系。第 0 类（再查一次）第 4 字节是时钟间隔、第 0xc 字节是物理内存页数（basic_layout 的答案） */
/* 第 23 类（SystemInterruptInformation）：每个处理器一份 6 个 ULONG（24 字节）。Wine 的 cryptbase 借它取随机数，
   给的长度是 PEB 里记的处理器个数乘 24（ADR 0309，PEB 那道在 probe.c 的 q_peb_processors）。只问长度、状态、写没写，不问内容（计数器每次不一样） */
static void q_system_interrupt(void)
{
    static BYTE buf[64 * 24 + 64];
    ULONG_PTR system[16]; ULONG n, need; NTS s;

    system_facts(system);
    n = (ULONG)system[4] * 24;
    if (n + 16 > sizeof(buf)) n = sizeof(buf) - 16;
    info_fill(buf, sizeof(buf));
    need = 0x99; s = pNtQuerySystemInformation(23, buf, n, &need);
    SAY("NtQuerySystemInformation/interrupt", "%08lX need_is_size=%d written=%d after_untouched=%d", CODE(s), need == n,
        !info_untouched(buf, n), info_untouched(buf + n, 16));
    info_fill(buf, sizeof(buf));
    need = 0x99; s = pNtQuerySystemInformation(23, buf, n - 1, &need);
    SAY("NtQuerySystemInformation/interrupt_short", "%08lX need_is_size=%d written=%d", CODE(s), need == n, !info_untouched(buf, sizeof(buf)));
    need = 0x99; s = pNtQuerySystemInformation(23, NULL, 0, &need);
    SAY("NtQuerySystemInformation/interrupt_zero", "%08lX need_is_size=%d", CODE(s), need == n);
    info_fill(buf, sizeof(buf));
    need = 0x99; s = pNtQuerySystemInformation(23, buf, n + 8, &need);
    SAY("NtQuerySystemInformation/interrupt_long", "%08lX need_is_size=%d after_untouched=%d", CODE(s), need == n, info_untouched(buf + n, 16));
    st("NtQuerySystemInformation/interrupt_null_need", pNtQuerySystemInformation(23, buf, n, NULL));
}

static void q_system_more(void)
{
    static BYTE perf[2048];
    BYTE adj[32]; ULONG basic[16], need, size, phys, tick; NTS s;
    static const ULONG adj_lengths[4] = { 0, 11, 13, 16 };
    static const char *adj_names[4] = { "NtQuerySystemInformation/time_adjustment_0", "NtQuerySystemInformation/time_adjustment_11",
                                        "NtQuerySystemInformation/time_adjustment_13", "NtQuerySystemInformation/time_adjustment_16" };
    ULONG i;

    for (i = 0; i < 16; i++) basic[i] = 0;
    pNtQuerySystemInformation(0, basic, sizeof(void *) == 8 ? 64 : 44, NULL);
    tick = basic[1]; phys = basic[3];
    info_fill(perf, sizeof(perf));
    need = 0x99; s = pNtQuerySystemInformation(2, perf, 0, &need);
    SAY("NtQuerySystemInformation/performance_zero", "%08lX need=%lx", CODE(s), (unsigned long)need);
    /* 不说要多大就照 Wine 的结构（0x138） */
    size = need > 0x100 && need <= sizeof(perf) - 16 ? need : 0x138;
    info_fill(perf, sizeof(perf));
    need = 0x99; s = pNtQuerySystemInformation(2, perf, size, &need);
    {
        ULONG avail = *(ULONG *)(perf + 0x2c), committed = *(ULONG *)(perf + 0x30), limit = *(ULONG *)(perf + 0x34);
        SAY("NtQuerySystemInformation/performance", "%08lX need=%lx avail_ok=%d commit_ok=%d after_untouched=%d", CODE(s), (unsigned long)need,
            avail != 0 && avail <= phys, committed != 0 && committed <= limit, info_untouched(perf + size, 16));
    }
    info_fill(perf, sizeof(perf));
    need = 0x99; s = pNtQuerySystemInformation(2, perf, size - 1, &need);
    SAY("NtQuerySystemInformation/performance_short", "%08lX need=%lx written=%d", CODE(s), (unsigned long)need, !info_untouched(perf, sizeof(perf)));
    info_fill(perf, sizeof(perf));
    need = 0x99; s = pNtQuerySystemInformation(2, perf, size + 8, &need);
    SAY("NtQuerySystemInformation/performance_long", "%08lX need=%lx after_untouched=%d", CODE(s), (unsigned long)need, info_untouched(perf + size, 8));

    /* 给得比要的少也答成功（performance_short）：最少要多少。实际要多大和整个结构一样大的写 full（各版本不一样大） */
    {
        static const ULONG lengths[9] = { 1, 4, 0x2c, 0x30, 0x38, 0x100, 0x137, 0x138, 0x157 };
        char text[200], *at = text; ULONG full = size, j;
        for (j = 0; j < 9; j++)
        {
            const char *hex = "0123456789abcdef"; ULONG v, k; char digits[12]; int n = 0;
            need = 0x99; s = pNtQuerySystemInformation(2, perf, lengths[j], &need);
            if (j) *at++ = ' ';
            for (v = lengths[j]; v || !n; v >>= 4) digits[n++] = hex[v & 0xf];
            while (n) *at++ = digits[--n];
            *at++ = ':'; *at++ = CODE(s) ? 'x' : 'o'; *at++ = '/';
            if (need == full) { *at++ = 'f'; *at++ = 'u'; *at++ = 'l'; *at++ = 'l'; }
            else for (v = need, k = 0; v || !k; v >>= 4, k++) digits[n++] = hex[v & 0xf];
            while (n) *at++ = digits[--n];
        }
        *at = 0;
        SAY("NtQuerySystemInformation/performance_lengths", "%s", text);
    }

    info_fill(adj, sizeof(adj));
    need = 0x99; s = pNtQuerySystemInformation(28, adj, 12, &need);
    /* 调整量、关没关看机器（GitHub 的机器在同步时间：调整量和间隔不一样、没关），只问关没关是不是 0 或 1 */
    SAY("NtQuerySystemInformation/time_adjustment", "%08lX need=%lx increment_is_tick=%d disabled_is_bool=%d after_untouched=%d",
        CODE(s), (unsigned long)need, *(ULONG *)(adj + 4) == tick, adj[8] <= 1, info_untouched(adj + 9, 3));
    for (i = 0; i < 4; i++)
    {
        info_fill(adj, sizeof(adj));
        need = 0x99; s = pNtQuerySystemInformation(28, adj, adj_lengths[i], &need);
        SAY(adj_names[i], "%08lX need=%lx written=%d", CODE(s), (unsigned long)need, !info_untouched(adj, sizeof(adj)));
    }
}

/* 时间和时区（里程碑 M5：Everything 显示的修改时间差了三百年。kernel32 的 FileTimeToLocalFileTime 经 ntdll 的 RtlSystemTimeToLocalTime
 * 拿第 3 类的时区偏差，底座没做、答不认，偏差就是没写的内存）。文档「NtQuerySystemInformation」说第 3 类（SystemTimeOfDayInformation）
 * 是 48 字节不公开的；第 44 类（SystemCurrentTimeZoneInformation）、第 102 类（SystemDynamicTimeZoneInformation）文档没写，Wine 的
 * GetTimeZoneInformation、GetDynamicTimeZoneInformation 拿它们填文档「TIME_ZONE_INFORMATION」「DYNAMIC_TIME_ZONE_INFORMATION」（172、432 字节）。
 * 字段的位置照 Wine 的 include/winternl.h 当线索：第 3 类 开机时间、现在、偏差（100 纳秒，UTC 减本地）各 8 字节，再是时区状态 ULONG。
 * 答案和机器在哪个时区无关：只问长度、写到哪、现在在哪、偏差和第 44 类说的对不对得上 */
static ULONG zone_written_to(const BYTE *buf, ULONG size)
{
    while (size && buf[size - 1] == INFO_FILL) size--;
    return size;
}
static void q_system_zone(void)
{
    static const ULONG day_sizes[6] = { 0, 8, 0x20, 0x2f, 0x30, 0x40 }, zone_sizes[4] = { 0, 0xab, 0xac, 0xb0 },
                       dynamic_sizes[4] = { 0, 0x1af, 0x1b0, 0x1c0 };
    static ALIGN8 BYTE day[0x60], zone[0xc0], dynamic[0x1d0];
    static const char *day_names[6] = { "NtQuerySystemInformation/time_of_day_0", "NtQuerySystemInformation/time_of_day_8",
                                        "NtQuerySystemInformation/time_of_day_20", "NtQuerySystemInformation/time_of_day_2f",
                                        "NtQuerySystemInformation/time_of_day_30", "NtQuerySystemInformation/time_of_day_40" },
                      *zone_names[4] = { "NtQuerySystemInformation/time_zone_0", "NtQuerySystemInformation/time_zone_ab",
                                         "NtQuerySystemInformation/time_zone_ac", "NtQuerySystemInformation/time_zone_b0" },
                      *dynamic_names[4] = { "NtQuerySystemInformation/dynamic_zone_0", "NtQuerySystemInformation/dynamic_zone_1af",
                                            "NtQuerySystemInformation/dynamic_zone_1b0", "NtQuerySystemInformation/dynamic_zone_1c0" };
    ULONG i, need, id, offset, found; NTS s; LONGLONG now, boot, bias, expected; LONG minutes;

    for (i = 0; i < 6; i++) {
        info_fill(day, sizeof(day));
        need = 0x99; s = pNtQuerySystemInformation(3, day, day_sizes[i], &need);
        SAY(day_names[i], "%08lX need=%lx written_to=%lx", CODE(s), (unsigned long)need, (unsigned long)zone_written_to(day, sizeof(day)));
    }
    for (i = 0; i < 4; i++) {
        info_fill(zone, sizeof(zone));
        need = 0x99; s = pNtQuerySystemInformation(44, zone, zone_sizes[i], &need);
        SAY(zone_names[i], "%08lX need=%lx written_to=%lx", CODE(s), (unsigned long)need, (unsigned long)zone_written_to(zone, sizeof(zone)));
    }
    for (i = 0; i < 4; i++) {
        info_fill(dynamic, sizeof(dynamic));
        need = 0x99; s = pNtQuerySystemInformation(102, dynamic, dynamic_sizes[i], &need);
        SAY(dynamic_names[i], "%08lX need=%lx written_to=%lx", CODE(s), (unsigned long)need, (unsigned long)zone_written_to(dynamic, sizeof(dynamic)));
    }
    /* 三样一起查：时区（第 44 类）、动态时区（第 102 类）、现在的时间（第 3 类） */
    info_fill(zone, sizeof(zone)); info_fill(dynamic, sizeof(dynamic)); info_fill(day, sizeof(day));
    pNtQuerySystemInformation(44, zone, 0xac, NULL);
    pNtQuerySystemInformation(102, dynamic, 0x1b0, NULL);
    pNtQuerySystemInformation(3, day, 0x30, NULL);
    now = file_time();
    found = 0;
    for (offset = 0; offset + 8 <= 0x30; offset += 8) {
        LONGLONG at; memcpy(&at, day + offset, 8);
        if (at - now < 20000000 && now - at < 20000000) found |= 1u << (offset / 8);
    }
    memcpy(&boot, day, 8); memcpy(&bias, day + 0x10, 8); memcpy(&id, day + 0x18, 4);
    /* TIME_ZONE_INFORMATION：Bias 在 0，StandardDate 在 0x44（wMonth 在 0x46），StandardBias 在 0x54，DaylightDate 在 0x98，DaylightBias 在 0xa8 */
    memcpy(&minutes, zone, 4);
    expected = minutes;
    if (id == 1) { LONG more; memcpy(&more, zone + 0x54, 4); expected += more; }
    if (id == 2) { LONG more; memcpy(&more, zone + 0xa8, 4); expected += more; }
    /* 时区状态（没有夏令时、标准、夏令）跟着机器在哪变，不打；只问它和第 44 类有没有夏令时的规则对不对得上 */
    SAY("NtQuerySystemInformation/time_of_day_layout", "now_at=%lx boot_before_now=%d bias_matches_zone=%d rule_matches_id=%d",
        (unsigned long)found, boot > 0 && boot < now && now - boot < 3650LL * 864000000000LL, bias == expected * 600000000LL,
        (zone[0x46] == 0 && zone[0x47] == 0) == (id == 0) && id <= 2);
    {
        ULONG reserved; LONGLONG boot_bias, sleep_bias;
        memcpy(&reserved, day + 0x1c, 4); memcpy(&boot_bias, day + 0x20, 8); memcpy(&sleep_bias, day + 0x28, 8);
        /* 开机时间的偏差每台、每次不一样（真 Windows 上 0.8～1.2 秒），只问是不是在一分钟以内 */
        SAY("NtQuerySystemInformation/time_of_day_rest", "reserved=%lx boot_bias_small=%d sleep_bias=%llx", (unsigned long)reserved,
            boot_bias >= 0 && boot_bias < 600000000LL, (unsigned long long)sleep_bias);
    }
    /* 单题的 dll 不带 C 运行库（没有 memcmp），自己比 */
    for (i = 0; i < 0xac && zone[i] == dynamic[i]; i++) {}
    SAY("NtQuerySystemInformation/dynamic_zone_layout", "starts_like_zone=%d minutes_multiple_of_15=%d", i == 0xac, minutes % 15 == 0);
}

/* 文档「NtQuerySystemInformation」：SystemBasicInformation 是 0，SYSTEM_BASIC_INFORMATION 是 24 字节保留、4 个指针保留，然后是处理器个数 */
static void q_system_info(void)
{
    ULONG_PTR buf[16], facts[12]; ULONG need, size = sizeof(void *) == 8 ? 64 : 44; NTS s; char layout[240], *at = layout + 1;

    info_fill(buf, sizeof(buf));
    need = 0; s = pNtQuerySystemInformation(0, buf, size, &need);
    system_facts(facts);
    SAY("NtQuerySystemInformation/basic", "%08lX need=%lx processors_match=%d", CODE(s), (unsigned long)need,
        ((BYTE *)buf)[24 + 4 * sizeof(void *)] == (BYTE)facts[4]);
    layout[0] = 0;
    at = info_where(at, "page", (BYTE *)buf, size, facts[0], 4);
    at = info_where(at, "lowest", (BYTE *)buf, size, facts[1], sizeof(void *));
    at = info_where(at, "highest", (BYTE *)buf, size, facts[2], sizeof(void *));
    at = info_where(at, "mask", (BYTE *)buf, size, facts[3], sizeof(void *));
    at = info_where(at, "granularity", (BYTE *)buf, size, facts[5], 4);
    at = info_where(at, "physical_pages", (BYTE *)buf, size, facts[6], 4);
    at = info_where(at, "tick", (BYTE *)buf, size, facts[7], 4);
    info_where(at, "untouched", (BYTE *)buf, size, INFO_UNTOUCHED, 4);
    SAY("NtQuerySystemInformation/basic_layout", "%s", layout + 1);
    need = 0; s = pNtQuerySystemInformation(0, buf, 4, &need);
    SAY("NtQuerySystemInformation/basic_short", "%08lX need=%lx", CODE(s), (unsigned long)need);
    s = pNtQuerySystemInformation(0, buf, size + 8, &need);
    SAY("NtQuerySystemInformation/basic_long", "%08lX need=%lx", CODE(s), (unsigned long)need);
    st("NtQuerySystemInformation/basic_null_need", pNtQuerySystemInformation(0, buf, size, NULL));
    st("NtQuerySystemInformation/bad_class", pNtQuerySystemInformation(0x7fff, buf, 64, &need));
    q_system_cpu(facts);
    q_system_more();
    q_system_interrupt();
    q_system_zone();
}

/* 文档「QueryPerformanceCounter」「QueryPerformanceFrequency」「Acquiring high-resolution time stamps」：计数器只增不减，频率开机后不变；
   NtQueryPerformanceCounter 是它下面那个调用，第二个参数放频率、可以不给（第三十九批，ADR 0204）。
   「写没写」先填 0x99，看变没变；不对齐的放在 8 对齐的缓冲区里挪 1、4 个字节。 */
static int pc_touched(const LARGE_INTEGER *x) { return x->QuadPart != (LONGLONG)0x9999999999999999ULL; }
/* 等系统时间跳一下，马上读计数器；答跳以后的系统时间。最多问一千万次 */
static LONGLONG pc_tick(LARGE_INTEGER *counter)
{
    LARGE_INTEGER a, b; int n = 0;
    pNtQuerySystemTime(&a);
    do pNtQuerySystemTime(&b); while (b.QuadPart == a.QuadPart && ++n < 10000000);
    pNtQueryPerformanceCounter(counter, NULL);
    return b.QuadPart;
}
/* 只读的一格：常量放在只读的数据段里 */
static const ALIGN8 LONGLONG pc_readonly = 0;
static void q_performance_counter(void)
{
    LARGE_INTEGER c, d, f, t1, t2; NTS s; int i, back = 0, moved = 0; LONGLONG dc, dt, expect;
    ALIGN8 BYTE odd[32];

    if (!pNtQueryPerformanceCounter) return;
    c.QuadPart = f.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter(&c, &f);
    SAY("NtQueryPerformanceCounter/basic", "%08lX freq=%llx counter_positive=%d", CODE(s), HEX(f.QuadPart), c.QuadPart > 0);
    c.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter(&c, NULL);
    SAY("NtQueryPerformanceCounter/no_frequency", "%08lX counter_written=%d", CODE(s), pc_touched(&c));
    /* 连读 1000 次：没有一次往回走，有走动 */
    pNtQueryPerformanceCounter(&c, NULL);
    for (i = 0; i < 1000; i++)
    {
        pNtQueryPerformanceCounter(&d, NULL);
        if (d.QuadPart < c.QuadPart) back = 1;
        if (d.QuadPart > c.QuadPart) moved = 1;
        c = d;
    }
    SAY("NtQueryPerformanceCounter/never_back", "back=%d moved=%d", back, moved);
    /* 走的快慢和系统时间对得上：系统时间一格可能有 15.6 毫秒（2022 的机器等 50 毫秒时差过 10%），
       所以两头都等系统时间刚跳的那一下再读计数器，中间等 200 毫秒，两边换成 100 纳秒比，差 10% 以内 */
    pNtQueryPerformanceCounter(&c, &f);
    t1.QuadPart = pc_tick(&c);
    wait_ms(200);
    t2.QuadPart = pc_tick(&d);
    dc = d.QuadPart - c.QuadPart; dt = t2.QuadPart - t1.QuadPart;
    expect = f.QuadPart > 0 ? dc * 10000000 / f.QuadPart : 0;
    SAY("NtQueryPerformanceCounter/rate_matches_system_time", "%d", dt > 0 && expect * 10 >= dt * 9 && expect * 10 <= dt * 11);
    f.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter(NULL, &f);
    SAY("NtQueryPerformanceCounter/null_counter", "%08lX frequency_written=%d", CODE(s), pc_touched(&f));
    st("NtQueryPerformanceCounter/both_null", pNtQueryPerformanceCounter(NULL, NULL));
    f.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter((LARGE_INTEGER *)(ULONG_PTR)1, &f);
    SAY("NtQueryPerformanceCounter/bad_counter", "%08lX frequency_written=%d", CODE(s), pc_touched(&f));
    c.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter(&c, (LARGE_INTEGER *)(ULONG_PTR)1);
    SAY("NtQueryPerformanceCounter/bad_frequency", "%08lX counter_written=%d", CODE(s), pc_touched(&c));
    for (i = 0; i < (int)sizeof(odd); i++) odd[i] = 0x99;
    s = pNtQueryPerformanceCounter((LARGE_INTEGER *)(void *)(odd + 1), NULL);
    SAY("NtQueryPerformanceCounter/counter_misaligned_by_1", "%08lX written=%d", CODE(s), odd[1] != 0x99 || odd[2] != 0x99 || odd[8] != 0x99);
    for (i = 0; i < (int)sizeof(odd); i++) odd[i] = 0x99;
    s = pNtQueryPerformanceCounter((LARGE_INTEGER *)(void *)(odd + 2), NULL);
    SAY("NtQueryPerformanceCounter/counter_misaligned_by_2", "%08lX written=%d", CODE(s), odd[2] != 0x99 || odd[3] != 0x99 || odd[9] != 0x99);
    for (i = 0; i < (int)sizeof(odd); i++) odd[i] = 0x99;
    s = pNtQueryPerformanceCounter((LARGE_INTEGER *)(void *)(odd + 4), NULL);
    SAY("NtQueryPerformanceCounter/counter_misaligned_by_4", "%08lX written=%d", CODE(s), odd[4] != 0x99 || odd[5] != 0x99 || odd[11] != 0x99);
    for (i = 0; i < (int)sizeof(odd); i++) odd[i] = 0x99;
    s = pNtQueryPerformanceCounter(&c, (LARGE_INTEGER *)(void *)(odd + 4));
    SAY("NtQueryPerformanceCounter/frequency_misaligned_by_4", "%08lX written=%d", CODE(s), odd[4] != 0x99 || odd[5] != 0x99 || odd[11] != 0x99);
    /* 只读的一格（Codex T-213 的题稿里有）：先查两个都能写才写，还是写一个算一个 */
    f.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter((LARGE_INTEGER *)(ULONG_PTR)&pc_readonly, &f);
    SAY("NtQueryPerformanceCounter/counter_readonly", "%08lX frequency_written=%d", CODE(s), pc_touched(&f));
    c.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter(&c, (LARGE_INTEGER *)(ULONG_PTR)&pc_readonly);
    SAY("NtQueryPerformanceCounter/frequency_readonly", "%08lX counter_written=%d", CODE(s), pc_touched(&c));
    /* 指针 8 对齐但没有这块内存 */
    c.QuadPart = (LONGLONG)0x9999999999999999ULL;
    s = pNtQueryPerformanceCounter(&c, (LARGE_INTEGER *)(ULONG_PTR)8);
    SAY("NtQueryPerformanceCounter/frequency_unmapped", "%08lX counter_written=%d", CODE(s), pc_touched(&c));
}

/* 文档「NtQuerySystemTime」「GetSystemTimeAsFileTime」：从 1601 年起的 100 纳秒数 */
static void q_system_time(void)
{
    LARGE_INTEGER a, b; LONGLONG now; NTS s;

    s = pNtQuerySystemTime(&a); wait_ms(20); pNtQuerySystemTime(&b);
    SAY("NtQuerySystemTime/moves_forward", "%08lX %d", CODE(s), b.QuadPart > a.QuadPart && b.QuadPart - a.QuadPart < 100000000);
    now = file_time();
    SAY("NtQuerySystemTime/same_as_file_time", "%d", now - b.QuadPart > -10000000 && now - b.QuadPart < 10000000);
    st("NtQuerySystemTime/null", pNtQuerySystemTime(NULL));
    q_performance_counter();
}
