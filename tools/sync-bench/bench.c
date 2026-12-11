/* sync-bench：Windows 线程同步原语的吞吐量基准，用来比较 Wine 的同步实现（msync 和 wineserver）（MIT）。
 *
 * 三项，各跑若干秒（默认 2 秒），输出每秒完成多少次：
 *   event_pingpong_per_s   两个线程用两个自动重置事件来回交接（SetEvent + WaitForSingleObject），一次来回算 1
 *   mutex_4t_per_s         4 个线程抢同一个互斥体（WaitForSingleObject + ReleaseMutex），每拿到一次算 1
 *   wait_signaled_per_s    对一个一直有信号的手动重置事件 WaitForSingleObject(…, 0)，只测调用本身的开销
 * 用法：sync-bench.exe [每项秒数]
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static double seconds = 2.0;
static volatile LONG stop;
static HANDLE ev_a, ev_b, mutex;
static LONG counts[4];

static double now(void)
{
    static LARGE_INTEGER freq;
    LARGE_INTEGER t;
    if (!freq.QuadPart)
        QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart / (double)freq.QuadPart;
}

static DWORD WINAPI pong(void *arg)
{
    (void)arg;
    for (;;) {
        WaitForSingleObject(ev_a, INFINITE);
        if (stop)
            break;
        SetEvent(ev_b);
    }
    return 0;
}

static double event_pingpong(void)
{
    ev_a = CreateEventW(NULL, FALSE, FALSE, NULL);
    ev_b = CreateEventW(NULL, FALSE, FALSE, NULL);
    stop = 0;
    HANDLE t = CreateThread(NULL, 0, pong, NULL, 0, NULL);
    unsigned long n = 0;
    double t0 = now(), el;
    while ((el = now() - t0) < seconds) {
        SetEvent(ev_a);
        WaitForSingleObject(ev_b, INFINITE);
        n++;
    }
    stop = 1;
    SetEvent(ev_a);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    CloseHandle(ev_a);
    CloseHandle(ev_b);
    return n / el;
}

static DWORD WINAPI contend(void *arg)
{
    LONG *count = arg;
    while (!stop) {
        WaitForSingleObject(mutex, INFINITE);
        (*count)++;
        ReleaseMutex(mutex);
    }
    return 0;
}

static double mutex_4t(void)
{
    mutex = CreateMutexW(NULL, FALSE, NULL);
    stop = 0;
    HANDLE th[4];
    for (int i = 0; i < 4; i++) {
        counts[i] = 0;
        th[i] = CreateThread(NULL, 0, contend, &counts[i], 0, NULL);
    }
    double t0 = now();
    Sleep((DWORD)(seconds * 1000));
    stop = 1;
    WaitForMultipleObjects(4, th, TRUE, INFINITE);
    double el = now() - t0;
    long total = 0;
    for (int i = 0; i < 4; i++) {
        total += counts[i];
        CloseHandle(th[i]);
    }
    CloseHandle(mutex);
    return total / el;
}

static double wait_signaled(void)
{
    HANDLE e = CreateEventW(NULL, TRUE, TRUE, NULL);
    unsigned long n = 0;
    double t0 = now(), el;
    while ((el = now() - t0) < seconds) {
        for (int i = 0; i < 64; i++)
            WaitForSingleObject(e, 0);
        n += 64;
    }
    CloseHandle(e);
    return n / el;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1)
        seconds = atof(argv[1]);
    printf("event_pingpong_per_s=%.0f\n", event_pingpong());
    printf("mutex_4t_per_s=%.0f\n", mutex_4t());
    printf("wait_signaled_per_s=%.0f\n", wait_signaled());
    printf("RESULT ok\n");
    return 0;
}
