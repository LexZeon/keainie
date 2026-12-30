// SPDX-License-Identifier: MIT
/* 调试第五份：
   again：停在断点里的线程先挂起，放开调试，再挂上，别的线程接着撞断点，最后都放开，两条线程都要走得完（exit 52）；
   codes：调试着的程序自己结束，调试器答完最后一件，退出码还是它自己的，一回回都是（几条线程一起忙着，看谁抢先）。
   x86_64-w64-mingw32-gcc -O1 dbg5.c */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static LONG WINAPI pass(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode != EXCEPTION_BREAKPOINT) return 0; e->ContextRecord->Rip++; return -1; }
static DWORD WINAPI breaks(void *x) { HANDLE stop = x; while (WaitForSingleObject(stop, 1)) __debugbreak(); return 0; }
static char me[MAX_PATH];
static PROCESS_INFORMATION run(const char *role, DWORD flags) {
    char l[MAX_PATH + 20]; STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi = {0}; sprintf(l, "\"%s\" kid %s", me, role);
    if (!CreateProcessA(me, l, 0, 0, FALSE, flags, 0, 0, &si, &pi)) printf("no %s %lu\n", role, GetLastError());
    return pi;
}
static void again(HANDLE stop, HANDLE up) {
    DEBUG_EVENT e; HANDLE t = 0; int first = 0, second = 0, stuck = 0; PROCESS_INFORMATION pi = run("breaks", 0); WaitForSingleObject(up, 10000);
    DebugActiveProcess(pi.dwProcessId); DebugSetProcessKillOnExit(0);
    /* 头一回：走过几个，停在一条线程的断点上，挂起它 */
    while (WaitForDebugEvent(&e, 5000)) {
        int x = e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT;
        if (x && ++first == 12) { t = OpenThread(THREAD_ALL_ACCESS, 0, e.dwThreadId); SuspendThread(t); break; }
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, x && first > 1 ? DBG_EXCEPTION_NOT_HANDLED : DBG_CONTINUE);
    }
    int off = DebugActiveProcessStop(pi.dwProcessId), on = DebugActiveProcess(pi.dwProcessId);
    while (second < 60) {
        if (!WaitForDebugEvent(&e, 5000)) { stuck = 1; break; }
        int x = e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT; second += x;
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, x && second > 1 ? DBG_EXCEPTION_NOT_HANDLED : DBG_CONTINUE);
    }
    ResumeThread(t); int off2 = DebugActiveProcessStop(pi.dwProcessId); SetEvent(stop);
    DWORD code = 0; WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &code);
    printf("again off %d on %d off %d waited in vain %d exit %lu\n", off, on, off2, stuck, code); TerminateProcess(pi.hProcess, 1);
}
static void codes(int times) {
    int right = 0, other = 0; DWORD last = 0; DebugSetProcessKillOnExit(1);
    for (int i = 0; i < times; i++) {
        PROCESS_INFORMATION pi = run("quick", DEBUG_ONLY_THIS_PROCESS); DEBUG_EVENT e;
        while (WaitForDebugEvent(&e, 10000)) { ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE); if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) break; }
        DWORD code = 0; WaitForSingleObject(pi.hProcess, 10000); GetExitCodeProcess(pi.hProcess, &code); if (code == 7) right++; else other++, last = code;
        CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    }
    printf("codes right %d other %d last %lx\n", right, other, last);
}
int main(int c, char **v) {
    setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, me, MAX_PATH); HANDLE stop = CreateEventA(0, 1, 0, "dbg5 stop"), up = CreateEventA(0, 1, 0, "dbg5 up");
    if (c > 2 && !strcmp(v[2], "quick")) ExitProcess(7);
    if (c > 2) {
        AddVectoredExceptionHandler(1, pass); HANDLE t[2]; int done = 0; for (int i = 0; i < 2; i++) t[i] = CreateThread(0, 0, breaks, stop, 0, 0);
        SetEvent(up); WaitForSingleObject(stop, 60000); for (int i = 0; i < 2; i++) done += !WaitForSingleObject(t[i], 5000);
        ExitProcess(50 + done);
    }
    again(stop, up); codes(60); return 0;
}
