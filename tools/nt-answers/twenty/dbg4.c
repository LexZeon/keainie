// SPDX-License-Identifier: MIT
/* 调试再接着问（dbg.c、dbg2.c、dbg3.c 之后）：几条线程撞同一个断点照老办法一条条走过去、别的线程不停撞断点时单步、停着时别的线程真的停了、往停着的进程里建线程、
   关不存在的句柄、自己结束自己、栈溢出、线程名字的异常、出着事就退出、出着事就放开、套着调试、装载的次序和名字、句柄漏不漏。
   x86_64-w64-mingw32-gcc -O1 dbg4.c -lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
static char me[MAX_PATH];
typedef struct { volatile LONG hits, ready, go, seen; volatile LONG64 spin[4]; } Shared;
static Shared *shared;
__attribute__((noinline)) int target(int x) { InterlockedIncrement(&shared->hits); return x * 3; }
__attribute__((noinline)) int deep(int n) { volatile char room[4096]; room[0] = (char)n; return n ? deep(n + 1) + room[0] : 0; }
static DWORD WINAPI calls(void *x) { int n = 0; InterlockedIncrement(&shared->ready); while (shared->ready < 4) Sleep(1); for (int i = 0; i < 50; i++) n += target(i); (void)x; return n; }
static DWORD WINAPI spins(void *x) { for (;;) shared->spin[(ULONG_PTR)x]++; }
static DWORD WINAPI raises(void *x) { (void)x; for (;;) RaiseException(0xE0000001, 0, 0, 0); }
static DWORD WINAPI breaks(void *x) { (void)x; LONG n = 0; while (!shared->go) __debugbreak(), n++; InterlockedExchangeAdd(&shared->seen, n); InterlockedIncrement(&shared->ready); return 0; }
/* 一步步走的那条，另外三条一直撞自己的断点 */
__attribute__((naked)) int walk(void) { __asm__("xorl %eax, %eax\n1: addl $1, %eax\n nop\n nop\n cmpl $2000000000, %eax\n jne 1b\n ret"); }
static DWORD WINAPI hits(void *x) { (void)x; for (;;) __debugbreak(); }
static DWORD WINAPI small(void *x) { InterlockedIncrement(&shared->seen); return (DWORD)(ULONG_PTR)x + 1; }
static LONG WINAPI pass(EXCEPTION_POINTERS *e) {
    DWORD k = e->ExceptionRecord->ExceptionCode;
    if (k == EXCEPTION_BREAKPOINT) { InterlockedIncrement(&shared->hits); e->ContextRecord->Rip++; return EXCEPTION_CONTINUE_EXECUTION; }
    if (k == 0xE0000001) return EXCEPTION_CONTINUE_EXECUTION;
    if (k == 0xC0000008) { InterlockedIncrement(&shared->seen); return EXCEPTION_CONTINUE_EXECUTION; }
    return EXCEPTION_CONTINUE_SEARCH;
}
static volatile DWORD noted;
static LONG WINAPI note(EXCEPTION_POINTERS *e) { DWORD k = e->ExceptionRecord->ExceptionCode; if (k == 0xC0000008 || k == 0xC0000235) { noted = k; return EXCEPTION_CONTINUE_EXECUTION; } return EXCEPTION_CONTINUE_SEARCH; }
static void map(void) { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, "dbg4 shared"); shared = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0); }
static PROCESS_INFORMATION run(const char *role, DWORD flags) {
    char cl[MAX_PATH + 40]; STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi = {0}; LONG was = shared->hits; (void)was;
    snprintf(cl, sizeof cl, "\"%s\" child %s", me, role); if (!CreateProcessA(me, cl, 0, 0, FALSE, flags, 0, 0, &si, &pi)) printf("no %s %lu\n", role, GetLastError());
    return pi;
}
static void clear(void) { memset((void *)shared, 0, sizeof *shared); }
static void on(DEBUG_EVENT *e, DWORD how) { ContinueDebugEvent(e->dwProcessId, e->dwThreadId, how); }
/* 走到完：各种事几件，异常里头两种另数 */
typedef struct { int made, gone, loads, unloads, strings, codes[4]; DWORD code; int over; } Tally;
static Tally whole(DWORD how, DWORD *kinds, int n) {
    Tally t = {0}; DEBUG_EVENT e;
    while (WaitForDebugEvent(&e, 15000)) {
        DWORD k = e.dwDebugEventCode, answer = DBG_CONTINUE;
        t.made += k == CREATE_THREAD_DEBUG_EVENT, t.gone += k == EXIT_THREAD_DEBUG_EVENT, t.loads += k == LOAD_DLL_DEBUG_EVENT, t.unloads += k == UNLOAD_DLL_DEBUG_EVENT, t.strings += k == OUTPUT_DEBUG_STRING_EVENT;
        if (k == CREATE_PROCESS_DEBUG_EVENT) CloseHandle(e.u.CreateProcessInfo.hFile);
        if (k == LOAD_DLL_DEBUG_EVENT) CloseHandle(e.u.LoadDll.hFile);
        if (k == EXCEPTION_DEBUG_EVENT) { static int first; DWORD c = e.u.Exception.ExceptionRecord.ExceptionCode; for (int i = 0; i < n; i++) t.codes[i] += c == kinds[i] && e.u.Exception.dwFirstChance; (void)first; answer = c == 0x80000003 && t.codes[0] <= 1 ? DBG_CONTINUE : how; }
        if (k == EXIT_PROCESS_DEBUG_EVENT) t.code = e.u.ExitProcess.dwExitCode, t.over = 1;
        on(&e, answer);
        if (t.over) break;
    }
    return t;
}
static int child(const char *role) {
    map();
    if (!strcmp(role, "calls")) { HANDLE h[4]; DWORD n, all = 0; for (int i = 0; i < 4; i++) h[i] = CreateThread(0, 0, calls, 0, 0, 0); WaitForMultipleObjects(4, h, TRUE, 60000); for (int i = 0; i < 4; i++) GetExitCodeThread(h[i], &n), all += n; return all; }
    if (!strcmp(role, "spins")) { for (int i = 0; i < 4; i++) CreateThread(0, 0, spins, (void *)(ULONG_PTR)i, 0, 0); shared->ready = 1; Sleep(20000); return 1; }
    if (!strcmp(role, "walk")) { for (int i = 0; i < 3; i++) CreateThread(0, 0, hits, 0, 0, 0); return walk(); }
    if (!strcmp(role, "quick")) return 4;
    if (!strcmp(role, "self")) { TerminateProcess(GetCurrentProcess(), 8); return 1; }
    if (!strcmp(role, "overflow")) return deep(1);
    if (!strcmp(role, "handle")) { AddVectoredExceptionHandler(1, pass); BOOL ok = CloseHandle((HANDLE)0x7770); return ok * 100 + GetLastError(); }
    if (!strcmp(role, "others")) { /* 哪些会抛，哪些只答错误 */
        AddVectoredExceptionHandler(1, note); HANDLE bad = (HANDLE)0x7770, dup = 0, keep = CreateEventA(0, 0, 0, 0); SetHandleInformation(keep, HANDLE_FLAG_PROTECT_FROM_CLOSE, HANDLE_FLAG_PROTECT_FROM_CLOSE);
#define T(name, call) do { noted = 0; SetLastError(0); LONG r = (LONG)(ULONG_PTR)(call); char l[120]; sprintf(l, name " %lx error %lu raised %lx", r, GetLastError(), noted); OutputDebugStringA(l); } while (0)
        T("CloseHandle bad", CloseHandle(bad)); T("NtClose bad", NtClose(bad)); T("CloseHandle 0", CloseHandle(0)); T("CloseHandle -1", CloseHandle((HANDLE)-1)); T("CloseHandle -2", CloseHandle((HANDLE)-2)); T("CloseHandle odd", CloseHandle((HANDLE)0x7773)); T("CloseHandle kept", CloseHandle(keep));
        T("SetEvent bad", SetEvent(bad)); T("wait bad", WaitForSingleObject(bad, 0)); T("duplicate bad", DuplicateHandle(GetCurrentProcess(), bad, GetCurrentProcess(), &dup, 0, 0, 2)); T("duplicate and close bad", DuplicateHandle(GetCurrentProcess(), bad, 0, 0, 0, 0, DUPLICATE_CLOSE_SOURCE)); T("duplicate and close kept", DuplicateHandle(GetCurrentProcess(), keep, 0, 0, 0, 0, DUPLICATE_CLOSE_SOURCE)); T("RegCloseKey bad", RegCloseKey((HKEY)bad)); T("NtClose 0", NtClose(0)); T("NtClose -1", NtClose((HANDLE)-1)); T("NtClose -6", NtClose((HANDLE)-6)); T("NtClose huge", NtClose((HANDLE)0x7fffffff0ULL)); { HANDLE h = CreateEventA(0, 0, 0, 0); T("closed twice", (CloseHandle(h), CloseHandle(h))); } return 0; }
    if (!strcmp(role, "name")) { struct { DWORD type; const char *name; DWORD id, flags; } n = {0x1000, "x", -1, 0}; AddVectoredExceptionHandler(1, pass); RaiseException(0x406D1388, 0, sizeof n / sizeof(ULONG_PTR), (ULONG_PTR *)&n); return 6; }
    if (!strcmp(role, "raises")) { AddVectoredExceptionHandler(1, pass); for (int i = 0; i < 4; i++) CreateThread(0, 0, raises, 0, 0, 0); Sleep(300); ExitProcess(33); }
    if (!strcmp(role, "breaks")) { AddVectoredExceptionHandler(1, pass); shared->ready = 0; for (int i = 0; i < 4; i++) CreateThread(0, 0, breaks, 0, 0, 0); for (int i = 0; i < 1000 && shared->ready < 4; i++) Sleep(10); return 50 + shared->ready; }
    if (!strcmp(role, "nested")) { run("quick", DEBUG_ONLY_THIS_PROCESS); DWORD k[1] = {0x80000003}; Tally t = whole(DBG_CONTINUE, k, 1); return 100 + t.codes[0] * 10 + t.code; }
    if (!strcmp(role, "thread")) { HANDLE t = CreateThread(0, 0, small, 0, 0, 0); WaitForSingleObject(t, 5000); return 2; }
    if (!strcmp(role, "dll")) { HMODULE m = LoadLibraryA("version.dll"); FreeLibrary(m); return 2; }
    return 99;
}
int main(int c, char **v) {
    setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, me, MAX_PATH); if (c > 2) return child(v[2]); map(); clear();
    DEBUG_EVENT e; PROCESS_INFORMATION pi; DWORD k2[2] = {0x80000003, 0};

    /* 四条线程各进 target 五十回，断点一直留着：停下、换回原字节、退一步、单步、再写上；走那一步时别的线程挂起 */
    { BYTE cc = 0xcc, old = 0; HANDLE proc = 0, th[64]; DWORD ids[64]; int n = 0, broke = 0, steps = 0, odd = 0, late = 0; DWORD walking = 0; pi = run("calls", DEBUG_ONLY_THIS_PROCESS); DWORD code = 0;
      while (WaitForDebugEvent(&e, 20000)) {
          DWORD k = e.dwDebugEventCode, how = DBG_CONTINUE; int at = -1;
          if (k == CREATE_PROCESS_DEBUG_EVENT) proc = e.u.CreateProcessInfo.hProcess, th[n] = e.u.CreateProcessInfo.hThread, ids[n++] = e.dwThreadId;
          if (k == CREATE_THREAD_DEBUG_EVENT) th[n] = e.u.CreateThread.hThread, ids[n++] = e.dwThreadId;
          for (int i = 0; i < n; i++) if (ids[i] == e.dwThreadId) at = i;
          if (k == EXIT_THREAD_DEBUG_EVENT) ids[at] = 0;
          if (k == EXCEPTION_DEBUG_EVENT) {
              DWORD x = e.u.Exception.ExceptionRecord.ExceptionCode; CONTEXT ct = {.ContextFlags = CONTEXT_CONTROL};
              if (x == EXCEPTION_BREAKPOINT && e.u.Exception.ExceptionRecord.ExceptionAddress == (void *)target) {
                  GetThreadContext(th[at], &ct); if (ct.Rip != (ULONG_PTR)target + 1) odd++; ct.Rip--;
                  if (walking) late++, SetThreadContext(th[at], &ct); /* 别人那一步还没走完，它的断点早排着了：退回去，轮到它再撞一回 */
                  else { walking = e.dwThreadId; broke++; WriteProcessMemory(proc, (void *)target, &old, 1, 0); FlushInstructionCache(proc, (void *)target, 1); ct.EFlags |= 0x100; SetThreadContext(th[at], &ct);
                      for (int i = 0; i < n; i++) if (ids[i] && i != at) SuspendThread(th[i]); }
              } else if (x == EXCEPTION_BREAKPOINT) { ReadProcessMemory(proc, (void *)target, &old, 1, 0); WriteProcessMemory(proc, (void *)target, &cc, 1, 0); FlushInstructionCache(proc, (void *)target, 1); }
              else if (x == EXCEPTION_SINGLE_STEP) { steps++; odd += walking != e.dwThreadId; walking = 0; WriteProcessMemory(proc, (void *)target, &cc, 1, 0); FlushInstructionCache(proc, (void *)target, 1); for (int i = 0; i < n; i++) if (ids[i] && i != at) ResumeThread(th[i]); }
              else odd++, how = DBG_EXCEPTION_NOT_HANDLED;
          }
          if (k == EXIT_PROCESS_DEBUG_EVENT) code = e.u.ExitProcess.dwExitCode;
          on(&e, how); if (k == EXIT_PROCESS_DEBUG_EVENT) break;
      } printf("shared breakpoint: hits %ld breaks %d steps %d odd %d exit %lu\n", shared->hits, broke, steps, odd, code); (void)late; }

    /* 单步五千步，每一步都该是下一条指令 */
    { clear(); pi = run("walk", DEBUG_ONLY_THIS_PROCESS); HANDLE t = 0; int steps = 0, wrong = 0, others = 0; ULONG_PTR last = 0; static const BYTE next[15] = {[2] = 5, [5] = 6, [6] = 7, [7] = 12, [12] = 2};
      while (steps < 5000 && WaitForDebugEvent(&e, 5000)) {
          if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) t = e.u.CreateProcessInfo.hThread;
          if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
              CONTEXT x = {.ContextFlags = CONTEXT_CONTROL}; int step = e.u.Exception.ExceptionRecord.ExceptionCode == EXCEPTION_SINGLE_STEP;
              if (step || ++others == 20) { SuspendThread(t); GetThreadContext(t, &x); ULONG_PTR at = x.Rip - (ULONG_PTR)walk; if (step) { steps++; wrong += last && last < 15 && next[last] != at; last = at < 15 ? at : 0; } x.EFlags |= 0x100; SetThreadContext(t, &x); ResumeThread(t); }
          }
          on(&e, DBG_CONTINUE);
      } printf("steps %d wrong %d\n", steps, wrong); TerminateProcess(pi.hProcess, 3); while (WaitForDebugEvent(&e, 5000)) { int over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT; on(&e, DBG_CONTINUE); if (over) break; } }

    /* 挂上四条空转的：停着时真不动；停着时往里建线程，接着跑才跑 */
    clear(); pi = run("spins", 0); for (int i = 0; i < 500 && !shared->ready; i++) Sleep(10); Sleep(50);
    printf("attach %d", DebugActiveProcess(pi.dwProcessId)); while (WaitForDebugEvent(&e, 5000) && e.dwDebugEventCode != EXCEPTION_DEBUG_EVENT) on(&e, DBG_CONTINUE);
    { LONG64 a[4], moved = 0, later = 0; Sleep(20); for (int i = 0; i < 4; i++) a[i] = shared->spin[i]; Sleep(60); for (int i = 0; i < 4; i++) moved += shared->spin[i] - a[i];
      HANDLE t = CreateRemoteThread(pi.hProcess, 0, 0, small, (void *)9, 0, 0); Sleep(100); printf(" moved while stopped %d, thread made there %d ran %ld", (int)(moved != 0), t != 0, shared->seen); on(&e, DBG_CONTINUE);
      int made = 0; for (int i = 0; i < 20 && WaitForDebugEvent(&e, 300); i++) { made += e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT && (void *)e.u.CreateThread.lpStartAddress == (void *)small; on(&e, DBG_CONTINUE); }
      DWORD x = 0; WaitForSingleObject(t, 3000); GetExitCodeThread(t, &x); for (int i = 0; i < 4; i++) later += shared->spin[i] - a[i]; printf(" then ran %ld told %d exit %lu, moving again %d\n", shared->seen, made, x, later != 0);
      TerminateProcess(pi.hProcess, 3); while (WaitForDebugEvent(&e, 5000)) { int over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT; on(&e, DBG_CONTINUE); if (over) break; } }

    clear(); run("self", DEBUG_ONLY_THIS_PROCESS); { Tally t = whole(DBG_EXCEPTION_NOT_HANDLED, k2, 1); printf("ends itself: breaks %d exit %lu\n", t.codes[0], t.code); }
    clear(); run("overflow", DEBUG_ONLY_THIS_PROCESS); k2[1] = 0xC00000FD; { Tally t = whole(DBG_EXCEPTION_NOT_HANDLED, k2, 2); printf("overflow: first %d exit %lx\n", t.codes[1], t.code); }
    clear(); run("handle", DEBUG_ONLY_THIS_PROCESS); k2[1] = 0xC0000008; { Tally t = whole(DBG_EXCEPTION_NOT_HANDLED, k2, 2); printf("bad handle: first %d handler %ld exit %lu\n", t.codes[1], shared->seen, t.code); }
    clear(); run("handle", DEBUG_ONLY_THIS_PROCESS); { Tally t = whole(DBG_CONTINUE, k2, 2); printf("bad handle, taken: first %d handler %ld exit %lu\n", t.codes[1], shared->seen, t.code); }
    clear(); run("name", DEBUG_ONLY_THIS_PROCESS); k2[1] = 0x406D1388; { Tally t = whole(DBG_CONTINUE, k2, 2); printf("thread name: first %d exit %lu\n", t.codes[1], t.code); }
    for (int i = 0; i < 3; i++) { clear(); run("raises", DEBUG_ONLY_THIS_PROCESS); k2[1] = 0xE0000001; Tally t = whole(DBG_EXCEPTION_NOT_HANDLED, k2, 2); printf("exits while raising: some %d over %d exit %lu\n", t.codes[1] > 10, t.over, t.code); }
    clear(); run("nested", DEBUG_ONLY_THIS_PROCESS); { Tally t = whole(DBG_EXCEPTION_NOT_HANDLED, k2, 1); printf("debugs its own: breaks %d exit %lu\n", t.codes[0], t.code); }

    /* 四条线程一直撞断点，撞着就放开，又挂上，又放开：程序自己的处理函数一回不多一回不少 */
    clear(); pi = run("breaks", DEBUG_ONLY_THIS_PROCESS); { int seen = 0, ok = 1; for (int turn = 0; turn < 6; turn++) { for (int i = 0; i < 200 && WaitForDebugEvent(&e, 3000); i++) { int x = e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT; if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) { on(&e, DBG_CONTINUE); break; } seen += x; on(&e, x && (seen > 1 || turn) ? DBG_EXCEPTION_NOT_HANDLED : DBG_CONTINUE); } ok &= DebugActiveProcessStop(pi.dwProcessId); Sleep(5); if (turn < 5) ok &= DebugActiveProcess(pi.dwProcessId); } Sleep(50); shared->go = 1;
      DWORD x = 0; WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &x); printf("let go while breaking: ok %d exit %lu own handler %s\n", ok, x, shared->seen < 1000 ? "hardly ran" : shared->hits >= shared->seen && shared->hits <= shared->seen + 6 ? "saw each" : "missed some"); }

    /* 会抛的那几个；调试器给的句柄什么时候关掉 */
    clear(); run("others", DEBUG_ONLY_THIS_PROCESS); { HANDLE proc = 0; while (WaitForDebugEvent(&e, 8000)) { int over = e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT; if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) proc = e.u.CreateProcessInfo.hProcess;
        if (e.dwDebugEventCode == OUTPUT_DEBUG_STRING_EVENT) { char l[200] = ""; SIZE_T got; ReadProcessMemory(proc, e.u.DebugString.lpDebugStringData, l, e.u.DebugString.nDebugStringLength, &got); printf("%s\n", l); } on(&e, e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT && e.u.Exception.ExceptionRecord.ExceptionCode != 0x80000003 ? DBG_EXCEPTION_NOT_HANDLED : DBG_CONTINUE); if (over) break; } }
#define ALIVE(h) (GetHandleInformation(h, &bits) != 0)
    { DWORD bits; HANDLE proc = 0, first = 0, th = 0, file = 0, dll = 0; clear(); pi = run("thread", DEBUG_ONLY_THIS_PROCESS); while (WaitForDebugEvent(&e, 8000)) { DWORD k = e.dwDebugEventCode; if (k == CREATE_PROCESS_DEBUG_EVENT) proc = e.u.CreateProcessInfo.hProcess, first = e.u.CreateProcessInfo.hThread, file = e.u.CreateProcessInfo.hFile; if (k == LOAD_DLL_DEBUG_EVENT && !dll) dll = e.u.LoadDll.hFile; if (k == CREATE_THREAD_DEBUG_EVENT && (void *)e.u.CreateThread.lpStartAddress == (void *)small) th = e.u.CreateThread.hThread;
        int mine = k == EXIT_THREAD_DEBUG_EVENT && th && GetThreadId(th) == e.dwThreadId; if (mine) printf("exit thread: handle %d", ALIVE(th)); on(&e, DBG_CONTINUE); if (mine) printf(" then %d\n", ALIVE(th)); if (k == EXIT_PROCESS_DEBUG_EVENT) break; }
      printf("exit process: process %d thread %d file %d dll file %d, ours %d %d\n", ALIVE(proc), ALIVE(first), ALIVE(file), ALIVE(dll), ALIVE(pi.hProcess), ALIVE(pi.hThread)); }
    { DWORD bits; HANDLE proc = 0, first = 0; clear(); pi = run("quick", DEBUG_ONLY_THIS_PROCESS); while (WaitForDebugEvent(&e, 8000)) { if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) proc = e.u.CreateProcessInfo.hProcess, first = e.u.CreateProcessInfo.hThread; if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) break; on(&e, DBG_CONTINUE); } DebugActiveProcessStop(pi.dwProcessId); printf("let go: process %d thread %d\n", ALIVE(proc), ALIVE(first)); }
    { typedef NTSTATUS(NTAPI *W)(HANDLE, BOOLEAN, LARGE_INTEGER *, void *); typedef HANDLE(NTAPI *G)(void); typedef NTSTATUS(NTAPI *C)(HANDLE, CLIENT_ID *, NTSTATUS); HMODULE nt = GetModuleHandleA("ntdll.dll"); W wait = (W)(void *)GetProcAddress(nt, "NtWaitForDebugEvent"); G port = (G)(void *)GetProcAddress(nt, "DbgUiGetThreadDebugObject"); C go = (C)(void *)GetProcAddress(nt, "NtDebugContinue"); DWORD bits; HANDLE proc = 0, first = 0; union { ULONG_PTR w[23]; struct { DWORD k, pad; CLIENT_ID id; } s; } x; clear(); run("quick", DEBUG_ONLY_THIS_PROCESS); LARGE_INTEGER t; t.QuadPart = -80000000;
      while (!wait(port(), 0, &t, &x)) { if (x.s.k == 3) proc = (HANDLE)x.w[3], first = (HANDLE)x.w[4]; go(port(), &x.s.id, DBG_CONTINUE); if (x.s.k == 5) break; } printf("the native calls: process %d thread %d\n", ALIVE(proc), ALIVE(first)); }

    /* 头一个装载的是谁，名字读不读得出；句柄漏不漏 */
    clear(); pi = run("dll", DEBUG_ONLY_THIS_PROCESS); { int n = 0, breaks = 0; char order[8][40] = {{0}}, at[40] = ""; void *base = 0; while (WaitForDebugEvent(&e, 5000)) { DWORD k = e.dwDebugEventCode; if (k == LOAD_DLL_DEBUG_EVENT) { char path[MAX_PATH] = "", *s; GetFinalPathNameByHandleA(e.u.LoadDll.hFile, path, MAX_PATH, 0); s = strrchr(path, '\\'); s = s ? s + 1 : path; if (n < 8) snprintf(order[n++], 40, "%s", s); if (!_stricmp(s, "version.dll")) base = e.u.LoadDll.lpBaseOfDll, snprintf(at, 40, "after %d breaks", breaks); CloseHandle(e.u.LoadDll.hFile); }
        breaks += k == EXCEPTION_DEBUG_EVENT; if (k == UNLOAD_DLL_DEBUG_EVENT && e.u.UnloadDll.lpBaseOfDll == base) printf("unloads version.dll\n"); int over = k == EXIT_PROCESS_DEBUG_EVENT; on(&e, DBG_CONTINUE); if (over) break; } for (int i = 0; i < 3; i++) printf("load %d %s\n", i, order[i]); printf("version.dll %s\n", at); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
    { DWORD a = 0, b = 0; for (int i = 0; i < 25; i++) { if (i == 5) GetProcessHandleCount(GetCurrentProcess(), &a); pi = run("quick", DEBUG_ONLY_THIS_PROCESS); whole(DBG_CONTINUE, k2, 1); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); } GetProcessHandleCount(GetCurrentProcess(), &b); printf("handles after twenty more %+ld\n", (long)(b - a)); }
    printf("done\n"); return 0;
}
