/* SPDX-License-Identifier: MIT
 * 审查挑出来的几样：按进程号问别的进程的映像名字、异步读写算不算进读写计数、线程结束时排给它的调用带着的预留放不放、
 * 冲写缓冲管不管别的线程写的。只放整卷，只问 64 位。
 * 依据（文档名）：「GetProcessImageFileName」「GetProcessIoCounters」「IO_COUNTERS structure」「Synchronous and Asynchronous I/O」
 * 「QueueUserAPC」「FlushProcessWriteBuffers」。没有公开文档的参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；怎么答以真 Windows 为准。
 * 跨进程的几题：照自己的命令行再开一个自己，环境变量 KN_M4_GO 是它要等的事件；它也按进程号问开它的那个（KN_M4_PARENT）。 */
#define M4_LIST(X) \
 X(NtQuerySystemInformation, (int, void *, ULONG, ULONG *)) X(NtQueryInformationProcess, (HANDLE, int, void *, ULONG, ULONG *)) \
 X(NtAllocateReserveObject, (HANDLE *, OATTR *, int)) X(NtQueueApcThreadEx, (HANDLE, HANDLE, void *, void *, void *, void *)) \
 X(NtReadFile, (HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, LARGE_INTEGER *, ULONG *)) \
 X(NtWriteFile, (HANDLE, HANDLE, void *, void *, IOSB *, const void *, ULONG, LARGE_INTEGER *, ULONG *)) \
 X(NtFlushProcessWriteBuffers, (void))
#define X(n, a) static NTS (NTAPI *m4_##n) a;
M4_LIST(X)
#undef X
static int m4_get(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    int all = 1;
#define X(n, a) m4_##n = (void *)GetProcAddress(nt, #n); if (!m4_##n) { fprintf(stderr, "没有 %s\n", #n); all = 0; }
    M4_LIST(X)
#undef X
    return all;
}

/* —— 第 88 类：按进程号问映像的名字 —— */
static NTS m4_image(ULONG64 id, WCHAR *w, USHORT room, USTR *back)
{
    struct { ULONG64 pid; USTR n; } q = { id, { 0, room, w } };
    NTS s = m4_NtQuerySystemInformation(88, &q, 24, NULL);
    *back = q.n;
    return s;
}
static PROCESS_INFORMATION m4_spawn(HANDLE go, DWORD flags)
{
    char self[MAX_PATH], line[MAX_PATH + 80], number[30];
    STARTUPINFOA si = { .cb = sizeof(si) };
    PROCESS_INFORMATION pi = { 0 };
    snprintf(number, sizeof(number), "%llx", (unsigned long long)(ULONG_PTR)go);
    SetEnvironmentVariableA("KN_M4_GO", number);
    snprintf(number, sizeof(number), "%lx", (unsigned long)GetCurrentProcessId());
    SetEnvironmentVariableA("KN_M4_PARENT", number);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof(line), "%s", GetCommandLineA());
    CreateProcessA(self, line, NULL, NULL, TRUE, flags, NULL, NULL, &si, &pi);
    SetEnvironmentVariableA("KN_M4_GO", NULL);
    return pi;
}
/* 子进程：问开它的那个的映像名字，和自己的一样（同一个 exe）就退出 77 */
static DWORD m4_child(HANDLE go)
{
    static WCHAR mine[600], theirs[600];
    char parent[30] = "";
    USTR u;
    GetEnvironmentVariableA("KN_M4_PARENT", parent, sizeof(parent));
    NTS s = m4_image(GetCurrentProcessId(), mine, sizeof(mine), &u), t = m4_image(strtoul(parent, NULL, 16), theirs, sizeof(theirs), &u);
    WaitForSingleObject(go, 10000);
    return s || t ? (DWORD)t : wcscmp(mine, theirs) ? 0x78 : 0x77;
}
static void m4_images(void)
{
    DWORD code = 0;
    static WCHAR mine[600], theirs[600];
    SECURITY_ATTRIBUTES passed = { sizeof(passed), NULL, TRUE };
    HANDLE go = CreateEventW(&passed, TRUE, FALSE, NULL);
    USTR u, own;
    NTS s = m4_image(GetCurrentProcessId(), mine, sizeof(mine), &own);
    PROCESS_INFORMATION c = m4_spawn(go, 0);
#define M4_IMAGE(id, pid) do { memset(theirs, 0, sizeof(theirs)); s = m4_image(pid, theirs, sizeof(theirs), &u); \
        SAY(id, "%08lX same_as_mine=%d length_right=%d", CODE(s), !s && !wcscmp(theirs, mine), !s && u.Length == own.Length && u.MaximumLength == own.MaximumLength); } while (0)
    M4_IMAGE("NtQuerySystemInformation/image_by_pid_child", c.dwProcessId);
    s = m4_image(c.dwProcessId, theirs, 8, &u);
    SAY("NtQuerySystemInformation/image_by_pid_child_short", "%08lX max_right=%d", CODE(s), u.MaximumLength == own.Length + 2);
    PROCESS_INFORMATION still = m4_spawn(go, CREATE_SUSPENDED);
    M4_IMAGE("NtQuerySystemInformation/image_by_pid_child_suspended", still.dwProcessId);
    SetEvent(go);
    ResumeThread(still.hThread);
    if (WaitForSingleObject(still.hProcess, 10000)) TerminateProcess(still.hProcess, 0xdead);
    if (WaitForSingleObject(c.hProcess, 10000)) TerminateProcess(c.hProcess, 0xdead);
    GetExitCodeProcess(c.hProcess, &code);
    SAY("NtQuerySystemInformation/image_by_pid_parent", "%08lX", (unsigned long)code);
    M4_IMAGE("NtQuerySystemInformation/image_by_pid_child_ended", c.dwProcessId);
    CloseHandle(still.hProcess); CloseHandle(still.hThread);
    CloseHandle(c.hProcess); CloseHandle(c.hThread);
    CloseHandle(go);
    M4_IMAGE("NtQuerySystemInformation/image_by_thread_id", GetCurrentThreadId());
    s = m4_image(GetCurrentProcessId() + 1, theirs, sizeof(theirs), &u); printf("info_image_by_pid_plus_1\t%08lX\n", CODE(s));
}

/* —— 读写计数（NtQueryInformationProcess 第 2 类） —— */
static ULONG64 m4_before[6];
static void m4_io(ULONG64 *at) { memset(at, 0xa5, 48); m4_NtQueryInformationProcess(CUR, 2, at, 48, NULL); }
static void m4_since(const char *name)
{
    ULONG64 now[6];
    char id[120];
    m4_io(now);
    snprintf(id, sizeof(id), "NtQueryInformationProcess/%s", name);
    SAY(id, "reads=%lld,%lld writes=%lld,%lld", (long long)(now[0] - m4_before[0]), (long long)(now[3] - m4_before[3]), (long long)(now[1] - m4_before[1]), (long long)(now[4] - m4_before[4]));
}
#define M4_COUNT(name, ...) do { m4_io(m4_before); __VA_ARGS__; m4_since(name); } while (0)
static OVERLAPPED *m4_at(DWORD offset)
{
    static OVERLAPPED o;
    if (o.hEvent) CloseHandle(o.hEvent);
    memset(&o, 0, sizeof(o));
    o.Offset = offset;
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    return &o;
}
static void m4_counters(void)
{
    static char bytes[8192];
    WCHAR folder[MAX_PATH], path[MAX_PATH + 40];
    DWORD got;
    OVERLAPPED *o;
    IOSB io;
    LARGE_INTEGER at = { .QuadPart = 0 };
    GetTempPathW(MAX_PATH, folder);
    swprintf(path, MAX_PATH + 40, L"%lskn_m4_%lx.tmp", folder, (unsigned long)GetCurrentProcessId());
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    M4_COUNT("io_write_async", o = m4_at(0); WriteFile(f, bytes, 5000, NULL, o); GetOverlappedResult(f, o, &got, TRUE));
    M4_COUNT("io_read_async", o = m4_at(0); ReadFile(f, bytes, 4096, NULL, o); GetOverlappedResult(f, o, &got, TRUE));
    M4_COUNT("io_read_async_partly", o = m4_at(4096); ReadFile(f, bytes, 4096, NULL, o); GetOverlappedResult(f, o, &got, TRUE));
    M4_COUNT("io_read_async_at_end", o = m4_at(5000); ReadFile(f, bytes, 4096, NULL, o); GetOverlappedResult(f, o, &got, TRUE));
    M4_COUNT("io_read_async_none", o = m4_at(0); ReadFile(f, bytes, 0, NULL, o); GetOverlappedResult(f, o, &got, TRUE));
    HANDLE w = CreateFileW(path, GENERIC_WRITE | DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    M4_COUNT("io_write", WriteFile(w, bytes, 6000, &got, NULL));
    M4_COUNT("io_write_none", WriteFile(w, bytes, 0, &got, NULL));
    /* 没读成的 */
    M4_COUNT("io_read_write_only", m4_NtReadFile(w, NULL, NULL, NULL, &io, bytes, 16, &at, NULL));
    M4_COUNT("io_read_bad_handle", m4_NtReadFile((HANDLE)0x7ffc, NULL, NULL, NULL, &io, bytes, 16, &at, NULL));
    M4_COUNT("io_read_null_buffer", m4_NtReadFile(f, NULL, NULL, NULL, &io, NULL, 16, &at, NULL));
    M4_COUNT("io_read_negative", at.QuadPart = -9; m4_NtReadFile(f, NULL, NULL, NULL, &io, bytes, 16, &at, NULL));
    CloseHandle(w);
    HANDLE r = CreateFileW(path, GENERIC_READ | DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    M4_COUNT("io_read_partly", ReadFile(r, bytes, 8192, &got, NULL));
    M4_COUNT("io_read_at_end", ReadFile(r, bytes, 8192, &got, NULL));
    M4_COUNT("io_write_read_only", at.QuadPart = 0; m4_NtWriteFile(r, NULL, NULL, NULL, &io, bytes, 16, &at, NULL));
    CloseHandle(r);
    CloseHandle(f);
    /* 管道：读的时候还没有东西，后来才读完 */
    swprintf(path, MAX_PATH, L"\\\\.\\pipe\\kn_m4_%lx", (unsigned long)GetCurrentProcessId());
    HANDLE server = CreateNamedPipeW(path, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0, NULL);
    HANDLE client = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    M4_COUNT("io_pipe_read_waiting", o = m4_at(0); ReadFile(server, bytes, 100, NULL, o));
    M4_COUNT("io_pipe_read_done", WriteFile(client, bytes, 10, &got, NULL); GetOverlappedResult(server, o, &got, TRUE));
    M4_COUNT("io_pipe_read_now", WriteFile(client, bytes, 20, &got, NULL); o = m4_at(0); ReadFile(server, bytes, 100, NULL, o); GetOverlappedResult(server, o, &got, TRUE));
    M4_COUNT("io_pipe_write_async", o = m4_at(0); WriteFile(server, bytes, 30, NULL, o); GetOverlappedResult(server, o, &got, TRUE));
    M4_COUNT("io_pipe_read", ReadFile(client, bytes, 100, &got, NULL));
    /* 挂着的读没给事件：等管道自己的句柄；只有这一条线程，一直等也等得到 */
    { OVERLAPPED bare = { 0 }; DWORD first = WaitForSingleObject(server, 0); BOOL now = ReadFile(server, bytes, 100, NULL, &bare); DWORD error = GetLastError(), waiting = WaitForSingleObject(server, 0); WriteFile(client, bytes, 40, &got, NULL); got = 0; BOOL done = GetOverlappedResult(server, &bare, &got, TRUE);
      printf("info_pipe_handle_before\t%lx\n", (unsigned long)first);
      SAY("NtReadFile/pipe_later_no_event", "now=%d,%lu waiting=%lx done=%d,%lu after=%lx", now, now ? 0 : (unsigned long)error, (unsigned long)waiting, done, (unsigned long)got, (unsigned long)WaitForSingleObject(server, 0)); }
    CloseHandle(server);
    M4_COUNT("io_pipe_read_broken", ReadFile(client, bytes, 100, &got, NULL));
    CloseHandle(client);
}
/* 套接字当文件读写 */
static void m4_sockets(void)
{
    static char bytes[256];
    typedef UINT_PTR SK;
    struct { SHORT family; USHORT port; ULONG address; char zero[8]; } name = { 2, 0, 0x0100007f, { 0 } };
    int length = sizeof(name);
    DWORD got;
    OVERLAPPED *o;
    HMODULE ws = LoadLibraryW(L"ws2_32.dll");
#define WS(ret, n, a) ret (WINAPI *n##_) a = (void *)GetProcAddress(ws, #n)
    WS(int, WSAStartup, (WORD, void *)); WS(SK, socket, (int, int, int)); WS(int, bind, (SK, void *, int)); WS(int, listen, (SK, int)); WS(int, getsockname, (SK, void *, int *));
    WS(int, connect, (SK, void *, int)); WS(SK, accept, (SK, void *, int *)); WS(int, send, (SK, const char *, int, int)); WS(int, recv, (SK, char *, int, int)); WS(int, closesocket, (SK));
#undef WS
    if (!WSAStartup_ || WSAStartup_(0x202, bytes)) return;
    SK l = socket_(2, 1, 6), a = socket_(2, 1, 6), b;
    bind_(l, &name, sizeof(name)); listen_(l, 1); getsockname_(l, &name, &length);
    connect_(a, &name, sizeof(name)); b = accept_(l, NULL, NULL);
    M4_COUNT("io_socket_send_recv", send_(a, bytes, 10, 0); recv_(b, bytes, 100, 0));
    M4_COUNT("io_socket_read_waiting", o = m4_at(0); ReadFile((HANDLE)b, bytes, 100, NULL, o));
    M4_COUNT("io_socket_read_done", send_(a, bytes, 20, 0); GetOverlappedResult((HANDLE)b, o, &got, TRUE));
    M4_COUNT("io_socket_write", o = m4_at(0); WriteFile((HANDLE)a, bytes, 30, NULL, o); GetOverlappedResult((HANDLE)a, o, &got, TRUE));
    M4_COUNT("io_socket_read_now", Sleep(50); o = m4_at(0); ReadFile((HANDLE)b, bytes, 100, NULL, o); GetOverlappedResult((HANDLE)b, o, &got, TRUE));
    closesocket_(a); closesocket_(b); closesocket_(l);
}

/* —— 线程结束时，排给它的调用带着的预留 —— */
static volatile LONG m4_ran;
static void NTAPI m4_apc(void *a, void *b, void *c) { (void)a; (void)b; (void)c; InterlockedIncrement(&m4_ran); }
static DWORD WINAPI m4_rest(void *go) { WaitForSingleObject(go, INFINITE); return 7; }
static void m4_reserves(void)
{
    HANDLE go = CreateEventW(NULL, TRUE, FALSE, NULL), never = CreateEventW(NULL, TRUE, FALSE, NULL), r = NULL;
    HANDLE one = CreateThread(NULL, 0, m4_rest, go, 0, NULL), two = CreateThread(NULL, 0, m4_rest, never, 0, NULL), three = CreateThread(NULL, 0, m4_rest, never, 0, NULL);
    NTS s, again, after;
    Sleep(50);
    m4_NtAllocateReserveObject(&r, NULL, 0);
    s = m4_NtQueueApcThreadEx(one, r, m4_apc, 0, 0, 0);
    again = m4_NtQueueApcThreadEx(two, r, m4_apc, 0, 0, 0);
    SetEvent(go);
    WaitForSingleObject(one, INFINITE);
    /* 那条线程没有再能被叫醒地等就结束了，它的句柄还开着 */
    after = m4_NtQueueApcThreadEx(two, r, m4_apc, 0, 0, 0);
    SAY("NtQueueApcThreadEx/reserve_thread_ended", "%08lX busy=%08lX after=%08lX ran=%ld", CODE(s), CODE(again), CODE(after), m4_ran);
    s = m4_NtQueueApcThreadEx(three, r, m4_apc, 0, 0, 0);
    if (TerminateThread(two, 1)) WaitForSingleObject(two, 10000);
    after = m4_NtQueueApcThreadEx(three, r, m4_apc, 0, 0, 0);
    printf("info_reserve_thread_killed\tbusy=%08lX after=%08lX\n", CODE(s), CODE(after));
    /* 排给已经结束的：不收，预留也不占着 */
    HANDLE r2 = NULL;
    m4_NtAllocateReserveObject(&r2, NULL, 0);
    s = m4_NtQueueApcThreadEx(one, r2, m4_apc, 0, 0, 0);
    after = m4_NtQueueApcThreadEx(three, r2, m4_apc, 0, 0, 0);
    SAY("NtQueueApcThreadEx/reserve_to_ended", "%08lX after=%08lX", CODE(s), CODE(after));
    /* 排给已经结束的，预留正占着：先说哪样 */
    s = m4_NtQueueApcThreadEx(one, r2, m4_apc, 0, 0, 0);
    SAY("NtQueueApcThreadEx/busy_reserve_to_ended", "%08lX", CODE(s));
    SetEvent(never);
    WaitForSingleObject(three, INFINITE);
    CloseHandle(one); CloseHandle(two); CloseHandle(three); CloseHandle(r); CloseHandle(r2); CloseHandle(go); CloseHandle(never);
}

/* —— 冲写缓冲：一边只写、不冲、接着读，另一边写了以后叫系统冲一下再读。两边都没看见对方写的，就是没冲着别的处理器 —— */
#define M4_ROUNDS 20000
static struct { volatile LONG v; char apart[124]; } m4_line[6]; /* 开始、快的写的、慢的写的、快的读到的、快的好了、停 */
static DWORD WINAPI m4_fast(void *unused)
{
    (void)unused;
    for (LONG round = 1;; round++) {
        while (m4_line[0].v != round) if (m4_line[5].v) return 0;
        m4_line[1].v = round;
        __asm__ __volatile__("" ::: "memory");
        LONG saw = m4_line[2].v;
        m4_line[3].v = saw;
        m4_line[4].v = round;
    }
}
static int m4_missed(int flush)
{
    int missed = 0;
    memset((void *)m4_line, 0, sizeof(m4_line));
    HANDLE t = CreateThread(NULL, 0, m4_fast, NULL, 0, NULL);
    for (LONG round = 1; round <= M4_ROUNDS; round++) {
        m4_line[0].v = round;
        for (volatile int i = 0; i < (round & 63); i++) { }
        m4_line[2].v = round;
        __asm__ __volatile__("" ::: "memory");
        if (flush) m4_NtFlushProcessWriteBuffers();
        LONG saw = m4_line[1].v;
        while (m4_line[4].v != round) { }
        if (saw != round && m4_line[3].v != round) missed++;
    }
    m4_line[5].v = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return missed;
}
static void m4_barriers(void)
{
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    if (si.dwNumberOfProcessors < 2) return;
    printf("info_no_flush\tmissed=%d\n", m4_missed(0));
    SAY("NtFlushProcessWriteBuffers/other_threads", "missed=%d", m4_missed(1));
}
static void q_misc4(void)
{
    char go[30];
    if (sizeof(void *) != 8 || !m4_get()) return;
    if (GetEnvironmentVariableA("KN_M4_GO", go, sizeof(go))) {
        ExitProcess(m4_child((HANDLE)(ULONG_PTR)strtoull(go, NULL, 16)));
    }
    m4_images();
    m4_counters();
    m4_sockets();
    m4_reserves();
    m4_barriers();
}
