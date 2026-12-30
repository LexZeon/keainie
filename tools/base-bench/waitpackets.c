/* SPDX-License-Identifier: MIT
 * waitpackets：等待完成包（NtAssociateWaitCompletionPacket），1 个和很多个等着时，触发一个、从端口取走、再关联上去各要多少微秒。
 *
 * 新的线程池、WinUI 3、Go 的计时器都是这个样子：几千样东西等着，一条线程守着一个端口。触发一个要把等着的全看一遍的话，
 * 等着的越多越慢。
 *
 * 用法：waitpackets.exe [几回，缺省 20000]
 * 一行一种：名字<Tab>几个等着<Tab>每回几微秒<Tab>其中触发到取走<Tab>它们等着时，放一个、取一个平常的包
 *   gcc -O2 -static waitpackets.c -lntdll
 */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>
#include <winternl.h>

typedef NTSTATUS(NTAPI *Create)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *Associate)(HANDLE, HANDLE, HANDLE, void *, void *, NTSTATUS, ULONG_PTR, BOOLEAN *);
typedef NTSTATUS(NTAPI *Cancel)(HANDLE, BOOLEAN);
static Create create;
static Associate associate;
static Cancel cancel;
static HANDLE port;

enum { MOST = 4096 };
static HANDLE packets[MOST], things[MOST];

static double now(void)
{
    LARGE_INTEGER t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return t.QuadPart * 1e6 / f.QuadPart;
}

static void tie(int i)
{
    NTSTATUS s = associate(packets[i], port, things[i], (void *)(ULONG_PTR)i, 0, 0, 0, 0);
    if (s) printf("关联答 %08lx\n", s), exit(1);
}

enum { EACH, SAME, TIMER, WALL };

/* 计时器很久以后到点：从现在起多久，或者到某个时刻 */
static LARGE_INTEGER far_off(int how, int i)
{
    LARGE_INTEGER due = { .QuadPart = -36000000000LL - i };
    if (how == WALL)
    {
        FILETIME f;
        GetSystemTimeAsFileTime(&f);
        due.QuadPart = ((LONGLONG)f.dwHighDateTime << 32 | f.dwLowDateTime) + 36000000000LL + i;
    }
    return due;
}

static void run(const char *name, int n, int rounds, int how)
{
    double whole, there = 0, plain;
    HANDLE one = CreateEventW(0, 0, 0, 0);
    for (int i = 0; i < n; i++)
    {
        things[i] = how == SAME ? one : how == EACH ? CreateEventW(0, 0, 0, 0) : CreateWaitableTimerW(0, 0, 0);
        /* 计时器全设在很久以后，每回把一个改成马上 */
        LARGE_INTEGER later = far_off(how, i);
        if (how >= TIMER) SetWaitableTimer(things[i], &later, 0, 0, 0, 0);
        tie(i);
    }
    whole = now();
    for (int r = 0, at = 0; r < rounds; r++)
    {
        DWORD bytes;
        ULONG_PTR key;
        OVERLAPPED *o;
        LARGE_INTEGER soon = { .QuadPart = -1 }, later = far_off(how, 0);
        at = (at + 1237) % n;
        double t = now();
        if (how >= TIMER) SetWaitableTimer(things[at], &soon, 0, 0, 0, 0);
        else SetEvent(things[at]);
        if (!GetQueuedCompletionStatus(port, &bytes, &key, &o, 5000)) printf("没等到\n"), exit(1);
        there += now() - t;
        if (how != SAME && key != (ULONG_PTR)at) printf("来的不是那一个\n"), exit(1);
        if (how >= TIMER) SetWaitableTimer(things[at], &later, 0, 0, 0, 0);
        tie((int)key);
    }
    whole = now() - whole;
    plain = now();
    for (int r = 0; r < 1000; r++)
    {
        DWORD bytes;
        ULONG_PTR key;
        OVERLAPPED *o;
        PostQueuedCompletionStatus(port, 0, 0, 0);
        GetQueuedCompletionStatus(port, &bytes, &key, &o, 5000);
    }
    plain = now() - plain;
    printf("%s\t%d\t%.2f\t%.2f\t%.2f\n", name, n, whole / rounds, there / rounds, plain / 1000);
    for (int i = 0; i < n; i++)
    {
        cancel(packets[i], TRUE);
        if (how != SAME) CloseHandle(things[i]);
    }
    CloseHandle(one);
}

int main(int argc, char **argv)
{
    int rounds = argc > 1 ? atoi(argv[1]) : 20000;
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    create = (Create)(void *)GetProcAddress(nt, "NtCreateWaitCompletionPacket");
    associate = (Associate)(void *)GetProcAddress(nt, "NtAssociateWaitCompletionPacket");
    cancel = (Cancel)(void *)GetProcAddress(nt, "NtCancelWaitCompletionPacket");
    if (!create || !associate || !cancel) return printf("没有等待完成包\n"), 1;
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 1);
    for (int i = 0; i < MOST; i++) create(&packets[i], 1, 0);
    for (int n = 1; n <= MOST; n *= MOST)
    {
        run("各等各的事件", n, rounds, EACH);
        run("等同一个自动事件", n, rounds, SAME);
        run("各等各的计时器", n, rounds, TIMER);
        run("各等各的计时器，到某个时刻的", n, rounds, WALL);
    }
    return 0;
}
