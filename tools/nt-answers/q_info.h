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
}
