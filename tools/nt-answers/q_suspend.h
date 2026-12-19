/* SPDX-License-Identifier: MIT
 * 挂起别的线程、读改它的寄存器（v5-23 出题，里程碑 M6：.NET 8 的垃圾回收挂起别的线程、读它们停在哪、改道，
 * 底座没有 NtSuspendThread，osu! 报「SuspendThread failed with error 1」退出）。只在整卷问，前缀 NtSuspendThread/。
 * 文档：「SuspendThread」「ResumeThread」「GetThreadContext」「SetThreadContext」「CONTEXT」「Thread Security and Access Rights」。
 * 只问关系：停在哪用「在不在那个函数里」「在不在 ntdll.dll 里」答，不打地址；计数只打 SuspendThread、ResumeThread 返回的挂起次数。 */

/* 文档「CONTEXT structure」列的值；mingw 的 64 位头文件没给 */
#ifndef CONTEXT_EXCEPTION_REQUEST
#define CONTEXT_EXCEPTION_REQUEST 0x40000000
#endif

static volatile LONG sus_counter, sus_landed, sus_quit;

/* 一直在用户代码里转 */
static DWORD WINAPI sus_spin(void *unused)
{
    (void)unused;
    while (!sus_quit) InterlockedIncrement(&sus_counter);
    return 0;
}
/* 改了 Rip（Eip）以后从这里接着跑 */
static void sus_landing(void)
{
    InterlockedExchange(&sus_landed, 1);
    while (!sus_quit) Sleep(1);
    ExitThread(7);
}
/* 一直在等（停在系统调用里） */
static DWORD WINAPI sus_sleeper(void *unused)
{
    (void)unused;
    while (!sus_quit) Sleep(5);
    return 0;
}
static DWORD WINAPI sus_short(void *unused)
{
    (void)unused;
    return 3;
}

/* 地址在不在模块里（照 PE 头的 SizeOfImage） */
static int sus_in_module(ULONG_PTR at, HMODULE module)
{
    const BYTE *base = (const BYTE *)module;
    const IMAGE_NT_HEADERS *nt = (const IMAGE_NT_HEADERS *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
    return at >= (ULONG_PTR)base && at < (ULONG_PTR)base + nt->OptionalHeader.SizeOfImage;
}

static ULONG_PTR sus_pc(const CONTEXT *c)
{
#ifdef _WIN64
    return c->Rip;
#else
    return c->Eip;
#endif
}

static void q_suspend(void)
{
    HANDLE spin, sleeper, gone, weak = NULL; DWORD first, second, third, fourth, code = 0; LONG before, after;
    CONTEXT c, c2; BOOL ok; ULONG_PTR pc; HMODULE ntdll = GetModuleHandleW(L"ntdll.dll"); int i;

    sus_quit = 0; sus_counter = 0; sus_landed = 0;
    spin = CreateThread(NULL, 0, sus_spin, NULL, 0, NULL);
    while (sus_counter < 1000) Sleep(1);
    /* 挂起计数：返回的是之前的次数 */
    first = SuspendThread(spin);
    second = SuspendThread(spin);
    third = ResumeThread(spin);
    SAY("NtSuspendThread/counts", "suspend=%lu,%lu resume=%lu", (unsigned long)first, (unsigned long)second, (unsigned long)third);
    /* 挂着的时候不动了 */
    before = sus_counter; Sleep(50); after = sus_counter;
    SAY("NtSuspendThread/stopped", "%d", before == after);
    /* 读寄存器：停在 sus_spin 里（用户代码），不在 ntdll 里 */
    memset(&c, 0, sizeof(c)); c.ContextFlags = CONTEXT_FULL;
    ok = GetThreadContext(spin, &c);
    pc = sus_pc(&c);
    SAY("NtSuspendThread/context_spin", "ok=%d in_ntdll=%d near_spin=%d flags_kept=%d", ok ? 1 : 0, sus_in_module(pc, ntdll),
        pc >= (ULONG_PTR)sus_spin && pc < (ULONG_PTR)sus_spin + 0x100, (c.ContextFlags & CONTEXT_FULL) == CONTEXT_FULL);
    /* 要报告标志（文档「CONTEXT」的 CONTEXT_EXCEPTION_REQUEST）：在用户代码里转的，看回来的高几位 */
    memset(&c2, 0, sizeof(c2)); c2.ContextFlags = CONTEXT_CONTROL | CONTEXT_EXCEPTION_REQUEST;
    ok = GetThreadContext(spin, &c2);
    SAY("NtSuspendThread/report_spin", "ok=%d high=%lx", ok ? 1 : 0, (unsigned long)(c2.ContextFlags & 0xf8000000UL));
    /* 改道：Rip（Eip）换成 sus_landing，恢复以后从那里跑 */
#ifdef _WIN64
    c.Rip = (ULONG_PTR)sus_landing;
    c.Rsp = (c.Rsp & ~(ULONG_PTR)15) - 8;
#else
    c.Eip = (ULONG_PTR)sus_landing;
#endif
    ok = SetThreadContext(spin, &c);
    fourth = ResumeThread(spin);
    for (i = 0; i < 200 && !sus_landed; i++) Sleep(5);
    SAY("NtSuspendThread/redirect", "set=%d resume=%lu landed=%d", ok ? 1 : 0, (unsigned long)fourth, sus_landed ? 1 : 0);
    /* 没挂起的再恢复：返回 0 */
    SAY("NtSuspendThread/resume_running", "%lu", (unsigned long)ResumeThread(spin));
    /* 在等的线程：停在 ntdll 里（系统调用那里） */
    sleeper = CreateThread(NULL, 0, sus_sleeper, NULL, 0, NULL);
    Sleep(30);
    SuspendThread(sleeper);
    memset(&c, 0, sizeof(c)); c.ContextFlags = CONTEXT_CONTROL;
    ok = GetThreadContext(sleeper, &c);
    SAY("NtSuspendThread/context_sleeping", "ok=%d in_ntdll=%d", ok ? 1 : 0, sus_in_module(sus_pc(&c), ntdll));
    memset(&c2, 0, sizeof(c2)); c2.ContextFlags = CONTEXT_CONTROL | CONTEXT_EXCEPTION_REQUEST;
    ok = GetThreadContext(sleeper, &c2);
    SAY("NtSuspendThread/report_sleeping", "ok=%d high=%lx", ok ? 1 : 0, (unsigned long)(c2.ContextFlags & 0xf8000000UL));
    /* 没挂起的线程也能读（不打值，只看成不成） */
    ResumeThread(sleeper);
    memset(&c2, 0, sizeof(c2)); c2.ContextFlags = CONTEXT_CONTROL;
    SAY("NtSuspendThread/context_running", "ok=%d", GetThreadContext(sleeper, &c2) ? 1 : 0);
    /* 权限不够：只给 SYNCHRONIZE */
    DuplicateHandle(GetCurrentProcess(), sleeper, GetCurrentProcess(), &weak, SYNCHRONIZE, FALSE, 0);
    SetLastError(0);
    first = SuspendThread(weak);
    SAY("NtSuspendThread/no_access", "ret=%lx error=%lu", (unsigned long)first, (unsigned long)GetLastError());
    CloseHandle(weak);
    /* 已经结束的线程 */
    gone = CreateThread(NULL, 0, sus_short, NULL, 0, NULL);
    WaitForSingleObject(gone, 2000);
    SetLastError(0);
    first = SuspendThread(gone);
    SAY("NtSuspendThread/exited", "ret=%lx error=%lu", (unsigned long)first, (unsigned long)GetLastError());
    SetLastError(0);
    first = ResumeThread(gone);
    SAY("NtSuspendThread/exited_resume", "ret=%lx error=%lu", (unsigned long)first, (unsigned long)GetLastError());
    /* 改道的线程从 sus_landing 退出，退出码是 7 */
    sus_quit = 1;
    WaitForSingleObject(spin, 2000);
    GetExitCodeThread(spin, &code);
    SAY("NtSuspendThread/redirect_exit", "%lu", (unsigned long)code);
    WaitForSingleObject(sleeper, 2000);
    CloseHandle(spin); CloseHandle(sleeper); CloseHandle(gone);
}
