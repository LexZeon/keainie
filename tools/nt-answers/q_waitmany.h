/* SPDX-License-Identifier: MIT
 * 同时等几个东西（NtWaitForMultipleObjects，第四十五批）。只在 probe.c 里问。
 * 用到的人先备好：pNtWaitForMultipleObjects、pNtCreateEvent、pNtClose；准备动作 weaker_handle；从旁边看 event_is_set。
 * 依据：文档「WaitForMultipleObjects function (synchapi.h)」：最多 MAXIMUM_WAIT_OBJECTS（64）个；bWaitAll 为 TRUE 时全都触发才返回，
 * FALSE 时任意一个触发就返回，答 WAIT_OBJECT_0 加上那一个的序号，几个同时触发时答最小的号；超时答 WAIT_TIMEOUT；
 * 「The array can contain handles to objects of different types. It may not contain multiple copies of the same handle.」
 * 全都要的等「不改变任何一个的状态，直到全都触发」（文档「Wait Functions」的 multiple-object wait）；
 * 自动重置的事件被等到一次就复原（文档「EVENT_TYPE」）。等要 SYNCHRONIZE（「Synchronization Object Security and Access Rights」）。
 * ntdll 这个调用的参数（个数、句柄表、等的方式、能不能被叫醒、超时）照 Wine 的 include/winternl.h（线索，以真 Windows 的答案为准）：
 * 等的方式 0 是全都要（WaitAll）、1 是任意一个（WaitAny）——下面 any_second_set、all_one_set 两道答案对得上才算认对了。
 * 文档没说的都问：0 个、65 个、表指针是空的、方式不认识、表里有坏句柄、同一个句柄两次、伪句柄。 */

static NTS (NTAPI *pNtWaitForMultipleObjects)(ULONG, HANDLE *, int, BOOLEAN, LARGE_INTEGER *);

#define MANY_ALL 0
#define MANY_ANY 1
static LARGE_INTEGER many_time;
#define MANY_ZERO() (many_time.QuadPart = 0, &many_time)
#define MANY_FOR(v) (many_time.QuadPart = (v), &many_time)

/* 照 spec 一个字一个事件：0 手动没触发、1 手动触发了、a 自动没触发、A 自动触发了 */
static int many_events(HANDLE *h, const char *spec)
{
    int n = 0;
    for (; spec[n]; n++) {
        h[n] = NULL;
        pNtCreateEvent(&h[n], 0x1F0003, NULL, spec[n] == 'a' || spec[n] == 'A', spec[n] == '1' || spec[n] == 'A');
    }
    return n;
}

/* 每个事件之后触发没有（自动的看一次就复原，所以只在最后看），再关掉 */
static void many_after(char *after, HANDLE *h, int n)
{
    int i;
    for (i = 0; i < n; i++) { after[i] = h[i] && event_is_set(h[i]) ? '1' : '0'; if (h[i]) pNtClose(h[i]); }
    after[n] = 0;
}

static void many_ask(const char *id, const char *spec, int type, LARGE_INTEGER *timeout)
{
    HANDLE h[8]; char after[9]; int n = many_events(h, spec); NTS s = pNtWaitForMultipleObjects(n, h, type, FALSE, timeout);
    many_after(after, h, n);
    SAY(id, "%08lX after=%s", (unsigned long)s, after);
}

/* 另一条线程隔一会儿触发：first 先（可以没有），second 后 */
struct many_later { HANDLE first, second; };
static DWORD WINAPI many_setter(void *p)
{
    struct many_later *l = p;
    Sleep(30); if (l->first) SetEvent(l->first);
    Sleep(30); SetEvent(l->second);
    return 0;
}

static void many_woken(const char *id, const char *spec, int type, int both)
{
    HANDLE h[2], t; char after[3]; NTS s; struct many_later l;
    many_events(h, spec);
    l.first = both ? h[0] : NULL; l.second = h[1];
    t = CreateThread(NULL, 0, many_setter, &l, 0, NULL);
    s = pNtWaitForMultipleObjects(2, h, type, FALSE, MANY_FOR(-50000000)); /* 最多等 5 秒 */
    if (t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
    many_after(after, h, 2);
    SAY(id, "%08lX after=%s thread=%d", (unsigned long)s, after, t != NULL);
}

static DWORD WINAPI many_quick(void *p) { (void)p; return 7; }

/* 第四十五批补题（顾问审 4ed0b0a）：
 * all_not_reserved：一条线程全都要 A（自动、触发了）、B（自动、没触发）等着的时候，别人 0 超时等 A 拿得到（全都要的不先占着）；
 *   之后再触发 A、B，那条线程等到，两个都拿走。
 * all_reverse_rounds：两条线程一条按 A、B，一条按 B、A 全都要，主线程一轮触发一次 A 和 B、等有一条等到再下一轮，500 轮都等得到。
 *   谁等到的那一轮不打（每次不一样），只打一共几轮、等到几次、最后两个的样子。 */
struct many_pending { HANDLE h[2]; NTS s; };
static DWORD WINAPI many_all_waiter(void *p)
{
    struct many_pending *w = p; LARGE_INTEGER t;
    t.QuadPart = -50000000; /* 最多等 5 秒 */
    w->s = pNtWaitForMultipleObjects(2, w->h, MANY_ALL, FALSE, &t);
    return 0;
}

static void many_not_reserved(const char *id)
{
    struct many_pending w; HANDLE t; DWORD single = 0xEEEE; char after[3];
    many_events(w.h, "Aa"); w.s = 0x7777;
    t = CreateThread(NULL, 0, many_all_waiter, &w, 0, NULL);
    if (t) {
        Sleep(100); /* 让它先等上 */
        single = WaitForSingleObject(w.h[0], 0);
        SetEvent(w.h[0]); SetEvent(w.h[1]);
        WaitForSingleObject(t, 10000); CloseHandle(t);
    }
    many_after(after, w.h, 2);
    SAY(id, "single=%lx all=%08lX after=%s thread=%d", (unsigned long)single, (unsigned long)w.s, after, t != NULL);
}

struct many_rounds { HANDLE a, b; volatile LONG done, stop; };
struct many_side { struct many_rounds *r; int reverse; };
static DWORD WINAPI many_round_waiter(void *p)
{
    struct many_side *side = p; struct many_rounds *r = side->r; HANDLE h[2]; LARGE_INTEGER t;
    h[0] = side->reverse ? r->b : r->a; h[1] = side->reverse ? r->a : r->b;
    while (!r->stop) {
        t.QuadPart = -1000000; /* 100 毫秒醒一次看要不要停 */
        if (pNtWaitForMultipleObjects(2, h, MANY_ALL, FALSE, &t) == 0) InterlockedIncrement(&r->done);
    }
    return 0;
}

static void many_reverse_rounds(const char *id, int rounds)
{
    struct many_rounds r; struct many_side one = { &r, 0 }, two = { &r, 1 }; HANDLE t[2], h[2]; char after[3];
    int i = 0; DWORD start;
    many_events(h, "aa"); r.a = h[0]; r.b = h[1]; r.done = 0; r.stop = 0;
    t[0] = CreateThread(NULL, 0, many_round_waiter, &one, 0, NULL);
    t[1] = CreateThread(NULL, 0, many_round_waiter, &two, 0, NULL);
    start = GetTickCount();
    if (t[0] && t[1]) {
        for (i = 0; i < rounds; i++) {
            SetEvent(r.a); SetEvent(r.b);
            while (r.done <= i && GetTickCount() - start < 20000) Sleep(0);
            if (r.done <= i) break;
        }
    }
    r.stop = 1;
    if (t[0]) { WaitForSingleObject(t[0], 5000); CloseHandle(t[0]); }
    if (t[1]) { WaitForSingleObject(t[1], 5000); CloseHandle(t[1]); }
    many_after(after, h, 2);
    SAY(id, "rounds=%d done=%ld after=%s threads=%d", i, (long)r.done, after, t[0] && t[1]);
}

static void q_waitmany(void)
{
    HANDLE h[66], t, one; NTS s; int i; DWORD r; char after[67];
    HANDLE bad = (HANDLE)(ULONG_PTR)0x7ffffff0;

    /* 任意一个：答触发的那一个的号，都触发了答小的；都没有马上超时 */
    many_ask("NtWaitForMultipleObjects/any_second_set", "01", MANY_ANY, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/any_both_set", "11", MANY_ANY, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/any_none_set", "00", MANY_ANY, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/any_one_millisecond", "00", MANY_ANY, MANY_FOR(-10000));
    /* 全都要：差一个就超时 */
    many_ask("NtWaitForMultipleObjects/all_one_set", "01", MANY_ALL, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/all_both_set", "11", MANY_ALL, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/count_one_any", "1", MANY_ANY, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/count_one_all", "1", MANY_ALL, MANY_ZERO());
    /* 自动重置的：任意一个只拿走答的那一个；全都要的全拿走；没全触发时一个也不拿 */
    many_ask("NtWaitForMultipleObjects/any_auto_both", "AA", MANY_ANY, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/any_auto_second", "aA", MANY_ANY, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/all_auto_both", "AA", MANY_ALL, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/all_auto_partial", "A0", MANY_ALL, MANY_ZERO());
    many_ask("NtWaitForMultipleObjects/all_auto_mixed", "A1", MANY_ALL, MANY_ZERO());

    /* 最多几个：64 个最后一个触发、64 个全触发、65 个 */
    for (i = 0; i < 64; i++) after[i] = i == 63 ? '1' : '0';
    after[64] = 0; many_events(h, after); s = pNtWaitForMultipleObjects(64, h, MANY_ANY, FALSE, MANY_ZERO());
    many_after(after, h, 64); SAY("NtWaitForMultipleObjects/count_64_last_set", "%08lX", (unsigned long)s);
    for (i = 0; i < 65; i++) after[i] = '1';
    after[64] = 0; many_events(h, after); s = pNtWaitForMultipleObjects(64, h, MANY_ALL, FALSE, MANY_ZERO());
    many_after(after, h, 64); SAY("NtWaitForMultipleObjects/count_64_all", "%08lX", (unsigned long)s);
    after[65] = 0; for (i = 0; i < 65; i++) after[i] = '1';
    many_events(h, after); s = pNtWaitForMultipleObjects(65, h, MANY_ANY, FALSE, MANY_ZERO());
    many_after(after, h, 65); SAY("NtWaitForMultipleObjects/count_65", "%08lX after=%s", (unsigned long)s, after + 60);

    /* 参数不对的 */
    many_events(h, "1");
    st("NtWaitForMultipleObjects/count_zero", pNtWaitForMultipleObjects(0, h, MANY_ANY, FALSE, MANY_ZERO()));
    st("NtWaitForMultipleObjects/null_list", pNtWaitForMultipleObjects(1, NULL, MANY_ANY, FALSE, MANY_ZERO()));
    st("NtWaitForMultipleObjects/bad_type", pNtWaitForMultipleObjects(1, h, 2, FALSE, MANY_ZERO()));
    st("NtWaitForMultipleObjects/bad_timeout", pNtWaitForMultipleObjects(1, h, MANY_ANY, FALSE, (LARGE_INTEGER *)(ULONG_PTR)1));
    /* 表里有坏的：触发了的排在前面也问 */
    h[1] = bad;
    st("NtWaitForMultipleObjects/bad_handle_any", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
    st("NtWaitForMultipleObjects/bad_handle_all", pNtWaitForMultipleObjects(2, h, MANY_ALL, FALSE, MANY_ZERO()));
    h[1] = NULL;
    st("NtWaitForMultipleObjects/null_handle_any", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
    /* 同一个句柄两次；同一个对象的两个句柄 */
    h[1] = h[0];
    st("NtWaitForMultipleObjects/same_handle_any", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
    st("NtWaitForMultipleObjects/same_handle_all", pNtWaitForMultipleObjects(2, h, MANY_ALL, FALSE, MANY_ZERO()));
    h[1] = weaker_handle(h[0], SYNCHRONIZE);
    if (h[1]) {
        st("NtWaitForMultipleObjects/same_object_any", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
        st("NtWaitForMultipleObjects/same_object_all", pNtWaitForMultipleObjects(2, h, MANY_ALL, FALSE, MANY_ZERO()));
        pNtClose(h[1]);
    } else { SAY("NtWaitForMultipleObjects/same_object_any", "no_handle"); SAY("NtWaitForMultipleObjects/same_object_all", "no_handle"); }
    /* 没有 SYNCHRONIZE 的句柄（只能查状态，EVENT_QUERY_STATE = 1） */
    h[1] = weaker_handle(h[0], 1);
    if (h[1]) {
        one = h[0]; h[0] = h[1];
        st("NtWaitForMultipleObjects/no_synchronize", pNtWaitForMultipleObjects(1, h, MANY_ANY, FALSE, MANY_ZERO()));
        pNtClose(h[0]); h[0] = one;
    } else SAY("NtWaitForMultipleObjects/no_synchronize", "no_handle");
    pNtClose(h[0]);

    /* 伪句柄：当前进程（还在跑）、当前线程 */
    many_events(h, "0"); h[1] = (HANDLE)(LONG_PTR)-1;
    st("NtWaitForMultipleObjects/current_process", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
    h[1] = (HANDLE)(LONG_PTR)-2;
    st("NtWaitForMultipleObjects/current_thread", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
    pNtClose(h[0]);

    /* 已经结束的线程和事件放一起 */
    t = CreateThread(NULL, 0, many_quick, NULL, 0, NULL);
    if (t) {
        WaitForSingleObject(t, INFINITE);
        many_events(h, "0"); h[1] = t;
        st("NtWaitForMultipleObjects/thread_exited_any", pNtWaitForMultipleObjects(2, h, MANY_ANY, FALSE, MANY_ZERO()));
        pNtClose(h[0]); many_events(h, "1"); h[1] = t;
        st("NtWaitForMultipleObjects/thread_exited_all", pNtWaitForMultipleObjects(2, h, MANY_ALL, FALSE, MANY_ZERO()));
        pNtClose(h[0]); CloseHandle(t);
    } else { SAY("NtWaitForMultipleObjects/thread_exited_any", "no_thread"); SAY("NtWaitForMultipleObjects/thread_exited_all", "no_thread"); }

    /* 真的要等：另一条线程隔 30 毫秒触发 */
    many_woken("NtWaitForMultipleObjects/woken_any", "00", MANY_ANY, 0);
    many_woken("NtWaitForMultipleObjects/woken_all", "00", MANY_ALL, 1);
    many_woken("NtWaitForMultipleObjects/woken_all_auto", "aa", MANY_ALL, 1);
    many_woken("NtWaitForMultipleObjects/woken_any_auto", "aa", MANY_ANY, 0);

    /* 经 kernel32 的 WaitForMultipleObjects（文档里的那个），和上面认的方式对一下 */
    many_events(h, "01");
    r = WaitForMultipleObjects(2, h, FALSE, 0); SAY("NtWaitForMultipleObjects/kernel32_any", "%lx", (unsigned long)r);
    r = WaitForMultipleObjects(2, h, TRUE, 0); SAY("NtWaitForMultipleObjects/kernel32_all", "%lx", (unsigned long)r);
    many_after(after, h, 2);
    for (i = 0; i < 65; i++) after[i] = '1';
    after[65] = 0; many_events(h, after); SetLastError(0);
    r = WaitForMultipleObjects(65, h, FALSE, 0);
    SAY("NtWaitForMultipleObjects/kernel32_count_65", "%lx error=%lu", (unsigned long)r, (unsigned long)GetLastError());
    many_after(after, h, 65);

    many_not_reserved("NtWaitForMultipleObjects/all_not_reserved");
    many_reverse_rounds("NtWaitForMultipleObjects/all_reverse_rounds", 500);
}

#undef MANY_ZERO
#undef MANY_FOR
