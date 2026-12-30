// SPDX-License-Identifier: MIT
/* 上一次的错误号，写到一半随时被打断还对吗：别的线程挂起它、换它的寄存器，特殊的 APC（文档「QueueUserAPC2」）插进来、自己也写错误号、
   走以前还原；碰到保护页往下长栈。三种读法（gs、GetLastError、经线程块指针）每一步当场核对，不隔系统调用。写法的来历见 gserror.c。
   一行一段，数的都是对不上的次数。now 开头的三行是两种写法混着用、中间没有系统调用：底座上分不出谁后写的，做不到（ADR 0405）。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
static inline DWORD gs(void) { DWORD v; __asm__ volatile("movl %%gs:0x68,%0" : "=r"(v)); return v; }
static inline void put(DWORD v) { __asm__ volatile("movl %0,%%gs:0x68" : : "r"(v)); }
static volatile DWORD *teb(void) { char *t; __asm__ volatile("movq %%gs:0x30,%0" : "=r"(t)); return (volatile DWORD *)(t + 0x68); }
static inline ULONG_PTR user(void) { ULONG_PTR v; __asm__ volatile("movq %%gs:0x28,%0" : "=r"(v)); return v; }
static inline void put_user(ULONG_PTR v) { __asm__ volatile("movq %0,%%gs:0x28" : : "r"(v)); }

typedef BOOL (WINAPI *APC2)(PAPCFUNC, HANDLE, ULONG_PTR, DWORD);
static volatile LONG stop, wrong[8], ran, busy;
#define BAD(i, x) do { if (x) InterlockedIncrement(&wrong[i]); } while (0)

/* 可能正插在 SetLastError 的半中间：这里只碰错误号，不能打字、不能拿锁 */
static void CALLBACK apc(ULONG_PTR v)
{
    DWORD e = GetLastError();
    BAD(5, gs() != e || *teb() != e);
    SetLastError((DWORD)v + 100000);
    BAD(6, gs() != v + 100000 || *teb() != v + 100000);
    if (v & 1) SetLastError(e); else put(e);
    InterlockedIncrement(&ran);
}
static DWORD WINAPI own(void *p)
{
    DWORD salt = (DWORD)(ULONG_PTR)p, n = 0;
    while (!stop) {
        DWORD v = n % 3 ? salt + n % 1000 : 0;
        SetLastError(v);
        BAD(0, gs() != v || *teb() != v || GetLastError() != v);
        put(v + 1);
        BAD(1, GetLastError() != v + 1 || gs() != v + 1);
        SetLastError(v + 2);
        *teb() = v + 3;
        BAD(2, GetLastError() != v + 3);
        SetLastError(v + 4);
        BAD(3, gs() != v + 4 || *teb() != v + 4);
        /* 经指针清掉以后又设成和上回一样的（Go 叫一个老是同样失败的接口）：第三格这时正好等于新值 */
        *teb() = 0;
        SetLastError(v + 4);
        BAD(3, gs() != v + 4 || *teb() != v + 4 || GetLastError() != v + 4);
        put_user(v + 7);
        BAD(4, user() != v + 7);
        n++;
    }
    InterlockedExchangeAdd(&busy, n > 1000);
    return 0;
}
static __attribute__((noinline)) void deep(int left)
{
    volatile char a[9000];
    a[0] = 1; a[8999] = 2;
    if (left) deep(left - 1);
    a[1] = a[0];
}
static DWORD WINAPI grower(void *p)
{
    put(4242);
    deep(60);
    BAD(1, gs() != 4242 || GetLastError() != 4242);
    SetLastError(77);
    *teb() = 0;
    deep(90);
    BAD(2, GetLastError() != 0);
    return 0; (void)p;
}
int main(void)
{
    static const char *const names[] = { "suspend", "special", "both" };
    APC2 queue = (APC2)GetProcAddress(GetModuleHandleA("kernel32"), "QueueUserAPC2");
    setvbuf(stdout, 0, _IONBF, 0);
    for (int kind = 0; kind < 3; kind++) {
        HANDLE all[3];
        LONG held = 0, sent = 0;
        stop = 0; busy = 0; ran = 0;
        memset((void *)wrong, 0, sizeof wrong);
        for (int i = 0; i < 3; i++) all[i] = CreateThread(0, 0, own, (void *)(ULONG_PTR)(10000 * (i + 1)), 0, 0);
        /* 做七百毫秒；机器忙，APC 还没跑够的，接着做，最多二十秒 */
        DWORD from = GetTickCount();
        for (int i = 0; GetTickCount() - from < (kind && ran <= 50 ? 20000 : 700); i++) {
            CONTEXT x = { .ContextFlags = CONTEXT_FULL };
            if (kind != 1) {
                SuspendThread(all[i % 3]);
                if (GetThreadContext(all[i % 3], &x) && i % 2) SetThreadContext(all[i % 3], &x);
            }
            if (kind != 0 && queue(apc, all[i % 3], i % 1000, 1)) sent++;
            if (kind != 1) ResumeThread(all[i % 3]);
            held++;
            /* 排得比跑得快就等一等 */
            while (sent - ran > 6 && GetTickCount() - from < 20000) Sleep(0);
        }
        for (DWORD more = GetTickCount() + 20000; ran != sent && (LONG)(GetTickCount() - more) < 0;) Sleep(0);
        stop = 1;
        WaitForMultipleObjects(3, all, TRUE, INFINITE);
        for (int i = 0; i < 3; i++) CloseHandle(all[i]);
        printf("%s\tset=%ld gs=%ld teb=%ld again=%ld user=%ld apc=%ld,%ld busy=%ld enough=%s\n", names[kind], wrong[0], wrong[1], wrong[2], wrong[3], wrong[4], wrong[5], wrong[6], busy,
               held > 50 && (kind == 0 || (ran > 50 && ran == sent)) ? "yes" : "no");
    }
    memset((void *)wrong, 0, sizeof wrong);
    for (int i = 0; i < 20; i++) {
        HANDLE t = CreateThread(0, 0, grower, 0, 0, 0);
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
    }
    printf("grow\tgs=%ld teb=%ld\n", wrong[1], wrong[2]);
    SetLastError(1); put(2); printf("now/gs_teb\t%lu\n", *teb());
    SetLastError(1); put(8); *teb() = 9; printf("now/gs_teb_api\t%lu\n", GetLastError());
    SetLastError(5); *teb() = 9; put(5); printf("now/teb_gs_same\t%lu\n", GetLastError());
    return 0;
}
