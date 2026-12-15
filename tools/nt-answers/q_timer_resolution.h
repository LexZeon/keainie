/* SPDX-License-Identifier: MIT
 * 系统时钟的精度（NtQueryTimerResolution、NtSetTimerResolution，ADR 0267、0268 的下一步）。只在整卷问。
 * 用处：程序要了 1 毫秒精度（timeBeginPeriod(1)，或者直接 NtSetTimerResolution）时，底座才在等的那一下开 Mach 的时间约束调度；
 * 底座先得知道真 Windows 在这两个调用上答什么，借来的 kernel32 的 timeBeginPeriod 进不进 ntdll。
 * 公开依据：文档「ExSetTimerResolution function (wdm.h)」：要的精度以 100 纳秒为单位，TRUE 是设、FALSE 是撤，答实际设上的精度；
 * 「timeBeginPeriod function (timeapi.h)」：要几毫秒的最小精度，和 timeEndPeriod 成对。
 * 接口（参数的次序、类型）照 Wine 的 dlls/ntdll/unix/sync.c 当线索：
 *   NtQueryTimerResolution(ULONG *最粗, ULONG *最细, ULONG *现在)，NtSetTimerResolution(ULONG 要的, BOOLEAN 设还是撤, ULONG *现在)，
 *   都是 100 纳秒为单位。放结果的地方先填 0xa5a5a5a5，才看得出写没写。答案只问关系，不问具体数（这台机器、别的进程要过的精度都会让「现在」不一样）：
 *   最粗是不是 156250（15.625 毫秒）、最细在不在 1 毫秒以内、现在在不在最细和最粗之间。
 * 次序要紧：先问「没设过就撤」，再设、撤；最后用「撤的时候答不答没设过」看 winmm 的 timeBeginPeriod(1) 有没有经过 NtSetTimerResolution。
 * 函数自己用 GetProcAddress 拿（winmm 用 LoadLibraryW），不改链接。 */

typedef NTS (NTAPI *timer_query_t)(ULONG *, ULONG *, ULONG *);
typedef NTS (NTAPI *timer_set_t)(ULONG, BOOLEAN, ULONG *);

static void q_timer_resolution(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"), mm = LoadLibraryW(L"winmm.dll");
    timer_query_t query = (timer_query_t)(void *)GetProcAddress(nt, "NtQueryTimerResolution");
    timer_set_t set = (timer_set_t)(void *)GetProcAddress(nt, "NtSetTimerResolution");
    UINT (WINAPI *begin)(UINT) = mm ? (void *)GetProcAddress(mm, "timeBeginPeriod") : NULL;
    UINT (WINAPI *end)(UINT) = mm ? (void *)GetProcAddress(mm, "timeEndPeriod") : NULL;
    ULONG coarsest = 0xa5a5a5a5, finest = 0xa5a5a5a5, now = 0xa5a5a5a5, got = 0, a, b, c;
    NTS s;

    if (!query || !set) {
        SAY("TimerResolution/query", "no_function");
        return;
    }
    /* 查：最粗、最细、现在 */
    s = query(&coarsest, &finest, &now);
    SAY("TimerResolution/query", "%08lX written=%d coarsest_is_15_625ms=%d finest_within_1ms=%d finest_le_coarsest=%d now_in_range=%d",
        CODE(s), coarsest != 0xa5a5a5a5 && finest != 0xa5a5a5a5 && now != 0xa5a5a5a5, coarsest == 156250, finest > 0 && finest <= 10000,
        finest <= coarsest, now >= finest && now <= coarsest);
    /* 具体数跟着机器、别的进程变，只当说明（info_ 开头的行比答案时跳过），实现时照它定「最细」 */
    printf("info_TimerResolution\tcoarsest=%lu finest=%lu now=%lu\n", (unsigned long)coarsest, (unsigned long)finest, (unsigned long)now);
    /* 放答案的地方是空的 */
    SAY("TimerResolution/query_null_coarsest", "%08lX", CODE(query(NULL, &b, &c)));
    SAY("TimerResolution/query_null_finest", "%08lX", CODE(query(&a, NULL, &c)));
    SAY("TimerResolution/query_null_now", "%08lX", CODE(query(&a, &b, NULL)));

    /* 没设过就撤 */
    got = 0xa5a5a5a5;
    s = set(10000, FALSE, &got);
    SAY("TimerResolution/unset_never_set", "%08lX now_written=%d", CODE(s), got != 0xa5a5a5a5);

    /* 设 1 毫秒：答的「现在」不粗过 1 毫秒；再查也是 */
    got = 0xa5a5a5a5;
    s = set(10000, TRUE, &got);
    SAY("TimerResolution/set_1ms", "%08lX now_within_1ms=%d", CODE(s), got > 0 && got <= 10000);
    now = 0xa5a5a5a5;
    s = query(&a, &b, &now);
    SAY("TimerResolution/query_after_set_1ms", "%08lX now_within_1ms=%d", CODE(s), now > 0 && now <= 10000);
    /* 要的比最细还细：给到最细 */
    got = 0;
    s = set(1, TRUE, &got);
    SAY("TimerResolution/set_finer_than_finest", "%08lX now_is_finest=%d", CODE(s), got == finest);
    /* 设了两次，撤两次：第二次答不答没设过 */
    got = 0;
    s = set(1, FALSE, &got);
    SAY("TimerResolution/unset_after_two_sets", "%08lX now_in_range=%d", CODE(s), got >= finest && got <= coarsest);
    s = set(1, FALSE, &got);
    SAY("TimerResolution/unset_again", "%08lX", CODE(s));

    /* 放「现在」的地方是空的：答什么，设上了没有（撤一次看答不答没设过） */
    s = set(10000, TRUE, NULL);
    SAY("TimerResolution/set_null_now", "%08lX", CODE(s));
    s = set(10000, FALSE, &got);
    SAY("TimerResolution/unset_after_set_null_now", "%08lX", CODE(s));

    /* 要的比最粗还粗 */
    got = 0;
    s = set(10000000, TRUE, &got);
    SAY("TimerResolution/set_coarser_than_coarsest", "%08lX now_in_range=%d", CODE(s), got >= finest && got <= coarsest);
    s = set(10000000, FALSE, &got);
    SAY("TimerResolution/unset_after_set_coarse", "%08lX", CODE(s));

    /* winmm 的 timeBeginPeriod(1) 经不经过 NtSetTimerResolution：经过的话，之后撤一次不答没设过 */
    if (!begin || !end) {
        SAY("TimerResolution/time_begin_period_sets", "no_winmm");
        return;
    }
    s = set(10000, FALSE, &got);
    SAY("TimerResolution/before_time_begin_period_unset", "%08lX", CODE(s));
    a = begin(1);
    s = set(10000, FALSE, &got);
    SAY("TimerResolution/time_begin_period_sets", "begin=%lu unset_after=%08lX", (unsigned long)a, CODE(s));
    SAY("TimerResolution/time_end_period", "%lu", (unsigned long)end(1));
}
