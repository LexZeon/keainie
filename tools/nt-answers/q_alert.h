/* SPDX-License-Identifier: MIT
 * 按线程号等提醒（NtWaitForAlertByThreadId、NtAlertThreadByThreadId，ADR 0293）和靠它们的几样：WaitOnAddress、SRW 锁、条件变量。只在整卷问。
 * 用处：Wine 的 ntdll（PE 那一半）的 RtlWaitOnAddress 用这两个，SRW 锁、条件变量、WaitOnAddress 争用时都走它；底座以前答还没做，
 * 锁争用时等的一方马上回来、空转。真游戏甲（SDL3）开头就碰到了。
 * 这两个没有公开文档，参数照 Wine 的 winternl.h 当线索：NtWaitForAlertByThreadId(地址, 超时 LARGE_INTEGER*)、NtAlertThreadByThreadId(线程号)；
 * 答什么照真 Windows 的答案。公开文档：「WaitOnAddress」「WakeByAddressSingle」「SleepConditionVariableSRW」「Slim Reader/Writer (SRW) Locks」。
 * 前缀 AlertByThreadId/、WaitOnAddress/、SrwCondition/；函数都用 GetProcAddress 拿；时间只打关系，不打具体的毫秒数。 */

typedef NTS (NTAPI *al_wait_t)(void *, const LARGE_INTEGER *);
typedef NTS (NTAPI *al_alert_t)(HANDLE);
typedef BOOL (WINAPI *al_wait_on_t)(volatile void *, void *, SIZE_T, DWORD);
typedef void (WINAPI *al_wake_t)(void *);

static al_wait_t al_wait;
static al_alert_t al_alert;
static al_wait_on_t al_wait_on;
static al_wake_t al_wake_one, al_wake_all;

struct al_shared {
    volatile LONG value;
    volatile LONG ready;
    volatile LONG counter;
    NTS status;
    DWORD result, error, tid;
    double elapsed;
    HANDLE go;
    SRWLOCK lock;
    CONDITION_VARIABLE cond;
};

static double al_ms(LARGE_INTEGER from)
{
    LARGE_INTEGER now, f;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&f);
    return (double)(now.QuadPart - from.QuadPart) * 1000.0 / (double)f.QuadPart;
}

/* 一直等提醒，记下答什么、等了多久 */
static DWORD WINAPI al_waiter(void *p)
{
    struct al_shared *s = p;
    LARGE_INTEGER start;
    QueryPerformanceCounter(&start);
    InterlockedExchange(&s->ready, 1);
    s->status = al_wait((void *)&s->value, NULL);
    s->elapsed = al_ms(start);
    return 0;
}

/* 先等 go，再看提醒（超时 0）：别人在它等以前就提醒了 */
static DWORD WINAPI al_late_waiter(void *p)
{
    struct al_shared *s = p;
    LARGE_INTEGER zero;
    zero.QuadPart = 0;
    WaitForSingleObject(s->go, 5000);
    s->status = al_wait((void *)&s->value, &zero);
    return 0;
}

static DWORD WINAPI al_sleeper(void *p)
{
    struct al_shared *s = p;
    LARGE_INTEGER start;
    QueryPerformanceCounter(&start);
    InterlockedExchange(&s->ready, 1);
    s->result = SleepEx(300, TRUE);
    s->elapsed = al_ms(start);
    return 0;
}

static DWORD WINAPI al_address_waiter(void *p)
{
    struct al_shared *s = p;
    LONG zero = 0;
    InterlockedExchange(&s->ready, 1);
    SetLastError(0xdead);
    s->result = al_wait_on(&s->value, &zero, sizeof(LONG), 5000);
    s->error = GetLastError();
    InterlockedIncrement(&s->counter);
    return 0;
}

static DWORD WINAPI al_srw_adder(void *p)
{
    struct al_shared *s = p;
    int i;
    for (i = 0; i < 200000; i++) {
        AcquireSRWLockExclusive(&s->lock);
        s->counter++;
        ReleaseSRWLockExclusive(&s->lock);
    }
    return 0;
}

static DWORD WINAPI al_cond_waiter(void *p)
{
    struct al_shared *s = p;
    AcquireSRWLockExclusive(&s->lock);
    InterlockedExchange(&s->ready, 1);
    while (!s->value) {
        if (!SleepConditionVariableSRW(&s->cond, &s->lock, 5000, 0)) {
            s->error = GetLastError();
            break;
        }
    }
    s->result = s->value;
    ReleaseSRWLockExclusive(&s->lock);
    return 0;
}

static void al_wait_ready(struct al_shared *s)
{
    int i;
    for (i = 0; i < 500 && !s->ready; i++) Sleep(1);
    Sleep(30);
}

static void q_alert(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"), kb = GetModuleHandleW(L"kernelbase.dll");
    LARGE_INTEGER zero, ten, start;
    struct al_shared s;
    HANDLE th, th2;
    DWORD tid, tid2;
    NTS a, b, c;
    double elapsed;
    LONG v, cmp;
    BOOL ok;
    DWORD e;

    al_wait = (al_wait_t)(void *)GetProcAddress(nt, "NtWaitForAlertByThreadId");
    al_alert = (al_alert_t)(void *)GetProcAddress(nt, "NtAlertThreadByThreadId");
    if (!kb) kb = GetModuleHandleW(L"kernel32.dll");
    al_wait_on = (al_wait_on_t)(void *)GetProcAddress(kb, "WaitOnAddress");
    al_wake_one = (al_wake_t)(void *)GetProcAddress(kb, "WakeByAddressSingle");
    al_wake_all = (al_wake_t)(void *)GetProcAddress(kb, "WakeByAddressAll");
    if (!al_wait || !al_alert || !al_wait_on || !al_wake_one || !al_wake_all) {
        SAY("AlertByThreadId/self_then_wait", "no_function");
        return;
    }
    zero.QuadPart = 0;
    ten.QuadPart = -100000;
    v = 0;

    /* 自己提醒自己、再等；没提醒等 0、等 10 毫秒；提醒两次只记一次；地址只是个记号 */
    a = al_alert((HANDLE)(ULONG_PTR)GetCurrentThreadId());
    b = al_wait(&v, &zero);
    SAY("AlertByThreadId/self_then_wait", "%08lX %08lX", CODE(a), CODE(b));
    b = al_wait(&v, &zero);
    SAY("AlertByThreadId/wait_zero_no_alert", "%08lX", CODE(b));
    QueryPerformanceCounter(&start);
    b = al_wait(&v, &ten);
    elapsed = al_ms(start);
    /* 只看没等太久：2022 上一次量出来不到 5 毫秒（时钟精度跟着机器走），下限不稳 */
    SAY("AlertByThreadId/wait_10ms_no_alert", "%08lX elapsed_ok=%d", CODE(b), elapsed < 1500.0);
    al_alert((HANDLE)(ULONG_PTR)GetCurrentThreadId());
    a = al_alert((HANDLE)(ULONG_PTR)GetCurrentThreadId());
    b = al_wait(&v, &zero);
    c = al_wait(&v, &zero);
    SAY("AlertByThreadId/twice_then_two_waits", "%08lX %08lX %08lX", CODE(a), CODE(b), CODE(c));
    al_alert((HANDLE)(ULONG_PTR)GetCurrentThreadId());
    b = al_wait(NULL, &zero);
    SAY("AlertByThreadId/null_address", "%08lX", CODE(b));
    al_alert((HANDLE)(ULONG_PTR)GetCurrentThreadId());
    b = al_wait(&cmp, &zero);
    SAY("AlertByThreadId/other_address", "%08lX", CODE(b));
    st("AlertByThreadId/bad_tid", al_alert((HANDLE)(ULONG_PTR)0xFFFFFFF0));
    st("AlertByThreadId/zero_tid", al_alert(NULL));
    st("AlertByThreadId/bad_timeout_pointer", al_wait(&v, (const LARGE_INTEGER *)(ULONG_PTR)8));

    /* 别的线程一直等，过一会儿提醒它 */
    memset(&s, 0, sizeof s);
    th = CreateThread(NULL, 0, al_waiter, &s, 0, &tid);
    al_wait_ready(&s);
    a = al_alert((HANDLE)(ULONG_PTR)tid);
    ok = WaitForSingleObject(th, 3000) == WAIT_OBJECT_0;
    SAY("AlertByThreadId/other_thread", "%08lX woke=%d %08lX waited_ok=%d", CODE(a), ok, CODE(s.status), s.elapsed >= 20.0);
    if (!ok) TerminateThread(th, 0);
    CloseHandle(th);
    /* 线程退出了再提醒它的号 */
    st("AlertByThreadId/exited_thread", al_alert((HANDLE)(ULONG_PTR)tid));

    /* 它等以前就提醒了 */
    memset(&s, 0, sizeof s);
    s.go = CreateEventW(NULL, TRUE, FALSE, NULL);
    th = CreateThread(NULL, 0, al_late_waiter, &s, 0, &tid);
    a = al_alert((HANDLE)(ULONG_PTR)tid);
    SetEvent(s.go);
    WaitForSingleObject(th, 3000);
    SAY("AlertByThreadId/before_wait", "%08lX %08lX", CODE(a), CODE(s.status));
    CloseHandle(th);
    CloseHandle(s.go);

    /* 可提醒的 SleepEx 不收这种提醒；自己的提醒 SleepEx(0, TRUE) 以后还在 */
    memset(&s, 0, sizeof s);
    th = CreateThread(NULL, 0, al_sleeper, &s, 0, &tid);
    al_wait_ready(&s);
    al_alert((HANDLE)(ULONG_PTR)tid);
    WaitForSingleObject(th, 3000);
    SAY("AlertByThreadId/sleepex_not_woken", "result=%lu slept_ok=%d", s.result, s.elapsed >= 250.0);
    CloseHandle(th);
    al_alert((HANDLE)(ULONG_PTR)GetCurrentThreadId());
    e = SleepEx(0, TRUE);
    b = al_wait(&v, &zero);
    SAY("AlertByThreadId/kept_after_sleepex", "sleep=%lu %08lX", e, CODE(b));

    /* WaitOnAddress：值不一样马上回来、一样就等到超时、被叫醒；大小不对 */
    v = 1;
    cmp = 0;
    SetLastError(0xdead);
    ok = al_wait_on(&v, &cmp, sizeof v, 0);
    e = GetLastError();
    SAY("WaitOnAddress/differs", "ok=%d error=%lu", ok, e);
    cmp = 1;
    SetLastError(0xdead);
    QueryPerformanceCounter(&start);
    ok = al_wait_on(&v, &cmp, sizeof v, 20);
    e = GetLastError();
    elapsed = al_ms(start);
    SAY("WaitOnAddress/timeout", "ok=%d error=%lu elapsed_ok=%d", ok, e, elapsed >= 4.0 && elapsed < 10000.0);
    SetLastError(0xdead);
    ok = al_wait_on(&v, &cmp, 3, 0);
    e = GetLastError();
    SAY("WaitOnAddress/bad_size", "ok=%d error=%lu", ok, e);
    memset(&s, 0, sizeof s);
    th = CreateThread(NULL, 0, al_address_waiter, &s, 0, &tid);
    al_wait_ready(&s);
    InterlockedExchange(&s.value, 1);
    al_wake_one((void *)&s.value);
    ok = WaitForSingleObject(th, 3000) == WAIT_OBJECT_0;
    SAY("WaitOnAddress/woken", "joined=%d ok=%lu error=%lu", ok, s.result, s.error);
    CloseHandle(th);
    memset(&s, 0, sizeof s);
    th = CreateThread(NULL, 0, al_address_waiter, &s, 0, &tid);
    th2 = CreateThread(NULL, 0, al_address_waiter, &s, 0, &tid2);
    al_wait_ready(&s);
    Sleep(30);
    InterlockedExchange(&s.value, 1);
    al_wake_all((void *)&s.value);
    ok = WaitForSingleObject(th, 3000) == WAIT_OBJECT_0 && WaitForSingleObject(th2, 3000) == WAIT_OBJECT_0;
    SAY("WaitOnAddress/wake_all", "joined=%d woken=%ld", ok, s.counter);
    CloseHandle(th);
    CloseHandle(th2);

    /* SRW 锁两条线程抢、条件变量被叫醒、超时 */
    memset(&s, 0, sizeof s);
    InitializeSRWLock(&s.lock);
    QueryPerformanceCounter(&start);
    th = CreateThread(NULL, 0, al_srw_adder, &s, 0, &tid);
    th2 = CreateThread(NULL, 0, al_srw_adder, &s, 0, &tid2);
    ok = WaitForSingleObject(th, 20000) == WAIT_OBJECT_0 && WaitForSingleObject(th2, 20000) == WAIT_OBJECT_0;
    SAY("SrwCondition/srw_contended", "joined=%d count=%ld", ok, s.counter);
    CloseHandle(th);
    CloseHandle(th2);
    memset(&s, 0, sizeof s);
    InitializeSRWLock(&s.lock);
    InitializeConditionVariable(&s.cond);
    th = CreateThread(NULL, 0, al_cond_waiter, &s, 0, &tid);
    al_wait_ready(&s);
    AcquireSRWLockExclusive(&s.lock);
    s.value = 7;
    ReleaseSRWLockExclusive(&s.lock);
    WakeConditionVariable(&s.cond);
    ok = WaitForSingleObject(th, 3000) == WAIT_OBJECT_0;
    SAY("SrwCondition/condition_woken", "joined=%d value=%lu error=%lu", ok, s.result, s.error);
    CloseHandle(th);
    memset(&s, 0, sizeof s);
    InitializeSRWLock(&s.lock);
    InitializeConditionVariable(&s.cond);
    AcquireSRWLockExclusive(&s.lock);
    SetLastError(0xdead);
    QueryPerformanceCounter(&start);
    ok = SleepConditionVariableSRW(&s.cond, &s.lock, 20, 0);
    e = GetLastError();
    elapsed = al_ms(start);
    ReleaseSRWLockExclusive(&s.lock);
    SAY("SrwCondition/condition_timeout", "ok=%d error=%lu elapsed_ok=%d", ok, e, elapsed >= 10.0 && elapsed < 1500.0);
}
