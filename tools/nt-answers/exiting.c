// SPDX-License-Identifier: MIT
// 库：-lsynchronization -luser32
// 退出进程（文档「ExitProcess」「Terminating a Process」）：别的线程先当场结束，再告诉每个模块。
// 收尾的那几段里还去拿死掉的线程拿着的锁、等它结束、给它的窗口发消息，会怎样。
// 每一种开一个子进程：另一条线程拿着东西停住，主线程 ExitProcess(30)，exe 自己的 TLS 回调在 DLL_PROCESS_DETACH 里去碰那样东西。
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { NOTHING, SRW, SRW_SHARED, CRIT, ADDRESS, CONDITION, MUTEX, THREAD, EVENT_SHORT, NEW_THREAD, WINDOW, HEAP, RUNNING, LAST };
static const char *const names[] = { "nothing", "srw", "srw_shared", "critical_section", "wait_on_address", "condition", "mutex",
    "thread", "event_short", "new_thread", "window", "heap", "running" };
static int kind = -1;
static SRWLOCK srw = SRWLOCK_INIT;
static CRITICAL_SECTION cs;
static CONDITION_VARIABLE cv = CONDITION_VARIABLE_INIT;
static HANDLE mutex, ready, never, worker;
static volatile LONG word, spins, ran, detached;
static HWND window;

static void say(const char *what, DWORD value)
{
    char line[96];
    DWORD n;
    wsprintfA(line, "Exiting/%s\t%s=%u\r\n", names[kind], what, value);
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, lstrlenA(line), &n, NULL);
}
static DWORD WINAPI late(void *p) { (void)p; ran = 1; return 5; }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { return m == WM_APP ? 7 : DefWindowProcA(w, m, a, b); }

static void NTAPI on_tls(void *module, DWORD reason, void *reserved)
{
    (void)module;
    if (reason == DLL_THREAD_DETACH) InterlockedIncrement(&detached);
    if (reason != DLL_PROCESS_DETACH || kind < 0) return;
    DWORD got = 0;
    LONG seen = spins;
    say("reserved", reserved != NULL);
    switch (kind) {
    case SRW: AcquireSRWLockExclusive(&srw); break;
    case SRW_SHARED: AcquireSRWLockShared(&srw); break;
    case CRIT: EnterCriticalSection(&cs); break;
    case ADDRESS: { LONG zero = 0; got = WaitOnAddress(&word, &zero, 4, INFINITE); break; }
    case CONDITION: EnterCriticalSection(&cs); got = SleepConditionVariableCS(&cv, &cs, INFINITE); break;
    case MUTEX: got = WaitForSingleObject(mutex, INFINITE); break;
    case THREAD: got = WaitForSingleObject(worker, INFINITE); say("got", got); GetExitCodeThread(worker, &got); break;
    case EVENT_SHORT: got = WaitForSingleObject(never, 100); break;
    case NEW_THREAD: { HANDLE h = CreateThread(NULL, 0, late, NULL, 0, NULL); say("made", h != NULL); got = h ? WaitForSingleObject(h, 200) : 0; say("ran", ran); break; }
    case WINDOW: say("is", IsWindow(window)); got = (DWORD)SendMessageA(window, WM_APP, 0, 0); break;
    case HEAP: for (int i = 0; i < 2000; i++) { void *q = HeapAlloc(GetProcessHeap(), 0, 16 + i % 900); if (!q) got++; HeapFree(GetProcessHeap(), 0, q); } break;
    case RUNNING: Sleep(30); got = spins != seen; break;
    }
    say("got", got);
}
__attribute__((section(".CRT$XLB"), used)) static PIMAGE_TLS_CALLBACK tls_entry = on_tls;

static DWORD WINAPI holds(void *p)
{
    MSG m;
    (void)p;
    switch (kind) {
    case SRW: case SRW_SHARED: AcquireSRWLockExclusive(&srw); break;
    case CRIT: EnterCriticalSection(&cs); break;
    case MUTEX: WaitForSingleObject(mutex, INFINITE); break;
    case HEAP: InterlockedIncrement(&word); if (word == 4) SetEvent(ready); for (unsigned i = 0;; i++) HeapFree(GetProcessHeap(), 0, HeapAlloc(GetProcessHeap(), 0, 16 + i % 900));
    case RUNNING: SetEvent(ready); for (;;) spins++;
    case WINDOW: {
        WNDCLASSA c = { .lpfnWndProc = proc, .lpszClassName = "keainie-exiting" };
        RegisterClassA(&c);
        window = CreateWindowA("keainie-exiting", "", 0, 0, 0, 9, 9, NULL, NULL, NULL, NULL);
        SetEvent(ready);
        while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
    }
    }
    SetEvent(ready);
    Sleep(INFINITE);
    return 0;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && argv[1][0] == '@') {
        InitializeCriticalSection(&cs);
        mutex = CreateMutexA(NULL, FALSE, NULL);
        ready = CreateEventA(NULL, FALSE, FALSE, NULL);
        never = CreateEventA(NULL, TRUE, FALSE, NULL);
        kind = argv[1][1] - 'a';
        for (int i = 0; i < (kind == HEAP ? 4 : 1); i++) worker = CreateThread(NULL, 0, holds, NULL, 0, NULL);
        WaitForSingleObject(ready, 5000);
        ExitProcess(30);
    }
    for (int k = 0; k < LAST; k++) {
        char path[MAX_PATH], line[MAX_PATH + 8];
        STARTUPINFOA si = { .cb = sizeof si };
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        GetModuleFileNameA(NULL, path, MAX_PATH);
        snprintf(line, sizeof line, "\"%s\" @%c", path, 'a' + k);
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
        DWORD wait = WaitForSingleObject(pi.hProcess, 4000);
        if (wait) TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, 5000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("Exiting/%s\twait=%lu code=%lu\n", names[k], wait, code);
    }
    return 0;
}
