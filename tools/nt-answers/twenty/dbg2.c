// SPDX-License-Identifier: MIT
/* 调试对象的规矩：参数、次序、停着时等不等得到下一件、挂上和放开、第二次机会、结束。dbg.c 问的是平常的一遍。
   x86_64-w64-mingw32-gcc -O0 dbg2.c -lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
typedef NTSTATUS(NTAPI *create_t)(HANDLE *, ACCESS_MASK, void *, ULONG);
typedef NTSTATUS(NTAPI *query_t)(HANDLE, int, void *, ULONG, ULONG *);
typedef HANDLE(NTAPI *get_t)(void);
typedef void(NTAPI *set_t)(HANDLE);
static create_t create;
static query_t query, info;
static get_t get;
static set_t set;
static char me[MAX_PATH];
static HANDLE go, up;

static LONG WINAPI see(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    CONTEXT *c = e->ContextRecord;
    if (r->ExceptionCode == EXCEPTION_BREAKPOINT) {
        printf("  child: break rax %llu address-rip %d\n", (unsigned long long)(c->Rax < 100 ? c->Rax : 0), (int)((DWORD64)r->ExceptionAddress - c->Rip)), fflush(stdout), c->Rip++;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (r->ExceptionCode == EXCEPTION_SINGLE_STEP) {
        printf("  child: step params %lu trap %d dr6 %llx address-rip %d\n", r->NumberParameters, !!(c->EFlags & 0x100), (unsigned long long)c->Dr6 & 0xffff, (int)((DWORD64)r->ExceptionAddress - c->Rip)), fflush(stdout);
        c->Dr7 = 0, c->Dr6 = 0;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) {
        printf("  child: fault params %lu %llu %llu\n", r->NumberParameters, (unsigned long long)r->ExceptionInformation[0], (unsigned long long)r->ExceptionInformation[1]), fflush(stdout), c->Rip += 3;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    return EXCEPTION_CONTINUE_SEARCH;
}
static DWORD WINAPI naps(void *x) { Sleep(INFINITE); return 0; }
static int child(char *how, char *a, char *b) {
    if (!strcmp(how, "quiet")) return 3;
    if (!strcmp(how, "look")) {
        ULONG_PTR v; ULONG f; NTSTATUS s;
        for (int class = 7; class <= 31; class = class == 7 ? 30 : class + 1) {
            v = 0x1234, f = 0x1234;
            s = class == 31 ? info(GetCurrentProcess(), class, &f, 4, 0) : info(GetCurrentProcess(), class, &v, 8, 0);
            if (class == 31) printf("  child: class %d %08lx %lx\n", class, s, f);
            else printf("  child: class %d %08lx %s\n", class, s, class == 30 && !s ? (v ? "handle" : "0") : v == (ULONG_PTR)-1 ? "-1" : v == 0 ? "0" : v == 0x1234 ? "same" : "other");
        }
        fflush(stdout);
        return 0;
    }
    if (!strcmp(how, "crash")) { ULONG_PTR p[2] = {5, 6}; RaiseException(0xE0001111, 0, 2, p); printf("  child: went on\n"); return 9; }
    AddVectoredExceptionHandler(1, see);
    if (!strcmp(how, "break")) { __asm__ volatile("mov $11, %%rax; int3" ::: "rax", "cc"); return 0; }
    if (!strcmp(how, "fault")) { __asm__ volatile("xor %%eax, %%eax; movq %%rcx, (%%rax)" ::: "rax", "cc", "memory"); return 0; }
    if (!strcmp(how, "nap")) {
        go = OpenEventA(EVENT_ALL_ACCESS, 0, a), up = OpenEventA(EVENT_ALL_ACCESS, 0, b);
        CloseHandle(CreateThread(0, 0, naps, 0, 0, 0));
        Sleep(50), SetEvent(up), WaitForSingleObject(go, 20000);
        return 21;
    }
    return 99;
}
static PROCESS_INFORMATION start(const char *how, DWORD flags, BOOL *ok) {
    char cl[MAX_PATH * 2];
    snprintf(cl, sizeof cl, "\"%s\" child %s", me, how);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi = {0};
    *ok = CreateProcessA(me, cl, 0, 0, TRUE, flags, 0, 0, &si, &pi);
    return pi;
}
static const char *names[] = {"?", "exception", "create thread", "create process", "exit thread", "exit process", "load", "unload", "string", "rip"};
static void done(DEBUG_EVENT *e, DWORD how) { ContinueDebugEvent(e->dwProcessId, e->dwThreadId, how); }
/* 走到头一个断点（装载器的）停住，答停着的那件；装载、装载器自己的线程不说 */
static int reach(DEBUG_EVENT *e, int code) {
    while (WaitForDebugEvent(e, 10000)) {
        if (e->dwDebugEventCode == code) return 1;
        done(e, DBG_CONTINUE);
    }
    return 0;
}
/* 走完，只说异常和结束 */
static void finish(DWORD first, DWORD second) {
    DEBUG_EVENT e;
    while (WaitForDebugEvent(&e, 10000)) {
        DWORD how = DBG_CONTINUE;
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            EXCEPTION_RECORD *r = &e.u.Exception.ExceptionRecord;
            printf("  %08lx first %lu params %lu flags %lx", r->ExceptionCode, e.u.Exception.dwFirstChance, r->NumberParameters, r->ExceptionFlags);
            for (DWORD i = 0; i < r->NumberParameters; i++) printf(" %llu", (unsigned long long)r->ExceptionInformation[i]);
            printf("\n");
            how = e.u.Exception.dwFirstChance ? first : second;
        }
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) printf("  exit process %lx\n", e.u.ExitProcess.dwExitCode);
        done(&e, how);
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) return;
    }
    printf("  no more %lu\n", GetLastError());
}
static DWORD WINAPI another(void *x) {
    BOOL ok = DebugActiveProcess((DWORD)(ULONG_PTR)x);
    printf("attach from another thread %d error %lu\n", ok, ok ? 0 : GetLastError());
    return 0;
}
static void rules(void) {
    DEBUG_EVENT e;
    HANDLE h = 0;
    BOOL ok = WaitForDebugEvent(&e, 0);
    printf("no object: wait %d error %lu\n", ok, GetLastError());
    ok = ContinueDebugEvent(GetCurrentProcessId(), GetCurrentThreadId(), DBG_CONTINUE);
    printf("no object: continue %d error %lu\n", ok, GetLastError());
    ok = DebugSetProcessKillOnExit(FALSE);
    printf("no object: kill on exit %d error %lu\n", ok, GetLastError());
    printf("create flags 0 %08lx\n", create(&h, 0x1f000f, 0, 0));
    BYTE b[1024];
    ULONG n;
    NTSTATUS s = query(h, 2, b, sizeof b, &n);
    UNICODE_STRING *name = (void *)b;
    /* OBJECT_TYPE_INFORMATION：名字、两个总数、四个用量、四个峰值，都是 ULONG，再是属性、四种通用权限、合法的 */
    ULONG *u = (void *)(b + 16);
    printf("type %08lx %.*ls generic %lx %lx %lx %lx valid %lx\n", s, name->Length / 2, name->Buffer, u[13], u[14], u[15], u[16], u[17]);
    printf("empty: wait on it %lx\n", WaitForSingleObject(h, 0));
    set(h);
    ok = WaitForDebugEvent(&e, 0), printf("empty: wait 0 %d error %lu\n", ok, GetLastError());
    ok = WaitForDebugEvent(&e, 30), printf("empty: wait 30 %d error %lu\n", ok, GetLastError());
    set(0), CloseHandle(h);
    printf("create flags 1 %08lx", create(&h, 0x1f000f, 0, 1)), CloseHandle(h);
    printf(" flags 2 %08lx", create(&h, 0x1f000f, 0, 2));
    printf(" no place %08lx\n", create((HANDLE *)8, 0x1f000f, 0, 0));
}
static void order(void) {
    BOOL ok;
    DEBUG_EVENT e, f;
    PROCESS_INFORMATION pi = start("quiet", DEBUG_ONLY_THIS_PROCESS, &ok);
    printf("order: start %d\n", ok);
    ok = WaitForDebugEvent(&e, 10000);
    printf("order: first %d %s\n", ok, names[e.dwDebugEventCode]);
    printf("order: object while stopped %lx\n", WaitForSingleObject(get(), 0));
    ok = WaitForDebugEvent(&f, 100), printf("order: next while stopped %d error %lu\n", ok, ok ? 0 : GetLastError());
    ok = ContinueDebugEvent(e.dwProcessId, e.dwThreadId + 4000, DBG_CONTINUE), printf("order: wrong thread %d error %lu\n", ok, ok ? 0 : GetLastError());
    ok = ContinueDebugEvent(e.dwProcessId + 4000, e.dwThreadId, DBG_CONTINUE), printf("order: wrong process %d error %lu\n", ok, ok ? 0 : GetLastError());
    ok = ContinueDebugEvent(e.dwProcessId, e.dwThreadId, 0x12345), printf("order: wrong status %d error %lu\n", ok, ok ? 0 : GetLastError());
    printf("order: suspend count while stopped %lu", SuspendThread(pi.hThread)), printf(" then %lu\n", ResumeThread(pi.hThread));
    ok = ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE), printf("order: right %d\n", ok);
    ok = ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE), printf("order: twice %d error %lu\n", ok, ok ? 0 : GetLastError());
    ok = reach(&e, EXIT_PROCESS_DEBUG_EVENT);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    printf("order: exit event %d code %lu process says %lu wait %lx\n", ok, e.u.ExitProcess.dwExitCode, code, WaitForSingleObject(pi.hProcess, 100));
    done(&e, DBG_CONTINUE);
    printf("order: after %lx\n", WaitForSingleObject(pi.hProcess, 5000));
    ok = WaitForDebugEvent(&e, 50), printf("order: nothing left %d error %lu\n", ok, GetLastError());
}
static void told(const char *how, DWORD first, DWORD second) {
    BOOL ok;
    DEBUG_EVENT e;
    printf("%s first %lx second %lx\n", how, first, second);
    start(how, DEBUG_ONLY_THIS_PROCESS, &ok);
    reach(&e, EXCEPTION_DEBUG_EVENT), done(&e, DBG_CONTINUE);
    finish(first, second);
}
static void changed(DWORD how) {
    BOOL ok;
    DEBUG_EVENT e;
    PROCESS_INFORMATION pi = start("break", DEBUG_ONLY_THIS_PROCESS, &ok);
    reach(&e, EXCEPTION_DEBUG_EVENT), done(&e, DBG_CONTINUE), reach(&e, EXCEPTION_DEBUG_EVENT);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    ok = GetThreadContext(pi.hThread, &c);
    printf("changed %lx: get %d rax %llu", how, ok, (unsigned long long)c.Rax);
    c.Rax = 77, printf(" set %d\n", SetThreadContext(pi.hThread, &c));
    done(&e, how), finish(DBG_EXCEPTION_NOT_HANDLED, DBG_EXCEPTION_NOT_HANDLED);
}
static void attach(void) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    char a[64], b[64], cl[MAX_PATH * 2];
    snprintf(a, sizeof a, "dbg2-go-%lu", GetCurrentProcessId()), snprintf(b, sizeof b, "dbg2-up-%lu", GetCurrentProcessId());
    HANDLE go = CreateEventA(&sa, 1, 0, a), up = CreateEventA(&sa, 1, 0, b);
    snprintf(cl, sizeof cl, "\"%s\" child nap %s %s", me, a, b);
    for (int turn = 0; turn < 3; turn++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi = {0};
        DEBUG_EVENT e;
        BOOL there = 5;
        DWORD code = 0;
        int process = 0, threads = 0, loads = 0, main = 0, other = 0;
        ResetEvent(go), ResetEvent(up);
        CreateProcessA(me, cl, 0, 0, TRUE, 0, 0, 0, &si, &pi);
        WaitForSingleObject(up, 10000);
        BOOL ok = DebugActiveProcess(pi.dwProcessId);
        printf("attach %d: %d\n", turn, ok);
        if (!ok) { TerminateProcess(pi.hProcess, 0); continue; }
        while (WaitForDebugEvent(&e, 10000)) {
            if (!process && e.dwDebugEventCode != CREATE_PROCESS_DEBUG_EVENT) other++;
            if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) process++, main = e.dwThreadId == pi.dwThreadId;
            if (e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) threads++;
            if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) loads++;
            if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) break;
            done(&e, DBG_CONTINUE);
        }
        printf("  process %d main %d before %d threads %d loads %d then %08lx on main %d\n", process, main, other, threads >= 2, loads >= 3, e.u.Exception.ExceptionRecord.ExceptionCode, e.dwThreadId == pi.dwThreadId);
        CheckRemoteDebuggerPresent(pi.hProcess, &there), printf("  debugged %d\n", there);
        CloseHandle(CreateThread(0, 0, another, (void *)(ULONG_PTR)pi.dwProcessId, 0, 0)), Sleep(300);
        if (turn == 0) {
            done(&e, DBG_CONTINUE);
            printf("  leave %d", DebugActiveProcessStop(pi.dwProcessId));
            CheckRemoteDebuggerPresent(pi.hProcess, &there), printf(" debugged %d alive %lx", there, WaitForSingleObject(pi.hProcess, 200));
            SetEvent(go), WaitForSingleObject(pi.hProcess, 5000), GetExitCodeProcess(pi.hProcess, &code), printf(" ends %lu\n", code);
        } else if (turn == 1) {
            /* 停着就放开 */
            BOOL left = DebugActiveProcessStop(pi.dwProcessId);
            Sleep(300), printf("  leave while stopped %d\n", left), SetEvent(go), WaitForSingleObject(pi.hProcess, 5000), GetExitCodeProcess(pi.hProcess, &code), printf(" ends %lx\n", code);
        } else {
            done(&e, DBG_CONTINUE);
            HANDLE h = get();
            set(0), CloseHandle(h);
            printf("  object closed: wait %lx", WaitForSingleObject(pi.hProcess, 5000)), GetExitCodeProcess(pi.hProcess, &code), printf(" ends %lx\n", code);
            TerminateProcess(pi.hProcess, 0);
        }
    }
    BOOL ok = DebugActiveProcess(GetCurrentProcessId());
    printf("attach self %d error %lu\n", ok, ok ? 0 : GetLastError());
    ok = DebugActiveProcess(0xfffffff0), printf("attach nobody %d error %lu\n", ok, ok ? 0 : GetLastError());
    ok = DebugActiveProcessStop(GetCurrentProcessId()), printf("leave self %d error %lu\n", ok, ok ? 0 : GetLastError());
    PROCESS_INFORMATION pi = start("quiet", CREATE_SUSPENDED, &ok);
    ok = DebugActiveProcessStop(pi.dwProcessId), printf("leave not attached %d error %lu\n", ok, ok ? 0 : GetLastError());
    /* 手里没有调试对象的 */
    set(0), ok = DebugActiveProcessStop(pi.dwProcessId), printf("leave with no object %d error %lu\n", ok, ok ? 0 : GetLastError());
    HANDLE weak = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pi.dwProcessId), h = 0;
    NTSTATUS(NTAPI *on)(HANDLE, HANDLE) = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtDebugActiveProcess");
    NTSTATUS(NTAPI *off)(HANDLE, HANDLE) = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtRemoveProcessDebug");
    create(&h, 0x1f000f, 0, 1);
    printf("weak handle: attach %08lx", on(weak, h)), printf(" leave %08lx\n", off(weak, h));
    printf("not an object: attach %08lx", on(pi.hProcess, pi.hThread)), printf(" none %08lx\n", on(pi.hProcess, 0));
    printf("full handle: attach %08lx", on(pi.hProcess, h)), printf(" again %08lx", on(pi.hProcess, h)), printf(" leave %08lx", off(pi.hProcess, h)), printf(" again %08lx\n", off(pi.hProcess, h));
    TerminateProcess(pi.hProcess, 0), WaitForSingleObject(pi.hProcess, 5000);
    printf("gone: attach %08lx", on(pi.hProcess, h)), printf(" leave %08lx\n", off(pi.hProcess, h));
}
static void kill(void) {
    BOOL ok;
    DEBUG_EVENT e;
    DWORD code = 0;
    PROCESS_INFORMATION pi = start("quiet", DEBUG_ONLY_THIS_PROCESS, &ok);
    reach(&e, EXCEPTION_DEBUG_EVENT);
    ok = TerminateProcess(pi.hProcess, 44);
    printf("kill while stopped %d: ends %lx\n", ok, WaitForSingleObject(pi.hProcess, 300));
    done(&e, DBG_CONTINUE);
    ok = reach(&e, EXIT_PROCESS_DEBUG_EVENT), printf("  exit event %d code %lu\n", ok, e.u.ExitProcess.dwExitCode), done(&e, DBG_CONTINUE);
    printf("  ends %lx", WaitForSingleObject(pi.hProcess, 5000)), GetExitCodeProcess(pi.hProcess, &code), printf(" code %lu\n", code);
}
int main(int c, char **v) {
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    create = (create_t)GetProcAddress(nt, "NtCreateDebugObject"), query = (query_t)GetProcAddress(nt, "NtQueryObject");
    info = (query_t)GetProcAddress(nt, "NtQueryInformationProcess");
    get = (get_t)GetProcAddress(nt, "DbgUiGetThreadDebugObject"), set = (set_t)GetProcAddress(nt, "DbgUiSetThreadDebugObject");
    setvbuf(stdout, 0, _IONBF, 0);
    if (c > 2 && !strcmp(v[1], "child")) return child(v[2], c > 3 ? v[3] : "", c > 4 ? v[4] : "");
    GetModuleFileNameA(0, me, MAX_PATH);
    rules();
    order();
    told("look", DBG_EXCEPTION_NOT_HANDLED, DBG_EXCEPTION_NOT_HANDLED);
    told("crash", DBG_EXCEPTION_NOT_HANDLED, DBG_EXCEPTION_NOT_HANDLED);
    told("crash", DBG_EXCEPTION_NOT_HANDLED, DBG_CONTINUE);
    told("crash", DBG_CONTINUE, DBG_CONTINUE);
    told("fault", DBG_EXCEPTION_NOT_HANDLED, DBG_CONTINUE);
    changed(DBG_EXCEPTION_NOT_HANDLED);
    changed(DBG_CONTINUE);
    kill();
    attach();
    return 0;
}
