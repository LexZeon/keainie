/* SPDX-License-Identifier: MIT
 * B131。文档「Event Objects」「SetEvent」「ZwSetEvent」「WaitForSingleObject」「WaitForMultipleObjects」。
 * wakeone.c 的 auto_twice 在无人等时连发，auto 等上一人报到才再发。这里还问两人报到准备等以后连发。
 * 报到不保证已经睡下，分马上发、稍等再发。问每一次的前值、等到的人数、超时和余量，不问谁先拿。
 * 只用本进程的无名对象。库：-lntdll。
 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

LONG NTAPI NtSetEvent(HANDLE, LONG *);

enum { LIMIT = 5000, WAIT_MS = 750 };
enum mode { ONCE, TWICE, SPACED, MANUAL, MIXED };

struct job {
    HANDLE ready, event, other;
    BOOL any;
};

static DWORD WINAPI worker(void *arg)
{
    struct job *j = arg;
    HANDLE pair[] = { j->other, j->event };
    if (!SetEvent(j->ready)) return WAIT_FAILED;
    if (j->any) return WaitForMultipleObjects(2, pair, FALSE, WAIT_MS);
    return WaitForSingleObject(j->event, WAIT_MS);
}

static LONG fire(HANDLE event)
{
    LONG was = -1;
    LONG status = NtSetEvent(event, &was);
    if (status != 0 || (was != 0 && was != 1)) {
        fprintf(stderr, "NtSetEvent %08lX prev=%ld\n", (DWORD)status, was);
        ExitProcess(2);
    }
    return was;
}

static void run(const char *name, int round, enum mode mode, DWORD n, DWORD pause)
{
    HANDLE event = CreateEventW(NULL, mode == MANUAL, FALSE, NULL);
    HANDLE other = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE threads[2];
    struct job jobs[2];
    if (!event || !other || !ready) ExitProcess(3);
    for (DWORD i = 0; i < n; i++) {
        jobs[i] = (struct job){ ready, event, other, mode == MIXED && i == 0 };
        threads[i] = CreateThread(NULL, 0, worker, &jobs[i], 0, NULL);
        if (!threads[i] || WaitForSingleObject(ready, LIMIT) != WAIT_OBJECT_0) ExitProcess(4);
    }
    if (pause) Sleep(pause);
    LONG first = fire(event);
    LONG second = -1;
    if (mode == SPACED) {
        DWORD who = WaitForMultipleObjects(n, threads, FALSE, LIMIT), result;
        if (who >= n || !GetExitCodeThread(threads[who], &result) || result != WAIT_OBJECT_0) ExitProcess(5);
    }
    if (mode != ONCE && mode != MANUAL) second = fire(event);

    int woke = 0, timed = 0;
    for (DWORD i = 0; i < n; i++) {
        DWORD result;
        if (WaitForSingleObject(threads[i], LIMIT) != WAIT_OBJECT_0 || !GetExitCodeThread(threads[i], &result))
            ExitProcess(6);
        if (result == (jobs[i].any ? WAIT_OBJECT_0 + 1 : WAIT_OBJECT_0)) woke++;
        else if (result == WAIT_TIMEOUT) timed++;
        else {
            fprintf(stderr, "%s wait=%08lX\n", name, result);
            ExitProcess(7);
        }
        CloseHandle(threads[i]);
    }
    DWORD left = WaitForSingleObject(event, 0);
    DWORD next = WaitForSingleObject(event, 0);
    if (left == WAIT_FAILED || next == WAIT_FAILED) ExitProcess(8);
    printf("EventPair/%s_%d\tprev=%ld,%ld woke=%d timeout=%d left=%lu,%lu\n",
           name, round, first, second, woke, timed, left, next);
    fflush(stdout);
    CloseHandle(ready);
    CloseHandle(other);
    CloseHandle(event);
}

int main(void)
{
    run("empty", 0, TWICE, 0, 0);
    run("one", 0, TWICE, 1, 50);
    run("once", 0, ONCE, 2, 50);
    run("spaced", 0, SPACED, 2, 50);
    run("manual", 0, MANUAL, 2, 50);
    for (int i = 1; i <= 4; i++) {
        run("immediate", i, TWICE, 2, 0);
        run("twice", i, TWICE, 2, 50);
        run("mixed", i, MIXED, 2, 50);
    }
    return 0;
}
