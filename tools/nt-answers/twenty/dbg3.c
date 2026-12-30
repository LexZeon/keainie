// SPDX-License-Identifier: MIT
/* 调试器真会碰的几样（接着 dbg.c、dbg2.c）：DebugBreakProcess 中断、一个调试器管两个、停着时再挂起一条线程、挂起着开的、
   映像文件的名字、调试器自己没了、硬件断点、孙进程也调试（DEBUG_PROCESS）、64 位的调试 32 位的。
   x86_64-w64-mingw32-gcc -O1 dbg3.c */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
static char me[MAX_PATH];
static volatile int watched;
__attribute__((noinline)) int target(int x) { return x * 3; }

static PROCESS_INFORMATION run(const char *role, DWORD flags) {
    char cl[MAX_PATH + 40];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi = {0};
    snprintf(cl, sizeof cl, "\"%s\" child %s", me, role);
    if (!CreateProcessA(me, cl, 0, 0, FALSE, flags, 0, 0, &si, &pi)) printf("no %s %lu\n", role, GetLastError());
    return pi;
}
static int child(const char *role) {
    if (!strcmp(role, "sleep")) return Sleep(20000), 1;
    if (!strcmp(role, "short")) return Sleep(600), 9;
    if (!strcmp(role, "quick")) return 4;
    if (!strcmp(role, "target")) {
        volatile int n = 0;
        __debugbreak();
        for (int i = 0; i < 3; i++) n += target(i);
        watched = 1;
        return n + 40;
    }
    if (!strcmp(role, "parent")) {
        PROCESS_INFORMATION pi = run("quick", 0);
        DWORD code = 0;
        WaitForSingleObject(pi.hProcess, 10000), GetExitCodeProcess(pi.hProcess, &code);
        return code + 20;
    }
    /* 自己当调试器，然后没了 */
    BOOL keep = !strcmp(role, "leaver");
    PROCESS_INFORMATION pi = run("short", DEBUG_ONLY_THIS_PROCESS);
    HANDLE shared = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, "dbg3 shared");
    *(DWORD *)MapViewOfFile(shared, FILE_MAP_WRITE, 0, 0, 0) = pi.dwProcessId;
    if (keep) DebugSetProcessKillOnExit(FALSE);
    for (DEBUG_EVENT e; WaitForDebugEvent(&e, 5000);) {
        BOOL stop = e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT;
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
        if (stop) break;
    }
    SetEvent(OpenEventA(EVENT_MODIFY_STATE, FALSE, "dbg3 ready"));
    if (!strcmp(role, "killed")) Sleep(20000);
    return 0;
}
/* 跑到头一个断点 */
static HANDLE first(PROCESS_INFORMATION pi, BOOL *ok) {
    HANDLE thread = 0;
    for (DEBUG_EVENT e; *ok = WaitForDebugEvent(&e, 10000), *ok;) {
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) thread = e.u.CreateProcessInfo.hThread;
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) break;
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    }
    return thread;
}
int main(int c, char **v) {
    GetModuleFileNameA(0, me, MAX_PATH);
    if (c > 2) return child(v[2]);
    DEBUG_EVENT e;
    BOOL ok;
    PROCESS_INFORMATION pi = run("sleep", DEBUG_ONLY_THIS_PROCESS);
    HANDLE main_thread = first(pi, &ok);
    printf("first break %d\n", ok);
    ContinueDebugEvent(pi.dwProcessId, pi.dwThreadId, DBG_CONTINUE);
    /* 它正睡着，中断它 */
    Sleep(200);
    printf("break process %d\n", DebugBreakProcess(pi.hProcess));
    DWORD fresh = 0;
    while (WaitForDebugEvent(&e, 3000)) {
        DWORD k = e.dwDebugEventCode;
        if (k == CREATE_THREAD_DEBUG_EVENT) fresh = e.dwThreadId, printf("  thread made, not main %d\n", fresh != pi.dwThreadId);
        else if (k == EXCEPTION_DEBUG_EVENT) {
            printf("  break %lx on it %d\n", e.u.Exception.ExceptionRecord.ExceptionCode, e.dwThreadId == fresh);
            printf("  main suspend %lu\n", SuspendThread(main_thread));
            CONTEXT x = {.ContextFlags = CONTEXT_CONTROL};
            printf("  main context %d resume %lu\n", GetThreadContext(main_thread, &x), ResumeThread(main_thread));
        } else if (k == EXIT_THREAD_DEBUG_EVENT) {
            printf("  thread gone %lu on it %d\n", e.u.ExitThread.dwExitCode, e.dwThreadId == fresh);
            ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
            break;
        }
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    }
    TerminateProcess(pi.hProcess, 6);
    while (WaitForDebugEvent(&e, 3000)) {
        BOOL over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT;
        if (over) printf("ended by us %lu\n", e.u.ExitProcess.dwExitCode);
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
        if (over) break;
    }

    /* 两个一起 */
    PROCESS_INFORMATION two[2] = {run("quick", DEBUG_ONLY_THIS_PROCESS), run("target", DEBUG_ONLY_THIS_PROCESS)};
    DWORD made = 0, breaks = 0, codes[2] = {0};
    for (int over = 0; over < 2 && WaitForDebugEvent(&e, 10000);) {
        int who = e.dwProcessId == two[1].dwProcessId;
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) {
            char path[MAX_PATH] = "", *name;
            made++;
            GetFinalPathNameByHandleA(e.u.CreateProcessInfo.hFile, path, MAX_PATH, 0);
            name = strrchr(path, '\\');
            printf("file name same %d\n", name && !_stricmp(name, strrchr(me, '\\')));
            CloseHandle(e.u.CreateProcessInfo.hFile);
        }
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) breaks++;
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) codes[who] = e.u.ExitProcess.dwExitCode, over++;
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    }
    printf("two: made %lu breaks %lu codes %lu %lu\n", made, breaks, codes[0], codes[1]);

    /* 挂起着开的：放开以前不出事 */
    pi = run("quick", DEBUG_ONLY_THIS_PROCESS | CREATE_SUSPENDED);
    ok = WaitForDebugEvent(&e, 500), printf("suspended: event %d error %lu\n", ok, ok ? 0 : GetLastError());
    printf("  resume %lu\n", ResumeThread(pi.hThread));
    if (ok) ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    while (WaitForDebugEvent(&e, 5000)) {
        BOOL over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT;
        if (over) printf("  exit %lu\n", e.u.ExitProcess.dwExitCode);
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
        if (over) break;
    }

    /* 硬件断点：Dr0 停在函数开头，Dr1 看着一个变量被写。在程序自己的断点上设：装载器那个断点上设的，真 Windows 接着跑就没了 */
    pi = run("target", DEBUG_ONLY_THIS_PROCESS);
    HANDLE t = first(pi, &ok);
    ContinueDebugEvent(pi.dwProcessId, pi.dwThreadId, DBG_CONTINUE);
    first(pi, &ok);
    CONTEXT x = {.ContextFlags = CONTEXT_DEBUG_REGISTERS};
    GetThreadContext(t, &x);
    x.Dr0 = (DWORD64)(ULONG_PTR)target, x.Dr1 = (DWORD64)(ULONG_PTR)&watched, x.Dr7 = 0x1 | 0x4 | 0xd00000;
    printf("hardware: set %d\n", SetThreadContext(t, &x));
    ContinueDebugEvent(pi.dwProcessId, pi.dwThreadId, DBG_CONTINUE);
    int hits = 0, writes = 0, other = 0;
    while (WaitForDebugEvent(&e, 5000)) {
        DWORD how = DBG_CONTINUE;
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            CONTEXT y = {.ContextFlags = CONTEXT_DEBUG_REGISTERS | CONTEXT_CONTROL};
            GetThreadContext(t, &y);
            if (e.u.Exception.ExceptionRecord.ExceptionCode != EXCEPTION_SINGLE_STEP) other++;
            else if (y.Dr6 & 1) hits++, y.EFlags |= 0x10000, y.Dr6 = 0, SetThreadContext(t, &y); /* RF：这条先走过去 */
            else if (y.Dr6 & 2) writes++, y.Dr6 = 0, SetThreadContext(t, &y);
            else other++;
        }
        BOOL over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT;
        if (over) printf("  hits %d writes %d other %d exit %lu\n", hits, writes, other, e.u.ExitProcess.dwExitCode);
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, how);
        if (over) break;
    }

    /* 孙进程 */
    pi = run("parent", DEBUG_PROCESS);
    made = breaks = 0;
    for (int left = 1; left && WaitForDebugEvent(&e, 10000);) {
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) made++, left += made > 1;
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) breaks++;
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) left--, printf("grandchildren: %s exit %lu\n", e.dwProcessId == pi.dwProcessId ? "child" : "grandchild", e.u.ExitProcess.dwExitCode);
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    }
    printf("grandchildren: made %lu breaks %lu\n", made, breaks);

    /* 调试器自己没了：平常结束、说过别跟着结束、被强行结束 */
    HANDLE shared = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, "dbg3 shared");
    DWORD *id = MapViewOfFile(shared, FILE_MAP_WRITE, 0, 0, 0);
    HANDLE ready = CreateEventA(0, FALSE, FALSE, "dbg3 ready");
    const char *ways[] = {"goer", "leaver", "killed"};
    for (int i = 0; i < 3; i++) {
        pi = run(ways[i], 0);
        DWORD code = 0;
        WaitForSingleObject(ready, 10000);
        HANDLE p = OpenProcess(PROCESS_QUERY_INFORMATION | SYNCHRONIZE, FALSE, *id);
        if (i == 2) TerminateProcess(pi.hProcess, 0);
        printf("debugger %s: wait %lx", ways[i], WaitForSingleObject(p, 5000));
        GetExitCodeProcess(p, &code), printf(" exit %lx\n", code);
    }

    /* 64 位的调试 32 位的 */
    char cl[MAX_PATH];
    STARTUPINFOA si = {sizeof si};
    GetSystemWow64DirectoryA(cl, MAX_PATH), strcat(cl, "\\cmd.exe /c exit 3");
    ok = CreateProcessA(0, cl, 0, 0, FALSE, DEBUG_ONLY_THIS_PROCESS, 0, 0, &si, &pi);
    printf("32-bit: %d error %lu\n", ok, ok ? 0 : GetLastError());
    int b64 = 0, b32 = 0;
    while (ok && WaitForDebugEvent(&e, 10000)) {
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            DWORD k = e.u.Exception.ExceptionRecord.ExceptionCode;
            b64 += k == 0x80000003, b32 += k == 0x4000001f;
        }
        BOOL over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT;
        if (over) printf("  breaks %d wow64 breaks %d exit %lu\n", b64, b32, e.u.ExitProcess.dwExitCode);
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
        if (over) break;
    }
    return 0;
}
