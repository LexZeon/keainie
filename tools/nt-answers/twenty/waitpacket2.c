// SPDX-License-Identifier: MIT
// 等待完成包的边边角角，接着 waitpacket.c 问：哪些东西能等、权限、先查哪个参数、几个包和几条线程排在同一样东西上归谁、
// 信号量减几、互斥量行不行、脉冲、句柄先关掉、取消、名字和类型。
// 接口照微软公开文档（Win32 devnotes 的 NtCreate/Associate/CancelWaitCompletionPacket）。
// x86_64-w64-mingw32-gcc -O1 -static waitpacket2.c -lntdll
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
typedef NTSTATUS (NTAPI *CreateP)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS (NTAPI *AssocP)(HANDLE, HANDLE, HANDLE, void *, void *, NTSTATUS, ULONG_PTR, BOOLEAN *);
typedef NTSTATUS (NTAPI *CancelP)(HANDLE, BOOLEAN);
typedef NTSTATUS (NTAPI *RemoveP)(HANDLE, ULONG_PTR *, ULONG_PTR *, IO_STATUS_BLOCK *, LARGE_INTEGER *);
typedef NTSTATUS (NTAPI *CountP)(HANDLE, int, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *ObjectP)(HANDLE, int, void *, ULONG, ULONG *);
static CreateP mk; static AssocP as; static CancelP ca; static RemoveP rm; static CountP cn; static ObjectP qo;
static HANDLE port;
static HANDLE packet(void) { HANDLE p = 0; mk(&p, 0x1f0003, NULL); return p; }
static HANDLE new_port(void) { return CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 1); }
static HANDLE autoev(void) { return CreateEventW(0, 0, 0, 0); }
static HANDLE manual(int set) { return CreateEventW(0, 1, set, 0); }
static NTSTATUS tie(HANDLE p, HANDLE t, ULONG_PTR key) { return as(p, port, t, (void *)key, 0, 0, 0, NULL); }
// 从端口全拿出来，照次序印键
static void drain_from(HANDLE from, const char *w, DWORD ms) {
    OVERLAPPED_ENTRY e; ULONG n; int any = 0; printf("%s", w);
    for (;;) {
        n = 0; if (!GetQueuedCompletionStatusEx(from, &e, 1, &n, any ? 0 : ms, FALSE)) break;
        printf(" %llx", (ULONG64)e.lpCompletionKey); any = 1;
    }
    printf("%s\n", any ? "" : " none");
}
static void drain(const char *w, DWORD ms) { drain_from(port, w, ms); }
static DWORD state(HANDLE h) { return WaitForSingleObject(h, 0); }
static DWORD WINAPI waits(void *h) { return WaitForSingleObject(h, 3000); }
static DWORD WINAPI waits_two(void *h) { return WaitForMultipleObjects(2, h, TRUE, 3000); }
static HANDLE go; static DWORD WINAPI holds(void *h) { WaitForSingleObject(h, INFINITE); SetEvent(go); Sleep(300); ReleaseMutex(h); SetEvent(go); Sleep(200); return 0; }
static DWORD WINAPI dies(void *h) { WaitForSingleObject(h, INFINITE); SetEvent(go); Sleep(200); return 5; }
static DWORD WINAPI takes(void *arg) { DWORD n; ULONG_PTR k = 0; OVERLAPPED *o; BOOL ok = GetQueuedCompletionStatus(port, &n, &k, &o, 3000); (void)arg; return ok ? (DWORD)k : 0xBAD; }
static HANDLE start(LPTHREAD_START_ROUTINE f, void *a) { HANDLE t = CreateThread(0, 0, f, a, 0, 0); Sleep(80); return t; }
static DWORD result(HANDLE t) { DWORD r = 0; WaitForSingleObject(t, 5000); GetExitCodeThread(t, &r); CloseHandle(t); return r; }
static void kind(const char *name, HANDLE target) {
    HANDLE p = packet(); BOOLEAN sig = 9; NTSTATUS s = as(p, port, target, (void *)0x77, 0, 0, 0, &sig);
    printf("kind %s %08lx sig=%d", name, s, sig); fflush(stdout); drain("", 0); CloseHandle(p);
}
int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child")) return 3;
    HMODULE m = GetModuleHandleA("ntdll.dll");
    mk = (CreateP)GetProcAddress(m, "NtCreateWaitCompletionPacket"); as = (AssocP)GetProcAddress(m, "NtAssociateWaitCompletionPacket"); ca = (CancelP)GetProcAddress(m, "NtCancelWaitCompletionPacket");
    rm = (RemoveP)GetProcAddress(m, "NtRemoveIoCompletion"); cn = (CountP)GetProcAddress(m, "NtQueryIoCompletion"); qo = (ObjectP)GetProcAddress(m, "NtQueryObject");
    if (!mk || !as || !ca) { printf("no exports\n"); return 0; }
    port = new_port(); HANDLE p = packet(), q = packet(), r = packet(), h; BOOLEAN sig;

    // 建
    printf("create null-out %08lx\n", mk(NULL, 1, NULL));
    ACCESS_MASK masks[] = { 0, 1, 2, 3, 0x100000, 0x10000, GENERIC_ALL, GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, MAXIMUM_ALLOWED, 0x1f0001, 0xf0003, 4 };
    for (int i = 0; i < (int)(sizeof masks / sizeof *masks); i++) {
        ULONG b[14] = {0}; h = 0; NTSTATUS s = mk(&h, masks[i], NULL); qo(h, 0, b, sizeof b, NULL);
        HANDLE ev = manual(1); NTSTATUS a = as(h, port, ev, (void *)1, 0, 0, 0, NULL); drain("", 0);
        printf("access %08lx create %08lx granted %05lx assoc %08lx cancel %08lx\n", masks[i], s, b[1], a, ca(h, TRUE)); CloseHandle(h); CloseHandle(ev);
    }
    { char buf[256] = {0}; ULONG n = 0; NTSTATUS s = qo(p, 2, buf, sizeof buf, &n); printf("type %08lx %ls\n", s, ((UNICODE_STRING *)buf)->Buffer); }
    { UNICODE_STRING u; OBJECT_ATTRIBUTES o; RtlInitUnicodeString(&u, L"\\BaseNamedObjects\\kn_wcp"); InitializeObjectAttributes(&o, &u, 0, 0, 0); h = 0; HANDLE h2 = 0;
      printf("named %08lx", mk(&h, 0x1f0003, &o)); printf(" again %08lx", mk(&h2, 0x1f0003, &o)); o.Attributes = OBJ_OPENIF; printf(" openif %08lx\n", mk(&h2, 0x1f0003, &o)); CloseHandle(h); CloseHandle(h2); }
    { OBJECT_ATTRIBUTES o; DWORD f = 0; InitializeObjectAttributes(&o, NULL, OBJ_INHERIT, 0, 0); h = 0; printf("inherit %08lx", mk(&h, 0x1f0003, &o)); GetHandleInformation(h, &f); printf(" %lu\n", f); CloseHandle(h); }
    { SetLastError(0); DWORD w = WaitForSingleObject(p, 0); printf("wait packet %lx %lu\n", w, GetLastError()); }

    // 哪些东西能等
    HANDLE mu = CreateMutexW(0, 0, 0), mine = CreateMutexW(0, 1, 0), sem = CreateSemaphoreW(0, 2, 5, 0), empty = CreateSemaphoreW(0, 0, 5, 0);
    kind("mutex-free", mu); printf("mutex-free mine-now %lu\n", ReleaseMutex(mu) ? 0 : GetLastError());
    kind("mutex-mine", mine); printf("release %lu", ReleaseMutex(mine) ? 0 : GetLastError()); printf(" %lu\n", ReleaseMutex(mine) ? 0 : GetLastError());
    kind("semaphore-2", sem); { LONG was = -1; ReleaseSemaphore(sem, 1, &was); printf("semaphore was %ld\n", was); }
    kind("semaphore-0", empty); kind("job", CreateJobObjectW(0, 0)); kind("port", port); kind("packet", q);
    kind("section", CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, 0));
    HANDLE token = 0; OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &token); kind("token", token);
    HKEY key = 0; RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE", 0, KEY_READ, &key); kind("key", key);
    kind("process-self", OpenProcess(PROCESS_ALL_ACCESS, 0, GetCurrentProcessId())); kind("thread-self", OpenThread(THREAD_ALL_ACCESS, 0, GetCurrentThreadId()));
    kind("pseudo-process", GetCurrentProcess()); kind("pseudo-thread", GetCurrentThread()); kind("null", NULL); kind("invalid-4", (HANDLE)-4);
    { HANDLE rd, wr; CreatePipe(&rd, &wr, 0, 0); kind("pipe-read", rd); kind("pipe-write", wr); }
    { char me[MAX_PATH], line[MAX_PATH + 20]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi = {0}; GetModuleFileNameA(0, me, MAX_PATH); snprintf(line, sizeof line, "\"%s\" child", me);
      CreateProcessA(me, line, 0, 0, 0, CREATE_SUSPENDED, 0, 0, &si, &pi); printf("child %08lx", tie(p, pi.hProcess, 0x21)); printf(" thread %08lx", tie(q, pi.hThread, 0x22)); drain(" before", 30);
      ResumeThread(pi.hThread); WaitForSingleObject(pi.hProcess, 10000); Sleep(100); ULONG n = 0; cn(port, 0, &n, 4, NULL); printf("child gone packets %lu\n", n); drain("child keys", 10); }
    { char me[MAX_PATH], line[MAX_PATH + 20]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi = {0}; GetModuleFileNameA(0, me, MAX_PATH); snprintf(line, sizeof line, "\"%s\" child", me);
      CreateProcessA(me, line, 0, 0, 0, CREATE_SUSPENDED, 0, 0, &si, &pi); tie(q, pi.hThread, 0x24); tie(p, pi.hProcess, 0x25); ResumeThread(pi.hThread); WaitForSingleObject(pi.hProcess, 10000); Sleep(100); drain("thread tied first", 10); }
    { go = autoev(); HANDLE e = autoev(); h = CreateThread(0, 0, waits, e, 0, 0); printf("thread %08lx", tie(p, h, 0x23)); drain(" before", 30); SetEvent(e); WaitForSingleObject(h, 5000); drain("thread gone", 1000); printf("still signaled %lu\n", state(h)); }

    // 权限、先查哪个
    { HANDLE e = manual(1), low = 0, sync = 0; DuplicateHandle(GetCurrentProcess(), e, GetCurrentProcess(), &low, 2, 0, 0); DuplicateHandle(GetCurrentProcess(), e, GetCurrentProcess(), &sync, SYNCHRONIZE, 0, 0);
      printf("target no-sync %08lx", tie(p, low, 1)); drain("", 0); printf("target sync %08lx", tie(p, sync, 2)); drain("", 0);
      DWORD rights[] = { 1, 2, 3, 0x100000, 0x100001 };
      for (int i = 0; i < 5; i++) { HANDLE po = 0; DuplicateHandle(GetCurrentProcess(), port, GetCurrentProcess(), &po, rights[i], 0, 0); printf("port right %lx %08lx", rights[i], as(p, po, e, (void *)3, 0, 0, 0, NULL)); drain("", 0); CloseHandle(po); }
      HANDLE bad = (HANDLE)0x7770;
      printf("order all-bad %08lx", as(bad, bad, bad, 0, 0, 0, 0, NULL)); printf(" packet-type %08lx", as(e, bad, bad, 0, 0, 0, 0, NULL)); printf(" port-bad %08lx", as(p, bad, (HANDLE)0x7771, 0, 0, 0, 0, NULL));
      printf(" port-type %08lx", as(p, e, bad, 0, 0, 0, 0, NULL)); printf(" port-type-target-low %08lx", as(p, e, low, 0, 0, 0, 0, NULL)); printf(" target-low-port-bad %08lx\n", as(p, bad, low, 0, 0, 0, 0, NULL));
      HANDLE never = autoev(); tie(p, never, 4); printf("busy bad-target %08lx", as(p, port, bad, 0, 0, 0, 0, NULL)); printf(" bad-port %08lx", as(p, bad, e, 0, 0, 0, 0, NULL)); printf(" low-target %08lx", as(p, port, low, 0, 0, 0, 0, NULL)); printf(" port-target %08lx\n", as(p, port, port, 0, 0, 0, 0, NULL));
      printf("busy bad-sig %08lx", as(p, port, e, 0, 0, 0, 0, (BOOLEAN *)8)); printf(" cancel %08lx\n", ca(p, FALSE));
      printf("bad-sig %08lx", as(p, port, e, (void *)5, 0, 0, 0, (BOOLEAN *)8)); drain("", 0); printf("bad-sig unsignaled %08lx", as(p, port, never, (void *)6, 0, 0, 0, (BOOLEAN *)8)); SetEvent(never); drain("", 0); printf("cancel %08lx\n", ca(p, TRUE));
      printf("cancel bad %08lx type %08lx null %08lx\n", ca(bad, 0), ca(e, 0), ca(NULL, 0)); ResetEvent(never);
      as(p, port, never, 0, 0, 0, 0, NULL); printf("cancel truthy %08lx", ca(p, 2)); tie(p, e, 7); printf(" queued truthy %08lx", ca(p, 2)); drain("", 0); }

    // 几个包排在同一样上
    HANDLE ev = autoev(), man = manual(0), one = CreateSemaphoreW(0, 0, 9, 0);
    tie(p, ev, 0xa1); tie(q, ev, 0xa2); tie(r, ev, 0xa3); SetEvent(ev); drain("auto first", 100); printf("left %lu\n", state(ev)); SetEvent(ev); SetEvent(ev); drain("auto next two", 100); printf("left %lu\n", state(ev));
    tie(p, man, 0xb1); tie(q, man, 0xb2); tie(r, man, 0xb3); SetEvent(man); ResetEvent(man); drain("manual all", 100);
    tie(p, one, 0xc1); tie(q, one, 0xc2); { LONG was = -1; ReleaseSemaphore(one, 3, &was); printf("release was %ld", was); ReleaseSemaphore(one, 1, &was); printf(" left %ld\n", was); } drain("semaphore two", 100);
    while (state(one) == 0) {}
    tie(p, one, 0xc3); { LONG was = -1; printf("over %d", ReleaseSemaphore(one, 10, &was)); printf(" fits %d", ReleaseSemaphore(one, 9, &was)); printf(" was %ld", was); ReleaseSemaphore(one, 1, &was); printf(" now %ld\n", was); } drain("semaphore full", 100);
    tie(p, man, 0xd1); tie(q, man, 0xd2); PulseEvent(man); drain("pulse manual", 100); tie(p, ev, 0xd3); tie(q, ev, 0xd4); PulseEvent(ev); drain("pulse auto", 100); printf("cancel %08lx %08lx\n", ca(p, 1), ca(q, 1));
    // 和线程一起排
    h = start(waits, ev); tie(p, ev, 0xe1); SetEvent(ev); Sleep(50); drain("thread first", 50); printf("thread %lx\n", result(h)); SetEvent(ev); drain("then packet", 100);
    tie(p, ev, 0xe2); h = start(waits, ev); SetEvent(ev); drain("packet first", 100); SetEvent(ev); printf("then thread %lx", result(h)); printf(" left %lu\n", state(ev));
    { HANDLE two[2] = { ev, manual(0) }; h = start(waits_two, two); tie(p, ev, 0xe3); SetEvent(ev); drain("behind wait-all", 100); SetEvent(ev); SetEvent(two[1]); printf("wait-all %lx", result(h)); printf(" left %lu\n", state(ev)); }
    h = start(takes, 0); tie(p, ev, 0xe4); SetEvent(ev); printf("blocked taker %lx\n", result(h)); h = start(takes, 0); SetEvent(ev); tie(p, ev, 0xe5); printf("blocked taker signaled %lx\n", result(h));

    // 互斥量
    go = autoev(); { HANDLE x = CreateMutexW(0, 0, 0); h = start(holds, x); WaitForSingleObject(go, 3000); printf("mutex held %08lx", tie(p, x, 0xf1)); drain("", 30); WaitForSingleObject(go, 3000); drain("mutex released", 200); printf("mutex state %lx", state(x)); printf(" release %lu\n", ReleaseMutex(x) ? 0 : GetLastError()); result(h); printf("cancel %08lx\n", ca(p, 1)); }
    { HANDLE x = CreateMutexW(0, 0, 0); h = start(dies, x); printf("mutex dying %08lx", tie(p, x, 0xf2)); result(h); drain(" abandoned", 200); printf("mutex state %lx cancel %08lx\n", state(x), ca(p, 1)); }

    // 取消以后东西还在不在，再关联
    ResetEvent(ev); tie(p, ev, 1); ca(p, 0); SetEvent(ev); printf("after cancel left %lu\n", state(ev));
    SetEvent(ev); tie(p, ev, 2); printf("queued then cancel %08lx left %lu", ca(p, 1), state(ev)); drain("", 0);
    ResetEvent(man); tie(p, man, 3); printf("retarget %08lx", ca(p, 1)); printf(" %08lx", tie(p, ev, 4)); SetEvent(man); drain("", 20); SetEvent(ev); drain("retargeted", 100);

    // 和平常的包一个队，数目也算上
    SetEvent(man); PostQueuedCompletionStatus(port, 0, 0x51, 0); tie(p, man, 0x52); PostQueuedCompletionStatus(port, 0, 0x53, 0); tie(q, man, 0x54); { ULONG n = 0; cn(port, 0, &n, 4, NULL); printf("count %lu port %lu\n", n, state(port)); }
    printf("middle out %08lx", ca(p, 1)); { ULONG n = 0; cn(port, 0, &n, 4, NULL); printf(" count %lu", n); } drain("", 0); ResetEvent(man);
    { IO_STATUS_BLOCK io = {0}; ULONG_PTR k = 0, v = 0; LARGE_INTEGER z = {{0}}; tie(q, ev, 0); ca(q, 1); SetEvent(ev); as(q, port, ev, (void *)(ULONG_PTR)0x1122334455667788ull, (void *)(ULONG_PTR)0x99aabbccddeeff00ull, 0x80000005, (ULONG_PTR)0x123456789abcdef0ull, NULL);
      printf("raw %08lx", rm(port, &k, &v, &io, &z)); printf(" %llx %llx %lx %llx\n", (ULONG64)k, (ULONG64)v, (ULONG)io.Status, (ULONG64)io.Information); }

    // 句柄先关掉
    { HANDLE e = autoev(), e2 = 0; DuplicateHandle(GetCurrentProcess(), e, GetCurrentProcess(), &e2, 0, 0, DUPLICATE_SAME_ACCESS); tie(p, e, 0x61); CloseHandle(e); SetEvent(e2); drain("target closed", 100); CloseHandle(e2);
      e = autoev(); tie(p, e, 0x62); CloseHandle(e); printf("last target gone cancel %08lx\n", ca(p, 1));
      HANDLE x = packet(); tie(x, man, 0x63); SetEvent(man); CloseHandle(x); { ULONG n = 9; cn(port, 0, &n, 4, NULL); printf("queued packet closed count %lu", n); } drain("", 0); ResetEvent(man);
      x = packet(); HANDLE x2 = 0; DuplicateHandle(GetCurrentProcess(), x, GetCurrentProcess(), &x2, 0, 0, DUPLICATE_SAME_ACCESS); tie(x, ev, 0x64); CloseHandle(x); SetEvent(ev); drain("one of two closed", 100); CloseHandle(x2);
      x = packet(); tie(x, ev, 0x65); CloseHandle(x); SetEvent(ev); drain("waiting packet closed", 20); printf("left %lu\n", state(ev)); }
    { HANDLE po = new_port(); as(p, po, ev, (void *)0x66, 0, 0, 0, NULL); CloseHandle(po); printf("port gone again %08lx", tie(p, man, 0x67)); SetEvent(ev); printf(" left %lu", state(ev)); printf(" after %08lx", tie(p, man, 0x68)); printf(" cancel-keep %08lx", ca(p, 0)); printf(" cancel %08lx", ca(p, 1)); printf(" then %08lx\n", tie(p, man, 0x69)); ca(p, 1);
      po = new_port(); SetEvent(ev); as(p, po, ev, (void *)0x6a, 0, 0, 0, NULL); CloseHandle(po); Sleep(20); printf("queued port gone cancel-keep %08lx", ca(p, 0)); printf(" cancel %08lx", ca(p, 1)); printf(" then %08lx\n", tie(p, man, 0x6b)); ca(p, 1);
      // 一个端口的句柄关了，里头别的包也放开；等着的那个还拿着它的，端口就还在
      po = new_port(); SetEvent(ev); as(p, po, ev, (void *)0x6c, 0, 0, 0, NULL); as(q, po, ev, (void *)0x6d, 0, 0, 0, NULL); CloseHandle(po); Sleep(20); printf("held by a waiter %08lx", ca(p, 0)); printf(" %08lx", ca(q, 0)); printf(" %08lx\n", ca(p, 1)); }

    // 计时器
    { HANDLE t = CreateWaitableTimerW(0, 0, 0), tm = CreateWaitableTimerW(0, 1, 0); LARGE_INTEGER due; due.QuadPart = -300000;
      tie(p, t, 0x71); drain("timer unset", 30); SetWaitableTimer(t, &due, 20, 0, 0, 0); drain("timer set later", 1000); Sleep(60); printf("next beat %lu", state(t)); tie(p, t, 0x72); drain(" again", 1000);
      tie(p, t, 0x73); CancelWaitableTimer(t); drain("timer cancelled", 60); SetWaitableTimer(t, &due, 0, 0, 0, 0); due.QuadPart = -1; SetWaitableTimer(t, &due, 0, 0, 0, 0); drain("timer moved up", 1000);
      due.QuadPart = -200000; SetWaitableTimer(tm, &due, 0, 0, 0, 0); tie(p, tm, 0x74); tie(q, tm, 0x75); drain("timer manual", 1000); printf("still %lu", state(tm)); sig = 9; printf(" %08lx", as(p, port, tm, (void *)0x76, 0, 0, 0, &sig)); printf(" sig=%d", sig); drain("", 0);
      // 没人在端口上等：计时器到了，看计时器的拿不到，包已经在队里
      SetWaitableTimer(t, &due, 0, 0, 0, 0); tie(p, t, 0x77); Sleep(100); printf("nobody taking timer %lu", state(t)); { ULONG n = 9; cn(port, 0, &n, 4, NULL); printf(" count %lu port %lu", n, state(port)); } printf(" cancel-keep %08lx", ca(p, 0)); drain("", 0);
      SetWaitableTimer(t, &due, 0, 0, 0, 0); tie(p, t, 0x78); h = start(takes, 0); printf("blocked on timer %lx\n", result(h)); }
    printf("done\n"); return 0;
}
