// SPDX-License-Identifier: LGPL-2.1-or-later
// 线程的数据块和栈，两种位数各问一遍：接着开的线程用的是上一条还回来的数据块，里面不许留着上一条的（TLS 格子、FLS 格子、上次的错误、
// 文档「NT_TIB」的 ArbitraryUserPointer）；栈长了以后 StackLimit 跟着走，下面还是保护页；栈用完了交给处理函数时还留多少
// （文档「SetThreadStackGuarantee」），收拾好（_resetstkoflw）再用完一回；程序用得到的最高地址（文档「Memory Limits for Windows」）；
// 直接叫 NtRaiseException 的第一次机会（没有公开文档，参数照 Wine 的 include/winternl.h：记录、现场、是不是第一次机会）。
// 编：gcc -O1 threads.c（32 位的 i686-w64-mingw32-gcc）；threads-large.c 是带 -DBIG 的，只问最高地址那几行
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <malloc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("Threads/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

// 最高地址：问系统、从上往下要、再往上的查不到
static void most(void)
{
    SYSTEM_INFO s;
    MEMORYSTATUSEX m = {.dwLength = sizeof m};
    MEMORY_BASIC_INFORMATION q;
    GetSystemInfo(&s);
    GlobalMemoryStatusEx(&m);
    say("most", "%llx total=%llx", (ULONGLONG)(ULONG_PTR)s.lpMaximumApplicationAddress, m.ullTotalVirtual);
    char *top = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_NOACCESS);
    // 64 位的：底座照 Mac 的习惯从低处给，程序看得到的只有「给了、在里面」
    say(sizeof(void *) == 8 ? "info_most_top_down" : "most_top_down", "%d", (ULONGLONG)(ULONG_PTR)top >= ((ULONGLONG)(ULONG_PTR)s.lpMaximumApplicationAddress + 1) / 2);
    say("most_inside", "%d", top + 0xffff <= (char *)s.lpMaximumApplicationAddress);
    if (top) VirtualFree(top, 0, MEM_RELEASE);
    say("most_query", "%lu %lu", (DWORD)VirtualQuery(s.lpMaximumApplicationAddress, &q, sizeof q) ? 1ul : 0ul,
        (DWORD)VirtualQuery((char *)s.lpMaximumApplicationAddress + 1, &q, sizeof q) ? 1ul : 0ul);
    SetLastError(0);
    void *past = VirtualAlloc((char *)s.lpMaximumApplicationAddress + 1, 0x10000, MEM_RESERVE, PAGE_NOACCESS);
    say("most_past", "%d error=%lu", past != NULL, GetLastError());
}

#ifndef BIG
// 接着开的线程：上一条把格子都写满了才走
static DWORD slots[100], fibers[20];
static LONG dirty[5];
static DWORD WINAPI leaves_things(void *p)
{
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    (void)p;
    dirty[0] += GetLastError() != 0;
    dirty[1] += tib->ArbitraryUserPointer != NULL;
    for (int i = 0; i < 100; i++) dirty[i ? 2 : 2] += slots[i] < 64 && TlsGetValue(slots[i]) != NULL;
    for (int i = 0; i < 100; i++) dirty[3] += slots[i] >= 64 && TlsGetValue(slots[i]) != NULL;
    for (int i = 0; i < 20; i++) dirty[4] += FlsGetValue(fibers[i]) != NULL;
    for (int i = 0; i < 100; i++) TlsSetValue(slots[i], (void *)(ULONG_PTR)(0x1000 + i));
    for (int i = 0; i < 20; i++) FlsSetValue(fibers[i], (void *)(ULONG_PTR)(0x2000 + i));
    tib->ArbitraryUserPointer = (void *)0x3000;
    SetLastError(0x1234);
    return 0;
}
static void clean(void)
{
    for (int i = 0; i < 100; i++) slots[i] = TlsAlloc();
    for (int i = 0; i < 20; i++) fibers[i] = FlsAlloc(NULL);
    for (int i = 0; i < 24; i++) {
        // 一条接一条的，再两条一起的
        HANDLE t[2];
        int count = i < 16 ? 1 : 2;
        for (int j = 0; j < count; j++) t[j] = CreateThread(NULL, 0, leaves_things, NULL, 0, NULL);
        for (int j = 0; j < count; j++) WaitForSingleObject(t[j], 5000), CloseHandle(t[j]);
    }
    say("clean", "user=%ld low=%ld high=%ld fls=%ld", dirty[1], dirty[2], dirty[3], dirty[4]);
    // 真 Windows 的每条新线程一开始就不是 0（装载时留下的），多少跟着版本走
    say("info_clean_error", "%ld", dirty[0]);
    for (int i = 0; i < 100; i++) TlsFree(slots[i]);
    for (int i = 0; i < 20; i++) FlsFree(fibers[i]);
}

// 256 KB 的栈一段一段用到快到底（底座一开始就提交到离底 64 KB 的地方，ADR 0241，用得浅的看不出长没长）：StackLimit 在用到的地方下面不远，再下面是保护页
__attribute__((noinline)) static void grown(const char *name, int pages)
{
    volatile char *room = alloca((size_t)pages * 0x1000);
    for (int i = pages - 1; i >= 0; i--) room[i * 0x1000] = 1;
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    MEMORY_BASIC_INFORMATION low = {0}, below = {0}, under = {0};
    VirtualQuery(tib->StackLimit, &low, sizeof low);
    VirtualQuery((char *)tib->StackLimit - 1, &below, sizeof below);
    VirtualQuery((char *)below.BaseAddress - 1, &under, sizeof under);
    say(name, "used=%d limit=%ld state=%lx,%lx guard=%lx,%lx size=%lx", (char *)room >= (char *)tib->StackLimit,
        (long)(((ULONG_PTR)room & ~(ULONG_PTR)0xfff) - (ULONG_PTR)tib->StackLimit) / 0x1000, low.State, low.Protect, below.State, below.Protect, (DWORD)below.RegionSize);
    // 保护页下面还有没有提交着的：真 Windows 有几页，底座只预留
    printf("Threads/info_%s_under\t%lx %lx %lx\n", name, under.State, under.Protect, (DWORD)under.RegionSize);
}
static DWORD WINAPI grows(void *p)
{
    (void)p;
    grown("info_grown_0", 1);
    grown("grown_48", 48);
    grown("grown_51", 51);
    grown("grown_54", 54);
    grown("info_grown_back", 10);
    return 0;
}

// 栈用完：处理函数里看还剩多少、记录里是什么，再用掉保底的大半，换到 rescued 收拾好
static void *landing[5];
static ULONG_PTR safe;
static ULONG promised;
static DWORD depth;
static struct { DWORD code, n; ULONG_PTR info[2]; ULONG_PTR sp, here, limit, bottom; DWORD below; } seen;
__attribute__((noinline)) static void rescued(void) { __builtin_longjmp(landing, 1); }
__attribute__((noinline)) static void uses(size_t size)
{
    volatile char *room = alloca(size);
    for (size_t i = 0; i < size; i += 0x800) room[i] = 1;
}
static LONG CALLBACK overflowed(EXCEPTION_POINTERS *e)
{
    MEMORY_BASIC_INFORMATION m;
    char here;
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_STACK_OVERFLOW) return EXCEPTION_CONTINUE_SEARCH;
    seen.code = e->ExceptionRecord->ExceptionCode, seen.n = e->ExceptionRecord->NumberParameters;
    seen.info[0] = e->ExceptionRecord->ExceptionInformation[0], seen.info[1] = e->ExceptionRecord->ExceptionInformation[1];
#ifdef _WIN64
    seen.sp = e->ContextRecord->Rsp;
#else
    seen.sp = e->ContextRecord->Esp;
#endif
    VirtualQuery(&here, &m, sizeof m);
    seen.bottom = (ULONG_PTR)m.AllocationBase, seen.here = (ULONG_PTR)&here;
    seen.limit = (ULONG_PTR)((NT_TIB *)NtCurrentTeb())->StackLimit;
    if (promised > 0x3000) uses(promised - 0x3000);
#ifdef _WIN64
    e->ContextRecord->Rip = (ULONG_PTR)rescued, e->ContextRecord->Rsp = (safe & ~(ULONG_PTR)15) - 0x408;
#else
    e->ContextRecord->Eip = (ULONG_PTR)rescued, e->ContextRecord->Esp = (safe & ~(ULONG_PTR)15) - 0x404;
#endif
    return EXCEPTION_CONTINUE_EXECUTION;
}
__attribute__((noinline)) static int deeper(int n)
{
    volatile char room[0x400];
    room[0] = (char)n;
    depth++;
    return deeper(n + 1) + room[0];
}
static void bottom_of(const char *name)
{
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    MEMORY_BASIC_INFORMATION m;
    char text[300], here;
    int n = 0;
    VirtualQuery(&here, &m, sizeof m);
    ULONG_PTR bottom = (ULONG_PTR)m.AllocationBase;
    n += snprintf(text, sizeof text, "limit=%lx", (DWORD)((ULONG_PTR)tib->StackLimit - bottom));
    // 从底往上三段：多大、什么状态、什么保护
    for (ULONG_PTR at = bottom, i = 0; i < 3 && at < (ULONG_PTR)&here; i++, at = (ULONG_PTR)m.BaseAddress + m.RegionSize) {
        VirtualQuery((void *)at, &m, sizeof m);
        ULONG_PTR end = (ULONG_PTR)m.BaseAddress + m.RegionSize;
        if (end > (ULONG_PTR)&here) n += snprintf(text + n, sizeof text - n, " rest:%lx:%lx", m.State, m.Protect);
        else n += snprintf(text + n, sizeof text - n, " %lx:%lx:%lx", (DWORD)m.RegionSize, m.State, m.State == MEM_RESERVE ? 0 : m.Protect);
    }
    say(name, "%s", text);
}
static DWORD WINAPI overflows(void *p)
{
    const char *who = p;
    char name[80], here;
    ULONG had = promised;
    BOOL ok = SetThreadStackGuarantee(&had);
    ULONG now = 0;
    SetThreadStackGuarantee(&now);
    say(who, "%d had=%lx now=%lx", ok, had, now);
    safe = (ULONG_PTR)&here;
    for (int turn = 0; turn < 2; turn++) {
        memset(&seen, 0, sizeof seen);
        depth = 0;
        if (!__builtin_setjmp(landing)) deeper(0);
        snprintf(name, sizeof name, "%s_%d", who, turn);
        // 碰的是离底第几页；出错时的 sp 在那一页还是上面一页，看递归到那里时怎么对齐的
        say(name, "%08lx n=%lu %llx page=%lx limit=%lx", seen.code, seen.n, (ULONGLONG)seen.info[0], (DWORD)((seen.info[1] - seen.bottom) >> 12), (DWORD)(seen.limit - seen.bottom));
        snprintf(name, sizeof name, "info_%s_%d_room", who, turn);
        say(name, "%lx sp=%lx depth=%lu", (DWORD)(seen.here - seen.bottom), (DWORD)(seen.sp - seen.bottom), depth);
        snprintf(name, sizeof name, "%s_%d_bottom", who, turn);
        bottom_of(name);
        int reset = _resetstkoflw();
        snprintf(name, sizeof name, "%s_%d_reset", who, turn);
        say(name, "%d", reset);
        // 收拾好以后又有保护页了：放在哪、几页跟着 C 运行库走，都在 StackLimit 下面、挨着它
        MEMORY_BASIC_INFORMATION m;
        NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
        VirtualQuery((char *)tib->StackLimit - 1, &m, sizeof m);
        snprintf(name, sizeof name, "%s_%d_guarded", who, turn);
        say(name, "%lx:%lx", m.State, m.Protect);
        snprintf(name, sizeof name, "info_%s_%d_reset_bottom", who, turn);
        bottom_of(name);
    }
    return 6;
}
static void runs_out(const char *name, ULONG guarantee, SIZE_T size)
{
    DWORD exit = 0;
    promised = guarantee;
    HANDLE t = CreateThread(NULL, size, overflows, (void *)name, size ? STACK_SIZE_PARAM_IS_A_RESERVATION : 0, NULL);
    DWORD wait = WaitForSingleObject(t, 20000);
    GetExitCodeThread(t, &exit);
    char label[80];
    snprintf(label, sizeof label, "%s_done", name);
    say(label, "%lu exit=%lx", wait, exit);
    CloseHandle(t);
}

// 直接叫 NtRaiseException：处理函数看到的记录、现场是哪一份，接着跑回到给的现场那里
static LONG(WINAPI *raise_it)(EXCEPTION_RECORD *, CONTEXT *, BOOLEAN);
static int raised;
static LONG CALLBACK catches(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if ((r->ExceptionCode & 0xffff0000) != 0xe0770000) return EXCEPTION_CONTINUE_SEARCH;
    raised++;
#ifdef _WIN64
    ULONGLONG marked = e->ContextRecord->R15;
#else
    ULONGLONG marked = e->ContextRecord->Edi;
#endif
    say("direct", "%08lx flags=%lx n=%lu %llx %llx %llx last=%llx chain=%d address=%llx mark=%llx context=%lx", r->ExceptionCode, r->ExceptionFlags, r->NumberParameters,
        (ULONGLONG)r->ExceptionInformation[0], (ULONGLONG)r->ExceptionInformation[1], (ULONGLONG)r->ExceptionInformation[2], (ULONGLONG)r->ExceptionInformation[14],
        r->ExceptionRecord != NULL, (ULONGLONG)(ULONG_PTR)r->ExceptionAddress, marked, e->ContextRecord->ContextFlags & 0xf);
    return EXCEPTION_CONTINUE_EXECUTION;
}
// 经过 RaiseException 抛：没给的参数格里是什么。抛以前把栈抹成 cc，十五格一格一个字：a 是给的那个，0，p 是抹的，x 别的。
// 64 位的都是 0；32 位的不清，是栈上原来有的，只看给了的那几格
static ULONG_PTR given[20];
static LONG CALLBACK sees(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if ((r->ExceptionCode & 0xffff0000) != 0xe0780000) return EXCEPTION_CONTINUE_SEARCH;
    char cells[16] = "", name[40];
    DWORD count = r->NumberParameters > 15 ? 15 : r->NumberParameters;
    for (int i = 0; i < 15; i++) {
        ULONG_PTR v = r->ExceptionInformation[i], painted = 0;
        memset(&painted, 0xcc, sizeof painted);
        cells[i] = v == given[i] ? 'a' : !v ? '0' : v == painted ? 'p' : 'x';
    }
    snprintf(name, sizeof name, "%sraise_%lx_cells", sizeof(void *) == 8 ? "" : "info_", r->ExceptionCode & 0xffff);
    say(name, "%s", cells);
    cells[count] = 0;
    snprintf(name, sizeof name, "raise_%lx", r->ExceptionCode & 0xffff);
    say(name, "flags=%lx n=%lu %s", r->ExceptionFlags, r->NumberParameters, cells);
    return EXCEPTION_CONTINUE_EXECUTION;
}
__attribute__((noinline)) static void paint(void)
{
    volatile BYTE under[0x3000];
    for (unsigned i = 0; i < sizeof under; i++) under[i] = 0xcc;
}
static void through(void)
{
    void *h = AddVectoredExceptionHandler(1, sees);
    static const struct { DWORD flags, count, given; } calls[] = {{0, 0, 0}, {0, 0, 1}, {0, 2, 0}, {0, 1, 1}, {0, 2, 1}, {0, 14, 1}, {0, 15, 1}, {0, 16, 1}, {0x100, 1, 1}, {0x80, 1, 1}};
    for (int i = 0; i < 20; i++) given[i] = 0x7100 + i;
    for (int i = 0; i < (int)(sizeof calls / sizeof *calls); i++) {
        paint();
        RaiseException(0xe0780000 + i, calls[i].flags, calls[i].count, calls[i].given ? given : NULL);
    }
    RemoveVectoredExceptionHandler(h);
}

// NtCreateThreadEx 的标志（没有公开文档，数照 Wine 的 include/winternl.h）：2 不叫 dll 和 TLS 回调的线程通知，0x20 连装载器的线程初始化
// 都不做。数这个程序自己的 TLS 回调被叫了几回
static volatile LONG came, left;
static void NTAPI told(void *module, DWORD reason, void *reserved)
{
    (void)module, (void)reserved;
    if (reason == DLL_THREAD_ATTACH) InterlockedIncrement(&came);
    if (reason == DLL_THREAD_DETACH) InterlockedIncrement(&left);
}
__attribute__((section(".CRT$XLF"), used)) static PIMAGE_TLS_CALLBACK callback = told;
static DWORD WINAPI quiet(void *back)
{
    return (DWORD)(ULONG_PTR)back + 1;
}
static void quietly(void)
{
    typedef LONG(NTAPI * Create)(HANDLE *, DWORD, void *, HANDLE, void *, void *, ULONG, SIZE_T, SIZE_T, SIZE_T, void *);
    Create create = (Create)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtCreateThreadEx");
    static const ULONG flags[] = {0, 2, 0x20, 0};
    for (int i = 0; i < 4; i++) {
        HANDLE t = NULL;
        DWORD exit = 0;
        char name[40];
        came = left = 0;
        LONG status = create(&t, THREAD_ALL_ACCESS, NULL, GetCurrentProcess(), (void *)quiet, (void *)(ULONG_PTR)i, flags[i], 0, 0, 0, NULL);
        DWORD wait = WaitForSingleObject(t, 10000);
        GetExitCodeThread(t, &exit);
        snprintf(name, sizeof name, "quiet_%d_%lx", i, flags[i]);
        // 32 位的装载器没做过这条线程，起始函数也没轮到，退出码是乱数
        if (sizeof(void *) == 4 && flags[i] == 0x20) exit = 0;
        say(name, "%08lx %lu exit=%lu came=%ld left=%ld", status, wait, exit, came, left);
        CloseHandle(t);
    }
}
// 刚开、还没跑的进程，头一条线程带着什么：入口和进程数据块（PEB）的地址，32 位的是 32 位那一份
static void unborn(const char *self)
{
    typedef LONG(NTAPI * Query)(HANDLE, DWORD, void *, ULONG, ULONG *);
    Query query = (Query)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationProcess");
    struct { LONG_PTR status; BYTE *peb; ULONG_PTR rest[4]; } basic = {0};
    static CONTEXT c __attribute__((aligned(16)));
    char line[600];
    STARTUPINFOA s = {.cb = sizeof s};
    PROCESS_INFORMATION child;
    snprintf(line, sizeof line, "\"%s\" raise0", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &s, &child)) return;
    LONG status = query(child.hProcess, 0, &basic, sizeof basic, NULL);
    c.ContextFlags = CONTEXT_FULL;
    BOOL got = GetThreadContext(child.hThread, &c);
    // ImageBaseAddress 在两种 PEB 里都是第三个指针（文档「PEB」没写，Wine 的 include/winternl.h）
    BYTE *base = NULL;
    ReadProcessMemory(child.hProcess, basic.peb + 2 * sizeof(void *), &base, sizeof base, NULL);
    BYTE *own = (BYTE *)GetModuleHandleW(NULL);
    ULONG entry = ((IMAGE_NT_HEADERS *)(own + ((IMAGE_DOS_HEADER *)own)->e_lfanew))->OptionalHeader.AddressOfEntryPoint;
#ifdef _WIN64
    ULONG_PTR first = c.Rcx, second = c.Rdx;
#else
    ULONG_PTR first = c.Eax, second = c.Ebx;
#endif
    say("unborn", "%08lx %d peb=%d base=%d entry=%d", status, got, second == (ULONG_PTR)basic.peb, base != NULL, first == (ULONG_PTR)base + entry);
    TerminateProcess(child.hProcess, 0);
    CloseHandle(child.hThread);
    CloseHandle(child.hProcess);
}

static CONTEXT where __attribute__((aligned(16)));
__attribute__((noinline)) static void direct(DWORD code, DWORD flags, DWORD count, BOOLEAN first)
{
    static volatile int back;
    static EXCEPTION_RECORD r;
    back = 0;
    r.ExceptionCode = code, r.ExceptionFlags = flags, r.NumberParameters = count, r.ExceptionAddress = (void *)0x12345678;
    for (int i = 0; i < 15; i++) r.ExceptionInformation[i] = 0x100 + i;
    RtlCaptureContext(&where);
    if (back) return;
    back = 1;
#ifdef _WIN64
    where.R15 = 0x1515;
#else
    where.Edi = 0x1515;
#endif
    LONG status = raise_it(&r, &where, first);
    say("direct_status", "%08lx", status);
}
static void directly(const char *self)
{
    raise_it = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtRaiseException");
    void *h = AddVectoredExceptionHandler(1, catches);
    direct(0xe0770000, 0, 0, TRUE);
    direct(0xe0770002, 0, 2, TRUE);
    direct(0xe077000f, 0, 15, TRUE);
    direct(0xe0770010, 0, 16, TRUE);
    direct(0xe0770080, 0x80, 1, TRUE);
    say("direct_after", "%d", raised);
    RemoveVectoredExceptionHandler(h);
    // 第二次机会、没人接的第一次机会：进程没了，退出码是异常的代码
    for (int first = 0; first < 2; first++) {
        char line[600];
        STARTUPINFOA s = {.cb = sizeof s};
        PROCESS_INFORMATION child;
        DWORD exit = 0;
        snprintf(line, sizeof line, "\"%s\" raise%d", self, first);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &child)) continue;
        DWORD wait = WaitForSingleObject(child.hProcess, 30000);
        GetExitCodeProcess(child.hProcess, &exit);
        say(first ? "direct_nobody" : "direct_second", "%lu exit=%lx", wait, exit);
        if (wait) TerminateProcess(child.hProcess, 0);
        CloseHandle(child.hThread);
        CloseHandle(child.hProcess);
    }
}
#endif

int main(int argc, char **argv)
{
#ifdef BIG
    (void)argc, (void)argv;
    most();
#else
    if (argc > 1 && !strncmp(argv[1], "raise", 5)) {
        SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
        raise_it = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtRaiseException");
        direct(0xe0771234, 0, 0, argv[1][5] == '1');
        return 9;
    }
    most();
    clean();
    HANDLE t = CreateThread(NULL, 0x40000, grows, NULL, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    through();
    quietly();
    unborn(argv[0]);
    directly(argv[0]);
    AddVectoredExceptionHandler(1, overflowed);
    runs_out("overflow", 0, 0);
    runs_out("overflow_5000", 0x5000, 0);
    runs_out("overflow_8001", 0x8001, 0x40000);
#endif
    say("end", "ok");
    return 0;
}
