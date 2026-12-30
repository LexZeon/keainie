/* SPDX-License-Identifier: MIT
 * herd：很多线程等同一样东西，每次只放一个（或几个）过，一回多少微秒、整个进程花多少处理器时间。
 *
 * 游戏引擎的干活线程、线程池、数据库的工人都是这个样子：平常全睡着，来一件活叫醒一条。叫一个醒一片的话，
 * 白醒的那些只费电、抢锁。
 *
 * 用法：herd.exe [几条线程，缺省 11] [几回，缺省 4000]
 * 一行一种：名字<Tab>每回几微秒<Tab>每回的处理器微秒<Tab>其中系统
 */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

static int workers = 11, rounds = 4000;
static HANDLE go, done;
static volatile LONG left, stop;

static DWORD WINAPI worker(void *unused)
{
    (void)unused;
    for (;;)
    {
        WaitForSingleObject(go, INFINITE);
        if (stop) return 0;
        if (!InterlockedDecrement(&left)) SetEvent(done);
    }
}

static double now(void)
{
    LARGE_INTEGER t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return t.QuadPart * 1e6 / f.QuadPart;
}

static void cpu(double *user, double *kernel)
{
    FILETIME c, e, k, u;
    GetProcessTimes(GetCurrentProcess(), &c, &e, &k, &u);
    *kernel = ((ULONGLONG)k.dwHighDateTime << 32 | k.dwLowDateTime) / 10.0;
    *user = ((ULONGLONG)u.dwHighDateTime << 32 | u.dwLowDateTime) / 10.0;
}

/* 每回放 n 个过，等 n 条都干完 */
static void herd(const char *name, HANDLE object, int n, int event)
{
    HANDLE t[64];
    double t0, t1, u0, u1, k0, k1;
    go = object;
    stop = 0;
    for (int i = 0; i < workers; i++) t[i] = CreateThread(0, 0, worker, 0, 0, 0);
    Sleep(50);
    cpu(&u0, &k0);
    t0 = now();
    for (int r = 0; r < rounds; r++)
    {
        left = n;
        if (event) SetEvent(go);
        else ReleaseSemaphore(go, n, 0);
        WaitForSingleObject(done, INFINITE);
    }
    t1 = now();
    cpu(&u1, &k1);
    printf("%s\t%.1f\t%.1f\t%.1f\n", name, (t1 - t0) / rounds, (u1 - u0 + k1 - k0) / rounds, (k1 - k0) / rounds);
    stop = 1;
    for (int i = 0; i < workers; i++)
    {
        if (event) SetEvent(go), Sleep(1);
        else ReleaseSemaphore(go, 1, 0);
    }
    if (WaitForMultipleObjects(workers, t, TRUE, 5000)) printf("%s：有线程没走\n", name), exit(1);
    for (int i = 0; i < workers; i++) CloseHandle(t[i]);
    CloseHandle(go);
}

int main(int argc, char **argv)
{
    if (argc > 1) workers = atoi(argv[1]);
    if (argc > 2) rounds = atoi(argv[2]);
    done = CreateEventW(0, 0, 0, 0);
    herd("信号量一次放一个", CreateSemaphoreW(0, 0, 1000, 0), 1, 0);
    herd("信号量一次放一半", CreateSemaphoreW(0, 0, 1000, 0), (workers + 1) / 2, 0);
    herd("信号量一次全放", CreateSemaphoreW(0, 0, 1000, 0), workers, 0);
    herd("自动事件", CreateEventW(0, 0, 0, 0), 1, 1);
    workers = 1;
    herd("一对一", CreateEventW(0, 0, 0, 0), 1, 1);
    return 0;
}
