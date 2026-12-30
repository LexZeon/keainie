// SPDX-License-Identifier: MIT
// 结束别的线程（TerminateThread）：它停在各种地方时能不能结束，等它的醒不醒，它拿着的互斥体、窗口、锁、栈怎么样；
// ExitProcess 收尾时别的线程还在不在跑。照公开文档「TerminateThread」「Terminating a Thread」「ExitProcess」出题。
// 编：x86_64-w64-mingw32-gcc -O1 -o killed.exe killed.c -lsynchronization -luser32
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HANDLE ev, never, mutex, port, pipe_r, pipe_w, named;
static SRWLOCK srw = SRWLOCK_INIT;
static CRITICAL_SECTION cs;
static CONDITION_VARIABLE cv = CONDITION_VARIABLE_INIT;
static volatile LONG word, spins, detached, fls_called, in_place;
static void *volatile stack_at;
static HWND target, theirs;
static DWORD fls;

static void NTAPI on_tls(void *module, DWORD reason, void *reserved);
__attribute__((section(".CRT$XLB"), used)) static PIMAGE_TLS_CALLBACK tls_entry = on_tls;
static BOOL telling;
static void NTAPI on_tls(void *module, DWORD reason, void *reserved)
{
    (void)module; (void)reserved;
    if (reason == DLL_THREAD_DETACH) InterlockedIncrement(&detached);
    if (reason == DLL_PROCESS_DETACH && telling) {
        LONG before = spins;
        Sleep(50);
        HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
        const char *line = spins == before ? "Killed/exit_process\tothers=stopped\r\n" : "Killed/exit_process\tothers=running\r\n";
        DWORD n;
        WriteFile(out, line, (DWORD)strlen(line), &n, NULL);
    }
}
static void WINAPI on_fls(void *p) { if (p) InterlockedIncrement(&fls_called); }

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_APP) { in_place = 1; Sleep(INFINITE); }
    if (m == WM_APP + 1) return 5;
    return DefWindowProcA(w, m, a, b);
}
static HWND window(void)
{
    WNDCLASSA c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "keainie-killed" };
    RegisterClassA(&c);
    return CreateWindowA("keainie-killed", "k", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, c.hInstance, NULL);
}
static BOOL CALLBACK each(HWND w, LPARAM p) { (void)w; (void)p; in_place = 1; Sleep(INFINITE); return FALSE; }

enum { SLEEP, SLEEP_EX, EVENT, ALL, MUTEX, SRW, CRIT, ADDRESS, CONDITION, PIPE, CONNECT, OVERLAP, PORT, MESSAGE, MSGWAIT,
       SEND, SPIN, SPIN_CALL, IN_PROC, IN_ENUM, OWNS, ATTACHED, FLS, SELF, KINDS };
static const char *const names[KINDS] = { "sleep", "sleep_alertable", "event", "all", "mutex", "srw", "critical_section",
    "wait_on_address", "condition", "pipe_read", "pipe_connect", "overlapped", "port", "get_message", "msg_wait", "send_message",
    "spin", "spin_call", "in_window_proc", "in_enum_callback", "owns_mutex", "window_owner", "fls", "self" };

static DWORD WINAPI body(void *arg)
{
    int kind = (int)(INT_PTR)arg, local;
    HANDLE two[2] = { ev, never };
    char byte;
    DWORD n;
    MSG m;
    stack_at = &local;
    if (kind != IN_PROC && kind != IN_ENUM) in_place = 1;
    switch (kind) {
    case SLEEP: Sleep(INFINITE); break;
    case SLEEP_EX: SleepEx(INFINITE, TRUE); break;
    case EVENT: WaitForSingleObject(never, INFINITE); break;
    case ALL: WaitForMultipleObjects(2, two, TRUE, INFINITE); break;
    case MUTEX: WaitForSingleObject(mutex, INFINITE); break;
    case SRW: AcquireSRWLockExclusive(&srw); break;
    case CRIT: EnterCriticalSection(&cs); break;
    case ADDRESS: { LONG zero = 0; for (;;) WaitOnAddress(&word, &zero, 4, INFINITE); }
    case CONDITION: { static SRWLOCK mine = SRWLOCK_INIT; AcquireSRWLockExclusive(&mine); for (;;) SleepConditionVariableSRW(&cv, &mine, INFINITE, 0); }
    case PIPE: ReadFile(pipe_r, &byte, 1, &n, NULL); break;
    case CONNECT: ConnectNamedPipe(named, NULL); break;
    case OVERLAP: {
        OVERLAPPED o = { .hEvent = CreateEventA(NULL, TRUE, FALSE, NULL) };
        HANDLE p = CreateNamedPipeA("\\\\.\\pipe\\keainie-killed-o", PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 1, 64, 64, 0, NULL);
        ConnectNamedPipe(p, &o);
        GetOverlappedResult(p, &o, &n, TRUE);
        break;
    }
    case PORT: { ULONG_PTR key; OVERLAPPED *o; GetQueuedCompletionStatus(port, &n, &key, &o, INFINITE); break; }
    case MESSAGE: GetMessageA(&m, NULL, 0, 0); break;
    case MSGWAIT: MsgWaitForMultipleObjects(1, &never, FALSE, INFINITE, QS_ALLINPUT); break;
    case SEND: SendMessageA(target, WM_APP + 1, 0, 0); break;
    case SPIN: for (;;) spins++;
    case SPIN_CALL: for (;;) { Sleep(0); spins++; }
    case IN_PROC: theirs = window(); while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m); break;
    case IN_ENUM: EnumWindows(each, 0); break;
    case OWNS: WaitForSingleObject(mutex, INFINITE); Sleep(INFINITE); break;
    case ATTACHED: theirs = window(); in_place = 1; Sleep(INFINITE); break;
    case FLS: FlsSetValue(fls, (void *)1); Sleep(INFINITE); break;
    case SELF: TerminateThread(GetCurrentThread(), 77); break;
    }
    return 9;
}

static void settle(void) { for (int i = 0; i < 300 && !in_place; i++) Sleep(10); Sleep(40); }
static DWORD finish(HANDLE h, DWORD *code) { DWORD w = WaitForSingleObject(h, 3000); GetExitCodeThread(h, code); return w; }

static void one(int kind)
{
    DWORD code = 0, id;
    if (kind == IN_ENUM && !target) return;
    in_place = 0;
    detached = 0;
    fls_called = 0;
    HANDLE h = CreateThread(NULL, 0, body, (void *)(INT_PTR)kind, 0, &id);
    settle();
    if (kind == IN_PROC) { in_place = 0; SendNotifyMessageA(theirs, WM_APP, 0, 0); settle(); }
    BOOL ok = kind == SELF ? TRUE : TerminateThread(h, 77);
    DWORD wait = finish(h, &code);
    printf("Killed/%s\tkill=%d wait=%lu code=%lu detached=%ld", names[kind], ok, wait, code, detached);
    if (kind == OWNS) { DWORD got = WaitForSingleObject(mutex, 1000); printf(" mutex=%lx", got); }
    if (kind == ATTACHED || kind == IN_PROC) printf(" window=%d", IsWindow(theirs));
    if (kind == FLS) printf(" fls=%ld", fls_called);
    if (kind == SPIN || kind == SPIN_CALL) { LONG was = spins; Sleep(30); printf(" stopped=%d", was == spins); }
    if (kind == SLEEP) {
        MEMORY_BASIC_INFORMATION m = { 0 };
        VirtualQuery(stack_at, &m, sizeof m);
        printf(" stack=%lx", m.State);
    }
    puts("");
    CloseHandle(h);
}

static DWORD WINAPI count(void *p) { (void)p; for (;;) spins++; }
static HANDLE main_thread;
static DWORD WINAPI kills_main(void *p)
{
    (void)p;
    Sleep(50);
    BOOL ok = TerminateThread(main_thread, 11);
    DWORD wait = WaitForSingleObject(main_thread, 3000), code = 0;
    GetExitCodeThread(main_thread, &code);
    printf("Killed/main_thread\tkill=%d wait=%lu code=%lu\n", ok, wait, code);
    ExitProcess(12);
}
static DWORD child(const char *what)
{
    char path[MAX_PATH], line[MAX_PATH + 32];
    STARTUPINFOA si = { .cb = sizeof si };
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    fflush(stdout);
    GetModuleFileNameA(NULL, path, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" %s", path, what);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return GetLastError();
    if (WaitForSingleObject(pi.hProcess, 8000)) TerminateProcess(pi.hProcess, 99);
    GetExitCodeProcess(pi.hProcess, &code);
    return code;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "main")) {
        DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &main_thread, 0, FALSE, DUPLICATE_SAME_ACCESS);
        CloseHandle(CreateThread(NULL, 0, kills_main, NULL, 0, NULL));
        Sleep(INFINITE);
    }
    if (argc > 1 && !strcmp(argv[1], "exit")) {
        CloseHandle(CreateThread(NULL, 0, count, NULL, 0, NULL));
        while (!spins) Sleep(1);
        telling = TRUE;
        ExitProcess(21);
    }
    ev = CreateEventA(NULL, TRUE, TRUE, NULL);
    never = CreateEventA(NULL, TRUE, FALSE, NULL);
    mutex = CreateMutexA(NULL, TRUE, NULL);
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
    CreatePipe(&pipe_r, &pipe_w, NULL, 0);
    named = CreateNamedPipeA("\\\\.\\pipe\\keainie-killed", PIPE_ACCESS_DUPLEX, 0, 1, 64, 64, 0, NULL);
    InitializeCriticalSection(&cs);
    EnterCriticalSection(&cs);
    AcquireSRWLockExclusive(&srw);
    fls = FlsAlloc(on_fls);
    target = window();
    for (int kind = 0; kind < KINDS; kind++) {
        if (kind == OWNS) ReleaseMutex(mutex);
        one(kind);
        if (kind == OWNS) ReleaseMutex(mutex);
    }

    DWORD code = 0;
    HANDLE h = CreateThread(NULL, 0, body, (void *)SLEEP, CREATE_SUSPENDED, NULL);
    in_place = 0;
    BOOL ok = TerminateThread(h, 78);
    DWORD wait = finish(h, &code);
    printf("Killed/never_started\tkill=%d wait=%lu code=%lu ran=%ld\n", ok, wait, code, in_place);
    SetLastError(0);
    ok = TerminateThread(h, 79);
    DWORD error = GetLastError();
    GetExitCodeThread(h, &code);
    printf("Killed/already_dead\tkill=%d error=%lu code=%lu\n", ok, ok ? 0 : error, code);
    SetLastError(0);
    DWORD count1 = SuspendThread(h);
    printf("Killed/suspend_dead\tcount=%ld error=%lu\n", (long)count1, count1 == (DWORD)-1 ? GetLastError() : 0);
    CloseHandle(h);

    // 不拿 SRW 锁再排一次：死掉的那条排队用的格子在它自己的栈上，栈已经没了
    static const int stopped[] = { SPIN, EVENT, MSGWAIT, MESSAGE };
    for (int i = 0; i < 4; i++) {
        in_place = 0;
        h = CreateThread(NULL, 0, body, (void *)(INT_PTR)stopped[i], 0, NULL);
        settle();
        SuspendThread(h);
        ok = TerminateThread(h, 80);
        wait = finish(h, &code);
        printf("Killed/suspended_%s\tkill=%d wait=%lu code=%lu\n", names[stopped[i]], ok, wait, code);
        CloseHandle(h);
    }

    DWORD id;
    in_place = 0;
    h = CreateThread(NULL, 0, body, (void *)EVENT, 0, &id);
    settle();
    HANDLE weak = OpenThread(THREAD_QUERY_INFORMATION | SYNCHRONIZE, FALSE, id);
    SetLastError(0);
    ok = TerminateThread(weak, 81);
    error = GetLastError();
    printf("Killed/no_right\tkill=%d error=%lu wait=%lu\n", ok, ok ? 0 : error, WaitForSingleObject(h, 50));
    ok = TerminateThread(h, STILL_ACTIVE);
    wait = finish(h, &code);
    printf("Killed/code_259\tkill=%d wait=%lu code=%lu\n", ok, wait, code);
    CloseHandle(h);

    // 这个子进程的退出码不问：真 Windows 载入 dll 时另开的几条线程闲够三十来秒才走，最后走的是它们
    child("main");
    DWORD left = child("exit");
    printf("Killed/exit_code\tcode=%lu\n", left);
    return 0;
}
