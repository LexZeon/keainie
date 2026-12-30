/* SPDX-License-Identifier: MIT
 * B261。文档「Event Objects」「Semaphore Objects」「Mutex Objects」「SignalObjectAndWait」「PulseEvent」。
 * 触发的那一下是当场归了等着的那条，还是先摆着、谁先来归谁。每题先让等的人睡稳，再动手，只印和先后无关的结果。
 * 库：-lntdll -luser32。
 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

LONG NTAPI NtSetEvent(HANDLE, LONG *);
LONG NTAPI NtResetEvent(HANDLE, LONG *);
LONG NTAPI NtPulseEvent(HANDLE, LONG *);
LONG NTAPI NtReleaseSemaphore(HANDLE, ULONG, LONG *);

enum { SETTLE = 80, BRIEF = 700, LONG_MS = 8000 };
enum how { ONE, ANY, EVERY, MESSAGE, ALERT };

struct waiter {
    enum how how;
    DWORD n, ms;
    HANDLE h[2];
    BOOL mutex;
    /* 等到以后先空等这么久再结束：被停、被结束时手里不能拿着装载锁，不然别的线程都退不出来 */
    DWORD linger;
    volatile LONG ran;
    HANDLE ready, thread;
};

static volatile LONG order;
static LONG calls;
static void CALLBACK called(ULONG_PTR p) { InterlockedIncrement(&calls); (void)p; }

static DWORD WINAPI worker(void *arg)
{
    struct waiter *w = arg;
    DWORD r = WAIT_FAILED;
    MSG m;
    if (w->how == MESSAGE) PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    SetEvent(w->ready);
    switch (w->how) {
    case ONE: r = WaitForSingleObject(w->h[0], w->ms); break;
    case ANY: r = WaitForMultipleObjects(w->n, w->h, FALSE, w->ms); break;
    case EVERY: r = WaitForMultipleObjects(w->n, w->h, TRUE, w->ms); break;
    case MESSAGE: r = MsgWaitForMultipleObjects(w->n, w->h, FALSE, w->ms, QS_ALLINPUT); break;
    case ALERT:
        r = WaitForSingleObjectEx(w->h[0], w->ms, TRUE);
        w->ran = calls;
        break;
    }
    if (w->how != ALERT) w->ran = InterlockedIncrement(&order);
    if (w->linger) Sleep(w->linger);
    if (w->mutex && r == WAIT_OBJECT_0) { Sleep(150); ReleaseMutex(w->h[0]); }
    return r;
}

static void start(struct waiter *w, enum how how, DWORD ms, HANDLE a, HANDLE b)
{
    memset(w, 0, sizeof *w);
    w->how = how; w->ms = ms; w->h[0] = a; w->h[1] = b; w->n = b ? 2 : 1;
    w->ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    w->thread = CreateThread(NULL, 0, worker, w, 0, NULL);
    if (!w->thread || WaitForSingleObject(w->ready, LONG_MS)) ExitProcess(3);
    Sleep(SETTLE);
}

static DWORD result(struct waiter *w)
{
    DWORD r = 0xDEAD;
    if (WaitForSingleObject(w->thread, LONG_MS)) return 0xBAD;
    GetExitCodeThread(w->thread, &r);
    CloseHandle(w->thread);
    CloseHandle(w->ready);
    return r;
}

/* 先收齐几条的结果，再看还剩没剩：放进同一个 printf 里次序不定 */
static DWORD got[4], left;
static void finish(struct waiter *w, int n, HANDLE rest)
{
    for (int i = 0; i < n; i++) got[i] = result(&w[i]);
    left = rest ? WaitForSingleObject(rest, 0) : 0;
}

static HANDLE event(BOOL manual, BOOL set) { return CreateEventW(NULL, manual, set, NULL); }

static void semaphores(void)
{
    struct waiter w[4];
    HANDLE s = CreateSemaphoreW(NULL, 0, 1, NULL);
    LONG p[4] = { -1, -1, -1, -1 }, r[4];
    start(&w[0], ONE, BRIEF, s, NULL);
    start(&w[1], ONE, BRIEF, s, NULL);
    for (int i = 0; i < 4; i++) r[i] = NtReleaseSemaphore(s, 1, &p[i]);
    finish(w, 2, s);
    printf("sem_max1: %lX/%ld %lX/%ld %lX/%ld %lX/%ld woke=%lu,%lu left=%lu\n", r[0], p[0], r[1], p[1], r[2], p[2], r[3],
           p[3], got[0], got[1], left);

    s = CreateSemaphoreW(NULL, 0, 3, NULL);
    for (int i = 0; i < 4; i++) start(&w[i], i & 1 ? ANY : ONE, BRIEF, s, NULL);
    r[0] = NtReleaseSemaphore(s, 3, &p[0]);
    r[1] = NtReleaseSemaphore(s, 3, &p[1]);
    r[2] = NtReleaseSemaphore(s, 2, &p[2]);
    finish(w, 4, s);
    printf("sem_max3: %lX/%ld %lX/%ld %lX/%ld woke=%lu,%lu,%lu,%lu left=%lu\n", r[0], p[0], r[1], p[1], r[2], p[2], got[0],
           got[1], got[2], got[3], left);
}

/* 当锁用：手里的放出去，马上自己再要。有人排着时要不要得到。 */
static void barge(void)
{
    struct waiter w;
    HANDLE e = event(FALSE, FALSE), s = CreateSemaphoreW(NULL, 0, 1, NULL), m = CreateMutexW(NULL, TRUE, NULL);
    start(&w, ONE, BRIEF, e, NULL);
    SetEvent(e);
    DWORD mine = WaitForSingleObject(e, 0);
    printf("barge_event: mine=%lX his=%lX\n", mine, result(&w));
    start(&w, ONE, BRIEF, s, NULL);
    ReleaseSemaphore(s, 1, NULL);
    mine = WaitForSingleObject(s, 0);
    printf("barge_semaphore: mine=%lX his=%lX\n", mine, result(&w));
    start(&w, ONE, BRIEF, m, NULL);
    w.mutex = TRUE;
    ReleaseMutex(m);
    mine = WaitForSingleObject(m, 0);
    DWORD later = WaitForSingleObject(m, BRIEF);
    printf("barge_mutex: mine=%lX later=%lX his=%lX\n", mine, later, result(&w));

    /* 来回一百次，每次都是对面先拿到的才对 */
    int kept = 0;
    for (int i = 0; i < 20; i++) {
        start(&w, ONE, BRIEF, e, NULL);
        SetEvent(e);
        if (WaitForSingleObject(e, 0) == WAIT_OBJECT_0) kept++, SetEvent(e);
        result(&w);
    }
    printf("barge_event_20: kept=%d\n", kept);
}

static void undone(void)
{
    struct waiter w, x;
    HANDLE e = event(FALSE, FALSE), f = event(FALSE, FALSE);
    LONG p = -1, q = -1;
    start(&w, ONE, BRIEF, e, NULL);
    NtSetEvent(e, &p);
    NtResetEvent(e, &q);
    printf("set_reset: prev=%ld,%ld woke=%lX\n", p, q, result(&w));

    start(&w, ONE, BRIEF, e, NULL);
    start(&x, ONE, BRIEF, e, NULL);
    w.linger = 200;
    SetEvent(e);
    DWORD n = SuspendThread(w.thread);
    DWORD second = result(&x);
    ResumeThread(w.thread);
    finish(&w, 1, e);
    printf("set_suspend: count=%ld second=%lX first=%lX left=%lX\n", (LONG)n, second, got[0], left);

    start(&w, ONE, BRIEF, e, NULL);
    start(&x, ONE, BRIEF, e, NULL);
    w.linger = 2000;
    SetEvent(e);
    TerminateThread(w.thread, 77);
    second = result(&x);
    result(&w);
    printf("set_terminate: second=%lX left=%lX\n", second, WaitForSingleObject(e, 0));

    /* 后面的先触发，前面的紧跟着触发 */
    start(&w, ANY, BRIEF, e, f);
    SetEvent(f);
    SetEvent(e);
    DWORD r = result(&w);
    left = WaitForSingleObject(e, 0);
    printf("second_then_first: woke=%lX e=%lX f=%lX\n", r, left, WaitForSingleObject(f, 0));

    calls = 0;
    start(&w, ALERT, BRIEF, e, NULL);
    SetEvent(e);
    QueueUserAPC(called, w.thread, 0);
    r = result(&w);
    printf("set_then_apc: woke=%lX ran=%ld left=%lX\n", r, w.ran, WaitForSingleObject(e, 0));
}

static void queues(void)
{
    struct waiter w[4];
    HANDLE e = event(FALSE, FALSE), yes = event(TRUE, TRUE), no = event(TRUE, FALSE);
    LONG p[4];
    for (int i = 0; i < 4; i++) start(&w[i], i & 1 ? ANY : ONE, BRIEF, e, i & 1 ? no : NULL);
    for (int i = 0; i < 4; i++) NtSetEvent(e, &p[i]);
    finish(w, 4, e);
    printf("four: prev=%ld,%ld,%ld,%ld woke=%lX,%lX,%lX,%lX left=%lX\n", p[0], p[1], p[2], p[3], got[0], got[1], got[2],
           got[3], left);

    start(&w[0], EVERY, BRIEF, e, yes);
    start(&w[1], ONE, BRIEF, e, NULL);
    SetEvent(e);
    finish(w, 2, e);
    printf("all_first_ready: all=%lX one=%lX left=%lX\n", got[0], got[1], left);
    start(&w[0], EVERY, BRIEF, e, no);
    start(&w[1], ONE, BRIEF, e, NULL);
    SetEvent(e);
    finish(w, 2, e);
    printf("all_first_not_ready: all=%lX one=%lX left=%lX\n", got[0], got[1], left);
    start(&w[0], ONE, BRIEF, e, NULL);
    start(&w[1], EVERY, BRIEF, e, yes);
    SetEvent(e);
    finish(w, 2, e);
    printf("all_second: one=%lX all=%lX left=%lX\n", got[0], got[1], left);

    start(&w[0], MESSAGE, BRIEF, e, NULL);
    start(&w[1], MESSAGE, BRIEF, e, NULL);
    NtSetEvent(e, &p[0]);
    NtSetEvent(e, &p[1]);
    finish(w, 2, e);
    printf("message_twice: prev=%ld,%ld woke=%lX,%lX left=%lX\n", p[0], p[1], got[0], got[1], left);
    start(&w[0], MESSAGE, BRIEF, e, NULL);
    start(&w[1], ONE, BRIEF, e, NULL);
    SetEvent(e);
    finish(w, 2, e);
    printf("message_first: message=%lX one=%lX left=%lX\n", got[0], got[1], left);

    start(&w[0], ONE, BRIEF, e, NULL);
    start(&w[1], ONE, BRIEF, e, NULL);
    start(&w[2], ONE, BRIEF, e, NULL);
    NtPulseEvent(e, &p[0]);
    NtSetEvent(e, &p[1]);
    NtPulseEvent(e, &p[2]);
    finish(w, 3, e);
    printf("pulse_set_pulse: prev=%ld,%ld,%ld woke=%lX,%lX,%lX left=%lX\n", p[0], p[1], p[2], got[0], got[1], got[2], left);

    LONG base = order;
    for (int i = 0; i < 4; i++) start(&w[i], ONE, BRIEF, e, NULL);
    for (int i = 0; i < 4; i++) { SetEvent(e); Sleep(40); }
    for (int i = 0; i < 4; i++) result(&w[i]);
    printf("in_turn: %ld,%ld,%ld,%ld\n", w[0].ran - base, w[1].ran - base, w[2].ran - base, w[3].ran - base);
}

/* 有名字的，等的两条在另一个进程里 */
static const WCHAR EVENT[] = L"keainie-handoff-event", SEM[] = L"keainie-handoff-sem", READY[] = L"keainie-handoff-ready";

static int child(void)
{
    HANDLE e = OpenEventW(EVENT_ALL_ACCESS, FALSE, EVENT), s = OpenSemaphoreW(SEMAPHORE_ALL_ACCESS, FALSE, SEM);
    HANDLE ready = OpenEventW(EVENT_ALL_ACCESS, FALSE, READY);
    struct waiter w[4];
    if (!e || !s || !ready) return 99;
    for (int i = 0; i < 4; i++) start(&w[i], ONE, 1500, i < 2 ? e : s, NULL);
    SetEvent(ready);
    int got = 0;
    for (int i = 0; i < 4; i++) if (result(&w[i]) == WAIT_OBJECT_0) got += i < 2 ? 1 : 10;
    return got;
}

static void apart(void)
{
    HANDLE e = CreateEventW(NULL, FALSE, FALSE, EVENT), s = CreateSemaphoreW(NULL, 0, 1, SEM);
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, READY);
    WCHAR line[MAX_PATH + 16];
    STARTUPINFOW si = { .cb = sizeof si };
    PROCESS_INFORMATION pi;
    LONG p[4] = { -1, -1, -1, -1 }, r[2];
    DWORD code = 0;
    line[0] = '"';
    GetModuleFileNameW(NULL, line + 1, MAX_PATH);
    lstrcatW(line, L"\" child");
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) ExitProcess(4);
    if (WaitForSingleObject(ready, LONG_MS)) ExitProcess(5);
    NtSetEvent(e, &p[0]);
    NtSetEvent(e, &p[1]);
    r[0] = NtReleaseSemaphore(s, 1, &p[2]);
    r[1] = NtReleaseSemaphore(s, 1, &p[3]);
    WaitForSingleObject(pi.hProcess, LONG_MS);
    GetExitCodeProcess(pi.hProcess, &code);
    printf("apart: event=%ld,%ld semaphore=%lX/%ld,%lX/%ld got=%lu left=%lX,%lX\n", p[0], p[1], r[0], p[2], r[1], p[3], code,
           WaitForSingleObject(e, 0), WaitForSingleObject(s, 0));
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) return child();
    setvbuf(stdout, NULL, _IONBF, 0);
    semaphores();
    barge();
    undone();
    queues();
    apart();
    printf("END\n");
    return 0;
}
