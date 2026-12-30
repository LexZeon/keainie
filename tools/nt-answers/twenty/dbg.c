// SPDX-License-Identifier: MIT
/* 一个最小的调试器：调试自己的一份，走完各种调试事件。gdb、lldb、各家开发环境、崩溃上报都靠这几个口。
   x86_64-w64-mingw32-gcc -O0 dbg.c */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "user32.lib")
__declspec(dllexport) __declspec(noinline) int target(int a) { volatile int b = a * 2; return b + 1; }
static DWORD WINAPI thr(void *x) { return 7; }
static int child(void) {
    printf("  child: IsDebuggerPresent %d\n", IsDebuggerPresent()); fflush(stdout); OutputDebugStringA("hello from child"); OutputDebugStringW(L"wide hello");
    printf("  child: target %d\n", target(20)); fflush(stdout); WaitForSingleObject(CreateThread(0, 0, thr, 0, 0, 0), INFINITE);
    HMODULE v = LoadLibraryA("version.dll"); FreeLibrary(v); int *p = 0; volatile int k = 0; (void)p;
    RaiseException(0xE0001234, 0, 0, 0); return k + 5;
}
static LONG WINAPI eat(EXCEPTION_POINTERS *e) { return e->ExceptionRecord->ExceptionCode == 0xE0001234 ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH; }
int main(int c, char **v) {
    if (c > 1 && !strcmp(v[1], "child")) { AddVectoredExceptionHandler(1, eat); return child(); }
    char me[MAX_PATH], cl[MAX_PATH + 20]; GetModuleFileNameA(0, me, MAX_PATH); snprintf(cl, sizeof cl, "\"%s\" child", me);
    STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi = { 0 }; setvbuf(stdout, 0, _IONBF, 0);
    BOOL ok = CreateProcessA(me, cl, 0, 0, TRUE, DEBUG_ONLY_THIS_PROCESS, 0, 0, &si, &pi); printf("CreateProcess %d error %lu\n", ok, ok ? 0 : GetLastError()); if (!ok) return 1;
    BOOL there = 0; CheckRemoteDebuggerPresent(pi.hProcess, &there); printf("CheckRemoteDebuggerPresent %d\n", there);
    BYTE *base = 0, old = 0, *at = 0; int dlls = 0, unload = 0, stop = 0, steps = 0, brk = 0; HANDLE th[64] = { pi.hThread }; DWORD id[64] = { pi.dwThreadId }; int n = 1;
    while (!stop) {
        DEBUG_EVENT e; if (!WaitForDebugEvent(&e, 20000)) { printf("wait error %lu\n", GetLastError()); break; } DWORD go = DBG_CONTINUE; HANDLE t = 0; for (int i = 0; i < n; i++) if (id[i] == e.dwThreadId) t = th[i];
        switch (e.dwDebugEventCode) {
        case CREATE_PROCESS_DEBUG_EVENT: base = e.u.CreateProcessInfo.lpBaseOfImage; printf("create process: file %d process %d thread %d start %d base %s\n", !!e.u.CreateProcessInfo.hFile, !!e.u.CreateProcessInfo.hProcess, !!e.u.CreateProcessInfo.hThread, !!e.u.CreateProcessInfo.lpStartAddress, base ? "set" : "0");
            { SIZE_T g; BYTE cc = 0xcc; at = base + ((BYTE *)target - (BYTE *)GetModuleHandleA(0)); ok = ReadProcessMemory(pi.hProcess, at, &old, 1, &g) && old == *(BYTE *)target; printf("  read target %d", ok); ok = WriteProcessMemory(pi.hProcess, at, &cc, 1, &g); printf(" write int3 %d flush %d\n", ok, FlushInstructionCache(pi.hProcess, at, 1)); } CloseHandle(e.u.CreateProcessInfo.hFile); break;
        case CREATE_THREAD_DEBUG_EVENT: printf("create thread%s\n", brk ? "" : " (before first breakpoint)"); if (n < 64) id[n] = e.dwThreadId, th[n++] = e.u.CreateThread.hThread; break;
        case EXIT_THREAD_DEBUG_EVENT: printf("exit thread %lu\n", e.u.ExitThread.dwExitCode); break;
        case LOAD_DLL_DEBUG_EVENT: if (!dlls++ ) printf("first load dll: file %d base %d\n", !!e.u.LoadDll.hFile, !!e.u.LoadDll.lpBaseOfDll); if (e.u.LoadDll.hFile) CloseHandle(e.u.LoadDll.hFile); break;
        case UNLOAD_DLL_DEBUG_EVENT: if (!unload++) printf("unload dll\n"); break;
        case OUTPUT_DEBUG_STRING_EVENT: { char b[100] = ""; SIZE_T g; ReadProcessMemory(pi.hProcess, e.u.DebugString.lpDebugStringData, b, e.u.DebugString.nDebugStringLength < 99 ? e.u.DebugString.nDebugStringLength : 99, &g); printf("debug string unicode %d length %d: %s\n", e.u.DebugString.fUnicode, e.u.DebugString.nDebugStringLength, b); break; }
        case EXCEPTION_DEBUG_EVENT: { EXCEPTION_RECORD *r = &e.u.Exception.ExceptionRecord; CONTEXT x = { .ContextFlags = CONTEXT_FULL }; BOOL g = GetThreadContext(t, &x); printf("exception %08lx first %lu at target %d context %d", r->ExceptionCode, e.u.Exception.dwFirstChance, (BYTE *)r->ExceptionAddress == at, g);
            if (r->ExceptionCode == EXCEPTION_BREAKPOINT) { if ((BYTE *)r->ExceptionAddress == at) { SIZE_T w; printf(" rip-at %d ecx %d", (int)(x.Rip - (DWORD64)at), (int)x.Rcx); WriteProcessMemory(pi.hProcess, at, &old, 1, &w); FlushInstructionCache(pi.hProcess, at, 1); x.Rip = (DWORD64)at; x.Rcx = 100; x.EFlags |= 0x100; printf(" set %d", SetThreadContext(t, &x)); } else brk++; }
            else if (r->ExceptionCode == EXCEPTION_SINGLE_STEP) { printf(" moved %d", x.Rip != (DWORD64)at); if (++steps < 3) { x.EFlags |= 0x100; SetThreadContext(t, &x); } }
            else go = DBG_EXCEPTION_NOT_HANDLED; printf("\n"); break; }
        case EXIT_PROCESS_DEBUG_EVENT: printf("exit process %lu\n", e.u.ExitProcess.dwExitCode); stop = 1; break;
        default: printf("event %lu\n", e.dwDebugEventCode); }
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, go);
    }
    printf("dlls loaded at least 3: %d\n", dlls >= 3);
    /* 挂上一个已经在跑的，再放开 */
    ok = CreateProcessA(me, cl, 0, 0, FALSE, CREATE_SUSPENDED, 0, 0, &si, &pi); ok = DebugActiveProcess(pi.dwProcessId); printf("DebugActiveProcess %d error %lu\n", ok, ok ? 0 : GetLastError());
    if (ok) { DEBUG_EVENT e; ok = WaitForDebugEvent(&e, 5000); printf("  first event %d code %lu\n", ok, ok ? e.dwDebugEventCode : 0); if (ok) ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE); printf("  KillOnExit %d stop %d\n", DebugSetProcessKillOnExit(FALSE), DebugActiveProcessStop(pi.dwProcessId)); }
    TerminateProcess(pi.hProcess, 0); return 0;
}
