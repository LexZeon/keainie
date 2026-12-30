// SPDX-License-Identifier: MIT
// 等待完成包再接着问（waitpacket.c、waitpacket2.c 之后）：和端口、计时器一起等的几种等法，别的进程触发的，重叠读写、文件夹变动的句柄，
// 到某个时刻的计时器，好几条线程守一个端口，触发和取消一起来。
// 接口照微软公开文档（Win32 devnotes 的 NtCreate/Associate/CancelWaitCompletionPacket）。
// x86_64-w64-mingw32-gcc -O1 -static waitpacket3.c -lntdll -luser32
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
typedef NTSTATUS (NTAPI *CreateP)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS (NTAPI *AssocP)(HANDLE, HANDLE, HANDLE, void *, void *, NTSTATUS, ULONG_PTR, BOOLEAN *);
typedef NTSTATUS (NTAPI *CancelP)(HANDLE, BOOLEAN);
typedef NTSTATUS (NTAPI *ManyP)(ULONG, HANDLE *, int, BOOLEAN, LARGE_INTEGER *);
static CreateP mk; static AssocP as; static CancelP ca; static ManyP many;
static HANDLE port;
static HANDLE packet(void) { HANDLE p = 0; mk(&p, 0x1f0003, NULL); return p; }
static HANDLE new_port(void) { return CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 0); }
static NTSTATUS tie(HANDLE p, HANDLE t, ULONG_PTR key) { return as(p, port, t, (void *)key, 0, 0, 0, NULL); }
static void drain(const char *w, DWORD ms) {
    OVERLAPPED_ENTRY e; ULONG n; int any = 0; printf("%s", w);
    for (;;) { n = 0; if (!GetQueuedCompletionStatusEx(port, &e, 1, &n, any ? 0 : ms, FALSE)) break; printf(" %llx", (ULONG64)e.lpCompletionKey); any = 1; }
    printf("%s\n", any ? "" : " none"); fflush(stdout);
}
static void after(HANDLE timer, int ms, int period) { LARGE_INTEGER d; d.QuadPart = -10000LL * ms; SetWaitableTimer(timer, &d, period, 0, 0, 0); }
static void at(HANDLE timer, int ms) { FILETIME f; LARGE_INTEGER d; GetSystemTimeAsFileTime(&f); d.LowPart = f.dwLowDateTime; d.HighPart = f.dwHighDateTime; d.QuadPart += 10000LL * ms; SetWaitableTimer(timer, &d, 0, 0, 0, 0); }
static HANDLE timer(int manual) { return CreateWaitableTimerW(0, manual, 0); }
static DWORD WINAPI takes(void *arg) { DWORD n; ULONG_PTR k = 0; OVERLAPPED *o; BOOL ok = GetQueuedCompletionStatus(port, &n, &k, &o, 5000); (void)arg; return ok ? (DWORD)k : 0xBAD; }
static DWORD WINAPI waits(void *h) { return WaitForSingleObject(h, 3000); }
static DWORD result(HANDLE t) { DWORD r = 0; WaitForSingleObject(t, 8000); GetExitCodeThread(t, &r); CloseHandle(t); return r; }
static HANDLE ev, sem; static volatile LONG over, sets;
static DWORD WINAPI beats(void *x) { (void)x; for (int i = 0; i < 20000; i++) { ReleaseSemaphore(sem, 1, 0); InterlockedIncrement(&sets); } over = 1; return 0; }
// 几条线程守一个端口，取到哪个就重新设、重新关联哪个，两步的先后随便：一个都不能从此没了消息
enum { MANY = 64 };
static HANDLE each[MANY], clocks[MANY];
static void soon(int i, unsigned *seed) { LARGE_INTEGER d; *seed = *seed * 1103515245 + 12345; unsigned r = (*seed >> 16) % 1000 * 20; FILETIME f; GetSystemTimeAsFileTime(&f); d.LowPart = f.dwLowDateTime; d.HighPart = f.dwHighDateTime; d.QuadPart += r; if ((i & 3) != 3) d.QuadPart = -(LONGLONG)r - 1; SetWaitableTimer(clocks[i], &d, 0, 0, 0, 0); }
static DWORD WINAPI turns(void *x) {
    unsigned seed = (unsigned)(ULONG_PTR)x; DWORD n; ULONG_PTR k; OVERLAPPED *o;
    while (!over) { if (!GetQueuedCompletionStatus(port, &n, &k, &o, 3000) || k >= MANY) continue; seed = seed * 1103515245 + 12345; int first = seed >> 16 & 1; if (first) soon((int)k, &seed); tie(each[k], clocks[k], k); if (!first) soon((int)k, &seed); }
    return 0;
}
static int child(const char *how) {
    if (!strcmp(how, "ends")) { Sleep(100); return 3; }
    HANDLE e = OpenEventA(EVENT_ALL_ACCESS, 0, "kn_wp3_auto"), m = OpenEventA(EVENT_ALL_ACCESS, 0, "kn_wp3_manual"), s = OpenSemaphoreA(SEMAPHORE_ALL_ACCESS, 0, "kn_wp3_sem"), t = OpenWaitableTimerA(TIMER_ALL_ACCESS, 0, "kn_wp3_timer");
    HANDLE go = OpenEventA(EVENT_ALL_ACCESS, 0, "kn_wp3_go"); LARGE_INTEGER d; d.QuadPart = -100000;
    #define STEP(x) WaitForSingleObject(go, 5000); x;
    STEP(SetEvent(e)) STEP(SetEvent(m)) STEP(ReleaseSemaphore(s, 2, 0)) STEP(PulseEvent(e)) STEP(PulseEvent(m)) STEP(SetWaitableTimer(t, &d, 0, 0, 0, 0)) STEP((void)0)
    return 0;
}
static HANDLE run(const char *how) {
    char me[MAX_PATH], line[MAX_PATH + 20]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi = {0}; GetModuleFileNameA(0, me, MAX_PATH); snprintf(line, sizeof line, "\"%s\" child %s", me, how);
    CreateProcessA(me, line, 0, 0, 0, 0, 0, 0, &si, &pi); CloseHandle(pi.hThread); return pi.hProcess;
}
int main(int argc, char **argv) {
    if (argc > 2) return child(argv[2]);
    HMODULE m = GetModuleHandleA("ntdll.dll");
    mk = (CreateP)(void *)GetProcAddress(m, "NtCreateWaitCompletionPacket"); as = (AssocP)(void *)GetProcAddress(m, "NtAssociateWaitCompletionPacket"); ca = (CancelP)(void *)GetProcAddress(m, "NtCancelWaitCompletionPacket"); many = (ManyP)(void *)GetProcAddress(m, "NtWaitForMultipleObjects");
    if (!mk || !as || !ca) { printf("no exports\n"); return 0; }
    port = new_port(); HANDLE p = packet(), q = packet(), r = packet(), t = timer(0), h; ev = CreateEventW(0, 0, 0, 0); sem = CreateSemaphoreW(0, 0, 1 << 30, 0); DWORD w;

    // 端口自己拿来等，里头要来的是计时器的包
    tie(p, t, 1); after(t, 30, 0); w = WaitForSingleObject(port, 2000); printf("wait port %lx", w); drain("", 0);
    { HANDLE two[2] = { ev, port }; tie(p, t, 2); after(t, 30, 0); w = WaitForMultipleObjects(2, two, FALSE, 2000); printf("wait any %lx", w); drain("", 0);
      tie(p, t, 3); after(t, 30, 0); w = MsgWaitForMultipleObjects(1, &port, FALSE, 2000, QS_ALLINPUT); printf("message wait %lx", w); drain("", 0); }
    // 全都要的里头有完成端口：哪种都不让等，照次序一个个查
    { HANDLE full = new_port(), on = CreateEventW(0, 1, 1, 0), off = CreateEventW(0, 1, 0, 0), bad = (HANDLE)0x7770, low = 0, sec = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 64, 0); PostQueuedCompletionStatus(full, 0, 0, 0); DuplicateHandle(GetCurrentProcess(), on, GetCurrentProcess(), &low, 2, 0, 0);
      struct { const char *name; int n; HANDLE h[2]; } sets_[] = { {"empty alone", 1, {port, 0}}, {"full alone", 1, {full, 0}}, {"set, empty", 2, {on, port}}, {"set, full", 2, {on, full}}, {"full, set", 2, {full, on}}, {"unset, full", 2, {off, full}}, {"timer, full", 2, {t, full}}, {"full, bad", 2, {full, bad}}, {"full, full", 2, {full, full}}, {"full, section", 2, {full, sec}}, {"section, full", 2, {sec, full}}, {"full, no right", 2, {full, low}}, {"no right, full", 2, {low, full}} };
      for (int i = 0; i < (int)(sizeof sets_ / sizeof *sets_); i++) for (int all = 1; all >= 0; all--) { LARGE_INTEGER z = {{0}}; printf("%s %s %08lx", all ? "all" : "any", sets_[i].name, many(sets_[i].n, sets_[i].h, !all, 0, &z)); SetLastError(0); w = WaitForMultipleObjects(sets_[i].n, sets_[i].h, all, 0); printf(" %lx %lu\n", w, w == WAIT_FAILED ? GetLastError() : 0); } }
    fflush(stdout);
    // 到某个时刻的：以后的、早过了的，先睡在端口上再设
    tie(p, t, 0x11); at(t, 30); drain("at a time", 2000); tie(p, t, 0x12); at(t, -1000); drain("already past", 100);
    h = CreateThread(0, 0, takes, 0, 0, 0); Sleep(50); tie(p, t, 0x13); Sleep(20); at(t, 30); printf("set while blocked %lx\n", result(h));
    h = CreateThread(0, 0, takes, 0, 0, 0); tie(p, t, 0x14); after(t, 60000, 0); Sleep(50); after(t, 20, 0); printf("moved up while blocked %lx\n", result(h));
    // 几条线程守着，看钟的那条先走了
    { HANDLE a[4]; for (int i = 0; i < 4; i++) a[i] = CreateThread(0, 0, takes, 0, 0, 0); Sleep(50); tie(p, t, 0x15); after(t, 300, 0); Sleep(20); PostQueuedCompletionStatus(port, 0, 0x16, 0); PostQueuedCompletionStatus(port, 0, 0x16, 0); PostQueuedCompletionStatus(port, 0, 0x16, 0); DWORD sum = 0; for (int i = 0; i < 4; i++) sum += result(a[i]); printf("the watcher left %lx\n", sum); }
    // 线程等计时器，包也等计时器，先来先得
    h = CreateThread(0, 0, waits, t, 0, 0); Sleep(50); tie(p, t, 0x17); after(t, 30, 0); drain("thread before packet on a timer", 100); printf("thread %lx\n", result(h)); after(t, 10, 0); drain("then the packet", 1000);
    tie(p, t, 0x18); h = CreateThread(0, 0, waits, t, 0, 0); Sleep(50); after(t, 30, 0); drain("packet before thread on a timer", 100); after(t, 10, 0); printf("thread %lx\n", result(h));
    // 计时器的句柄关了
    { HANDLE x = timer(0); tie(p, x, 0x19); after(x, 30, 0); CloseHandle(x); drain("timer closed", 200); printf("cancel %08lx\n", ca(p, 1)); }
    // 别的进程触发的：包先排着，名字别的进程后来才打开
    { HANDLE a = CreateEventA(0, 0, 0, "kn_wp3_auto"), b = CreateEventA(0, 1, 0, "kn_wp3_manual"), s = CreateSemaphoreA(0, 0, 9, "kn_wp3_sem"), x = CreateWaitableTimerA(0, 0, "kn_wp3_timer"), go = CreateEventA(0, 0, 0, "kn_wp3_go"); LONG was = -1;
      tie(p, a, 0x21); tie(q, a, 0x22); tie(r, b, 0x23); HANDLE c = run("sets"); SetEvent(go); drain("set there, auto", 5000); SetEvent(go); drain("set there, manual", 2000); ca(q, 1); ResetEvent(b);
      tie(p, s, 0x24); tie(q, s, 0x25); tie(r, s, 0x26); SetEvent(go); Sleep(100); drain("released there", 2000); ca(p, 1); ca(q, 1); ca(r, 1); ReleaseSemaphore(s, 1, &was); printf("left %ld\n", was);
      tie(p, a, 0x27); tie(q, a, 0x28); SetEvent(go); drain("pulsed there, auto", 500); ca(p, 1); ca(q, 1); tie(p, b, 0x29); tie(q, b, 0x2a); SetEvent(go); drain("pulsed there, manual", 500); ca(p, 1); ca(q, 1);
      tie(p, x, 0x2b); SetEvent(go); drain("timer set there", 2000); ca(p, 1); SetEvent(go); WaitForSingleObject(c, 5000); CloseHandle(c); }
    { HANDLE c = run("ends"); h = CreateThread(0, 0, takes, 0, 0, 0); Sleep(20); tie(p, c, 0x2c); printf("process ends %lx\n", result(h)); CloseHandle(c); }
    // 重叠读写、文件夹变动
    { HANDLE pipe = CreateNamedPipeA("\\\\.\\pipe\\kn_wp3", PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED, 0, 1, 64, 64, 0, 0), cl = CreateFileA("\\\\.\\pipe\\kn_wp3", GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0); char b[8]; DWORD n; OVERLAPPED o = {0}; o.hEvent = CreateEventW(0, 1, 0, 0);
      BOOL ok = ReadFile(pipe, b, 4, 0, &o); printf("pending %d %lu", ok, GetLastError()); tie(p, o.hEvent, 0x31); drain("", 20); WriteFile(cl, "abcd", 4, &n, 0); drain("event of a read", 2000);
      OVERLAPPED o2 = {0}; ok = ReadFile(pipe, b, 4, 0, &o2); printf("pending %d %lu tie %08lx", ok, GetLastError(), tie(p, pipe, 0x32)); drain("", 20); WriteFile(cl, "abcd", 4, &n, 0); drain("the file itself", 2000); CloseHandle(cl); CloseHandle(pipe); }
    { char dir[MAX_PATH], f[MAX_PATH + 20]; GetTempPathA(MAX_PATH, dir); strcat(dir, "kn_wp3"); CreateDirectoryA(dir, 0); HANDLE c = FindFirstChangeNotificationA(dir, 0, FILE_NOTIFY_CHANGE_FILE_NAME); printf("tie to a folder %08lx", tie(p, c, 0x33)); drain("", 20); snprintf(f, sizeof f, "%s\\a", dir); CloseHandle(CreateFileA(f, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0)); drain("folder changed", 3000); ca(p, 1); FindCloseChangeNotification(c); DeleteFileA(f); RemoveDirectoryA(dir); }
    // 触发和关联、取消一起来：一份都不多不少
    { HANDLE x[8]; LONG got = 0, was = 0; OVERLAPPED_ENTRY e; ULONG n; for (int i = 0; i < 8; i++) x[i] = packet(); h = CreateThread(0, 0, beats, 0, 0, 0);
      for (int i = 0; !over; i++) { HANDLE y = x[i & 7]; tie(y, sem, 1); if (i % 3 == 0) ca(y, FALSE); while (GetQueuedCompletionStatusEx(port, &e, 1, &n, 0, FALSE)) got++; }
      result(h); for (int i = 0; i < 8; i++) ca(x[i], FALSE); while (GetQueuedCompletionStatusEx(port, &e, 1, &n, 0, FALSE)) got++; ReleaseSemaphore(sem, 1, &was); printf("sets %ld lost %ld\n", sets, sets - got - was); for (int i = 0; i < 8; i++) CloseHandle(x[i]); }
    { HANDLE a[4]; unsigned seed = 5; over = 0; for (int i = 0; i < MANY; i++) { each[i] = packet(); clocks[i] = timer(i & 1); soon(i, &seed); tie(each[i], clocks[i], i); }
      for (int i = 0; i < 4; i++) a[i] = CreateThread(0, 0, turns, (void *)(ULONG_PTR)(i + 1), 0, 0); Sleep(3000); over = 1; for (int i = 0; i < 4; i++) PostQueuedCompletionStatus(port, 0, MANY, 0); for (int i = 0; i < 4; i++) result(a[i]);
      Sleep(100); int in = 0; DWORD n; ULONG_PTR k; OVERLAPPED *o; while (GetQueuedCompletionStatus(port, &n, &k, &o, 500)) in += k < MANY; printf("timers lost %d\n", MANY - in); }
    printf("done\n"); return 0;
}
