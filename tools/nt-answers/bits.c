// SPDX-License-Identifier: LGPL-2.1-or-later
// 32 位程序和 64 位程序在系统里走的不是同一条路的几处，两种位数各问一遍：异常处理函数改了浮点寄存器、只给老格式的浮点、
// 除法出错是除以零还是放不下、刚建好还没跑的线程的寄存器、开关很多条线程、位图放在文件映射里、别的线程和别的进程发来的带结构的消息、
// 读写做完了从完成端口拿。只用公开文档里有的调用。
// 编：gcc -O1 bits.c -lgdi32 -luser32（32 位的 i686-w64-mingw32-gcc -m32）
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("Bits/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

#ifdef __i386__
#define PC Eip
static M128A *xmm_of(CONTEXT *c) { return (M128A *)(c->ExtendedRegisters + 0xa0); }
static DWORD *mxcsr_of(CONTEXT *c) { return (DWORD *)(c->ExtendedRegisters + 0x18); }
#else
#define PC Rip
static M128A *xmm_of(CONTEXT *c) { return c->FltSave.XmmRegisters; }
static DWORD *mxcsr_of(CONTEXT *c) { return &c->MxCsr; }
#endif

static volatile int how;
static volatile DWORD code;
static LONG CALLBACK handler(EXCEPTION_POINTERS *e)
{
    CONTEXT *c = e->ContextRecord;
    code = e->ExceptionRecord->ExceptionCode;
    if (code != EXCEPTION_BREAKPOINT && code != EXCEPTION_INT_DIVIDE_BY_ZERO && code != EXCEPTION_INT_OVERFLOW)
        return EXCEPTION_CONTINUE_SEARCH;
    if (code == EXCEPTION_BREAKPOINT) {
        c->PC += 1;
        if (how == 1 || how == 3)
            for (int i = 0; i < 8; i++) {
                M128A *x = xmm_of(c) + i;
                x->Low += 0x100 + i;
                x->High = (ULONGLONG)0x5500 + i;
            }
        if (how == 1) *mxcsr_of(c) = 0x1fa0;
        if (how == 2 || how == 3) {
#ifdef __i386__
            // 老格式：控制字改成单精度，别的照旧；不说带着 xmm
            c->FloatSave.ControlWord = (c->FloatSave.ControlWord & ~0xffff) | 0x007f;
            if (how == 3) c->ContextFlags = CONTEXT_FULL | CONTEXT_FLOATING_POINT;
#else
            c->FltSave.ControlWord = 0x007f;
#endif
        }
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    // 除法：F7 /7 是 2 个字节加寻址的，跳过它
    c->PC += how;
    return EXCEPTION_CONTINUE_EXECUTION;
}

__attribute__((target("sse2"))) static void floats(int which, const char *name)
{
    static ULONGLONG in[16] __attribute__((aligned(16))), out[16] __attribute__((aligned(16)));
    unsigned short control = 0;
    DWORD mxcsr = 0;
    char line[600];
    int at = 0;
    for (int i = 0; i < 16; i++) in[i] = 0x1000 * (i + 1);
    how = which;
#define LOAD(n) "movaps " #n "*16(%0), %%xmm" #n "\n"
#define KEEP(n) "movaps %%xmm" #n ", " #n "*16(%1)\n"
    __asm__ volatile("fninit\n" LOAD(0) LOAD(1) LOAD(2) LOAD(3) LOAD(4) LOAD(5) LOAD(6) LOAD(7) "int3\n" KEEP(0) KEEP(1)
                         KEEP(2) KEEP(3) KEEP(4) KEEP(5) KEEP(6) KEEP(7) "fnstcw %2\n stmxcsr %3\n"
                     :
                     : "r"(in), "r"(out), "m"(control), "m"(mxcsr)
                     : "memory", "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7");
    for (int i = 0; i < 16; i++) at += sprintf(line + at, "%llx ", out[i]);
    say(name, "%scw=%x mxcsr=%lx", line, control, mxcsr);
    DWORD normal = 0x1f80;
    __asm__ volatile("ldmxcsr %0\n fninit" : : "m"(normal));
}

int zeros[4] = {0, 0, 0, 0}, minus[4] = {5, 5, -1, 5};
#ifdef __i386__
#define AT(name) "_" #name
#else
#define AT(name) #name "(%%rip)"
#endif
static void divide(const char *name, int *divisor, int index)
{
    code = 0;
    if (index == 0) { // 写死地址的：32 位的是绝对地址，64 位的相对下一条指令，都是 6 个字节
        how = 6;
        if (divisor == zeros) __asm__ volatile("movl $0x80000000, %%eax\n cltd\n idivl " AT(zeros) : : : "eax", "edx");
        else __asm__ volatile("movl $0x80000000, %%eax\n cltd\n idivl 8+" AT(minus) : : : "eax", "edx");
    } else {
        how = 3;
#ifdef __i386__
        __asm__ volatile("movl $0x80000000, %%eax\n cltd\n idivl (%%ecx,%%ebx,4)" : : "c"(divisor + 2 - index), "b"(index) : "eax", "edx");
#else
        __asm__ volatile("movl $0x80000000, %%eax\n cltd\n idivl (%%rcx,%%rbx,4)" : : "c"(divisor + 2 - index), "b"((LONG_PTR)index) : "eax", "edx");
#endif
    }
    say(name, "%08lx", code);
}

static volatile LONG ran, given;
static DWORD WINAPI one(void *p) { ran = 1; given = (LONG)(LONG_PTR)p; return 7; }
static DWORD WINAPI two(void *p) { ran = 2; given = (LONG)(LONG_PTR)p; return 8; }
static DWORD WINAPI nothing(void *p) { (void)p; return 0; }

static void fresh_thread(void)
{
    static CONTEXT c __attribute__((aligned(16)));
    HANDLE t = CreateThread(NULL, 0, one, (void *)0x1234, CREATE_SUSPENDED, NULL);
    c.ContextFlags = CONTEXT_FULL;
    BOOL got = GetThreadContext(t, &c);
#ifdef __i386__
    say("fresh_registers", "%d entry=%d argument=%lx stack=%d pc=%d", got, c.Eax == (DWORD)one, c.Ebx, c.Esp != 0, c.Eip != 0);
    c.Eax = (DWORD)two;
    c.Ebx = 0x4321;
#else
    say("fresh_registers", "%d entry=%d argument=%llx stack=%d pc=%d", got, c.Rcx == (DWORD64)one, c.Rdx, c.Rsp != 0, c.Rip != 0);
    c.Rcx = (DWORD64)two;
    c.Rdx = 0x4321;
#endif
    BOOL set = SetThreadContext(t, &c);
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
    DWORD exit = 0;
    GetExitCodeThread(t, &exit);
    say("fresh_changed", "%d ran=%ld given=%lx exit=%lu", set, ran, given, exit);
    CloseHandle(t);
}

static void many_threads(void)
{
    int made = 0;
    for (int i = 0; i < 9000; i++) {
        HANDLE t = CreateThread(NULL, 0x10000, nothing, NULL, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
        if (!t) break;
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
        made++;
    }
    say("many_threads", "%d", made);
}

static void mapped_bitmap(void)
{
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 64, -64, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x30000, NULL);
    DWORD *bits = NULL, *view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, map, 0x10000);
    DIBSECTION section = {0};
    int size = GetObjectW(bitmap, sizeof(section), &section);
    bits[65] = 0x00123456;
    HGDIOBJ old = SelectObject(dc, bitmap);
    COLORREF seen = GetPixel(dc, 1, 1);
    SetPixel(dc, 2, 1, RGB(9, 8, 7));
    GdiFlush();
    say("mapped_bitmap", "%d size=%d same=%d offset=%lx pixel=%lx view=%lx,%lx", bitmap != NULL, size == sizeof(section),
        section.dsBm.bmBits == bits, section.dsOffset, seen, view[0x4000 + 65], view[0x4000 + 66]);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    UnmapViewOfFile(view);
    CloseHandle(map);
}

// 窗口过程收到什么：打出每一项，再改掉几项，看发的人看不看得见
static const char *from = "";
static LRESULT CALLBACK proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam)
{
    char name[80];
    switch (message) {
    case WM_MEASUREITEM: {
        MEASUREITEMSTRUCT *m = (void *)lparam;
        sprintf(name, "%s_measure_got", from);
        say(name, "w=%x %x %x %x %x %x %x", (int)wparam, m->CtlType, m->CtlID, m->itemID, m->itemWidth, m->itemHeight, (int)m->itemData);
        m->itemWidth = 77;
        m->itemHeight = 88;
        return 5;
    }
    case WM_DRAWITEM: {
        DRAWITEMSTRUCT *d = (void *)lparam;
        sprintf(name, "%s_draw_got", from);
        say(name, "w=%x %x %x %x %x %x %x dc=%x %ld,%ld,%ld,%ld %x", (int)wparam, d->CtlType, d->CtlID, d->itemID, d->itemAction, d->itemState,
            d->hwndItem == hwnd, (int)(ULONG_PTR)d->hDC, d->rcItem.left, d->rcItem.top, d->rcItem.right, d->rcItem.bottom, (int)d->itemData);
        return 6;
    }
    case WM_COMPAREITEM: {
        COMPAREITEMSTRUCT *c = (void *)lparam;
        sprintf(name, "%s_compare_got", from);
        say(name, "w=%x %x %x %d %x %x %x %x %lx", (int)wparam, c->CtlType, c->CtlID, c->hwndItem == hwnd, c->itemID1, (int)c->itemData1, c->itemID2,
            (int)c->itemData2, c->dwLocaleId);
        return -1;
    }
    case WM_DELETEITEM: {
        DELETEITEMSTRUCT *d = (void *)lparam;
        sprintf(name, "%s_delete_got", from);
        say(name, "w=%x %x %x %x %d %x", (int)wparam, d->CtlType, d->CtlID, d->itemID, d->hwndItem == hwnd, (int)d->itemData);
        return 7;
    }
    case WM_GETMINMAXINFO: {
        MINMAXINFO *m = (void *)lparam;
        if (!*from) break;
        sprintf(name, "%s_minmax_got", from);
        say(name, "%ld,%ld %ld,%ld", m->ptReserved.x, m->ptMaxSize.x, m->ptMinTrackSize.x, m->ptMaxTrackSize.y);
        m->ptMinTrackSize.x = 321;
        return 8;
    }
    case WM_WINDOWPOSCHANGING: {
        WINDOWPOS *p = (void *)lparam;
        if (!*from) break;
        sprintf(name, "%s_pos_got", from);
        say(name, "%d after=%x %d,%d %d,%d %x", p->hwnd == hwnd, (int)(ULONG_PTR)p->hwndInsertAfter, p->x, p->y, p->cx, p->cy, p->flags);
        p->x = 99;
        return 9;
    }
    case WM_NCCALCSIZE: {
        if (!*from) break;
        sprintf(name, "%s_calc_got", from);
        if (wparam) {
            NCCALCSIZE_PARAMS *n = (void *)lparam;
            say(name, "1 %ld,%ld %ld %ld pos=%d,%d %x", n->rgrc[0].left, n->rgrc[0].top, n->rgrc[1].right, n->rgrc[2].bottom, n->lppos->x, n->lppos->cy,
                n->lppos->flags);
            n->rgrc[0].left += 3;
            n->lppos->x = 55;
        } else {
            RECT *r = (void *)lparam;
            say(name, "0 %ld,%ld,%ld,%ld", r->left, r->top, r->right, r->bottom);
            r->top += 4;
        }
        return 0;
    }
    case WM_COPYDATA: {
        COPYDATASTRUCT *c = (void *)lparam;
        sprintf(name, "%s_copy_got", from);
        say(name, "%x %lu %s", (int)c->dwData, c->cbData, c->lpData ? (char *)c->lpData : "没有");
        return 10;
    }
    case WM_SETTEXT:
        if (*from) {
            sprintf(name, "%s_text_got", from);
            say(name, "%ls", (WCHAR *)lparam);
        }
        break;
    case WM_STYLECHANGING: {
        STYLESTRUCT *s = (void *)lparam;
        if (!*from) break;
        sprintf(name, "%s_style_got", from);
        say(name, "w=%d %lx %lx", (int)wparam, s->styleOld, s->styleNew);
        s->styleNew = 0x777;
        return 11;
    }
    case WM_APP: return lparam == 1 ? (from = (const char *)"thread", 1) : (from = (const char *)"process", 2);
    case WM_APP + 1: Sleep(300); return 0;
    case WM_CLOSE: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

static HWND make(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieBits";
    RegisterClassW(&c);
    return CreateWindowExW(0, c.lpszClassName, L"bits", WS_OVERLAPPEDWINDOW, 10, 10, 200, 100, NULL, NULL, c.hInstance, NULL);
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

#define SENT(which, call)                                                                                                                             \
    SetLastError(0xbeef);                                                                                                                              \
    result = (call);                                                                                                                                   \
    error = GetLastError();                                                                                                                            \
    sprintf(name, "%s_%s", who, which)

static void messages(HWND to, const char *who, int kind)
{
    char name[80];
    LRESULT result;
    DWORD error;
    DWORD_PTR out = 0xbeef;
    SendMessageW(to, WM_APP, 0, kind);
    MEASUREITEMSTRUCT measure = {ODT_MENU, 1, 2, 3, 4, 0x55667788};
    SENT("measure", SendMessageW(to, WM_MEASUREITEM, 0x11, (LPARAM)&measure));
    say(name, "%Id %lx %x %x %x", result, error, measure.itemWidth, measure.itemHeight, (int)measure.itemData);
    DRAWITEMSTRUCT draw = {ODT_BUTTON, 1, 2, 3, 4, to, (HDC)(ULONG_PTR)0x1234, {5, 6, 7, 8}, 0x99};
    SENT("draw", SendMessageW(to, WM_DRAWITEM, 0x12, (LPARAM)&draw));
    say(name, "%Id %lx", result, error);
    COMPAREITEMSTRUCT compare = {ODT_LISTBOX, 1, to, 2, 0x33, 4, 0x55, 0x409};
    SENT("compare", SendMessageW(to, WM_COMPAREITEM, 0x13, (LPARAM)&compare));
    say(name, "%Id %lx", result, error);
    DELETEITEMSTRUCT gone = {ODT_LISTBOX, 1, 2, to, 0x33};
    SENT("delete", SendMessageW(to, WM_DELETEITEM, 0x14, (LPARAM)&gone));
    say(name, "%Id %lx", result, error);
    MINMAXINFO limits = {{1, 2}, {3, 4}, {5, 6}, {7, 8}, {9, 10}};
    SENT("minmax", SendMessageW(to, WM_GETMINMAXINFO, 0, (LPARAM)&limits));
    say(name, "%Id %lx %ld", result, error, limits.ptMinTrackSize.x);
    WINDOWPOS pos = {to, (HWND)(LONG_PTR)-1, 1, 2, 3, 4, SWP_NOACTIVATE};
    SENT("pos", SendMessageW(to, WM_WINDOWPOSCHANGING, 0, (LPARAM)&pos));
    say(name, "%Id %lx %d", result, error, pos.x);
    NCCALCSIZE_PARAMS calc = {{{1, 2, 3, 4}, {5, 6, 7, 8}, {9, 10, 11, 12}}, &pos};
    SENT("calc", SendMessageW(to, WM_NCCALCSIZE, TRUE, (LPARAM)&calc));
    say(name, "%Id %lx %ld %d", result, error, calc.rgrc[0].left, pos.x);
    RECT rect = {1, 2, 3, 4};
    SENT("calc_rect", SendMessageW(to, WM_NCCALCSIZE, FALSE, (LPARAM)&rect));
    say(name, "%Id %lx %ld", result, error, rect.top);
    STYLESTRUCT style = {0x12, 0x34};
    SENT("style", SendMessageW(to, WM_STYLECHANGING, (WPARAM)GWL_STYLE, (LPARAM)&style));
    say(name, "%Id %lx %lx", result, error, style.styleNew);
    COPYDATASTRUCT copy = {0x42, 6, "hello"}, empty = {0x43, 0, NULL};
    SENT("copy", SendMessageW(to, WM_COPYDATA, 0, (LPARAM)&copy));
    say(name, "%Id %lx", result, error);
    SENT("copy_empty", SendMessageW(to, WM_COPYDATA, 0, (LPARAM)&empty));
    say(name, "%Id %lx", result, error);
    SENT("text", SendMessageW(to, WM_SETTEXT, 0, (LPARAM)L"wide words"));
    say(name, "%Id %lx", result, error);
    WCHAR text[40] = L"";
    SENT("get_text", SendMessageW(to, WM_GETTEXT, 40, (LPARAM)text));
    say(name, "%Id %lx %ls", result, error, text);
    measure.itemWidth = 3;
    SENT("timeout", SendMessageTimeoutW(to, WM_MEASUREITEM, 0x15, (LPARAM)&measure, SMTO_NORMAL, 3000, &out));
    say(name, "%Id %lx out=%x %x", result, error, (int)out, measure.itemWidth);
    // 不等答案的：结构这时就没了
    measure.itemWidth = 9;
    SENT("notify", SendNotifyMessageW(to, WM_MEASUREITEM, 0x16, (LPARAM)&measure));
    memset(&measure, 0xee, sizeof measure);
    say(name, "%Id %lx", result, error);
    SendMessageW(to, WM_NULL, 0, 0);
    // 等过了时间：对面后来才做，改的到不了这里
    PostMessageW(to, WM_APP + 1, 0, 0);
    Sleep(50);
    MEASUREITEMSTRUCT late = {ODT_MENU, 1, 2, 3, 4, 0x77};
    SENT("late", SendMessageTimeoutW(to, WM_MEASUREITEM, 0x17, (LPARAM)&late, SMTO_NORMAL, 60, &out));
    say(name, "%Id %lx %x", result, error, late.itemWidth);
    SendMessageW(to, WM_NULL, 0, 0);
    say(name, "after %x", late.itemWidth);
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
    HANDLE up = CreateEventW(NULL, FALSE, FALSE, L"KeainieBitsUp");
    sprintf(line, "\"%s\" child", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &start, &child)) {
        say("process_child", "error=%lu", GetLastError());
        return;
    }
    WaitForSingleObject(up, 20000);
    HWND to = FindWindowW(L"KeainieBits", NULL);
    messages(to, "sent", 2);
    PostMessageW(to, WM_CLOSE, 0, 0);
    say("process_child", "%lu", WaitForSingleObject(child.hProcess, 10000));
    CloseHandle(child.hProcess);
    CloseHandle(child.hThread);
}

// 完成端口的包一到，OVERLAPPED 就要是写好的
static HANDLE port;
static volatile LONG early, packets;
static DWORD WINAPI drain(void *p)
{
    (void)p;
    for (;;) {
        DWORD got;
        ULONG_PTR key;
        OVERLAPPED *o = NULL;
        BOOL ok = GetQueuedCompletionStatus(port, &got, &key, &o, INFINITE);
        if (key == 9) return 0;
        if (!ok || !o || o->Internal != 0 || o->InternalHigh != 512 || got != 512) InterlockedIncrement(&early);
        InterlockedIncrement(&packets);
    }
}
static void file_packets(void)
{
    WCHAR folder[MAX_PATH], path[MAX_PATH];
    static BYTE data[512];
    GetTempPathW(MAX_PATH, folder);
    GetTempFileNameW(folder, L"bit", 0, path);
    HANDLE file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    port = CreateIoCompletionPort(file, NULL, 1, 2);
    HANDLE t = CreateThread(NULL, 0, drain, NULL, 0, NULL);
    for (int i = 0; i < 4000; i++) {
        // 每次一个新的，填满别的数：没写好就拿到的看得出来
        OVERLAPPED *o = malloc(sizeof *o);
        memset(o, 0, sizeof *o);
        o->Internal = 0x55;
        o->InternalHigh = 0x66;
        DWORD moved;
        BOOL ok = i & 1 ? ReadFile(file, data, 512, &moved, o) : WriteFile(file, data, 512, &moved, o);
        if (!ok && GetLastError() != ERROR_IO_PENDING) break;
        while (packets <= i) SwitchToThread();
        free(o);
    }
    PostQueuedCompletionStatus(port, 0, 9, NULL);
    WaitForSingleObject(t, 5000);
    say("file_packets", "%ld early=%ld", packets, early);
    CloseHandle(file);
    CloseHandle(port);
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) {
        MSG m;
        make();
        SetEvent(OpenEventW(EVENT_MODIFY_STATE, FALSE, L"KeainieBitsUp"));
        while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
        return 0;
    }
    void *cookie = AddVectoredExceptionHandler(1, handler);
    floats(0, "float_kept");
    floats(1, "float_changed");
    floats(2, "float_old_layout");
    floats(3, "float_old_only");
    divide("divide_zero", zeros, 0);
    divide("divide_overflow", minus, 0);
    divide("divide_zero_negative", zeros, -1);
    divide("divide_overflow_negative", minus, -1);
    RemoveVectoredExceptionHandler(cookie);
    fresh_thread();
    many_threads();
    mapped_bitmap();
    file_packets();
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, owner, NULL, 0, NULL);
    WaitForSingleObject(ready, 20000);
    messages(window, "other", 1);
    PostMessageW(window, WM_CLOSE, 0, 0);
    WaitForSingleObject(t, 10000);
    across_processes(argv[0]);
    say("end", "ok");
    return 0;
}
