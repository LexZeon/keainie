// SPDX-License-Identifier: LGPL-2.1-or-later
// 程序带着方向标志（DF=1）进系统调用：调用照常答，线程照常结束，进程照常退得掉。调用约定（文档「x64 calling convention」）说进函数时
// 该是 0，正常程序碰不到；真有的（自己写的汇编漏了 cld），系统里面抄内存也不能往反方向走。
// 只问 64 位的：32 位程序这样进系统调用，真 Windows 自己（wow64 那一层）也当场崩掉。
// 编：gcc -O1 direction.c -lntdll
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define BACKWARD __asm__ volatile("std" ::: "cc")
#define FORWARD __asm__ volatile("cld" ::: "cc")
#define NT(name) (void *)GetProcAddress(GetModuleHandleA("ntdll"), name)

typedef LONG(NTAPI *Context)(HANDLE, CONTEXT *);
typedef LONG(NTAPI *Delay)(BOOLEAN, LARGE_INTEGER *);
typedef LONG(NTAPI *Create)(HANDLE *, ACCESS_MASK, void *, HANDLE, void *, void *, ULONG, SIZE_T, SIZE_T, SIZE_T, void *);
typedef LONG(NTAPI *Allocate)(HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG);
typedef LONG(NTAPI *Free)(HANDLE, void **, SIZE_T *, ULONG);
typedef LONG(NTAPI *End)(HANDLE, LONG);
typedef LONG(NTAPI *Close)(HANDLE);

static volatile LONG ran;
static void CALLBACK runs(ULONG_PTR none) { (void)none; ran++; }

static struct { unsigned char before[4096]; CONTEXT context; unsigned char after[4096]; } room __attribute__((aligned(16)));
static int spilled(void)
{
    int i, n = 0;
    for (i = 0; i < 4096; i++) n += room.before[i] != 0x55 || room.after[i] != 0x55;
    return n;
}

static volatile int how;
static Close shut;
static End end;
static DWORD WINAPI ends(void *none)
{
    (void)none;
    BACKWARD;
    if (how == 1) ExitThread(7);
    if (how == 2) end(GetCurrentThread(), 7);
    if (how == 3) {
        shut((HANDLE)(ULONG_PTR)0x7ffff0);
        BACKWARD;
    }
    return 7;
}

int main(void)
{
    static const char *const names[] = {"returns", "exits", "ends_itself", "calls_then_returns"};
    Context get = NT("NtGetContextThread");
    Delay delay = NT("NtDelayExecution");
    Create create = NT("NtCreateThreadEx");
    Allocate allocate = NT("NtAllocateVirtualMemory");
    Free release = NT("NtFreeVirtualMemory");
    void *exit_thread = NT("RtlExitUserThread"), *at = NULL;
    LARGE_INTEGER now = {0};
    SIZE_T size = 1 << 20;
    HANDLE thread = NULL;
    LONG status, freed;
    int i;

    setvbuf(stdout, NULL, _IONBF, 0);
    shut = NT("NtClose"), end = NT("NtTerminateThread");
    memset(&room, 0x55, sizeof room);
    memset(&room.context, 0, sizeof room.context);
    room.context.ContextFlags = CONTEXT_FULL;
    BACKWARD;
    status = get(GetCurrentThread(), &room.context);
    FORWARD;
    printf("Direction/get_context\t%08lx stack=%d spilled=%d\n", status, room.context.Rsp != 0, spilled());
    // 真 Windows 上取到的还是 1、回来也还是 1；底座进来时清掉了，不为这个多存一次
    printf("Direction/get_context\tinfo_direction=%d\n", !!(room.context.EFlags & 0x400));

    QueueUserAPC(runs, GetCurrentThread(), 0);
    BACKWARD;
    status = delay(TRUE, &now);
    FORWARD;
    printf("Direction/queued\t%08lx ran=%ld\n", status, ran);

    BACKWARD;
    status = create(&thread, THREAD_ALL_ACCESS, NULL, GetCurrentProcess(), exit_thread, NULL, 0, 0, 0, 0, NULL);
    FORWARD;
    printf("Direction/create_thread\t%08lx wait=%lu\n", status, WaitForSingleObject(thread, 5000));

    BACKWARD;
    status = allocate(GetCurrentProcess(), &at, 0, &size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    FORWARD;
    printf("Direction/allocate\t%08lx given=%d size=%lx\n", status, at != NULL, (unsigned long)size);
    if (at) {
        ((volatile char *)at)[5] = 1;
        size = 0;
        BACKWARD;
        freed = release(GetCurrentProcess(), &at, &size, MEM_RELEASE);
        FORWARD;
        printf("Direction/free\t%08lx\n", freed);
    }
    for (i = 0; i < 4; i++) {
        DWORD wait, code = 0;
        how = i;
        thread = CreateThread(NULL, 0, ends, NULL, 0, NULL);
        wait = WaitForSingleObject(thread, 5000);
        GetExitCodeThread(thread, &code);
        printf("Direction/thread_%s\twait=%lu code=%lu\n", names[i], wait, code);
    }
    // 退不掉的走不到真 Windows 这样：外面看着这个进程有没有好好结束
    printf("END\tok\n");
    return 0;
}
