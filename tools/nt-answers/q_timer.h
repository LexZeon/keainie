/* SPDX-License-Identifier: MIT
 * 可等待计时器（NtCreateTimer、NtOpenTimer、NtSetTimer、NtCancelTimer、NtQueryTimer，ADR 0292）。只在整卷问。
 * 用处：SDL3 的精确等待（每帧 CreateWaitableTimerExW 带 CREATE_WAITABLE_TIMER_HIGH_RESOLUTION）、很多游戏控帧率都靠它，底座以前没有。
 * 公开依据：文档「ZwCreateTimer」（句柄放在哪、权限、OBJECT_ATTRIBUTES、TIMER_TYPE：NotificationTimer 0 手动、SynchronizationTimer 1 自动）、
 * 「ZwOpenTimer」「ZwSetTimer」（句柄、到点时间、APC、APC 的参数、ResumeTimer、周期毫秒、以前的状态放在哪）、「ZwCancelTimer」（句柄、
 * 现在的状态放在哪）、「CreateWaitableTimerExW」「SetWaitableTimer」「CancelWaitableTimer」、「Synchronization Object Security and Access Rights」
 * （TIMER_ALL_ACCESS 0x1F0003、TIMER_QUERY_STATE 1、TIMER_MODIFY_STATE 2）。NtQueryTimer 的参数照 Wine 的 winternl.h 当线索：
 * 句柄、类（TimerBasicInformation 0）、放在哪、多大、实际多大放在哪；TIMER_BASIC_INFORMATION 是剩下的时间（LARGE_INTEGER）和状态（BOOLEAN），16 个字节。
 * 和时间有关的只问关系、范围放得很宽（机器忙时会晚），不打具体的毫秒数。函数自己用 GetProcAddress 拿，printf 的参数里不放有副作用的调用。 */

typedef NTS (NTAPI *tm_create_t)(HANDLE *, ACCESS_MASK, OATTR *, int);
typedef NTS (NTAPI *tm_open_t)(HANDLE *, ACCESS_MASK, OATTR *);
typedef NTS (NTAPI *tm_set_t)(HANDLE, const LARGE_INTEGER *, void *, void *, BOOLEAN, LONG, BOOLEAN *);
typedef NTS (NTAPI *tm_cancel_t)(HANDLE, BOOLEAN *);
typedef NTS (NTAPI *tm_query_t)(HANDLE, int, void *, ULONG, ULONG *);

#define TM_ALL 0x1F0003
#define TM_UNTOUCHED ((HANDLE)(ULONG_PTR)0xa5a5a5a5)

static tm_create_t tm_create;
static tm_open_t tm_open;
static tm_set_t tm_set;
static tm_cancel_t tm_cancel;
static tm_query_t tm_query;
static volatile LONG tm_apc_calls;
static void *volatile tm_apc_arg;

static void CALLBACK tm_apc(void *arg, DWORD low, DWORD high)
{
    (void)low;
    (void)high;
    tm_apc_arg = arg;
    InterlockedIncrement(&tm_apc_calls);
}

static double tm_ms(LARGE_INTEGER from)
{
    LARGE_INTEGER now, f;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&f);
    return (double)(now.QuadPart - from.QuadPart) * 1000.0 / (double)f.QuadPart;
}

static HANDLE tm_new(int type)
{
    HANDLE h = NULL;
    return tm_create(&h, TM_ALL, NULL, type) >= 0 ? h : NULL;
}

/* 相对的到点时间：从现在起 `ms` 毫秒（负数，100 纳秒为单位） */
static LARGE_INTEGER tm_after(LONGLONG ms)
{
    LARGE_INTEGER due;
    due.QuadPart = -ms * 10000;
    return due;
}

/* 剩下的时间归类（第二版细分了第一版的 other）：零、10 秒以内的正数、10 秒以内的负数、约等于负的开机时长（GetTickCount64 换成
 * 100 纳秒，差 10 秒以内）、约等于负的系统时间（1601 年起）、别的正数、别的负数 */
static const char *tm_kind(LONGLONG t)
{
    LONGLONG up = (LONGLONG)GetTickCount64() * 10000, sys, d;
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    sys = (LONGLONG)(((ULONGLONG)ft.dwHighDateTime << 32) | ft.dwLowDateTime);
    if (t == 0) return "zero";
    if (t > 0 && t <= 100000000) return "small_pos";
    if (t < 0 && t >= -100000000) return "small_neg";
    d = t + up;
    if (d >= -100000000 && d <= 100000000) return "minus_uptime";
    d = t + sys;
    if (d >= -100000000 && d <= 100000000) return "minus_system_time";
    return t > 0 ? "other_pos" : "other_neg";
}

/* 建一个：成功时打句柄是不是 4 的倍数、触发没有；失败时打句柄动没动 */
static void tm_create_ask(const char *id, ACCESS_MASK access, OATTR *o, int type)
{
    HANDLE h = TM_UNTOUCHED;
    NTS s = tm_create(&h, access, o, type);
    int ok = h != TM_UNTOUCHED && h && !((ULONG_PTR)h & 3);
    DWORD w;
    if (s < 0) {
        SAY(id, "%08lX handle=%s", CODE(s), h == TM_UNTOUCHED ? "untouched" : h ? "other" : "zero");
        return;
    }
    w = WaitForSingleObject(h, 0);
    SAY(id, "%08lX handle_ok=%d wait=%lX", CODE(s), ok, w);
    pNtClose(h);
}

static void tm_win32_create(const char *id, DWORD flags)
{
    HANDLE h;
    DWORD e, w = 0xa5a5;
    SetLastError(0xdead);
    h = CreateWaitableTimerExW(NULL, NULL, flags, TM_ALL);
    e = GetLastError();
    if (h) w = WaitForSingleObject(h, 0);
    SAY(id, "ok=%d error=%lu wait=%lX", h != NULL, e, w);
    if (h) CloseHandle(h);
}

static void tm_query_ask(const char *id, HANDLE h, int cls, ULONG length, int give_returned)
{
    unsigned char b[32];
    ULONG got = 0xa5a5a5a5;
    NTS s;
    LONGLONG remaining;
    memset(b, 0xa5, sizeof b);
    s = tm_query(h, cls, b, length, give_returned ? &got : NULL);
    memcpy(&remaining, b, 8);
    if (s < 0) {
        SAY(id, "%08lX returned=%lX", CODE(s), (unsigned long)got);
        return;
    }
    SAY(id, "%08lX returned=%lu remaining=%s state=%u after=%02X", CODE(s), (unsigned long)got, tm_kind(remaining), b[8], b[9]);
}

static void q_timer(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    struct object_name n;
    OATTR o;
    HANDLE root = NULL, h, h2, ev;
    NTS s;
    BOOLEAN prev, state;
    LARGE_INTEGER due, start;
    FILETIME ft;
    DWORD w1, w2, e;
    double elapsed;
    int count, ok;

    tm_create = (tm_create_t)(void *)GetProcAddress(nt, "NtCreateTimer");
    tm_open = (tm_open_t)(void *)GetProcAddress(nt, "NtOpenTimer");
    tm_set = (tm_set_t)(void *)GetProcAddress(nt, "NtSetTimer");
    tm_cancel = (tm_cancel_t)(void *)GetProcAddress(nt, "NtCancelTimer");
    tm_query = (tm_query_t)(void *)GetProcAddress(nt, "NtQueryTimer");
    if (!tm_create || !tm_open || !tm_set || !tm_cancel || !tm_query) {
        SAY("NtCreateTimer/notification", "no_function");
        return;
    }

    /* 建：两种类型、类型不对、放句柄的地方是空的、不要权限；Win32 的几种标志 */
    tm_create_ask("NtCreateTimer/notification", TM_ALL, NULL, 0);
    tm_create_ask("NtCreateTimer/synchronization", TM_ALL, NULL, 1);
    tm_create_ask("NtCreateTimer/bad_type", TM_ALL, NULL, 2);
    tm_create_ask("NtCreateTimer/bad_type_negative", TM_ALL, NULL, -1);
    tm_create_ask("NtCreateTimer/no_access", 0, NULL, 0);
    st("NtCreateTimer/null_handle", tm_create(NULL, TM_ALL, NULL, 0));
    names_attr(&o, NULL, NULL);
    tm_create_ask("NtCreateTimer/unnamed_attributes", TM_ALL, &o, 1);
    tm_win32_create("NtCreateTimer/win32_auto", 0);
    tm_win32_create("NtCreateTimer/win32_manual", 1);
    tm_win32_create("NtCreateTimer/win32_high_resolution", 2);
    tm_win32_create("NtCreateTimer/win32_high_resolution_manual", 3);
    tm_win32_create("NtCreateTimer/win32_bad_flags", 4);

    /* 相对的到点时间：没到点没触发，等得到，等了大约那么久；手动的一直触发着，自动的等到一次就复原 */
    /* 从设以前开始量（ADR 0295 那一轮：设好、查一次以后才开始量，中间线程被挤开十几毫秒时量出来不到 10 毫秒，2022 的 32 位两遍不一样过一次） */
    h = tm_new(0);
    QueryPerformanceCounter(&start);
    due = tm_after(20);
    s = tm_set(h, &due, NULL, NULL, FALSE, 0, &prev);
    w1 = WaitForSingleObject(h, 0);
    w2 = WaitForSingleObject(h, 2000);
    elapsed = tm_ms(start);
    SAY("NtSetTimer/relative", "%08lX prev=%u before=%lX wait=%lX elapsed_ok=%d", CODE(s), prev, w1, w2, elapsed >= 10.0 && elapsed < 1500.0);
    w1 = WaitForSingleObject(h, 0);
    w2 = WaitForSingleObject(h, 0);
    SAY("NtSetTimer/notification_stays", "first=%lX second=%lX", w1, w2);
    /* 已经触发的再设：以前的状态是 1，设完不触发 */
    due = tm_after(10000);
    s = tm_set(h, &due, NULL, NULL, FALSE, 0, &prev);
    w1 = WaitForSingleObject(h, 0);
    SAY("NtSetTimer/resets_state", "%08lX prev=%u now=%lX", CODE(s), prev, w1);
    /* 取消没到点的：现在的状态 0，之后一直不触发 */
    s = tm_cancel(h, &state);
    w1 = WaitForSingleObject(h, 100);
    SAY("NtCancelTimer/before_due", "%08lX state=%u wait=%lX", CODE(s), state, w1);
    s = tm_cancel(h, &state);
    SAY("NtCancelTimer/again", "%08lX state=%u", CODE(s), state);
    pNtClose(h);

    h = tm_new(1);
    due = tm_after(10);
    s = tm_set(h, &due, NULL, NULL, FALSE, 0, &prev);
    w1 = WaitForSingleObject(h, 2000);
    w2 = WaitForSingleObject(h, 0);
    SAY("NtSetTimer/synchronization_once", "%08lX prev=%u first=%lX second=%lX", CODE(s), prev, w1, w2);
    pNtClose(h);

    /* 绝对时间：早就过了的、0（1601 年）马上触发 */
    h = tm_new(0);
    GetSystemTimeAsFileTime(&ft);
    due.LowPart = ft.dwLowDateTime;
    due.HighPart = (LONG)ft.dwHighDateTime;
    due.QuadPart -= 100000000;
    s = tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    w1 = WaitForSingleObject(h, 0);
    SAY("NtSetTimer/absolute_past", "%08lX now=%lX", CODE(s), w1);
    pNtClose(h);
    h = tm_new(0);
    due.QuadPart = 0;
    s = tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    w1 = WaitForSingleObject(h, 0);
    SAY("NtSetTimer/zero", "%08lX now=%lX", CODE(s), w1);
    /* 到点以后取消：状态还是触发的 */
    s = tm_cancel(h, &state);
    w1 = WaitForSingleObject(h, 0);
    SAY("NtCancelTimer/after_signaled", "%08lX state=%u now=%lX", CODE(s), state, w1);
    /* 绝对时间在 10 秒以后：剩下的时间 */
    GetSystemTimeAsFileTime(&ft);
    due.LowPart = ft.dwLowDateTime;
    due.HighPart = (LONG)ft.dwHighDateTime;
    due.QuadPart += 50000000;
    s = tm_set(h, &due, NULL, NULL, FALSE, 0, &prev);
    w1 = WaitForSingleObject(h, 0);
    SAY("NtSetTimer/absolute_future", "%08lX prev=%u now=%lX", CODE(s), prev, w1);
    tm_query_ask("NtQueryTimer/absolute_future", h, 0, 16, 1);
    pNtClose(h);

    /* 参数不对 */
    h = tm_new(0);
    st("NtSetTimer/null_due", tm_set(h, NULL, NULL, NULL, FALSE, 0, NULL));
    due = tm_after(10000);
    st("NtSetTimer/negative_period", tm_set(h, &due, NULL, NULL, FALSE, -1, NULL));
    st("NtSetTimer/bad_handle", tm_set((HANDLE)(ULONG_PTR)0x1230, &due, NULL, NULL, FALSE, 0, NULL));
    ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    st("NtSetTimer/event_handle", tm_set(ev, &due, NULL, NULL, FALSE, 0, NULL));
    st("NtCancelTimer/event_handle", tm_cancel(ev, NULL));
    st("NtCancelTimer/null_state", tm_cancel(h, NULL));
    st("NtCancelTimer/bad_handle", tm_cancel((HANDLE)(ULONG_PTR)0x1230, NULL));
    SetLastError(0xdead);
    ok = SetWaitableTimer(h, &due, -1, NULL, NULL, FALSE);
    e = GetLastError();
    SAY("NtSetTimer/win32_negative_period", "ok=%d error=%lu", ok, e);
    CloseHandle(ev);
    /* 只有 SYNCHRONIZE、只有查询的句柄 */
    if (DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &h2, SYNCHRONIZE, FALSE, 0)) {
        st("NtSetTimer/synchronize_only", tm_set(h2, &due, NULL, NULL, FALSE, 0, NULL));
        st("NtCancelTimer/synchronize_only", tm_cancel(h2, NULL));
        tm_query_ask("NtQueryTimer/synchronize_only", h2, 0, 16, 1);
        CloseHandle(h2);
    }
    if (DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &h2, 1, FALSE, 0)) {
        tm_query_ask("NtQueryTimer/query_only", h2, 0, 16, 1);
        w1 = WaitForSingleObject(h2, 0);
        SAY("NtQueryTimer/query_only_wait", "wait=%lX", w1);
        CloseHandle(h2);
    }

    /* 查：没设过的、设了 1 秒的、类不对、地方不够、地方大、不给放实际多大的地方 */
    pNtClose(h);
    h = tm_new(0);
    tm_query_ask("NtQueryTimer/unset", h, 0, 16, 1);
    due = tm_after(1000);
    tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    tm_query_ask("NtQueryTimer/set_one_second", h, 0, 16, 1);
    tm_query_ask("NtQueryTimer/bad_class", h, 1, 16, 1);
    tm_query_ask("NtQueryTimer/short_buffer", h, 0, 15, 1);
    tm_query_ask("NtQueryTimer/long_buffer", h, 0, 32, 1);
    tm_query_ask("NtQueryTimer/null_returned", h, 0, 16, 0);
    tm_cancel(h, NULL);
    tm_query_ask("NtQueryTimer/cancelled", h, 0, 16, 1);
    due.QuadPart = 0;
    tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    tm_query_ask("NtQueryTimer/signaled", h, 0, 16, 1);
    pNtClose(h);
    /* 到点过了的（手动、自动被拿走以后）、取消了到点过的、周期的正在跑：剩下的时间照什么算 */
    h = tm_new(0);
    due = tm_after(10);
    tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    WaitForSingleObject(h, 2000);
    tm_query_ask("NtQueryTimer/expired_relative", h, 0, 16, 1);
    tm_cancel(h, NULL);
    tm_query_ask("NtQueryTimer/expired_then_cancelled", h, 0, 16, 1);
    pNtClose(h);
    h = tm_new(1);
    due = tm_after(10);
    tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    WaitForSingleObject(h, 2000);
    tm_query_ask("NtQueryTimer/expired_auto_taken", h, 0, 16, 1);
    pNtClose(h);
    h = tm_new(1);
    due = tm_after(10);
    tm_set(h, &due, NULL, NULL, FALSE, 1000, NULL);
    WaitForSingleObject(h, 2000);
    tm_query_ask("NtQueryTimer/periodic_running", h, 0, 16, 1);
    pNtClose(h);
    h = tm_new(0);
    GetSystemTimeAsFileTime(&ft);
    due.LowPart = ft.dwLowDateTime;
    due.HighPart = (LONG)ft.dwHighDateTime;
    due.QuadPart -= 50000000;
    tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    tm_query_ask("NtQueryTimer/absolute_past", h, 0, 16, 1);
    pNtClose(h);

    /* 周期：自动的，10 毫秒以后第一次、以后每 20 毫秒；300 毫秒里等到几次（放宽到 6～20） */
    h = tm_new(1);
    due = tm_after(10);
    s = tm_set(h, &due, NULL, NULL, FALSE, 20, NULL);
    count = 0;
    QueryPerformanceCounter(&start);
    while (tm_ms(start) < 300.0)
        if (WaitForSingleObject(h, 50) == WAIT_OBJECT_0) count++;
    tm_cancel(h, NULL);
    w1 = WaitForSingleObject(h, 100);
    SAY("NtSetTimer/periodic", "%08lX count_ok=%d after_cancel=%lX", CODE(s), count >= 6 && count <= 20, w1);
    pNtClose(h);

    /* 高精度的：2 毫秒以后，等了不少于 1.5 毫秒、不多于 50 毫秒 */
    h = CreateWaitableTimerExW(NULL, NULL, 2, TM_ALL);
    if (h) {
        QueryPerformanceCounter(&start); /* 同上，从设以前开始量 */
        due = tm_after(2);
        ok = SetWaitableTimer(h, &due, 0, NULL, NULL, FALSE);
        w1 = WaitForSingleObject(h, 1000);
        elapsed = tm_ms(start);
        SAY("NtSetTimer/high_resolution", "ok=%d wait=%lX elapsed_ok=%d", ok, w1, elapsed >= 1.5 && elapsed < 50.0);
        CloseHandle(h);
    }

    /* 完成例程：能被叫醒地等时调一次，参数照给的；不能被叫醒的等计时器照样等到、例程不调，之后能被叫醒地等时才调 */
    h = CreateWaitableTimerW(NULL, TRUE, NULL);
    tm_apc_calls = 0;
    tm_apc_arg = NULL;
    due = tm_after(10);
    ok = SetWaitableTimer(h, &due, 0, tm_apc, (void *)(ULONG_PTR)0x1234, FALSE);
    w1 = SleepEx(2000, TRUE);
    SAY("NtSetTimer/apc_alertable", "ok=%d sleep=%lu calls=%ld arg_ok=%d", ok, w1, tm_apc_calls, tm_apc_arg == (void *)(ULONG_PTR)0x1234);
    tm_apc_calls = 0;
    due = tm_after(10);
    ok = SetWaitableTimer(h, &due, 0, tm_apc, NULL, FALSE);
    w1 = WaitForSingleObject(h, 2000);
    count = tm_apc_calls;
    /* 计时器先触发、例程稍后才排进线程的队列：等 0 毫秒有时赶在前面（main 上两遍答得不一样过一次，ADR 0294「后来」），
       所以能被叫醒地等最多 200 毫秒，排进来了马上返回 192 */
    w2 = SleepEx(200, TRUE);
    SAY("NtSetTimer/apc_not_alertable", "ok=%d wait=%lX calls_before=%d sleep=%lu calls_after=%ld", ok, w1, count, w2, tm_apc_calls);
    /* 取消以后还没送的例程不送 */
    tm_apc_calls = 0;
    due = tm_after(10);
    SetWaitableTimer(h, &due, 0, tm_apc, NULL, FALSE);
    WaitForSingleObject(h, 2000);
    ok = CancelWaitableTimer(h);
    w2 = SleepEx(0, TRUE);
    SAY("NtCancelTimer/apc_dropped", "ok=%d sleep=%lu calls=%ld", ok, w2, tm_apc_calls);
    CloseHandle(h);

    /* 同时等事件和计时器：计时器先到 */
    h = tm_new(0);
    ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    due = tm_after(10);
    tm_set(h, &due, NULL, NULL, FALSE, 0, NULL);
    {
        HANDLE both[2];
        both[0] = ev;
        both[1] = h;
        w1 = WaitForMultipleObjects(2, both, FALSE, 2000);
        w2 = WaitForMultipleObjects(2, both, TRUE, 100);
    }
    SAY("NtSetTimer/wait_any", "any=%lX all=%lX", w1, w2);
    CloseHandle(ev);
    pNtClose(h);

    /* 带名字：建、重名、OBJ_OPENIF、开、开没有的、和事件重名、Win32 的建两次和开 */
    names_attr(&o, NULL, object_name(&n, named_objects()));
    if (pNtOpenDirectoryObject(&root, 3, &o)) return;
    names_attr(&o, root, object_name(&n, "KeainieAnswersTimer"));
    h = NULL;
    s = tm_create(&h, TM_ALL, &o, 0);
    SAY("NtCreateTimer/named", "%08lX", CODE(s));
    tm_create_ask("NtCreateTimer/named_again", TM_ALL, &o, 0);
    o.Attributes = OBJ_CASE_INSENSITIVE | OBJ_OPENIF;
    tm_create_ask("NtCreateTimer/named_again_openif", TM_ALL, &o, 1);
    o.Attributes = OBJ_CASE_INSENSITIVE;
    h2 = TM_UNTOUCHED;
    s = tm_open(&h2, TM_ALL, &o);
    if (s >= 0) {
        due.QuadPart = 0;
        tm_set(h2, &due, NULL, NULL, FALSE, 0, NULL);
        w1 = WaitForSingleObject(h, 0);
        pNtClose(h2);
    } else
        w1 = 0xa5a5;
    SAY("NtOpenTimer/open", "%08lX shared=%lX", CODE(s), w1);
    ev = NULL;
    s = pNtCreateEvent(&ev, 0x1F0003, &o, 0, 0);
    SAY("NtCreateTimer/named_event_clash", "%08lX", CODE(s));
    if (s >= 0) pNtClose(ev);
    object_name(&n, "KeainieAnswersTimerMissing");
    h2 = TM_UNTOUCHED;
    s = tm_open(&h2, TM_ALL, &o);
    SAY("NtOpenTimer/missing", "%08lX handle=%s", CODE(s), h2 == TM_UNTOUCHED ? "untouched" : h2 ? "other" : "zero");
    ev = CreateEventW(NULL, TRUE, FALSE, L"KeainieAnswersTimerEvent");
    object_name(&n, "KeainieAnswersTimerEvent");
    h2 = TM_UNTOUCHED;
    s = tm_open(&h2, TM_ALL, &o);
    SAY("NtOpenTimer/event_name", "%08lX handle=%s", CODE(s), h2 == TM_UNTOUCHED ? "untouched" : h2 ? "other" : "zero");
    if (ev) CloseHandle(ev);
    st("NtOpenTimer/null_attributes", tm_open(&h2, TM_ALL, NULL));
    SetLastError(0xdead);
    h2 = CreateWaitableTimerW(NULL, TRUE, L"KeainieAnswersTimer");
    e = GetLastError();
    SAY("NtCreateTimer/win32_named_again", "ok=%d error=%lu", h2 != NULL, e);
    if (h2) CloseHandle(h2);
    SetLastError(0xdead);
    h2 = OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, L"KeainieAnswersTimer");
    e = GetLastError();
    SAY("NtOpenTimer/win32", "ok=%d error=%lu", h2 != NULL, e);
    if (h2) CloseHandle(h2);
    pNtClose(h);
    SetLastError(0xdead);
    h2 = OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, L"KeainieAnswersTimer");
    e = GetLastError();
    SAY("NtOpenTimer/win32_after_close", "ok=%d error=%lu", h2 != NULL, e);
    if (h2) CloseHandle(h2);
    pNtClose(root);

}
