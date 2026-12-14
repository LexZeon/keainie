/* SPDX-License-Identifier: MIT
 * 信号量和互斥体（第四十六批）。只在 probe.c 里问；题单照 Codex T-240 的题稿（C-043 收下），代码自己写。
 * 用到的人先备好：pNtClose、pNtWaitForSingleObject、pNtWaitForMultipleObjects、pNtCreateEvent；准备动作 weaker_handle。
 * 依据：文档「Semaphore Objects」「Mutex Objects」「ReleaseSemaphore」「ReleaseMutex」「WaitForSingleObject」「WaitForMultipleObjects」：
 * 信号量计数大于 0 就算触发，等到一次减 1，放的时候加，不能超过上限；互斥体没人拥有就算触发，等到的线程拥有它，
 * 同一条线程可以再等（每等一次要放一次），只有拥有它的线程能放；拥有的线程没放就结束了，互斥体被放弃，
 * 下一个等到的答 WAIT_ABANDONED（全都要时答 WAIT_ABANDONED_0 加几）。权限见「Synchronization Object Security and Access Rights」
 * （MUTEX_ALL_ACCESS 0x1F0001、SEMAPHORE_ALL_ACCESS 0x1F0003、SEMAPHORE_MODIFY_STATE 2、MUTEX_MODIFY_STATE 1，等要 SYNCHRONIZE）。
 * ntdll 这几个调用的参数和查询的两种结构（互斥体：计数 LONG、是不是自己拥有、是不是被放弃；信号量：现在的计数、上限）
 * 照 Wine 的 include/winternl.h（线索，以真 Windows 的答案为准）。只用这个进程新建的无名对象；只打状态码和数，不打句柄值。
 * 第五十批（ADR 0247）：事件触发、复位、清掉（文档「ZwSetEvent」「ZwClearEvent」，「SetEvent」「ResetEvent」：手动重置的复位以后一直
 * 不触发，直到再触发；要 EVENT_MODIFY_STATE 2）。NtResetEvent 的第二个参数（原来触发了没有）照 Wine 的 winternl.h（线索）。 */

static NTS (NTAPI *pNtCreateMutant)(HANDLE *, ULONG, OATTR *, BOOLEAN);
static NTS (NTAPI *pNtReleaseMutant)(HANDLE, LONG *);
static NTS (NTAPI *pNtQueryMutant)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtCreateSemaphore)(HANDLE *, ULONG, OATTR *, LONG, LONG);
static NTS (NTAPI *pNtReleaseSemaphore)(HANDLE, ULONG, ULONG *);
static NTS (NTAPI *pNtQuerySemaphore)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtSetEvent)(HANDLE, LONG *);
static NTS (NTAPI *pNtResetEvent)(HANDLE, LONG *);
static NTS (NTAPI *pNtClearEvent)(HANDLE);

#define SYNC_MUTANT_ALL 0x1F0001
#define SYNC_SEMAPHORE_ALL 0x1F0003
#define SYNC_MARK 0x5A5A5A5AUL
enum { SYNC_MUT, SYNC_SEM };

/* 建一个：互斥体的 a 是一开始自己拥有不，信号量的 a、b 是一开始的计数和上限 */
static HANDLE sync_make(int kind, LONG a, LONG b, NTS *s)
{
    HANDLE h = NULL;
    *s = kind == SYNC_MUT ? pNtCreateMutant(&h, SYNC_MUTANT_ALL, NULL, (BOOLEAN)a) : pNtCreateSemaphore(&h, SYNC_SEMAPHORE_ALL, NULL, a, b);
    return *s >= 0 ? h : NULL;
}

/* 查一次，写成「状态/写了几个字节/字段…」；没写的字段是事先填的 0x5A */
static void sync_query(char *out, size_t n, int kind, HANDLE h, int cls, ULONG len)
{
    union { struct { LONG count; BOOLEAN mine, abandoned; } m; struct { LONG count, max; } s; BYTE room[16]; } b;
    ULONG size = SYNC_MARK; NTS s;
    memset(&b, 0x5A, sizeof b);
    if (kind == SYNC_MUT) {
        s = pNtQueryMutant(h, cls, &b, len, &size);
        snprintf(out, n, "%08lX/%lx/%ld/%u/%u", (unsigned long)s, (unsigned long)size, (long)b.m.count, b.m.mine, b.m.abandoned);
    } else {
        s = pNtQuerySemaphore(h, cls, &b, len, &size);
        snprintf(out, n, "%08lX/%lx/%ld/%ld", (unsigned long)s, (unsigned long)size, (long)b.s.count, (long)b.s.max);
    }
}

/* 用一般的查法（第 0 类、8 个字节）看现在的样子 */
static const char *sync_now(int kind, HANDLE h)
{
    static char text[4][96]; static int at;
    at = (at + 1) % 4;
    sync_query(text[at], sizeof text[at], kind, h, 0, 8);
    return text[at];
}

/* 收尾：自己拥有几次就放几次。只在放成功（正好 0）时接着放，最多 8 次：放一个自己没拥有的、被放弃的互斥体答什么没问过，
 * 不能拿「不是失败」当条件一直放（第一次交卷时就是这样卡住、跑到超时的） */
static void sync_release_owned(HANDLE h)
{
    int i;
    for (i = 0; i < 8 && pNtReleaseMutant(h, NULL) == 0; i++) {}
}

static NTS sync_wait(HANDLE h)
{
    LARGE_INTEGER zero; zero.QuadPart = 0;
    return pNtWaitForSingleObject(h, FALSE, &zero);
}

/* ---- 建 ---- */

static void sync_create(const char *id, int kind, LONG a, LONG b)
{
    NTS s; HANDLE h = sync_make(kind, a, b, &s);
    if (!h) { SAY(id, "%08lX handle=0", (unsigned long)s); return; }
    SAY(id, "%08lX handle=1 q=%s", (unsigned long)s, sync_now(kind, h));
    if (kind == SYNC_MUT && a) pNtReleaseMutant(h, NULL);
    pNtClose(h);
}

/* ---- 查：哪一类、给几个字节、句柄只有 SYNCHRONIZE ---- */

static void sync_info(const char *id, int kind, int cls, ULONG len, int weak)
{
    char text[96]; NTS s; HANDLE h = sync_make(kind, kind == SYNC_SEM ? 2 : 0, 3, &s), q = h;
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    if (weak) q = weaker_handle(h, SYNCHRONIZE);
    sync_query(text, sizeof text, kind, q, cls, len);
    SAY(id, "q=%s", text);
    if (weak && q) pNtClose(q);
    pNtClose(h);
}

/* ---- 互斥体：一开始拥有不、等几次、放几次（放的时候不要原来的计数） ---- */

static void sync_mutex(const char *id, int own, int waits, int releases, int no_previous)
{
    int i; NTS s; HANDLE h = sync_make(SYNC_MUT, own, 0, &s);
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    printf("%s\tq=%s", id, sync_now(SYNC_MUT, h));
    for (i = 0; i < waits; i++) { s = sync_wait(h); printf(" w=%08lX q=%s", (unsigned long)s, sync_now(SYNC_MUT, h)); }
    for (i = 0; i < releases; i++) {
        LONG previous = (LONG)SYNC_MARK;
        s = pNtReleaseMutant(h, no_previous ? NULL : &previous);
        printf(" r=%08lX prev=%ld q=%s", (unsigned long)s, (long)previous, sync_now(SYNC_MUT, h));
    }
    printf("\n");
    pNtClose(h);
}

/* ---- 信号量：一开始的计数、上限、放几个（不要原来的计数、句柄只有 SYNCHRONIZE） ---- */

static void sync_semaphore(const char *id, LONG count, LONG max, ULONG add, int no_previous, int weak)
{
    NTS s; ULONG previous = SYNC_MARK; HANDLE h = sync_make(SYNC_SEM, count, max, &s), r = h;
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    if (weak) r = weaker_handle(h, SYNCHRONIZE);
    s = pNtReleaseSemaphore(r, add, no_previous ? NULL : &previous);
    SAY(id, "%08lX prev=%lu q=%s", (unsigned long)s, (unsigned long)previous, sync_now(SYNC_SEM, h));
    if (weak && r) pNtClose(r);
    pNtClose(h);
}

/* 计数 2 的信号量连等 3 次 */
static void sync_drain(const char *id)
{
    int i; NTS s; HANDLE h = sync_make(SYNC_SEM, 2, 3, &s);
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    printf("%s\tq=%s", id, sync_now(SYNC_SEM, h));
    for (i = 0; i < 3; i++) { s = sync_wait(h); printf(" w=%08lX q=%s", (unsigned long)s, sync_now(SYNC_SEM, h)); }
    printf("\n");
    pNtClose(h);
}

/* ---- 别的线程 ---- */

enum { SYNC_RELEASE_MUTEX, SYNC_TAKE_AND_LEAVE, SYNC_RELEASE_SEMAPHORE, SYNC_HOLD_UNTIL_GO };
struct sync_job { HANDLE target, held, go; int act; NTS status; LONG previous; };

static DWORD WINAPI sync_worker(void *p)
{
    struct sync_job *job = p;
    switch (job->act) {
    case SYNC_RELEASE_MUTEX: job->status = pNtReleaseMutant(job->target, &job->previous); break;
    case SYNC_RELEASE_SEMAPHORE: job->status = pNtReleaseSemaphore(job->target, 1, (ULONG *)&job->previous); break;
    case SYNC_TAKE_AND_LEAVE: job->status = sync_wait(job->target); break; /* 拿到了不放就结束：互斥体被放弃 */
    case SYNC_HOLD_UNTIL_GO:
        job->status = sync_wait(job->target);
        SetEvent(job->held);
        WaitForSingleObject(job->go, 5000);
        pNtReleaseMutant(job->target, NULL);
        break;
    }
    return 0;
}

/* 开一条线程做 act，等它结束（SYNC_HOLD_UNTIL_GO 不等，返回线程句柄） */
static HANDLE sync_on_thread(struct sync_job *job, HANDLE target, int act)
{
    HANDLE t;
    job->target = target; job->act = act; job->status = (NTS)SYNC_MARK; job->previous = (LONG)SYNC_MARK;
    job->held = CreateEventW(NULL, TRUE, FALSE, NULL); job->go = CreateEventW(NULL, TRUE, FALSE, NULL);
    t = CreateThread(NULL, 0, sync_worker, job, 0, NULL);
    if (act == SYNC_HOLD_UNTIL_GO) { WaitForSingleObject(job->held, 5000); return t; }
    WaitForSingleObject(t, 10000); CloseHandle(t);
    CloseHandle(job->held); CloseHandle(job->go);
    return NULL;
}

/* 一个被别的线程放弃了的互斥体 */
static HANDLE sync_abandoned(struct sync_job *job)
{
    NTS s; HANDLE h = sync_make(SYNC_MUT, 0, 0, &s);
    if (h) sync_on_thread(job, h, SYNC_TAKE_AND_LEAVE);
    return h;
}

static void sync_release_elsewhere(const char *id)
{
    struct sync_job job; NTS s; HANDLE h = sync_make(SYNC_MUT, 1, 0, &s);
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    sync_on_thread(&job, h, SYNC_RELEASE_MUTEX);
    SAY(id, "%08lX prev=%ld q=%s", (unsigned long)job.status, (long)job.previous, sync_now(SYNC_MUT, h));
    pNtReleaseMutant(h, NULL);
    pNtClose(h);
}

static void sync_held_elsewhere(const char *id)
{
    struct sync_job job; NTS s; HANDLE t, h = sync_make(SYNC_MUT, 0, 0, &s);
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    t = sync_on_thread(&job, h, SYNC_HOLD_UNTIL_GO);
    s = sync_wait(h);
    printf("%s\tthread=%08lX w=%08lX q=%s", id, (unsigned long)job.status, (unsigned long)s, sync_now(SYNC_MUT, h));
    SetEvent(job.go); WaitForSingleObject(t, 10000); CloseHandle(t); CloseHandle(job.held); CloseHandle(job.go);
    s = sync_wait(h);
    printf(" after=%08lX q=%s\n", (unsigned long)s, sync_now(SYNC_MUT, h));
    pNtReleaseMutant(h, NULL);
    pNtClose(h);
}

/* 被放弃以后：等到的答什么、查到什么；twice 再放了再等一次；kernel32 用 WaitForSingleObject 等 */
static void sync_after_abandon(const char *id, int twice, int kernel32)
{
    struct sync_job job; HANDLE h = sync_abandoned(&job);
    if (!h) { SAY(id, "setup=0"); return; }
    printf("%s\tthread=%08lX q=%s", id, (unsigned long)job.status, sync_now(SYNC_MUT, h));
    if (kernel32) printf(" w=%08lX", (unsigned long)WaitForSingleObject(h, 0));
    else printf(" w=%08lX", (unsigned long)sync_wait(h));
    printf(" q=%s", sync_now(SYNC_MUT, h));
    if (twice) {
        LONG previous = (LONG)SYNC_MARK; NTS s = pNtReleaseMutant(h, &previous);
        printf(" r=%08lX prev=%ld q=%s", (unsigned long)s, (long)previous, sync_now(SYNC_MUT, h));
        printf(" w=%08lX q=%s", (unsigned long)sync_wait(h), sync_now(SYNC_MUT, h));
    }
    printf("\n");
    sync_release_owned(h);
    pNtClose(h);
}

/* 被放弃的互斥体放在第二个，和一个手动事件（event_set：触发了没有）一起等 */
static void sync_abandoned_second(const char *id, int how, int event_set)
{
    struct sync_job job; HANDLE pair[2]; LARGE_INTEGER zero; NTS s, released; char after[96];
    zero.QuadPart = 0;
    pair[1] = sync_abandoned(&job);
    pair[0] = NULL; pNtCreateEvent(&pair[0], 0x1F0003, NULL, 0, event_set);
    if (!pair[0] || !pair[1]) { SAY(id, "setup=0"); return; }
    s = pNtWaitForMultipleObjects(2, pair, how, FALSE, &zero);
    snprintf(after, sizeof after, "%s", sync_now(SYNC_MUT, pair[1]));
    /* 再放一次：等到了的是放自己拥有的；没等到的是放一个自己没拥有的、被放弃的 */
    released = pNtReleaseMutant(pair[1], NULL);
    SAY(id, "%08lX q=%s r=%08lX", (unsigned long)s, after, (unsigned long)released);
    if (released == 0) sync_release_owned(pair[1]);
    pNtClose(pair[0]); pNtClose(pair[1]);
}

static void sync_semaphore_elsewhere(const char *id)
{
    struct sync_job job; NTS s; HANDLE h = sync_make(SYNC_SEM, 0, 2, &s);
    if (!h) { SAY(id, "setup=%08lX", (unsigned long)s); return; }
    sync_on_thread(&job, h, SYNC_RELEASE_SEMAPHORE);
    SAY(id, "%08lX prev=%ld q=%s", (unsigned long)job.status, (long)job.previous, sync_now(SYNC_SEM, h));
    pNtClose(h);
}

/* ---- 互斥体和信号量一起等：how 全都要或任意一个，sem_first 信号量放前面，count 信号量的计数，owned 互斥体先拥有着 ---- */

static void sync_mixed(const char *id, int how, int sem_first, LONG count, int owned)
{
    HANDLE m, sem, pair[2]; LARGE_INTEGER zero; NTS s, sm, ss;
    zero.QuadPart = 0;
    m = sync_make(SYNC_MUT, owned, 0, &sm);
    sem = sync_make(SYNC_SEM, count, 3, &ss);
    if (!m || !sem) { SAY(id, "setup=%08lX/%08lX", (unsigned long)sm, (unsigned long)ss); return; }
    pair[0] = sem_first ? sem : m; pair[1] = sem_first ? m : sem;
    s = pNtWaitForMultipleObjects(2, pair, how, FALSE, &zero);
    SAY(id, "%08lX mutant=%s semaphore=%s", (unsigned long)s, sync_now(SYNC_MUT, m), sync_now(SYNC_SEM, sem));
    sync_release_owned(m);
    pNtClose(m); pNtClose(sem);
}

/* ---- 第五十批：事件触发、复位、清掉 ---- */
enum { EVS_SET, EVS_RESET, EVS_CLEAR };
#define EVS_MODIFY 2 /* EVENT_MODIFY_STATE */
#define EVS_QUERY 1  /* EVENT_QUERY_STATE */
/* 原来触发了没有放的地方：0 是给空的，1 是给坏地址（不能写的），2 是给好的 */
enum { EVS_NO_PREV, EVS_BAD_PREV, EVS_PREV };

static NTS event_state_call(int op, HANDLE h, LONG *prev)
{
    return op == EVS_SET ? pNtSetEvent(h, prev) : op == EVS_RESET ? pNtResetEvent(h, prev) : pNtClearEvent(h);
}

/* 建一个事件（type：0 手动、1 自动；initial：一开始触发没有），用只准 access 的句柄做一次 op。
 * 打：状态、原来触发了没有（没写是 0x5A 的那个数；清掉没有这个参数，不打）、之后触发了没有 */
static void event_state(const char *id, int op, int type, BOOLEAN initial, ULONG access, int prev_kind)
{
    HANDLE h = NULL, use; LONG prev = (LONG)SYNC_MARK; NTS s;
    if (pNtCreateEvent(&h, EV_ALL, NULL, type, initial) < 0) { SAY(id, "make_failed"); return; }
    use = access == EV_ALL ? h : weaker_handle(h, access);
    s = event_state_call(op, use, prev_kind == EVS_PREV ? &prev : prev_kind == EVS_BAD_PREV ? (LONG *)(ULONG_PTR)8 : NULL);
    if (op == EVS_CLEAR) SAY(id, "%08lX set=%d", CODE(s), event_is_set(h));
    else SAY(id, "%08lX prev=%ld set=%d", CODE(s), (long)prev, event_is_set(h));
    if (use != h) pNtClose(use);
    pNtClose(h);
}

/* 句柄不是事件：信号量、这个进程（-1）、不存在的句柄 */
static void event_state_wrong(const char *id, int op, int which)
{
    HANDLE h = NULL; LONG prev = (LONG)SYNC_MARK; NTS s, made = 0;
    if (which == 0) { h = sync_make(SYNC_SEM, 1, 2, &made); if (!h) { SAY(id, "make_failed"); return; } }
    else h = which == 1 ? (HANDLE)(LONG_PTR)-1 : (HANDLE)(ULONG_PTR)0x7FF0;
    s = event_state_call(op, h, &prev);
    if (op == EVS_CLEAR) SAY(id, "%08lX", CODE(s));
    else SAY(id, "%08lX prev=%ld", CODE(s), (long)prev);
    if (which == 0) pNtClose(h);
}

static void q_event_state(void)
{
    event_state("NtSetEvent/manual_unset", EVS_SET, 0, 0, EV_ALL, EVS_PREV);
    event_state("NtSetEvent/manual_set", EVS_SET, 0, 1, EV_ALL, EVS_PREV);
    event_state("NtSetEvent/auto_unset", EVS_SET, 1, 0, EV_ALL, EVS_PREV);
    event_state("NtSetEvent/no_previous", EVS_SET, 0, 0, EV_ALL, EVS_NO_PREV);
    event_state("NtSetEvent/bad_previous", EVS_SET, 0, 0, EV_ALL, EVS_BAD_PREV);
    event_state("NtSetEvent/modify_only", EVS_SET, 0, 0, EVS_MODIFY, EVS_PREV);
    event_state("NtSetEvent/query_only", EVS_SET, 0, 0, EVS_QUERY | SYNCHRONIZE, EVS_PREV);
    event_state_wrong("NtSetEvent/semaphore", EVS_SET, 0);
    event_state_wrong("NtSetEvent/current_process", EVS_SET, 1);
    event_state_wrong("NtSetEvent/no_such_handle", EVS_SET, 2);

    event_state("NtResetEvent/manual_set", EVS_RESET, 0, 1, EV_ALL, EVS_PREV);
    event_state("NtResetEvent/manual_unset", EVS_RESET, 0, 0, EV_ALL, EVS_PREV);
    event_state("NtResetEvent/auto_set", EVS_RESET, 1, 1, EV_ALL, EVS_PREV);
    event_state("NtResetEvent/no_previous", EVS_RESET, 0, 1, EV_ALL, EVS_NO_PREV);
    event_state("NtResetEvent/bad_previous", EVS_RESET, 0, 1, EV_ALL, EVS_BAD_PREV);
    event_state("NtResetEvent/modify_only", EVS_RESET, 0, 1, EVS_MODIFY, EVS_PREV);
    event_state("NtResetEvent/query_only", EVS_RESET, 0, 1, EVS_QUERY | SYNCHRONIZE, EVS_PREV);
    event_state_wrong("NtResetEvent/semaphore", EVS_RESET, 0);
    event_state_wrong("NtResetEvent/current_process", EVS_RESET, 1);
    event_state_wrong("NtResetEvent/no_such_handle", EVS_RESET, 2);

    event_state("NtClearEvent/manual_set", EVS_CLEAR, 0, 1, EV_ALL, EVS_NO_PREV);
    event_state("NtClearEvent/manual_unset", EVS_CLEAR, 0, 0, EV_ALL, EVS_NO_PREV);
    event_state("NtClearEvent/auto_set", EVS_CLEAR, 1, 1, EV_ALL, EVS_NO_PREV);
    event_state("NtClearEvent/modify_only", EVS_CLEAR, 0, 1, EVS_MODIFY, EVS_NO_PREV);
    event_state("NtClearEvent/query_only", EVS_CLEAR, 0, 1, EVS_QUERY | SYNCHRONIZE, EVS_NO_PREV);
    event_state_wrong("NtClearEvent/semaphore", EVS_CLEAR, 0);
    event_state_wrong("NtClearEvent/current_process", EVS_CLEAR, 1);
    event_state_wrong("NtClearEvent/no_such_handle", EVS_CLEAR, 2);
}

static void q_sync(void)
{
    /* 互斥体 */
    sync_create("NtCreateMutant/free", SYNC_MUT, 0, 0);
    sync_create("NtCreateMutant/owned", SYNC_MUT, 1, 0);
    sync_create("NtCreateMutant/owner_two", SYNC_MUT, 2, 0);
    sync_info("NtQueryMutant/basic", SYNC_MUT, 0, 8, 0);
    sync_info("NtQueryMutant/short", SYNC_MUT, 0, 7, 0);
    sync_info("NtQueryMutant/long", SYNC_MUT, 0, 9, 0);
    sync_info("NtQueryMutant/other_class", SYNC_MUT, 99, 8, 0);
    sync_info("NtQueryMutant/sync_only", SYNC_MUT, 0, 8, 1);
    sync_mutex("NtReleaseMutant/free", 0, 0, 1, 0);
    sync_mutex("NtReleaseMutant/twice", 1, 0, 2, 0);
    sync_mutex("NtReleaseMutant/no_previous", 1, 0, 1, 1);
    sync_mutex("NtWaitForSingleObject/mutant_recursive", 0, 2, 2, 0);
    sync_mutex("NtWaitForSingleObject/mutant_owned_recursive", 1, 2, 3, 0);
    sync_release_elsewhere("NtReleaseMutant/other_thread");
    sync_held_elsewhere("NtWaitForSingleObject/mutant_held_elsewhere");
    sync_after_abandon("NtWaitForSingleObject/mutant_abandoned", 0, 0);
    sync_after_abandon("NtWaitForSingleObject/mutant_abandoned_twice", 1, 0);
    sync_after_abandon("NtWaitForSingleObject/kernel32_abandoned", 0, 1);
    sync_abandoned_second("NtWaitForMultipleObjects/any_abandoned_second", 1, 0);
    sync_abandoned_second("NtWaitForMultipleObjects/all_abandoned_second", 0, 1);
    sync_abandoned_second("NtWaitForMultipleObjects/all_partial_abandoned", 0, 0);
    /* 信号量 */
    sync_create("NtCreateSemaphore/empty", SYNC_SEM, 0, 2);
    sync_create("NtCreateSemaphore/full", SYNC_SEM, 2, 2);
    sync_create("NtCreateSemaphore/negative_initial", SYNC_SEM, -1, 2);
    sync_create("NtCreateSemaphore/above_max", SYNC_SEM, 3, 2);
    sync_create("NtCreateSemaphore/zero_max", SYNC_SEM, 0, 0);
    sync_create("NtCreateSemaphore/negative_max", SYNC_SEM, 0, -1);
    sync_create("NtCreateSemaphore/max_long", SYNC_SEM, 0, 0x7FFFFFFF);
    sync_info("NtQuerySemaphore/basic", SYNC_SEM, 0, 8, 0);
    sync_info("NtQuerySemaphore/short", SYNC_SEM, 0, 7, 0);
    sync_info("NtQuerySemaphore/long", SYNC_SEM, 0, 9, 0);
    sync_info("NtQuerySemaphore/other_class", SYNC_SEM, 99, 8, 0);
    sync_info("NtQuerySemaphore/sync_only", SYNC_SEM, 0, 8, 1);
    sync_semaphore("NtReleaseSemaphore/to_max", 1, 3, 2, 0, 0);
    sync_semaphore("NtReleaseSemaphore/exceed_max", 2, 3, 2, 0, 0);
    sync_semaphore("NtReleaseSemaphore/already_full", 3, 3, 1, 0, 0);
    sync_semaphore("NtReleaseSemaphore/zero", 1, 3, 0, 0, 0);
    sync_semaphore("NtReleaseSemaphore/minus_one_bits", 1, 3, 0xFFFFFFFFUL, 0, 0);
    sync_semaphore("NtReleaseSemaphore/over_long", 0x7FFFFFFE, 0x7FFFFFFF, 2, 0, 0);
    sync_semaphore("NtReleaseSemaphore/no_previous", 0, 2, 1, 1, 0);
    sync_semaphore("NtReleaseSemaphore/sync_only", 0, 2, 1, 0, 1);
    sync_semaphore_elsewhere("NtReleaseSemaphore/other_thread");
    sync_drain("NtWaitForSingleObject/semaphore_twice_then_empty");
    /* 一起等 */
    sync_mixed("NtWaitForMultipleObjects/any_mutant_sem", 1, 0, 1, 0);
    sync_mixed("NtWaitForMultipleObjects/any_sem_mutant", 1, 1, 1, 0);
    sync_mixed("NtWaitForMultipleObjects/any_empty_then_mutant", 1, 1, 0, 0);
    sync_mixed("NtWaitForMultipleObjects/all_mutant_sem", 0, 0, 2, 0);
    sync_mixed("NtWaitForMultipleObjects/all_sem_owned", 0, 1, 1, 1);
    sync_mixed("NtWaitForMultipleObjects/all_mutant_empty", 0, 0, 0, 0);
    sync_mixed("NtWaitForMultipleObjects/all_owned_empty", 0, 0, 0, 1);
    q_event_state();
}
