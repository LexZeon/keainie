// SPDX-License-Identifier: MIT
// 线程的句柄交给别的进程（文档「DuplicateHandle」「Handle Inheritance」）：等得到它结束，问得到退出码、号、是不是同一个。
// 安装服务把自定义动作的 dll 放在另一个进程里跑，等的就是那边交回来的线程。
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

NTSTATUS NTAPI NtDuplicateObject(HANDLE, HANDLE, HANDLE, HANDLE *, ACCESS_MASK, ULONG, ULONG);
typedef BOOL(WINAPI *Same)(HANDLE, HANDLE);
static Same same;
#define ME GetCurrentProcess()

typedef struct { int what; ULONG64 a, b; } Message;
enum { QUIT = 1, START, FREE, IDS, CLOSE, WAIT, CODE, SAME, MAIN, EXIT, IS_OPEN, TIMES, PRIORITY, SLEEPER };
static HANDLE in, out;
static HANDLE go[8];

static DWORD WINAPI worker(void *n)
{
    WaitForSingleObject(go[(int)(INT_PTR)n], INFINITE);
    return 70 + (DWORD)(INT_PTR)n;
}

// 睡着，叫得醒
static DWORD WINAPI sleeper(void *n)
{
    (void)n;
    for (;;) SleepEx(INFINITE, TRUE);
    return 0;
}

static ULONG64 made(HANDLE t)
{
    FILETIME c, e, k, u;
    if (!GetThreadTimes(t, &c, &e, &k, &u)) return 0;
    return ((ULONG64)c.dwHighDateTime << 32) | c.dwLowDateTime;
}

static int child(void)
{
    Message m, r;
    DWORD n;
    in = GetStdHandle(STD_INPUT_HANDLE);
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    while (ReadFile(in, &m, sizeof m, &n, 0) && n == sizeof m) {
        HANDLE h = (HANDLE)(ULONG_PTR)m.a;
        memset(&r, 0, sizeof r);
        switch (m.what) {
        case QUIT: return 5;
        case START: go[m.a] = CreateEventA(0, 1, 0, 0); r.a = (ULONG_PTR)CreateThread(0, 0, worker, (void *)(INT_PTR)m.a, 0, &n); r.b = n; break;
        case SLEEPER: r.a = (ULONG_PTR)CreateThread(0, 0, sleeper, 0, 0, &n); r.b = n; break;
        case FREE: SetEvent(go[m.a]); break;
        case IDS: r.a = GetThreadId(h); r.b = GetProcessIdOfThread(h); break;
        case CLOSE: r.a = CloseHandle(h); break;
        case WAIT: r.a = WaitForSingleObject(h, (DWORD)m.b); r.b = GetLastError(); break;
        case CODE: n = 0; r.b = GetExitCodeThread(h, &n); r.a = n; break;
        case SAME: r.a = same(h, (HANDLE)(ULONG_PTR)m.b); break;
        case MAIN: n = 0; r.a = (ULONG_PTR)OpenThread(THREAD_ALL_ACCESS, 0, GetCurrentThreadId()); r.b = GetCurrentThreadId(); break;
        case EXIT: ExitProcess((UINT)m.a);
        case IS_OPEN: { DWORD flags; r.a = GetHandleInformation(h, &flags); break; }
        case TIMES: r.a = made(h); break;
        case PRIORITY: r.a = (ULONG64)(LONG64)GetThreadPriority(h); break;
        }
        WriteFile(out, &r, sizeof r, &n, 0);
    }
    return 6;
}

typedef struct { HANDLE process, thread, to, from; DWORD id; } Kid;
static Message ask(Kid *k, int what, ULONG64 a, ULONG64 b)
{
    Message m = { what, a, b }, r = { 0 };
    DWORD n;
    WriteFile(k->to, &m, sizeof m, &n, 0);
    ReadFile(k->from, &r, sizeof r, &n, 0);
    return r;
}
static void tell(Kid *k, int what, ULONG64 a) { Message m = { what, a, 0 }; DWORD n; WriteFile(k->to, &m, sizeof m, &n, 0); }

static Kid begin_as(const char *what, DWORD flags)
{
    char self[600], line[700];
    HANDLE a, b, c, d;
    SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE };
    STARTUPINFOA si = { sizeof si };
    PROCESS_INFORMATION pi;
    Kid k = { 0 };
    CreatePipe(&a, &b, &sa, 0);
    CreatePipe(&c, &d, &sa, 0);
    SetHandleInformation(b, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(c, HANDLE_FLAG_INHERIT, 0);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = a;
    si.hStdOutput = d;
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    GetModuleFileNameA(0, self, 600);
    snprintf(line, sizeof line, "\"%s\" %s", self, what);
    if (!CreateProcessA(0, line, 0, 0, TRUE, flags, 0, 0, &si, &pi)) { printf("XT/start %lu\n", GetLastError()); exit(1); }
    CloseHandle(a);
    CloseHandle(d);
    k.process = pi.hProcess; k.thread = pi.hThread; k.id = pi.dwProcessId; k.to = b; k.from = c;
    return k;
}
static Kid begin(void) { return begin_as("child", 0); }
static void end(Kid *k) { tell(k, QUIT, 0); WaitForSingleObject(k->process, 10000); CloseHandle(k->process); CloseHandle(k->thread); CloseHandle(k->to); CloseHandle(k->from); }

static NTSTATUS take(Kid *k, ULONG64 h, HANDLE *to, DWORD access, DWORD options)
{
    *to = 0;
    return NtDuplicateObject(k->process, (HANDLE)(ULONG_PTR)h, ME, to, access, 0, options);
}
static DWORD code(HANDLE t) { DWORD c = 12345; if (!GetExitCodeThread(t, &c)) return 1000000 + GetLastError(); return c; }

// 给别的进程的线程排一个调用（文档「QueueUserAPC」：在那条线程自己的进程里跑）。kernel32 在哪个进程里都放在同一处
static void apc(const char *name, HANDLE t, void *function, DWORD with)
{
    DWORD ok, error, w;
    SetLastError(0);
    ok = QueueUserAPC((PAPCFUNC)function, t, with);
    error = GetLastError();
    ResumeThread(t);
    w = WaitForSingleObject(t, ok ? 8000 : 0);
    printf("XT/%s ok=%d error=%lu wait=%lu code=%lu\n", name, ok != 0, ok ? 0 : error, w, w ? 0 : code(t));
}

static void calls(void)
{
    Kid k;
    Message t;
    HANDLE h;
    DWORD id;
    // 自己开的进程的主线程：睡着叫得醒的、还没跑起来的
    k = begin_as("sleeper", 0);
    Sleep(300);
    apc("apc_main", k.thread, (void *)ExitProcess, 77);
    end(&k);
    k = begin_as("child", CREATE_SUSPENDED);
    apc("apc_suspended", k.thread, (void *)ExitProcess, 78);
    end(&k);
    // 抄过来的、按号打开的，只结束那一条
    k = begin();
    t = ask(&k, SLEEPER, 0, 0);
    take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS);
    apc("apc_taken", h, (void *)ExitThread, 79);
    apc("apc_ended", h, (void *)ExitThread, 80);
    ask(&k, CLOSE, t.a, 0);
    id = (DWORD)t.b;
    SetLastError(0);
    CloseHandle(h);
    h = OpenThread(THREAD_ALL_ACCESS, FALSE, id);
    printf("XT/open_ended open=%d error=%lu\n", h != 0, GetLastError());
    t = ask(&k, SLEEPER, 0, 0);
    h = OpenThread(THREAD_ALL_ACCESS, FALSE, (DWORD)t.b);
    printf("XT/open_theirs open=%d id=%d process=%d wait=%lu\n", h != 0, GetThreadId(h) == t.b, GetProcessIdOfThread(h) == k.id, WaitForSingleObject(h, 0));
    apc("apc_opened", h, (void *)ExitThread, 81);
    CloseHandle(h);
    h = OpenThread(THREAD_SET_CONTEXT, FALSE, GetThreadId(k.thread));
    printf("XT/open_main open=%d\n", h != 0);
    CloseHandle(h);
    end(&k);
}

// 它的进程正在退出的当口，把线程交给第三个进程：谁都读得到进程的退出码
static void given_while_exiting(void)
{
    enum { ROUNDS = 120 };
    LARGE_INTEGER f, a, b;
    Kid third = begin(), k;
    Message t, m;
    HANDLE h, h2;
    int i, wrong = 0, mine_wrong = 0, failed = 0;
    QueryPerformanceFrequency(&f);
    for (i = 0; i < ROUNDS; i++) {
        k = begin();
        t = ask(&k, START, 0, 0);
        take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS);
        tell(&k, EXIT, 66);
        QueryPerformanceCounter(&a);
        do QueryPerformanceCounter(&b); while ((b.QuadPart - a.QuadPart) * 1000000 / f.QuadPart < i * 10);
        h2 = 0;
        if (NtDuplicateObject(ME, h, third.process, &h2, 0, 0, DUPLICATE_SAME_ACCESS)) failed++;
        else {
            ask(&third, WAIT, (ULONG_PTR)h2, 8000);
            m = ask(&third, CODE, (ULONG_PTR)h2, 0);
            wrong += m.a != 66;
            ask(&third, CLOSE, (ULONG_PTR)h2, 0);
        }
        WaitForSingleObject(h, 8000);
        mine_wrong += code(h) != 66;
        CloseHandle(h); CloseHandle(k.process); CloseHandle(k.thread); CloseHandle(k.to); CloseHandle(k.from);
    }
    end(&third);
    printf("XT/given_while_exiting failed=%d third_wrong=%d mine_wrong=%d\n", failed, wrong, mine_wrong);
}

static HANDLE mine;
static DWORD WINAPI here(void *x) { (void)x; WaitForSingleObject(mine, INFINITE); return 90; }

int main(int argc, char **argv)
{
    Kid k;
    Message m, t;
    HANDLE h, h2, e, both[2];
    NTSTATUS s;
    DWORD w, id;
    same = (Same)(void *)GetProcAddress(GetModuleHandleA("kernelbase.dll"), "CompareObjectHandles");
    if (argc > 1 && !strcmp(argv[1], "sleeper")) sleeper(0);
    if (argc > 1) return child();
    setvbuf(stdout, 0, _IONBF, 0);

    k = begin();
    t = ask(&k, START, 0, 0);
    s = take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS);
    w = WaitForSingleObject(h, 0);
    printf("XT/take %08lX id=%d process=%d wait=%lu code=%lu\n", s, GetThreadId(h) == t.b, GetProcessIdOfThread(h) == k.id, w, code(h));
    printf("XT/created same=%d\n", made(h) != 0 && made(h) == ask(&k, TIMES, t.a, 0).a);
    s = take(&k, t.a, &h2, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/take_twice %08lX same=%d\n", s, same(h, h2));
    CloseHandle(h2);
    s = take(&k, t.a, &h2, SYNCHRONIZE, 0);
    w = WaitForSingleObject(h2, 0);
    printf("XT/take_wait_only %08lX wait=%lu code=%lu\n", s, w, code(h2));
    CloseHandle(h2);
    // 还给它：和它自己的是同一个
    h2 = 0;
    s = NtDuplicateObject(ME, h, k.process, &h2, 0, 0, DUPLICATE_SAME_ACCESS);
    m = ask(&k, IDS, (ULONG_PTR)h2, 0);
    printf("XT/give_back %08lX same=%d id=%d process=%d\n", s, (int)ask(&k, SAME, (ULONG_PTR)h2, t.a).a, m.a == t.b, m.b == k.id);
    ask(&k, CLOSE, (ULONG_PTR)h2, 0);
    e = CreateEventA(0, 1, 0, 0);
    both[0] = e; both[1] = h;
    w = WaitForMultipleObjects(2, both, FALSE, 50);
    ask(&k, FREE, 0, 0);
    printf("XT/wait_two before=%lu", w);
    w = WaitForMultipleObjects(2, both, FALSE, 8000);
    printf(" after=%lu code=%lu\n", w, code(h));
    s = take(&k, t.a, &h2, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE);
    w = WaitForSingleObject(h2, 0);
    printf("XT/take_after_end %08lX wait=%lu code=%lu same=%d theirs=%d\n", s, w, code(h2), same(h, h2), (int)ask(&k, IS_OPEN, t.a, 0).a);
    printf("XT/id_after_end %d %d\n", GetThreadId(h2) == t.b, GetProcessIdOfThread(h2) == k.id);
    CloseHandle(h); CloseHandle(h2);

    // 拿来就关那边的，那边的线程接着跑；等着的时候它结束
    t = ask(&k, START, 1, 0);
    s = take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE);
    printf("XT/take_close %08lX theirs=%d wait=%lu\n", s, (int)ask(&k, IS_OPEN, t.a, 0).a, WaitForSingleObject(h, 0));
    ask(&k, FREE, 1, 0);
    w = WaitForSingleObject(h, 8000);
    printf("XT/take_close_end wait=%lu code=%lu\n", w, code(h));
    CloseHandle(h);

    // 主线程：开进程时给的那个、从那边拿来的
    m = ask(&k, MAIN, 0, 0);
    s = take(&k, m.a, &h, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/main %08lX same=%d id=%d wait=%lu code=%lu\n", s, same(h, k.thread), GetThreadId(h) == GetThreadId(k.thread), WaitForSingleObject(h, 0), code(h));
    CloseHandle(h);

    // 这边的线程交给它等
    mine = CreateEventA(0, 1, 0, 0);
    h = CreateThread(0, 0, here, 0, 0, &id);
    h2 = 0;
    s = NtDuplicateObject(ME, h, k.process, &h2, 0, 0, DUPLICATE_SAME_ACCESS);
    m = ask(&k, IDS, (ULONG_PTR)h2, 0);
    printf("XT/give %08lX id=%d process=%d wait=%d code=%d\n", s, m.a == id, m.b == GetCurrentProcessId(), (int)ask(&k, WAIT, (ULONG_PTR)h2, 0).a, (int)ask(&k, CODE, (ULONG_PTR)h2, 0).a);
    s = take(&k, (ULONG_PTR)h2, &e, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/give_and_take %08lX same=%d\n", s, same(h, e));
    CloseHandle(e);
    SetEvent(mine);
    m = ask(&k, WAIT, (ULONG_PTR)h2, 8000);
    printf("XT/give_end wait=%d code=%d\n", (int)m.a, (int)ask(&k, CODE, (ULONG_PTR)h2, 0).a);
    CloseHandle(h);

    // 伪句柄交过去是真的
    h2 = 0;
    s = NtDuplicateObject(ME, GetCurrentThread(), k.process, &h2, 0, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/give_pseudo %08lX id=%d wait=%d\n", s, ask(&k, IDS, (ULONG_PTR)h2, 0).a == GetCurrentThreadId(), (int)ask(&k, WAIT, (ULONG_PTR)h2, 0).a);

    // 说「那边的 -2」，是谁
    s = take(&k, (ULONG64)-2, &h, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/their_pseudo %08lX mine=%d main=%d process=%d\n", s, GetThreadId(h) == GetCurrentThreadId(), GetThreadId(h) == GetThreadId(k.thread), GetProcessIdOfThread(h) == k.id);
    CloseHandle(h);

    // 优先级
    t = ask(&k, START, 2, 0);
    take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/priority %d", GetThreadPriority(h));
    printf(" set=%d", SetThreadPriority(h, THREAD_PRIORITY_ABOVE_NORMAL));
    printf(" now=%d theirs=%d\n", GetThreadPriority(h), (int)(LONG64)ask(&k, PRIORITY, t.a, 0).a);
    w = SuspendThread(h);
    printf("XT/suspend %lu", w);
    w = SuspendThread(h);
    printf(" %lu", w);
    w = ResumeThread(h);
    printf(" resume %lu", w);
    w = ResumeThread(h);
    printf(" %lu", w);
    w = ResumeThread(h);
    printf(" %lu\n", w);
    printf("XT/terminate %d", TerminateThread(h, 88));
    w = WaitForSingleObject(h, 8000);
    printf(" wait=%lu code=%lu theirs=%d\n", w, code(h), (int)ask(&k, CODE, t.a, 0).a);
    CloseHandle(h);

    // 进程结束：线程的退出码
    t = ask(&k, START, 3, 0);
    take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS);
    tell(&k, EXIT, 66);
    w = WaitForSingleObject(h, 8000);
    WaitForSingleObject(k.process, 8000);
    printf("XT/process_exits wait=%lu code=%lu main=%lu\n", w, code(h), code(k.thread));
    CloseHandle(h);
    k = begin();
    t = ask(&k, START, 4, 0);
    take(&k, t.a, &h, 0, DUPLICATE_SAME_ACCESS);
    TerminateProcess(k.process, 55);
    w = WaitForSingleObject(h, 8000);
    WaitForSingleObject(k.process, 8000);
    printf("XT/process_killed wait=%lu code=%lu main=%lu\n", w, code(h), code(k.thread));
    s = NtDuplicateObject(ME, h, ME, &h2, 0, 0, DUPLICATE_SAME_ACCESS);
    printf("XT/after_gone %08lX id=%d\n", s, GetThreadId(h2) == t.b);
    CloseHandle(h); CloseHandle(h2);

    // 继承：开子进程时线程的句柄跟着过去
    ResetEvent(mine);
    h = CreateThread(0, 0, here, 0, 0, &id);
    SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    k = begin();
    m = ask(&k, IDS, (ULONG_PTR)h, 0);
    printf("XT/inherit id=%d process=%d wait=%d", m.a == id, m.b == GetCurrentProcessId(), (int)ask(&k, WAIT, (ULONG_PTR)h, 0).a);
    SetEvent(mine);
    printf(" end=%d", (int)ask(&k, WAIT, (ULONG_PTR)h, 8000).a);
    printf(" code=%d\n", (int)ask(&k, CODE, (ULONG_PTR)h, 0).a);
    end(&k);
    calls();
    given_while_exiting();
    printf("XT/done\n");
    return 0;
}
