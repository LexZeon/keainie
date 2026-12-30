// SPDX-License-Identifier: MIT
// 往别的进程里建线程的边边角角，接着 rthread.c 问：句柄要哪些权限、先查哪个参数、挂起着建、线程句柄能做什么、
// 对方的 DLL_THREAD_ATTACH（用 exe 自己的 TLS 回调看，文档「PE Format」的 TLS callback 和 DllMain 收一样的）、还没开始跑的、已经结束的、
// 位数不同的进程、对方那边的线程替它结束。
// 接口照微软公开文档「CreateRemoteThread」「CreateRemoteThreadEx」「Process Security and Access Rights」；NtCreateThreadEx 没有公开，
// 参数照 Wine 的 include/winternl.h。
// x86_64-w64-mingw32-gcc -O1 -static rthread2.c -lntdll
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <tlhelp32.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
typedef NTSTATUS(NTAPI *CreateT)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, HANDLE, void *, void *, ULONG, ULONG_PTR, SIZE_T, SIZE_T, void *);
typedef NTSTATUS(NTAPI *ObjectP)(HANDLE, int, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *ThreadP)(HANDLE, int, void *, ULONG, ULONG *);
static CreateT mk; static ObjectP qo; static ThreadP qt;

// 子进程记在这里，父进程看
typedef struct { volatile LONG n; struct { DWORD reason, id; } log[200]; volatile LONG hits, ready, linger, leaving; ULONG64 worker, waiter, quits, exits, last; DWORD last_id; } Shared;
static Shared *shared; static HANDLE gate;
static void NTAPI told(void *module, DWORD reason, void *reserved) {
    (void)module; (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) { HANDLE m = OpenFileMappingA(FILE_MAP_ALL_ACCESS, 0, "kn_rthread2"); if (m) shared = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 0); }
    if (shared) { LONG i = InterlockedIncrement(&shared->n) - 1; if (i < 200) { shared->log[i].reason = reason; shared->log[i].id = GetCurrentThreadId(); } }
    if (reason == DLL_PROCESS_DETACH && shared && shared->linger) { InterlockedExchange(&shared->leaving, 1); Sleep(1500); }
}
__attribute__((section(".CRT$XLD"), used)) PIMAGE_TLS_CALLBACK told_at = told;
static __thread int own = 5;
static DWORD WINAPI worker(void *p) { InterlockedIncrement(&shared->hits); shared->last = (ULONG64)(ULONG_PTR)p; shared->last_id = GetCurrentThreadId(); own += 2; return (DWORD)(ULONG_PTR)p + own; }
static DWORD WINAPI waiter(void *p) { InterlockedIncrement(&shared->hits); WaitForSingleObject(gate, 20000); return (DWORD)(ULONG_PTR)p; }
static DWORD WINAPI quits(void *p) { ExitProcess((UINT)(ULONG_PTR)p); }
static DWORD WINAPI exits(void *p) { ExitThread((DWORD)(ULONG_PTR)p); }
static int child(void) {
    gate = OpenEventA(SYNCHRONIZE, 0, "kn_rthread2_gate"); shared->worker = (ULONG64)(ULONG_PTR)worker; shared->waiter = (ULONG64)(ULONG_PTR)waiter; shared->quits = (ULONG64)(ULONG_PTR)quits; shared->exits = (ULONG64)(ULONG_PTR)exits;
    InterlockedExchange(&shared->ready, 1); Sleep(30000); return 9;
}

static char me[MAX_PATH];
static SECURITY_ATTRIBUTES *who_may; // 子进程的描述符
static PROCESS_INFORMATION start(DWORD flags, int wait) {
    char line[MAX_PATH + 20]; STARTUPINFOA s = { sizeof s }; PROCESS_INFORMATION p = {0}; memset(shared, 0, sizeof *shared); snprintf(line, sizeof line, "\"%s\" child", me);
    CreateProcessA(me, line, who_may, 0, 0, flags, 0, 0, &s, &p); for (int i = 0; wait && i < 500 && !shared->ready; i++) Sleep(10);
    return p;
}
static DWORD over(HANDLE t) { DWORD e = 0xBAD; DWORD w = WaitForSingleObject(t, 8000); GetExitCodeThread(t, &e); if (w) printf(" wait=%lu", w); return e; }
static ULONG access_of(HANDLE h) { ULONG b[14] = {0}; qo(h, 0, b, sizeof b, NULL); return b[1]; }
#define FN(x) ((void *)(ULONG_PTR)(x))
static void remote(const char *what, HANDLE p, void *f, void *arg) {
    DWORD id = 0; SetLastError(0); HANDLE t = CreateRemoteThread(p, 0, 0, (LPTHREAD_START_ROUTINE)f, arg, 0, &id); DWORD e = t ? 0 : GetLastError();
    printf("%s %s error %lu", what, t ? "ok" : "failed", e); if (t) { printf(" exit %lu", over(t)); CloseHandle(t); } printf("\n"); fflush(stdout);
}

static int notes(DWORD id) { int n = 0; for (LONG i = 0; i < shared->n; i++) n += shared->log[i].id == id; return n; }
// 句柄权限不够时，CreateRemoteThread 到底怎么样：线程真在那边跑了没有、句柄有哪些权限
static void lowly(const char *what, DWORD pid, DWORD right) {
    HANDLE h = OpenProcess(right, 0, pid); DWORD e = h ? 0 : GetLastError(), id = 0; LONG before = shared->hits; printf("%s %06lx open %d error %lu", what, right, h != 0, e); if (!h) { printf("\n"); return; }
    SetLastError(0); HANDLE t = CreateRemoteThread(h, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)5, 0, &id); e = GetLastError(); printf(" made %d error %lu", t != 0, e);
    if (t) { printf(" exit %lu", over(t)); printf(" ran %ld there %d access %05lx", shared->hits - before, GetProcessIdOfThread(t) == pid, access_of(t)); CloseHandle(t); } printf("\n"); CloseHandle(h);
}
int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child")) return child();
    HMODULE nt = GetModuleHandleA("ntdll.dll"); mk = (CreateT)(void *)GetProcAddress(nt, "NtCreateThreadEx"); qo = (ObjectP)(void *)GetProcAddress(nt, "NtQueryObject"); qt = (ThreadP)(void *)GetProcAddress(nt, "NtQueryInformationThread");
    setvbuf(stdout, NULL, _IONBF, 0); GetModuleFileNameA(0, me, MAX_PATH); gate = CreateEventA(0, 1, 0, "kn_rthread2_gate");
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, sizeof(Shared), "kn_rthread2"); shared = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    PROCESS_INFORMATION p = start(0, 1); DWORD id, e; HANDLE t; LONG before; printf("child ready %ld\n", shared->ready);

    // 平常的：退出码、线程号、谁的、起始地址、对方收到的通知
    before = shared->n; id = 0; t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)30, 0, &id); printf("plain %d exit %lu", t != 0, over(t)); Sleep(50);
    printf(" id %d owner %d ran-as %d arg %d hits %ld", GetThreadId(t) == id, GetProcessIdOfThread(t) == p.dwProcessId, shared->last_id == id, (int)shared->last, shared->hits);
    { void *at = 0; NTSTATUS s = qt(t, 9, &at, sizeof at, NULL); printf(" start %08lx %d", s, at == FN(shared->worker)); } printf(" access %05lx\n", access_of(t));
    printf("told"); for (LONG i = before; i < shared->n; i++) printf(" %lu%s", shared->log[i].reason, shared->log[i].id == id ? "" : "?"); printf("\n"); CloseHandle(t);
    { ULONG_PTR big = (ULONG_PTR)0x1122334455667788ull; t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)big, 0, 0); over(t); printf("wide argument %llx\n", shared->last); CloseHandle(t); }
    remote("ExitThread", p.hProcess, FN(shared->exits), (void *)77);

    // 挂起着建
    before = shared->hits; t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)1, CREATE_SUSPENDED, &id); Sleep(100); GetExitCodeThread(t, &e);
    printf("suspended ran %ld code %lu wait %lu", shared->hits - before, e, WaitForSingleObject(t, 0)); printf(" suspend %ld", (long)SuspendThread(t)); printf(" resume %ld", (long)ResumeThread(t)); printf(" resume %ld", (long)ResumeThread(t)); printf(" exit %lu\n", over(t)); CloseHandle(t);
    { t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)1, CREATE_SUSPENDED, &id); CONTEXT c; memset(&c, 0, sizeof c); c.ContextFlags = CONTEXT_FULL; BOOL b = GetThreadContext(t, &c); printf("suspended context %d", b);
#ifdef _WIN64
      printf(" rcx %d rdx %d", c.Rcx == shared->worker, c.Rdx == 1);
#else
      printf(" eax %d ebx %d", c.Eax == shared->worker, c.Ebx == 1);
#endif
      printf(" terminate %d", TerminateThread(t, 66)); printf(" exit %lu", over(t)); Sleep(50); printf(" told %d\n", notes(id)); CloseHandle(t); }

    // 活着的看得见，别的进程等得到、停得住、结束得了
    before = shared->hits; t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->waiter), (void *)12, 0, &id); for (int i = 0; i < 300 && shared->hits == before; i++) Sleep(10);
    { HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0); THREADENTRY32 x = { sizeof x }; int found = 0, count = 0; for (BOOL b = Thread32First(s, &x); b; b = Thread32Next(s, &x)) if (x.th32OwnerProcessID == p.dwProcessId) { count++; found |= x.th32ThreadID == id; } CloseHandle(s); printf("listed %d of 2+ %d", found, count >= 2); }
    { HANDLE o = OpenThread(SYNCHRONIZE | THREAD_QUERY_INFORMATION, 0, id); GetExitCodeThread(t, &e); printf(" opened %d code %lu", o != 0, e); SetEvent(gate); printf(" exit %lu", over(t)); printf(" both %lu\n", WaitForSingleObject(o, 1000)); CloseHandle(o); CloseHandle(t); ResetEvent(gate); }
    before = shared->hits; t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->waiter), (void *)12, 0, &id); for (int i = 0; i < 300 && shared->hits == before; i++) Sleep(10); printf("terminate %d", TerminateThread(t, 55)); printf(" exit %lu", over(t)); Sleep(50); printf(" told %d\n", notes(id)); CloseHandle(t);

    // 标志：不发通知
    before = shared->n; t = 0; { NTSTATUS s = mk(&t, THREAD_ALL_ACCESS, NULL, p.hProcess, FN(shared->worker), (void *)3, 2, 0, 0, 0, NULL); printf("skip attach %08lx exit %lu", s, over(t)); Sleep(50); id = GetThreadId(t); int n = 0; for (LONG i = before; i < shared->n; i++) n += shared->log[i].id == id; printf(" told %d\n", n); CloseHandle(t); }

    // 句柄要哪些权限
    DWORD rights[] = { 0x2, 0x402, 0x40a, 0x43a, 0x1002, 0x438, 0x1ffffd, 0x100000 };
    for (int i = 0; i < 8; i++) { HANDLE h = OpenProcess(rights[i], 0, p.dwProcessId); t = 0; SetLastError(0); t = CreateRemoteThread(h, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)1, 0, 0); e = t ? 0 : GetLastError(); printf("right %06lx open %d win %d error %lu", rights[i], h != 0, t != 0, e); if (t) { over(t); CloseHandle(t); }
        t = 0; NTSTATUS s = mk(&t, THREAD_ALL_ACCESS, NULL, h, FN(shared->worker), (void *)1, 0, 0, 0, 0, NULL); printf(" nt %08lx\n", s); if (t) { over(t); CloseHandle(t); } CloseHandle(h); }

    // 要线程的哪些权限、继承
    ACCESS_MASK masks[] = { 0, SYNCHRONIZE, THREAD_ALL_ACCESS, GENERIC_ALL, GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, MAXIMUM_ALLOWED, 0x40, 0x800 };
    for (int i = 0; i < 10; i++) { t = 0; NTSTATUS s = mk(&t, masks[i], NULL, p.hProcess, FN(shared->worker), (void *)1, 0, 0, 0, 0, NULL); printf("thread access %08lx %08lx", masks[i], s); if (!s) { printf(" granted %06lx", access_of(t)); CloseHandle(t); } printf("\n"); }
    for (int i = 0; i < 10; i++) { t = 0; NTSTATUS s = mk(&t, masks[i], NULL, GetCurrentProcess(), FN(worker), (void *)1, 0, 0, 0, 0, NULL); printf("own access %08lx %08lx", masks[i], s); if (!s) { printf(" granted %06lx", access_of(t)); CloseHandle(t); } printf("\n"); }
    { SECURITY_ATTRIBUTES a = { sizeof a, NULL, TRUE }; DWORD f = 9; t = CreateRemoteThread(p.hProcess, &a, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)1, 0, 0); GetHandleInformation(t, &f); printf("inherit %d flags %lu\n", t != 0, f); CloseHandle(t); }
    t = CreateRemoteThreadEx(p.hProcess, 0, 0x20000, (LPTHREAD_START_ROUTINE)FN(shared->worker), (void *)1, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL, &id); printf("ex %d exit %lu\n", t != 0, t ? over(t) : 0); CloseHandle(t);

    // 先查哪个
#define TRY(name, ...) { t = 0; NTSTATUS s = mk(__VA_ARGS__); printf("order %s %08lx\n", name, s); if (t) { over(t); CloseHandle(t); } }
    HANDLE ev = CreateEventW(0, 0, 0, 0), low = OpenProcess(SYNCHRONIZE, 0, p.dwProcessId);
    TRY("bad-process", &t, THREAD_ALL_ACCESS, NULL, (HANDLE)0x7ff0, FN(shared->worker), 0, 0, 0, 0, 0, NULL)
    TRY("event", &t, THREAD_ALL_ACCESS, NULL, ev, FN(shared->worker), 0, 0, 0, 0, 0, NULL)
    TRY("null-process", &t, THREAD_ALL_ACCESS, NULL, NULL, FN(shared->worker), 0, 0, 0, 0, 0, NULL)
    TRY("null-out", NULL, THREAD_ALL_ACCESS, NULL, p.hProcess, FN(shared->worker), 0, 0, 0, 0, 0, NULL)
    TRY("null-out-bad-process", NULL, THREAD_ALL_ACCESS, NULL, (HANDLE)0x7ff0, FN(shared->worker), 0, 0, 0, 0, 0, NULL)
    TRY("null-out-low", NULL, THREAD_ALL_ACCESS, NULL, low, FN(shared->worker), 0, 0, 0, 0, 0, NULL)
    { SetLastError(0); t = CreateRemoteThread((HANDLE)0x7ff0, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), 0, 0, 0); printf("win bad-process %lu", GetLastError()); SetLastError(0); t = CreateRemoteThread(ev, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), 0, 0, 0); printf(" event %lu", GetLastError()); SetLastError(0); t = CreateRemoteThread(low, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->worker), 0, 0, 0); printf(" low %lu\n", GetLastError()); over(t); CloseHandle(t); }

    // 权限不够的句柄（问的那台机器开着 SeDebugPrivilege，所以被拒绝的进程也打得开，建线程还是不准）
    lowly("low", p.dwProcessId, SYNCHRONIZE); lowly("low", p.dwProcessId, 0x1000); lowly("low", p.dwProcessId, 0x1); lowly("low", p.dwProcessId, 0x2);
    { SECURITY_ATTRIBUTES a = { sizeof a }; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(D;;0x2;;;WD)(A;;0x1fffff;;;WD)", SDDL_REVISION_1, &a.lpSecurityDescriptor, 0); PROCESS_INFORMATION first = p; who_may = &a; p = start(0, 1); who_may = 0;
      lowly("denied", p.dwProcessId, SYNCHRONIZE); lowly("denied", p.dwProcessId, 0x1000); lowly("denied", p.dwProcessId, 0x2); remote("denied full", p.hProcess, FN(shared->worker), 0); TerminateProcess(p.hProcess, 0); WaitForSingleObject(p.hProcess, 8000); CloseHandle(p.hThread); CloseHandle(p.hProcess); p = first; }

    // 替它结束；已经结束的
    t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->quits), (void *)21, 0, &id); printf("ExitProcess %d thread %lu", t != 0, over(t)); WaitForSingleObject(p.hProcess, 8000); GetExitCodeProcess(p.hProcess, &e); printf(" process %lu\n", e); CloseHandle(t);
    ULONG64 where = shared->worker; remote("gone", p.hProcess, FN(where), 0); TRY("gone", &t, THREAD_ALL_ACCESS, NULL, p.hProcess, FN(where), 0, 0, 0, 0, 0, NULL) CloseHandle(p.hThread); CloseHandle(p.hProcess);

    // 正在退出的：收 DLL_PROCESS_DETACH 的那 1.5 秒里建
    p = start(0, 1); shared->linger = 1; { ULONG64 to = shared->worker; HANDLE q = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(shared->quits), (void *)23, 0, 0); for (int i = 0; i < 500 && !shared->leaving; i++) Sleep(10); before = shared->hits;
      SetLastError(0); id = 0; t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)FN(to), (void *)1, 0, &id); e = t ? 0 : GetLastError(); HANDLE t2 = 0; NTSTATUS s = mk(&t2, THREAD_ALL_ACCESS, NULL, p.hProcess, FN(to), (void *)1, 0, 0, 0, 0, NULL); printf("leaving %ld made %d error %lu nt %08lx", shared->leaving, t != 0, e, s);
      if (t) { printf(" exit %lu", over(t)); CloseHandle(t); } if (t2) { printf(" exit %lu", over(t2)); CloseHandle(t2); } printf(" ran %ld", shared->hits - before); WaitForSingleObject(p.hProcess, 8000); GetExitCodeProcess(p.hProcess, &e); printf(" process %lu\n", e); CloseHandle(q); CloseHandle(p.hThread); CloseHandle(p.hProcess); }

    // 还没开始跑的：先在里头建一条，再放主线程（装钩子的常这样）
    { p = start(CREATE_SUSPENDED, 0); unsigned char code[] = {
#ifdef _WIN64
        0x8d, 0x41, 0x07, 0xc3 /* lea eax,[rcx+7]; ret */
#else
        0x8b, 0x44, 0x24, 0x04, 0x83, 0xc0, 0x07, 0xc2, 0x04, 0x00 /* mov eax,[esp+4]; add eax,7; ret 4 */
#endif
      }; void *m = VirtualAllocEx(p.hProcess, 0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE); WriteProcessMemory(p.hProcess, m, code, sizeof code, NULL);
      printf("early memory %d ", m != 0); remote("thread", p.hProcess, m, (void *)35); printf("early told"); for (LONG i = 0; i < shared->n; i++) printf(" %lu%s", shared->log[i].reason, shared->log[i].id == p.dwThreadId ? " main" : ""); printf(" ready %ld\n", shared->ready);
      strcpy((char *)code, ""); char dll[] = "version.dll"; WriteProcessMemory(p.hProcess, (char *)m + 64, dll, sizeof dll, NULL); t = CreateRemoteThread(p.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)(void *)GetProcAddress(GetModuleHandleA("kernel32"), "LoadLibraryA"), (char *)m + 64, 0, 0); printf("early load %d", t != 0); e = over(t); printf(" %s\n", e ? "loaded" : "not loaded"); CloseHandle(t);
      ResumeThread(p.hThread); for (int i = 0; i < 500 && !shared->ready; i++) Sleep(10); printf("then main ready %ld\n", shared->ready); TerminateProcess(p.hProcess, 0); }

    // 结束它的主线程，也就是最后一条：跑着的、还没放它跑的
    for (int kind = 0; kind < 2; kind++) { p = start(kind ? CREATE_SUSPENDED : 0, !kind); BOOL b = TerminateThread(p.hThread, 9); DWORD w = WaitForSingleObject(p.hProcess, 5000); GetExitCodeProcess(p.hProcess, &e); printf("terminate main suspended %d made %d wait %lu process %lu thread %lu ready %ld again %d\n", kind, b, w, e, over(p.hThread), shared->ready, TerminateThread(p.hThread, 1)); TerminateProcess(p.hProcess, 0); CloseHandle(p.hThread); CloseHandle(p.hProcess); }

    // 位数不同的：cmd.exe 等着管道里的输入。64 位的开 32 位的，32 位的开 64 位的
    { char dir[MAX_PATH], path[MAX_PATH + 40]; GetWindowsDirectoryA(dir, MAX_PATH);
#ifdef _WIN64
      snprintf(path, sizeof path, "%s\\SysWOW64\\cmd.exe", dir); unsigned char code[] = { 0x8b, 0x44, 0x24, 0x04, 0x83, 0xc0, 0x07, 0xc2, 0x04, 0x00 };
#else
      snprintf(path, sizeof path, "%s\\Sysnative\\cmd.exe", dir); unsigned char code[] = { 0x8d, 0x41, 0x07, 0xc3 };
#endif
      SECURITY_ATTRIBUTES a = { sizeof a, NULL, TRUE }; HANDLE rd, wr, nul = CreateFileA("NUL", GENERIC_WRITE, 3, &a, OPEN_EXISTING, 0, 0); CreatePipe(&rd, &wr, &a, 0); SetHandleInformation(wr, HANDLE_FLAG_INHERIT, 0); STARTUPINFOA s = { sizeof s }; s.dwFlags = STARTF_USESTDHANDLES; s.hStdInput = rd; s.hStdOutput = s.hStdError = nul;
      BOOL ok = CreateProcessA(path, 0, 0, 0, 1, CREATE_NO_WINDOW, 0, 0, &s, &p); Sleep(1500); void *m = VirtualAllocEx(p.hProcess, 0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE); ok &= WriteProcessMemory(p.hProcess, m, code, sizeof code, NULL);
      printf("other bits made %d ", ok); remote("win", p.hProcess, m, (void *)35); TRY("other-bits", &t, THREAD_ALL_ACCESS, NULL, p.hProcess, m, (void *)35, 0, 0, 0, 0, NULL)
      t = 0; NTSTATUS st = mk(&t, THREAD_ALL_ACCESS, NULL, p.hProcess, m, (void *)36, 0, 0, 0, 0, NULL); printf("other bits nt %08lx", st); if (t) printf(" exit %lu", over(t)); printf("\n"); TerminateProcess(p.hProcess, 0); }
    printf("done\n"); return 0;
}
