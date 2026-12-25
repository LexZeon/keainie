// SPDX-License-Identifier: LGPL-2.1-or-later
// bits.c 没问到的几处，两种位数各问一遍（故意弄坏底座时没有哪道题看得出来的）：停在自己代码里的线程，取、换寄存器；自己的浮点和段；
// 线程的栈在哪；线程局部存储的格子换了人，别的线程那一格也清掉；程序自己抛的异常；自己线程的窗口收带结构的消息；WM_MDICREATE
// 带的两个字符串；群发带指针的；读写做完先写结果再触发事件；别的进程发来带结构的消息不越收越占地方。只用公开文档里有的调用。
// 编：gcc -O1 narrow.c -lgdi32 -luser32（32 位的 i686-w64-mingw32-gcc）
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("Narrow/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

#ifdef __i386__
#define NAME(n) "_" #n
#define AT(n) "_" #n
#define REG(c, r) (c).E##r
static M128A *xmm_of(CONTEXT *c) { return (M128A *)(c->ExtendedRegisters + 0xa0); }
static DWORD *mxcsr_of(CONTEXT *c) { return (DWORD *)(c->ExtendedRegisters + 0x18); }
#define ALL_OF_IT (CONTEXT_FULL | CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS)
#define CONTROL_WORD(c) ((c).FloatSave.ControlWord & 0xffff)
#else
#define NAME(n) #n
#define AT(n) #n "(%%rip)"
#define REG(c, r) (c).R##r
static M128A *xmm_of(CONTEXT *c) { return c->FltSave.XmmRegisters; }
static DWORD *mxcsr_of(CONTEXT *c) { return &c->MxCsr; }
#define ALL_OF_IT (CONTEXT_FULL | CONTEXT_SEGMENTS)
#define CONTROL_WORD(c) ((c).FltSave.ControlWord)
#endif

// 停在自己代码里的线程：寄存器各放一个数，转圈等别人把 ecx 改成 0x99
ULONGLONG spin_in[2] __attribute__((aligned(16))) = {0x1111, 0x2222}, spin_xmm[2] __attribute__((aligned(16)));
DWORD spin_out[6];
volatile DWORD spin_up;
extern char spin_from[], spin_to[];
__attribute__((noinline, target("sse2"))) static DWORD WINAPI spin(void *p)
{
    (void)p;
    __asm__ volatile("movaps " AT(spin_in) ", %%xmm1\n movl $0x10, %%eax\n movl $0x20, %%ebx\n movl $0x30, %%ecx\n movl $0x40, %%edx\n"
                     "movl $0x50, %%esi\n movl $0x60, %%edi\n movl $1, " AT(spin_up) "\n .globl " NAME(spin_from) "\n .globl " NAME(spin_to) "\n"
                     NAME(spin_from) ": cmpl $0x99, %%ecx\n jne " NAME(spin_from) "\n" NAME(spin_to) ":\n"
                     "movl %%eax, " AT(spin_out) "\n movl %%ebx, 4+" AT(spin_out) "\n movl %%ecx, 8+" AT(spin_out) "\n movl %%edx, 12+" AT(spin_out) "\n"
                     "movl %%esi, 16+" AT(spin_out) "\n movl %%edi, 20+" AT(spin_out) "\n movaps %%xmm1, " AT(spin_xmm) "\n"
                     : : : "eax", "ebx", "ecx", "edx", "esi", "edi", "xmm1", "memory", "cc");
    return 3;
}
static void stopped(void)
{
    static CONTEXT c __attribute__((aligned(16)));
    HANDLE t = CreateThread(NULL, 0, spin, NULL, 0, NULL);
    while (!spin_up) Sleep(1);
    Sleep(20);
    DWORD count = SuspendThread(t), exit = 0;
    c.ContextFlags = ALL_OF_IT;
    BOOL got = GetThreadContext(t, &c);
    char *pc = (char *)(ULONG_PTR)REG(c, ip);
    MEMORY_BASIC_INFORMATION m = {0};
    VirtualQuery((void *)(ULONG_PTR)REG(c, sp), &m, sizeof m);
    say("stopped", "%lu %d ax=%x bx=%x cx=%x dx=%x si=%x di=%x pc=%d sp=%d xmm=%llx,%llx", count, got, (int)REG(c, ax), (int)REG(c, bx), (int)REG(c, cx),
        (int)REG(c, dx), (int)REG(c, si), (int)REG(c, di), pc >= spin_from && pc < spin_to, m.State == MEM_COMMIT, xmm_of(&c)[1].Low, (ULONGLONG)xmm_of(&c)[1].High);
    REG(c, cx) = 0x99;
    REG(c, dx) = 0x4321;
    xmm_of(&c)[1].Low = 0x3333;
    BOOL set = SetThreadContext(t, &c);
    // 换了还停着的，再取是换过的
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_INTEGER;
    BOOL again = GetThreadContext(t, &c);
    say("stopped_set", "%d %d cx=%x dx=%x", set, again, (int)REG(c, cx), (int)REG(c, dx));
    ResumeThread(t);
    DWORD wait = WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &exit);
    say("stopped_after", "%lu exit=%lu %lx %lx %lx %lx %lx %lx xmm=%llx,%llx", wait, exit, spin_out[0], spin_out[1], spin_out[2], spin_out[3], spin_out[4],
        spin_out[5], spin_xmm[0], spin_xmm[1]);
    if (wait) TerminateThread(t, 0);
    CloseHandle(t);
}

// 取自己的：控制字、MXCSR 是自己刚设的，段不是 0
static void own_context(void)
{
    static CONTEXT c __attribute__((aligned(16)));
    unsigned short control = 0x7f;
    DWORD mxcsr = 0x1fa0, normal = 0x1f80;
    c.ContextFlags = ALL_OF_IT | CONTEXT_SEGMENTS;
    __asm__ volatile("fninit\n fldcw %0\n ldmxcsr %1" : : "m"(control), "m"(mxcsr));
    BOOL got = GetThreadContext(GetCurrentThread(), &c);
    __asm__ volatile("fninit\n ldmxcsr %0" : : "m"(normal));
    unsigned short cs, ds, fs;
    __asm__("movw %%cs, %0\n movw %%ds, %1\n movw %%fs, %2" : "=r"(cs), "=r"(ds), "=r"(fs));
    say("own", "%d cw=%x mxcsr=%lx cs=%d ss=%d fs=%d", got, (int)CONTROL_WORD(c), *mxcsr_of(&c), c.SegCs == cs, c.SegSs != 0, c.SegFs == fs);
#ifdef __i386__
    // 32 位的数据段都是同一个
    say("own_segments", "ds=%d es=%d gs=%d", c.SegDs == ds, c.SegEs == c.SegDs, c.SegGs != 0);
#else
    say("own_segments", "%d", ds == 0 || c.SegDs == ds);
#endif
}

// 文档「NT_TIB」：栈底、提交到哪、自己；32 位的异常链表最后是 -1
static DWORD WINAPI stack_of(void *p)
{
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    MEMORY_BASIC_INFORMATION low = {0}, below = {0};
    char here;
    VirtualQuery(tib->StackLimit, &low, sizeof low);
    VirtualQuery((char *)tib->StackLimit - 1, &below, sizeof below);
    say((const char *)p, "self=%d inside=%d limit=%lx %d below=%d same=%d", tib->Self == tib, &here > (char *)tib->StackLimit && &here < (char *)tib->StackBase,
        low.State, low.Protect == PAGE_READWRITE, (below.Protect & PAGE_GUARD) != 0 || below.State == MEM_RESERVE, low.AllocationBase == below.AllocationBase);
#ifdef __i386__
    DWORD *frame = (DWORD *)tib->ExceptionList;
    int count = 0;
    while (frame != (DWORD *)-1 && frame && count < 100) frame = (DWORD *)*frame, count++;
    say("chain_ends", "%d some=%d", frame == (DWORD *)-1, count > 0);
#endif
    return 0;
}

// 别的线程的格子：主线程还了又要到同一格，它那一格是 0
static DWORD tls_low, tls_high;
static HANDLE tls_set, tls_look;
static DWORD WINAPI tls_other(void *p)
{
    (void)p;
    TlsSetValue(tls_low, (void *)0x55);
    TlsSetValue(tls_high, (void *)0x66);
    SetEvent(tls_set);
    WaitForSingleObject(tls_look, 5000);
    say("tls_other", "%x %x", (int)(ULONG_PTR)TlsGetValue(tls_low), (int)(ULONG_PTR)TlsGetValue(tls_high));
    return 0;
}
static void tls(void)
{
    DWORD all[100];
    int same = 0;
    for (int i = 0; i < 100; i++) all[i] = TlsAlloc();
    tls_low = all[0], tls_high = all[99];
    say("tls_where", "%d %d", tls_low < 64, tls_high >= 64 && tls_high != TLS_OUT_OF_INDEXES);
    TlsSetValue(tls_low, (void *)0x77);
    TlsSetValue(tls_high, (void *)0x88);
    tls_set = CreateEventW(NULL, FALSE, FALSE, NULL), tls_look = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, tls_other, NULL, 0, NULL);
    WaitForSingleObject(tls_set, 5000);
    for (int i = 0; i < 100; i++) TlsFree(all[i]);
    for (int i = 0; i < 100; i++) {
        DWORD now = TlsAlloc();
        same += now == tls_low || now == tls_high;
        all[i] = now;
    }
    say("tls_own", "same=%d %x %x", same, (int)(ULONG_PTR)TlsGetValue(tls_low), (int)(ULONG_PTR)TlsGetValue(tls_high));
    SetEvent(tls_look);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    for (int i = 0; i < 100; i++) TlsFree(all[i]);
}

// 程序自己抛的异常：处理函数看到代码、标志、参数，接着跑
static LONG CALLBACK catches(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != 0xe0001234 && r->ExceptionCode != 0xe0005678) return EXCEPTION_CONTINUE_SEARCH;
    say("raised", "%08lx flags=%lx n=%lu %x %x address=%d", r->ExceptionCode, r->ExceptionFlags, r->NumberParameters, (int)r->ExceptionInformation[0],
        (int)r->ExceptionInformation[1], r->ExceptionAddress != NULL);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void raises(void)
{
    ULONG_PTR arguments[2] = {0x11, 0x22};
    void *h = AddVectoredExceptionHandler(1, catches);
    volatile int kept = 5;
    RaiseException(0xe0001234, 0, 2, arguments);
    RaiseException(0xe0005678, 0, 0, NULL);
    say("raised_after", "%d", kept);
    RemoveVectoredExceptionHandler(h);
}

// 窗口过程：打出收到的，再改掉几项
static const char *from = "";
static LRESULT CALLBACK proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam)
{
    char name[80];
    if (message == WM_APP) {
        from = lparam == 1 ? "own" : lparam == 2 ? "thread" : "process";
        return 1;
    }
    if (message == WM_CLOSE) {
        PostQuitMessage(0);
        return 0;
    }
    if (!*from) return DefWindowProcW(hwnd, message, wparam, lparam);
    switch (message) {
    case WM_MEASUREITEM: {
        MEASUREITEMSTRUCT *m = (void *)lparam;
        m->itemWidth += 7;
        return 5;
    }
    case WM_WINDOWPOSCHANGING: {
        WINDOWPOS *p = (void *)lparam;
        p->x += 90;
        return 9;
    }
    case WM_NCCALCSIZE: {
        NCCALCSIZE_PARAMS *n = (void *)lparam;
        n->rgrc[0].left += 3;
        n->lppos->x = 55;
        return 0;
    }
    case WM_NEXTMENU: {
        MDINEXTMENU *n = (void *)lparam;
        sprintf(name, "%s_next_got", from);
        say(name, "%x %x %x", (int)(ULONG_PTR)n->hmenuIn, (int)(ULONG_PTR)n->hmenuNext, n->hwndNext == hwnd);
        n->hmenuNext = (HMENU)(ULONG_PTR)0x321;
        return 12;
    }
    case WM_COPYDATA: {
        COPYDATASTRUCT *c = (void *)lparam;
        sprintf(name, "%s_copy_got", from);
        say(name, "%x %lu %.20s", (int)c->dwData, c->cbData, (char *)c->lpData);
        return ((char *)c->lpData)[c->cbData - 2];
    }
    case WM_HELP: {
        HELPINFO *h = (void *)lparam;
        sprintf(name, "%s_help_got", from);
        say(name, "%d %d %x %x %ld,%ld", h->iContextType, h->iCtrlId, h->hItemHandle == hwnd, (int)h->dwContextId, h->MousePos.x, h->MousePos.y);
        return 13;
    }
    case WM_GETDLGCODE: {
        MSG *m = (void *)lparam;
        sprintf(name, "%s_code_got", from);
        if (m) say(name, "%d %x %x %x %lx %ld,%ld", m->hwnd == hwnd, m->message, (int)m->wParam, (int)m->lParam, m->time, m->pt.x, m->pt.y);
        else say(name, "没有");
        return 14;
    }
    case WM_APP + 2: { // 自己这个进程用着几块内存
        MEMORY_BASIC_INFORMATION m;
        int count = 0;
        for (char *at = NULL; VirtualQuery(at, &m, sizeof m); at = (char *)m.BaseAddress + m.RegionSize) count += m.State != MEM_FREE;
        return count;
    }
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}
static HWND make(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieNarrow";
    RegisterClassW(&c);
    return CreateWindowExW(0, c.lpszClassName, L"narrow", WS_OVERLAPPEDWINDOW, 10, 10, 200, 100, NULL, NULL, c.hInstance, NULL);
}
static void messages(HWND to, const char *who, int kind)
{
    char name[80];
    SendMessageW(to, WM_APP, 0, kind);
#define SAY(what) (sprintf(name, "%s_%s", who, what), name)
    MEASUREITEMSTRUCT measure = {ODT_MENU, 1, 2, 3, 4, 0x55667788};
    LRESULT r = SendMessageW(to, WM_MEASUREITEM, 0x11, (LPARAM)&measure);
    say(SAY("measure"), "%Id %x", r, measure.itemWidth);
    r = SendMessageA(to, WM_MEASUREITEM, 0x11, (LPARAM)&measure);
    say(SAY("measure_a"), "%Id %x", r, measure.itemWidth);
    WINDOWPOS pos = {to, NULL, 1, 2, 3, 4, SWP_NOACTIVATE};
    r = SendMessageW(to, WM_WINDOWPOSCHANGING, 0, (LPARAM)&pos);
    say(SAY("pos"), "%Id %d", r, pos.x);
    NCCALCSIZE_PARAMS calc = {{{1, 2, 3, 4}, {5, 6, 7, 8}, {9, 10, 11, 12}}, &pos};
    r = SendMessageW(to, WM_NCCALCSIZE, TRUE, (LPARAM)&calc);
    say(SAY("calc"), "%Id %ld %d", r, calc.rgrc[0].left, pos.x);
    MDINEXTMENU next = {(HMENU)(ULONG_PTR)0x12, (HMENU)(ULONG_PTR)0x34, to};
    r = SendMessageW(to, WM_NEXTMENU, 0x25, (LPARAM)&next);
    say(SAY("next"), "%Id %x", r, (int)(ULONG_PTR)next.hmenuNext);
    HELPINFO help = {sizeof(HELPINFO), HELPINFO_WINDOW, 6, to, 0x77, {8, 9}};
    say(SAY("help"), "%Id", SendMessageW(to, WM_HELP, 0, (LPARAM)&help));
    MSG key = {to, WM_KEYDOWN, 0x41, 0x1e0001, 5, {6, 7}};
    say(SAY("code"), "%Id", SendMessageW(to, WM_GETDLGCODE, 0x41, (LPARAM)&key));
    say(SAY("code_none"), "%Id", SendMessageW(to, WM_GETDLGCODE, 0x41, 0));
    // 不长的接在后面带去，长的照原来的地方读：两种都要看得到最后一个字
    static char big[5000];
    memset(big, 'b', sizeof big - 2);
    big[sizeof big - 2] = 'z';
    COPYDATASTRUCT small = {0x42, 6, "hellq"}, large = {0x43, sizeof big, big};
    say(SAY("copy"), "%Id", SendMessageW(to, WM_COPYDATA, 0, (LPARAM)&small));
    say(SAY("copy_large"), "%Id", SendMessageW(to, WM_COPYDATA, 0, (LPARAM)&large));
    // 一样的消息收了好多遍，占的地方不跟着长
    int before = (int)SendMessageW(to, WM_APP + 2, 0, 0);
    for (int i = 0; i < 300; i++) SendMessageW(to, WM_MEASUREITEM, 0x11, (LPARAM)&measure);
    int after = (int)SendMessageW(to, WM_APP + 2, 0, 0);
    say(SAY("regions"), "%d", after - before < 100);
}
static HWND window;
static HANDLE ready;
static DWORD WINAPI owner(void *p)
{
    MSG m;
    (void)p;
    window = make();
    SetEvent(ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    DestroyWindow(window);
    return 0;
}

// WM_MDICREATE：结构里有类名、标题两个字符串，宽的窄的各一遍；从自己线程、别的线程各发一遍
static HWND client;
static LRESULT CALLBACK document(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam)
{
    if (message == WM_CREATE) {
        CREATESTRUCTW *c = (void *)lparam;
        MDICREATESTRUCTW *m = c->lpCreateParams;
        say("mdi_made", "%ls title=%x,%x,%x %d,%d %d,%d param=%x", c->lpszClass > (WCHAR *)0xffff ? c->lpszClass : L"-", c->lpszName[0], c->lpszName[1],
            c->lpszName[2], m->x, m->y, m->cx, m->cy, (int)m->lParam);
    }
    return DefMDIChildProcW(hwnd, message, wparam, lparam);
}
static DWORD WINAPI documents(void *p)
{
    char name[80];
    WCHAR title[60], class[60];
    MDICREATESTRUCTW wide = {L"KeainieDocument", L"w\x5bbd", GetModuleHandleW(NULL), 1, 2, 130, 140, 0, 0x77};
    MDICREATESTRUCTA thin = {"KeainieDocument", "thin", GetModuleHandleW(NULL), 3, 4, 150, 160, 0, 0x88};
    for (int i = 0; i < 2; i++) {
        HWND made = (HWND)(i ? SendMessageA(client, WM_MDICREATE, 0, (LPARAM)&thin) : SendMessageW(client, WM_MDICREATE, 0, (LPARAM)&wide));
        *title = *class = 0;
        GetWindowTextW(made, title, 60);
        GetClassNameW(made, class, 60);
        // 不是英文的按码说，不靠控制台的代码页
        sprintf(name, "mdi_%s_%d", (const char *)p, i);
        say(name, "%d title=%x,%x,%x class=%ls child=%d", made != NULL, title[0], title[1], title[2], class, GetParent(made) == client);
        SendMessageW(client, WM_MDIDESTROY, (WPARAM)made, 0);
    }
    return 0;
}
static void mdi(void)
{
    WNDCLASSW c = {0};
    CLIENTCREATESTRUCT first = {NULL, 100};
    MSG m;
    c.lpfnWndProc = document;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieDocument";
    RegisterClassW(&c);
    HWND frame = CreateWindowExW(0, L"STATIC", L"frame", WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, NULL, NULL, c.hInstance, NULL);
    client = CreateWindowExW(0, L"MDICLIENT", NULL, WS_CHILD | WS_CLIPCHILDREN, 0, 0, 380, 260, frame, NULL, c.hInstance, &first);
    documents("own");
    HANDLE t = CreateThread(NULL, 0, documents, "thread", 0, NULL);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 10000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    CloseHandle(t);
    DestroyWindow(frame);
}

// 群发、投递带指针的
static void without_waiting(HWND to)
{
    MEASUREITEMSTRUCT measure = {ODT_MENU, 1, 2, 3, 4, 0};
    struct { const char *name; HWND to; } places[] = {{"window", to}, {"all", HWND_BROADCAST}};
    char name[80];
    for (int i = 0; i < 2; i++) {
        SetLastError(0xbeef);
        BOOL notify = SendNotifyMessageW(places[i].to, WM_MEASUREITEM, 0, (LPARAM)&measure);
        DWORD error = GetLastError();
        SetLastError(0xbeef);
        BOOL post = PostMessageW(places[i].to, WM_MEASUREITEM, 0, (LPARAM)&measure);
        sprintf(name, "pointers_%s", places[i].name);
        say(name, "notify=%d %lx post=%d %lx", notify, error, post, GetLastError());
    }
}

// 事件一响，结果就要是写好的：另一条线程等着，醒来马上看
static OVERLAPPED shared;
static HANDLE fired, seen;
static volatile LONG early, rings, done;
static DWORD WINAPI watcher(void *p)
{
    (void)p;
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    for (;;) {
        WaitForSingleObject(fired, INFINITE);
        if (done) return 0;
        if (*(volatile ULONG_PTR *)&shared.Internal != 0 || *(volatile ULONG_PTR *)&shared.InternalHigh != 512) InterlockedIncrement(&early);
        InterlockedIncrement(&rings);
        SetEvent(seen);
    }
}
static void file_events(void)
{
    WCHAR folder[MAX_PATH], path[MAX_PATH];
    static BYTE data[512];
    GetTempPathW(MAX_PATH, folder);
    GetTempFileNameW(folder, L"nar", 0, path);
    HANDLE file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    fired = CreateEventW(NULL, FALSE, FALSE, NULL), seen = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, watcher, NULL, 0, NULL);
    const char *names[] = {"event_write", "event_read"};
    for (int kind = 0; kind < 2; kind++) {
        early = rings = 0;
        for (int i = 0; i < 1000; i++) {
            memset(&shared, 0, sizeof shared);
            shared.Internal = 0x55;
            shared.InternalHigh = 0x66;
            shared.hEvent = fired;
            BOOL ok = kind ? ReadFile(file, data, 512, NULL, &shared) : WriteFile(file, data, 512, NULL, &shared);
            if (!ok && GetLastError() != ERROR_IO_PENDING) break;
            if (WaitForSingleObject(seen, 5000)) break;
        }
        say(names[kind], "%ld early=%ld", rings, early);
    }
    done = 1;
    SetEvent(fired);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    CloseHandle(file);
}

static void across_processes(const char *self)
{
    char line[600];
    STARTUPINFOA start;
    memset(&start, 0, sizeof start);
    start.cb = sizeof start;
    start.dwFlags = STARTF_USESTDHANDLES;
    start.hStdOutput = start.hStdError = GetStdHandle(STD_OUTPUT_HANDLE);
    SetHandleInformation(start.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    PROCESS_INFORMATION child;
    HANDLE up = CreateEventW(NULL, FALSE, FALSE, L"KeainieNarrowUp");
    sprintf(line, "\"%s\" child", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &start, &child)) {
        say("child", "error=%lu", GetLastError());
        return;
    }
    WaitForSingleObject(up, 20000);
    HWND to = FindWindowW(L"KeainieNarrow", NULL);
    messages(to, "sent", 3);
    PostMessageW(to, WM_CLOSE, 0, 0);
    say("child", "%lu", WaitForSingleObject(child.hProcess, 10000));
    CloseHandle(child.hProcess);
    CloseHandle(child.hThread);
}

int main(int argc, char **argv)
{
    MSG m;
    if (argc > 1 && !strcmp(argv[1], "child")) {
        window = make();
        HANDLE up = OpenEventW(EVENT_MODIFY_STATE, FALSE, L"KeainieNarrowUp");
        SetEvent(up);
        SetTimer(NULL, 0, 60000, NULL); // 发的那个没了也会自己走
        while (GetMessageW(&m, NULL, 0, 0) > 0 && m.message != WM_TIMER) DispatchMessageW(&m);
        return 0;
    }
    stopped();
    own_context();
    stack_of("stack_main");
    HANDLE t = CreateThread(NULL, 0, stack_of, "stack_thread", 0, NULL);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    tls();
    raises();
    file_events();
    HWND own = make();
    messages(own, "own", 1);
    from = "";
    DestroyWindow(own);
    mdi();
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    t = CreateThread(NULL, 0, owner, NULL, 0, NULL);
    WaitForSingleObject(ready, 10000);
    messages(window, "other", 2);
    without_waiting(window);
    PostMessageW(window, WM_CLOSE, 0, 0);
    WaitForSingleObject(t, 5000);
    from = "";
    across_processes(argv[0]);
    say("end", "ok");
    return 0;
}
