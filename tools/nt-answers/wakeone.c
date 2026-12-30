/* SPDX-License-Identifier: MIT
 * 文档「Wait Functions」「Semaphore Objects」「Event Objects」「Mutex Objects」「I/O Completion Ports」
 * 「SignalObjectAndWait」。每行 WakeOne/题名、制表符、答案。库：-lntdll。
 * 普通等待没有先到先得的保证，SignalObjectAndWait 的两步也不保证原子。分批放行，上一批报到才放下一批；
 * 同一批不问谁先被调度。顺序问两种能定下来的：先等但还差一样的能不能挡住后来的，包按什么顺序拿。
 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

#define SAY(name, ...) do { printf("WakeOne/%s\t", name); printf(__VA_ARGS__); puts(""); fflush(stdout); } while (0)
enum { LIMIT = 5000, N = 4 };
enum kind { SEM, AUTO, MANUAL, MUTEX, PORT, ALL, ANY, RACE };

struct job {
    enum kind kind;
    HANDLE object, other, ready, done, leave;
    DWORD result;
};

static DWORD WINAPI worker(void *arg)
{
    struct job *j = arg;
    HANDLE pair[] = { j->object, j->other };
    if (j->kind == PORT) {
        DWORD bytes;
        ULONG_PTR key;
        OVERLAPPED *ov;
        SetEvent(j->ready);
        j->result = GetQueuedCompletionStatus(j->object, &bytes, &key, &ov, LIMIT) ? WAIT_OBJECT_0 : WAIT_FAILED;
    } else if (j->kind == ALL || j->kind == ANY) {
        SetEvent(j->ready);
        j->result = WaitForMultipleObjects(2, pair, j->kind == ALL, LIMIT);
    } else {
        j->result = SignalObjectAndWait(j->ready, j->object, j->kind == RACE ? 1 : LIMIT, FALSE);
    }
    if (j->result == WAIT_OBJECT_0) {
        ReleaseSemaphore(j->done, 1, NULL);
        if (j->kind == MUTEX) {
            WaitForSingleObject(j->leave, LIMIT);
            ReleaseMutex(j->object);
        }
    }
    return 0;
}

static HANDLE start(struct job *j)
{
    HANDLE t = CreateThread(NULL, 0, worker, j, 0, NULL);
    if (!t || WaitForSingleObject(j->ready, LIMIT) != WAIT_OBJECT_0) ExitProcess(2);
    return t;
}

static void join(HANDLE t)
{
    if (WaitForSingleObject(t, LIMIT + 1000) != WAIT_OBJECT_0) ExitProcess(3);
    CloseHandle(t);
}

static struct job job(enum kind k, HANDLE object)
{
    struct job j = { k, object, NULL, CreateEventW(NULL, FALSE, FALSE, NULL),
                     CreateSemaphoreW(NULL, 0, N, NULL), CreateEventW(NULL, TRUE, FALSE, NULL), WAIT_FAILED };
    return j;
}

static void close_job(struct job *j)
{
    CloseHandle(j->object);
    CloseHandle(j->ready);
    CloseHandle(j->done);
    CloseHandle(j->leave);
}

/* 先放一批再放余下的。互斥体拿到的人留着，主线程发话才放开。 */
static void batch(const char *name, enum kind k, int first)
{
    HANDLE t[N], object;
    struct job jobs[N];
    int i, got = 0, total = 0;
    DWORD extra;
    if (k == SEM) object = CreateSemaphoreW(NULL, 0, N, NULL);
    else if (k == MUTEX) object = CreateMutexW(NULL, TRUE, NULL);
    else if (k == PORT) object = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, N);
    else object = CreateEventW(NULL, k == MANUAL, FALSE, NULL);
    struct job j = job(k, object);
    for (i = 0; i < N; ++i) {
        jobs[i] = j;
        t[i] = start(&jobs[i]);
    }
    if (k == SEM) ReleaseSemaphore(object, first, NULL);
    else if (k == MUTEX) ReleaseMutex(object);
    else if (k == PORT) {
        for (i = 0; i < first; ++i) PostQueuedCompletionStatus(object, 0, 1, NULL);
    } else SetEvent(object);
    for (i = 0; i < first; ++i) got += WaitForSingleObject(j.done, LIMIT) == WAIT_OBJECT_0;
    extra = WaitForSingleObject(j.done, 0);
    if (k == SEM && first < N) ReleaseSemaphore(object, N - first, NULL);
    if (k == MUTEX) SetEvent(j.leave);
    for (i = first; i < N; ++i) {
        if (k == PORT) PostQueuedCompletionStatus(object, 0, 2, NULL);
        if (k == AUTO) {
            SetEvent(object);
            if (WaitForSingleObject(j.done, LIMIT) != WAIT_OBJECT_0) ExitProcess(4);
        }
    }
    for (i = 0; i < N; ++i) {
        join(t[i]);
        total += jobs[i].result == WAIT_OBJECT_0;
    }
    SAY(name, "first=%d extra=%lu total=%d", got, extra, total);
    close_job(&j);
}

static void mixed(void)
{
    struct job a = job(ALL, CreateSemaphoreW(NULL, 0, 2, NULL));
    a.other = CreateEventW(NULL, FALSE, FALSE, NULL);
    struct job b = a;
    b.kind = ANY;
    HANDLE first = start(&a), second = start(&b);
    ReleaseSemaphore(a.object, 1, NULL);
    DWORD one = WaitForMultipleObjects(2, (HANDLE[]){ first, second }, FALSE, LIMIT);
    SetEvent(a.other);
    DWORD both = SignalObjectAndWait(a.object, first, LIMIT, FALSE);
    join(first);
    join(second);
    SAY("all_first_any_second", "first=%lu then=%lu all=%lu any=%lu left=%lu,%lu",
        one, both, a.result, b.result, WaitForSingleObject(a.object, 0), WaitForSingleObject(a.other, 0));
    CloseHandle(a.other);
    close_job(&a);
}

/* 不问超时和放谁赢，问这一下算了几次。 */
static void race(void)
{
    struct job j = job(RACE, CreateSemaphoreW(NULL, 0, 2, NULL));
    int bad = 0;
    for (int i = 0; i < 64; ++i) {
        HANDLE t = start(&j);
        Sleep(1);
        ReleaseSemaphore(j.object, 1, NULL);
        join(t);
        DWORD left = WaitForSingleObject(j.object, 0);
        if (!((j.result == WAIT_OBJECT_0 && left == WAIT_TIMEOUT) ||
              (j.result == WAIT_TIMEOUT && left == WAIT_OBJECT_0))) ++bad;
        WaitForSingleObject(j.done, 0);
    }
    SAY("timeout_release", "bad=%d", bad);
    close_job(&j);
}

/* 文档「WaitForMultipleObjects」：两个都能拿的时候，给的次序和放的次序相反。 */
static void ready_order(void)
{
    HANDLE pair[] = { CreateSemaphoreW(NULL, 0, 1, NULL), CreateEventW(NULL, FALSE, FALSE, NULL) };
    SetEvent(pair[1]);
    ReleaseSemaphore(pair[0], 1, NULL);
    DWORD first = WaitForMultipleObjects(2, pair, FALSE, 0);
    DWORD second = WaitForMultipleObjects(2, pair, FALSE, 0);
    SAY("ready_order", "%lu %lu left=%lu", first, second, WaitForMultipleObjects(2, pair, FALSE, 0));
    CloseHandle(pair[0]);
    CloseHandle(pair[1]);
}

static void stored(void)
{
    HANDLE port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    HANDLE e = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE s = CreateSemaphoreW(NULL, 0, 2, NULL);
    DWORD bytes, order = 0;
    ULONG_PTR key;
    OVERLAPPED *ov;
    for (int i = 1; i <= N; ++i) PostQueuedCompletionStatus(port, 0, i, NULL);
    for (int i = 0; i < N; ++i)
        if (GetQueuedCompletionStatus(port, &bytes, &key, &ov, LIMIT)) order = order * 10 + (DWORD)key;
    SAY("packets", "order=%lu extra=%d", order, GetQueuedCompletionStatus(port, &bytes, &key, &ov, 0));
    SetEvent(e);
    SetEvent(e);
    DWORD first = WaitForSingleObject(e, 0);
    SAY("auto_twice", "%lu %lu", first, WaitForSingleObject(e, 0));
    DWORD timed = SignalObjectAndWait(s, e, 0, FALSE);
    DWORD used = SignalObjectAndWait(e, s, 0, FALSE);
    SAY("signal_wait", "%lu %lu left=%lu,%lu", timed, used, WaitForSingleObject(e, 0), WaitForSingleObject(s, 0));
    CloseHandle(s);
    CloseHandle(e);
    CloseHandle(port);
}

/* 文档「SuspendThread」「TerminateThread」：先等的那条停住了、没了，给它后面的。读一次寄存器，等它真停下来。 */
static void stop_for_good(HANDLE t)
{
    CONTEXT c;
    c.ContextFlags = CONTEXT_CONTROL;
    SuspendThread(t);
    GetThreadContext(t, &c);
}

static void hand_over(const char *name, enum kind k, int kill)
{
    HANDLE object = k == SEM ? CreateSemaphoreW(NULL, 0, N, NULL)
                  : k == PORT ? CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, N)
                              : CreateEventW(NULL, FALSE, FALSE, NULL);
    struct job a = job(k, object), b = a;
    HANDLE first, second;
    DWORD got, again;
    if (k == PORT) { second = start(&b); Sleep(50); first = start(&a); Sleep(50); }
    else { first = start(&a); Sleep(50); second = start(&b); Sleep(50); }
    if (kill) { TerminateThread(first, 7); WaitForSingleObject(first, LIMIT); }
    else stop_for_good(first);
    if (k == SEM) ReleaseSemaphore(object, 1, NULL);
    else if (k == PORT) PostQueuedCompletionStatus(object, 0, 1, NULL);
    else SetEvent(object);
    got = WaitForSingleObject(second, 1000);
    again = kill ? WAIT_TIMEOUT : (ResumeThread(first), WaitForSingleObject(first, 200));
    if (k == SEM) ReleaseSemaphore(object, 1, NULL);
    else if (k == PORT) PostQueuedCompletionStatus(object, 0, 1, NULL);
    else SetEvent(object);
    join(first);
    join(second);
    SAY(name, "second=%lu first=%lu then=%lu,%lu", got, again, a.result, b.result);
    close_job(&a);
}

/* 停着的时候放的，别人马上来拿拿得到；没人拿的，它恢复以后拿；停着时过了时限的，恢复以后答什么 */
static void while_stopped(void)
{
    struct job j = job(AUTO, CreateEventW(NULL, FALSE, FALSE, NULL));
    HANDLE t = start(&j);
    DWORD main_got, late;
    Sleep(50);
    stop_for_good(t);
    SetEvent(j.object);
    main_got = WaitForSingleObject(j.object, 0);
    ResumeThread(t);
    late = WaitForSingleObject(t, 100);
    stop_for_good(t);
    SetEvent(j.object);
    ResumeThread(t);
    join(t);
    SAY("suspended_barge", "main=%lu still=%lu then=%lu", main_got, late, j.result);
    close_job(&j);
}

struct timed { HANDLE event; DWORD result; };
static DWORD WINAPI short_wait(void *arg)
{
    struct timed *w = arg;
    w->result = WaitForSingleObject(w->event, 100);
    return 0;
}

static void stopped_past_its_time(void)
{
    DWORD results[2];
    for (int set = 0; set < 2; ++set) {
        struct timed w = { CreateEventW(NULL, FALSE, FALSE, NULL), 99 };
        HANDLE t = CreateThread(NULL, 0, short_wait, &w, 0, NULL);
        Sleep(30);
        stop_for_good(t);
        Sleep(200);
        if (set) SetEvent(w.event);
        ResumeThread(t);
        join(t);
        results[set] = w.result;
        CloseHandle(w.event);
    }
    SAY("suspended_past_timeout", "unset=%lu set=%lu", results[0], results[1]);
}

int main(void)
{
    batch("semaphore_one", SEM, 1);
    batch("semaphore_two", SEM, 2);
    batch("semaphore_all", SEM, N);
    batch("auto", AUTO, 1);
    batch("manual", MANUAL, N);
    batch("mutex", MUTEX, 1);
    batch("port_one", PORT, 1);
    batch("port_two", PORT, 2);
    mixed();
    race();
    ready_order();
    stored();
    hand_over("suspended_auto", AUTO, 0);
    hand_over("suspended_semaphore", SEM, 0);
    hand_over("suspended_port", PORT, 0);
    hand_over("ended_auto", AUTO, 1);
    hand_over("ended_semaphore", SEM, 1);
    hand_over("ended_port", PORT, 1);
    while_stopped();
    stopped_past_its_time();
    return 0;
}
