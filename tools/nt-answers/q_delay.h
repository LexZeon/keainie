/* SPDX-License-Identifier: MIT
 * 让这条线程睡一会儿（NtDelayExecution，kernel32 的 Sleep、SleepEx 用它，ADR 0181）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 用到的人先备好：pNtDelayExecution、pNtQuerySystemTime。
 * 依据：文档「KeDelayExecutionThread function (wdm.h)」：能不能被叫醒、睡多久（100 纳秒为单位，负数是从现在起多久，正数是到哪个时刻）；
 * 睡够了答 STATUS_SUCCESS，被叫醒答 STATUS_ALERTED、STATUS_USER_APC。「SleepEx function (synchapi.h)」：0 是让出这一次的时间片，
 * 没有别的线程要跑就马上回来。NtDelayExecution 是它的后两个参数（Wine 的 ntdll 也是这样）。
 * 只问很快就回来的：0、很短的、早就过了的时刻、10 毫秒，还有放时间的地方不对的。
 * 一直睡的（NULL、最长的一段）不问：真 Windows 要是一直睡，出题程序就回不来了。
 * 睡了多久只看大概：用 NtQuerySystemTime 量，不到要睡的一半、或者超过 2 秒就算不对（系统时钟一格 1～16 毫秒）。
 * 睡 0 让出去没有，看当时有没有别的线程在等，同一台机器两遍也会不一样（windows-2025 一遍 40000024、一遍 0，ADR 0183），
 * 这两种都记成 either。 */

static LARGE_INTEGER delay_time;
#define DELAY_FOR(v) (delay_time.QuadPart = (v), &delay_time)
/* 放时间的地方没对齐：里面是 0 */
static union { LONGLONG align; char raw[24]; } delay_raw;

/* 睡一次，说答了什么、睡的长短对不对（至少要睡 at_least，100 纳秒为单位） */
static void delay_ask(const char *id, BOOLEAN alertable, LARGE_INTEGER *interval, LONGLONG at_least)
{
    LARGE_INTEGER before, after; NTS s; LONGLONG slept;
    pNtQuerySystemTime(&before);
    s = pNtDelayExecution(alertable, interval);
    pNtQuerySystemTime(&after);
    slept = after.QuadPart - before.QuadPart;
    SAY(id, "%08lX slept=%s", CODE(s), slept >= at_least / 2 && slept < 20000000 ? "right" : "wrong");
}

/* 睡 0：让出去了答 STATUS_SUCCESS，没有别的线程要跑答 STATUS_NO_YIELD_PERFORMED（40000024，[MS-ERREF]），两种都对 */
static void delay_zero_ask(const char *id, BOOLEAN alertable, LARGE_INTEGER *interval)
{
    NTS s = pNtDelayExecution(alertable, interval);
    if (s == 0 || s == 0x40000024) SAY(id, "either");
    else SAY(id, "%08lX", CODE(s));
}

static void q_delay(void)
{
    LARGE_INTEGER now;

    /* 0：让一下就回来；能被叫醒的、BOOLEAN 给的不是 0 和 1 的，没有排着的 APC，一样 */
    delay_zero_ask("NtDelayExecution/zero", FALSE, DELAY_FOR(0));
    delay_zero_ask("NtDelayExecution/zero_alertable", TRUE, DELAY_FOR(0));
    delay_zero_ask("NtDelayExecution/zero_odd_alertable", 2, DELAY_FOR(0));

    /* 很短的一段、1 毫秒、10 毫秒（只有这个看睡够没有） */
    delay_ask("NtDelayExecution/one_tick", FALSE, DELAY_FOR(-1), 0);
    delay_ask("NtDelayExecution/one_millisecond", FALSE, DELAY_FOR(-10000), 0);
    delay_ask("NtDelayExecution/one_millisecond_alertable", TRUE, DELAY_FOR(-10000), 0);
    delay_ask("NtDelayExecution/ten_milliseconds", FALSE, DELAY_FOR(-100000), 100000);

    /* 时刻：早就过了的、10 毫秒以后的 */
    delay_ask("NtDelayExecution/long_ago", FALSE, DELAY_FOR(1), 0);
    pNtQuerySystemTime(&now);
    delay_ask("NtDelayExecution/ten_milliseconds_from_now", FALSE, DELAY_FOR(now.QuadPart + 100000), 100000);

    /* 放时间的地方：不能读的（没对齐的 1、最高处那一页）、没对齐的（里面是 0） */
    delay_ask("NtDelayExecution/bad_interval", FALSE, (LARGE_INTEGER *)(ULONG_PTR)1, 0);
    delay_ask("NtDelayExecution/top_page_interval", FALSE, (LARGE_INTEGER *)(ULONG_PTR)-4096, 0);
    delay_ask("NtDelayExecution/misaligned_by_1", FALSE, (LARGE_INTEGER *)(void *)(delay_raw.raw + 1), 0);
    delay_zero_ask("NtDelayExecution/misaligned_by_4", FALSE, (LARGE_INTEGER *)(void *)(delay_raw.raw + 4));
}

#undef DELAY_FOR
