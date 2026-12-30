/* SPDX-License-Identifier: MIT
 * base-bench：每种系统调用一次多少纳秒，同一个程序经新底座、经 Keainie Wine 各跑一遍来比（ADR 0203）。
 *
 * 用法：bench.exe          每种调用各量一遍，一行一种：「名字<Tab>纳秒<Tab>次数」，量不了的写「名字<Tab>-<Tab>状态」
 *       bench.exe start    什么都不做就退出，量冷启动到 main（外面计时）
 *
 * 计时用 NtQuerySystemTime（100 纳秒一格）：每种调用一批 1000 次，一直做到至少 0.3 秒，误差不到千分之一。
 * 先空跑一批热身。只用 ntdll 的入口（按名字找），量的是从 ntdll 往下的那一截，和程序自己的代码无关。
 * 选哪几种：每帧最常用的（看时间、睡 0、等一个已经好了的事件、触发事件），和 Wine 里贵的（读注册表值、复制再关句柄），
 * 见 docs/research/nt-traffic.md。
 * 「NtOpenFile_NtClose」：按名字打开一个临时文件（只要读、许别人读写）再关掉，量打开要查的共享方式（ADR 0245）。
 * 带参数时只量参数里点名的几项（`bench.exe NtReadFile_4 NtSetEvent`）。
 * 「NtQueryAttributesFile」：按名字查同一个文件的基本信息；「NtWriteFile_4」：往开头写 4 个字节；
 * 「NtQueryDirectoryFile_8」：从头列一个有 8 个文件的文件夹（第 63 类，FindFirstFile 用的）。这三样量属性、时间怎么从 Mac 来（ADR 0251、0252）。
 * 「PeekMessageW_empty」：游戏每帧都调的 PeekMessageW（PM_REMOVE），队列是空的（ADR 0240）。user32 到量的时候才装，
 * 不改冷启动那一项（`bench.exe start` 照旧只有 kernel32、ntdll）。
 * 「BitBlt_dib_1080p」：软件渲染每帧的那一拷（ADR 0281）：1920×1080 的 32 位 DIB section 整块 SRCCOPY 到一样大的单色兼容位图，
 * 都在内存 DC 里，不开窗口（上屏那一段 ADR 0277 量过）。gdi32 也是到量的时候才装；一次几毫秒，一批 20 次。
 * 「StretchDIBits_540to1080」：游戏把 960×540 的一帧画在自己的内存里、放大两倍上屏（ADR 0282）：32 位从上往下的 DIB，
 * StretchDIBits 到 1920×1080 的单色兼容位图（内存 DC，不开窗口），默认的缩放方式；一批 20 次。
 * 「LineTo_dib_1080p」：软件渲染画框线、网格（ADR 0283）：1920×1080 的 32 位 DIB section 上 64 条从左边斜着画到右边的
 * 细线（最难的情形：每条盖住整张图），一次 64 条，一批 20 次。
 * 「TextOut_dib_1080p」：程序画一屏字（ADR 0284）：1920×1080 的 32 位 DIB section 上用 Arial 字高 -16（默认质量，抗锯齿）
 * 画 60 行、每行 120 个字（「The quick brown fox…」接着重复），TRANSPARENT；一次一屏，一批 5 次。
 * 另有一种「编号不存在的调用」：照 ntdll 入口的样子直接调 0x7ffe1000 里写着的函数，编号 0xfff 两边都没有，
 * 量的是进出一次、什么都不做的固定开销（ADR 0208）。
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef LONG NTS;
typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } USTR;

static NTS (WINAPI *pNtQuerySystemTime)(LARGE_INTEGER *);
static NTS (WINAPI *pNtQueryPerformanceCounter)(LARGE_INTEGER *, LARGE_INTEGER *);
static NTS (WINAPI *pNtDelayExecution)(BOOLEAN, LARGE_INTEGER *);
static NTS (WINAPI *pNtWaitForSingleObject)(HANDLE, BOOLEAN, LARGE_INTEGER *);
static NTS (WINAPI *pNtSetEvent)(HANDLE, LONG *);
static NTS (WINAPI *pNtCreateEvent)(HANDLE *, ACCESS_MASK, void *, int, BOOLEAN);
static NTS (WINAPI *pNtClose)(HANDLE);
static NTS (WINAPI *pNtDuplicateObject)(HANDLE, HANDLE, HANDLE, HANDLE *, ACCESS_MASK, ULONG, ULONG);
static NTS (WINAPI *pNtQueryValueKey)(HANDLE, USTR *, int, void *, ULONG, ULONG *);
static NTS (WINAPI *pNtReadFile)(HANDLE, HANDLE, void *, void *, void *, void *, ULONG, LARGE_INTEGER *, ULONG *);
typedef struct { ULONG Length; HANDLE RootDirectory; USTR *ObjectName; ULONG Attributes; void *SecurityDescriptor, *SecurityQualityOfService; } OATTR;
static NTS (WINAPI *pNtOpenFile)(HANDLE *, ACCESS_MASK, OATTR *, void *, ULONG, ULONG);
static NTS (WINAPI *pNtQueryAttributesFile)(OATTR *, void *);
static NTS (WINAPI *pNtWriteFile)(HANDLE, HANDLE, void *, void *, void *, const void *, ULONG, LARGE_INTEGER *, ULONG *);
static NTS (WINAPI *pNtQueryDirectoryFile)(HANDLE, HANDLE, void *, void *, void *, void *, ULONG, int, BOOLEAN, USTR *, BOOLEAN);

static HANDLE event, key;
static USTR value_name;
static NTS last;

static void query_system_time(void) { LARGE_INTEGER t; last = pNtQuerySystemTime(&t); }
static void query_performance_counter(void) { LARGE_INTEGER t; last = pNtQueryPerformanceCounter(&t, NULL); }
/* 程序平常用的那一层（kernel32）：借来的 ntdll 自己决定要不要往下调 NtQueryPerformanceCounter */
static void query_performance_counter_win32(void) { LARGE_INTEGER t; last = QueryPerformanceCounter(&t) ? 0 : -1; }
static void delay_zero(void) { LARGE_INTEGER zero; zero.QuadPart = 0; last = pNtDelayExecution(FALSE, &zero); }
static void wait_signaled(void) { last = pNtWaitForSingleObject(event, FALSE, NULL); }
static void set_event(void) { last = pNtSetEvent(event, NULL); }
static void query_value(void)
{
    BYTE buf[64]; ULONG need;
    last = pNtQueryValueKey(key, &value_name, 2 /* KeyValuePartialInformation */, buf, sizeof(buf), &need);
}
static void duplicate_close(void)
{
    HANDLE copy = NULL;
    last = pNtDuplicateObject(GetCurrentProcess(), event, GetCurrentProcess(), &copy, 0, 0, DUPLICATE_SAME_ACCESS);
    if (!last) last = pNtClose(copy);
}

/* ntdll 的入口是：mov r10, rcx；mov eax, 编号；0x7ffe0308 的最低位是 1 就 call *0x7ffe1000（Wine 的 ntdll.dll 反汇编所见）。
 * 这里照抄，编号换成两边都没有的 0xfff */
NTS unknown_number(void);
__asm__(".text\n.globl unknown_number\nunknown_number:\n"
        "movq %rcx, %r10\n"
        "movl $0xfff, %eax\n"
        "callq *0x7ffe1000\n"
        "ret\n");
/* 该答「没有这个调用」：底座答 C0000002（没做），Wine 答 C000001C（编号不对）；答别的才算量不了 */
/* 从开头读 4 个字节（ADR 0242：读写前要看文件锁，没有锁时应该不花什么） */
static HANDLE read_file;
static void read_four(void)
{
    struct { NTS status; ULONG_PTR information; } io; char b[4]; LARGE_INTEGER at;
    at.QuadPart = 0;
    last = pNtReadFile(read_file, NULL, NULL, NULL, &io, b, 4, &at, NULL);
}
/* 按名字打开再关（ADR 0245：打开时要和开着的比共享方式；没人开着时应该不花什么） */
static OATTR open_attr;
static USTR open_name;
static void open_close(void)
{
    struct { NTS status; ULONG_PTR information; } io; HANDLE h;
    last = pNtOpenFile(&h, FILE_READ_DATA | SYNCHRONIZE, &open_attr, &io, FILE_SHARE_READ | FILE_SHARE_WRITE, 0x20 /* 同步 */);
    if (!last) pNtClose(h);
}
static void query_attributes(void)
{
    LONGLONG basic[5];
    last = pNtQueryAttributesFile(&open_attr, basic);
}
static void write_four(void)
{
    struct { NTS status; ULONG_PTR information; } io; LARGE_INTEGER at;
    at.QuadPart = 0;
    last = pNtWriteFile(read_file, NULL, NULL, NULL, &io, "abcd", 4, &at, NULL);
}
static HANDLE list_dir;
static void list_eight(void)
{
    struct { NTS status; ULONG_PTR information; } io; static BYTE buf[8192];
    last = pNtQueryDirectoryFile(list_dir, NULL, NULL, NULL, &io, buf, sizeof(buf), 63 /* FileIdExtdBothDirectoryInformation */,
                                 FALSE, NULL, TRUE);
}
static void unknown_call(void)
{
    NTS status = unknown_number();
    last = status == (NTS)0xC0000002 || status == (NTS)0xC000001C ? 0 : status;
}

static BOOL (WINAPI *pPeekMessageW)(MSG *, HWND, UINT, UINT, UINT);
static void peek_empty(void) { MSG m; last = pPeekMessageW(&m, NULL, 0, 0, PM_REMOVE) ? -1 : 0; }

static LONGLONG now(void) { LARGE_INTEGER t; pNtQuerySystemTime(&t); return t.QuadPart; }

/* 命令行给了名字就只量这几项（ADR 0252：成对量快慢只量这一轮动过的路，别的不占时间、不互相挤） */
static char **only;
static int only_count;
static int wanted(const char *name)
{
    int i;
    if (!only_count) return 1;
    for (i = 0; i < only_count; i++)
        if (!strcmp(only[i], name)) return 1;
    return 0;
}

static void measure_batch(const char *name, void (*one)(void), long batch)
{
    LONGLONG start, end;
    long n = 0, i;
    if (!wanted(name)) return;
    if (!one) { printf("%s\t-\t找不到入口\n", name); return; }
    one();
    if (last < 0) { printf("%s\t-\t%08lX\n", name, (unsigned long)last); return; }
    for (i = 0; i < batch; i++) one(); /* 热身 */
    start = now();
    do
    {
        for (i = 0; i < batch; i++) one();
        n += batch;
        end = now();
    } while (end - start < 3000000 && n < 100000000);
    if (last < 0) { printf("%s\t-\t%08lX\n", name, (unsigned long)last); return; }
    printf("%s\t%.1f\t%ld\n", name, (double)(end - start) * 100.0 / (double)n, n);
    fflush(stdout);
}

static void measure(const char *name, void (*one)(void)) { measure_batch(name, one, 1000); }

static HDC blt_from, blt_to;
static BOOL (WINAPI *pBitBlt)(HDC, int, int, int, int, HDC, int, int, DWORD);
static void blt_dib(void) { last = pBitBlt(blt_to, 0, 0, 1920, 1080, blt_from, 0, 0, SRCCOPY) ? 0 : -1; }
static int (WINAPI *pStretchDIBits)(HDC, int, int, int, int, int, int, int, int, const void *, const BITMAPINFO *, UINT, DWORD);
static BITMAPINFO stretch_info;
static void *stretch_bits;
static void stretch_dib(void)
{
    last = pStretchDIBits(blt_to, 0, 0, 1920, 1080, 0, 0, 960, 540, stretch_bits, &stretch_info, DIB_RGB_COLORS, SRCCOPY) ? 0 : -1;
}

static BOOL (WINAPI *pMoveToEx)(HDC, int, int, POINT *);
static BOOL (WINAPI *pLineTo)(HDC, int, int);
static HDC line_dc;
static void line_dib(void)
{
    int k;
    last = 0;
    for (k = 0; k < 64; k++) {
        pMoveToEx(line_dc, 0, k * 16, NULL);
        if (!pLineTo(line_dc, 1919, 1079 - k * 16)) last = -1;
    }
}

static BOOL (WINAPI *pTextOutW)(HDC, int, int, const WCHAR *, int);
static HDC text_dc;
static WCHAR text_line[121];
static void text_dib(void)
{
    int k;
    last = 0;
    for (k = 0; k < 60; k++)
        if (!pTextOutW(text_dc, 0, k * 18, text_line, 120)) last = -1;
}

/* ADR 0331：进程默认不感知，混合时只有建窗的线程切成每显示器第二版。
 * 隐藏窗口。照 PeekMessageW 一样现找 user32 的入口，启动测试不装它。 */
static HWND dpi_window;
static BOOL (WINAPI *window_rect)(HWND, RECT *);
static int (WINAPI *metric)(int);
static LRESULT (WINAPI *send_message)(HWND, UINT, WPARAM, LPARAM);
static void query_rect(void) { RECT r; window_rect(dpi_window, &r); }
static void screen_width(void) { metric(SM_CXSCREEN); }
static void send_null(void) { send_message(dpi_window, WM_NULL, 0, 0); }

static int dpi_calls(int mixed)
{
    HMODULE u = LoadLibraryW(L"user32.dll");
    if (!u) return 1;
    HWND (WINAPI *create)(DWORD,LPCWSTR,LPCWSTR,DWORD,int,int,int,int,HWND,HMENU,HINSTANCE,LPVOID) =
        (void *)GetProcAddress(u, "CreateWindowExW");
    BOOL (WINAPI *destroy)(HWND) = (void *)GetProcAddress(u, "DestroyWindow");
    HANDLE (WINAPI *set)(HANDLE) = (void *)GetProcAddress(u, "SetThreadDpiAwarenessContext");
    window_rect = (void *)GetProcAddress(u, "GetWindowRect");
    metric = (void *)GetProcAddress(u, "GetSystemMetrics");
    send_message = (void *)GetProcAddress(u, "SendMessageW");
    if (!create || !destroy || !window_rect || !metric || !send_message) return 1;
    if (mixed && (!set || !set((HANDLE)(INT_PTR)-4))) return 1;
    dpi_window = create(0, L"STATIC", L"", WS_POPUP, 11, 13, 320, 240, NULL, NULL, NULL, NULL);
    if (!dpi_window) return 1;
    measure("GetWindowRect", query_rect);
    measure("GetSystemMetrics", screen_width);
    measure("SendMessageW_null", send_null);
    destroy(dpi_window);
    printf("END\tok\n");
    return 0;
}

int main(int argc, char **argv)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    DWORD dword = 0x12345678;
    static WCHAR name[] = L"v";

    if (argc > 1 && !strcmp(argv[1], "start")) return 0;
    only = argv + 1;
    only_count = argc - 1;

#define GET(f) p##f = (void *)GetProcAddress(nt, #f)
    GET(NtQuerySystemTime); GET(NtQueryPerformanceCounter); GET(NtDelayExecution); GET(NtWaitForSingleObject);
    GET(NtSetEvent); GET(NtCreateEvent); GET(NtClose); GET(NtDuplicateObject); GET(NtQueryValueKey); GET(NtReadFile); GET(NtOpenFile);
    GET(NtQueryAttributesFile); GET(NtWriteFile); GET(NtQueryDirectoryFile);
    if (!pNtQuerySystemTime || !pNtCreateEvent) { printf("ntdll 里找不到计时或建事件的入口\n"); return 1; }

    if (argc == 2 && (!strcmp(argv[1], "dpi") || !strcmp(argv[1], "mixed"))) {
        only_count = 0;
        return dpi_calls(!strcmp(argv[1], "mixed"));
    }

    /* 手动重置、一开始就有信号：等它马上返回 */
    if (pNtCreateEvent(&event, EVENT_ALL_ACCESS, NULL, 0 /* NotificationEvent */, TRUE)) { printf("建不了事件\n"); return 1; }
    /* 易失的键，不留在注册表里 */
    if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieBench", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL,
                        (HKEY *)&key, NULL)
        || RegSetValueExW((HKEY)key, name, 0, REG_DWORD, (const BYTE *)&dword, sizeof(dword)))
        key = NULL;
    value_name.Buffer = name;
    value_name.Length = value_name.MaximumLength = (USHORT)(wcslen(name) * sizeof(WCHAR));

    /* 最低位不是 1 时 ntdll 的入口走 syscall 指令，这里不照抄。Wine 的分派函数照这样进去回不来（程序崩在回来以后），
     * run.py 跑 Wine 那一边时设 KEAINIE_BENCH_NO_UNKNOWN，跳过这一项、量别的（ADR 0240） */
    if (GetEnvironmentVariableA("KEAINIE_BENCH_NO_UNKNOWN", NULL, 0)) printf("unknown_number\t-\t跳过（Wine 的分派函数这样进去回不来）\n");
    else if (*(volatile BYTE *)0x7ffe0308 & 1) measure("unknown_number", unknown_call);
    else printf("unknown_number\t-\t入口不经 0x7ffe1000\n");
    measure("NtQuerySystemTime", query_system_time);
    measure("NtQueryPerformanceCounter", pNtQueryPerformanceCounter ? query_performance_counter : NULL);
    measure("QueryPerformanceCounter", query_performance_counter_win32);
    measure("NtDelayExecution_zero", pNtDelayExecution ? delay_zero : NULL);
    measure("NtWaitForSingleObject_signaled", pNtWaitForSingleObject ? wait_signaled : NULL);
    measure("NtSetEvent", pNtSetEvent ? set_event : NULL);
    if (key) measure("NtQueryValueKey", pNtQueryValueKey ? query_value : NULL);
    else printf("NtQueryValueKey\t-\t建不了键\n");
    measure("NtDuplicateObject_NtClose", pNtDuplicateObject && pNtClose ? duplicate_close : NULL);
    {
        WCHAR path[MAX_PATH]; DWORD n;
        GetTempPathW(MAX_PATH, path);
        wcscat(path, L"keainie-bench-read.tmp");
        read_file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
        if (read_file != INVALID_HANDLE_VALUE && WriteFile(read_file, "0123456789abcdef", 16, &n, NULL)) {
            measure("NtReadFile_4", pNtReadFile ? read_four : NULL);
            measure("NtWriteFile_4", pNtWriteFile ? write_four : NULL);
        } else printf("NtReadFile_4\t-\t建不了临时文件\n");
        if (read_file != INVALID_HANDLE_VALUE) CloseHandle(read_file);
    }
    {
        static WCHAR nt_path[MAX_PATH + 8]; WCHAR path[MAX_PATH]; HANDLE f; DWORD n;
        GetTempPathW(MAX_PATH, path);
        wcscat(path, L"keainie-bench-open.tmp");
        f = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
        if (f != INVALID_HANDLE_VALUE && wcslen(path) < MAX_PATH && WriteFile(f, "x", 1, &n, NULL)) {
            CloseHandle(f);
            wcscpy(nt_path, L"\\??\\"); wcscat(nt_path, path);
            open_name.Buffer = nt_path;
            open_name.Length = open_name.MaximumLength = (USHORT)(wcslen(nt_path) * sizeof(WCHAR));
            open_attr.Length = sizeof(open_attr); open_attr.ObjectName = &open_name; open_attr.Attributes = 0x40; /* OBJ_CASE_INSENSITIVE */
            measure("NtOpenFile_NtClose", pNtOpenFile && pNtClose ? open_close : NULL);
            measure("NtQueryAttributesFile", pNtQueryAttributesFile ? query_attributes : NULL);
        } else {
            printf("NtOpenFile_NtClose\t-\t建不了临时文件\n");
            if (f != INVALID_HANDLE_VALUE) CloseHandle(f);
        }
        DeleteFileW(path);
    }
    {
        WCHAR path[MAX_PATH], one[MAX_PATH + 16]; int i; HANDLE f;
        GetTempPathW(MAX_PATH, path);
        wcscat(path, L"keainie-bench-dir");
        CreateDirectoryW(path, NULL);
        for (i = 0; i < 8; i++) {
            swprintf(one, MAX_PATH + 16, L"%ls\\f%d.tmp", path, i);
            f = CreateFileW(one, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
            if (f != INVALID_HANDLE_VALUE) CloseHandle(f);
        }
        list_dir = CreateFileW(path, FILE_LIST_DIRECTORY | SYNCHRONIZE, 7, NULL, OPEN_EXISTING,
                               FILE_FLAG_BACKUP_SEMANTICS, NULL);
        if (list_dir != INVALID_HANDLE_VALUE) measure("NtQueryDirectoryFile_8", pNtQueryDirectoryFile ? list_eight : NULL);
        else printf("NtQueryDirectoryFile_8\t-\t开不了文件夹\n");
        if (list_dir != INVALID_HANDLE_VALUE) CloseHandle(list_dir);
        for (i = 0; i < 8; i++) {
            swprintf(one, MAX_PATH + 16, L"%ls\\f%d.tmp", path, i);
            DeleteFileW(one);
        }
        RemoveDirectoryW(path);
    }
    {
        HMODULE user32 = LoadLibraryW(L"user32.dll");
        pPeekMessageW = user32 ? (void *)GetProcAddress(user32, "PeekMessageW") : NULL;
        measure("PeekMessageW_empty", pPeekMessageW ? peek_empty : NULL);
    }
    if (wanted("BitBlt_dib_1080p")) {
        HMODULE gdi32 = LoadLibraryW(L"gdi32.dll");
        HDC (WINAPI *pCreateCompatibleDC)(HDC) = gdi32 ? (void *)GetProcAddress(gdi32, "CreateCompatibleDC") : NULL;
        HBITMAP (WINAPI *pCreateDIBSection)(HDC, const BITMAPINFO *, UINT, void **, HANDLE, DWORD) =
            gdi32 ? (void *)GetProcAddress(gdi32, "CreateDIBSection") : NULL;
        HBITMAP (WINAPI *pCreateCompatibleBitmap)(HDC, int, int) = gdi32 ? (void *)GetProcAddress(gdi32, "CreateCompatibleBitmap") : NULL;
        HGDIOBJ (WINAPI *pSelectObject)(HDC, HGDIOBJ) = gdi32 ? (void *)GetProcAddress(gdi32, "SelectObject") : NULL;
        pBitBlt = gdi32 ? (void *)GetProcAddress(gdi32, "BitBlt") : NULL;
        if (pCreateCompatibleDC && pCreateDIBSection && pCreateCompatibleBitmap && pSelectObject && pBitBlt) {
            BITMAPINFO bi;
            void *bits = NULL;
            HBITMAP dib, ddb;
            memset(&bi, 0, sizeof bi);
            bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            bi.bmiHeader.biWidth = 1920;
            bi.bmiHeader.biHeight = -1080;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            blt_from = pCreateCompatibleDC(NULL);
            blt_to = pCreateCompatibleDC(NULL);
            dib = pCreateDIBSection(blt_from, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
            ddb = pCreateCompatibleBitmap(blt_from, 1920, 1080);
            if (dib && bits && ddb) {
                memset(bits, 0x5a, 1920 * 1080 * 4);
                pSelectObject(blt_from, dib);
                /* Window/memdc_bitmap：建 ddb 时 blt_from 还选着库存单色图，目标也是单色。 */
                pSelectObject(blt_to, ddb);
                measure_batch("BitBlt_dib_1080p", blt_dib, 20);
            } else printf("BitBlt_dib_1080p\t-\t建不了位图\n");
        } else printf("BitBlt_dib_1080p\t-\t找不到入口\n");
    }
    if (wanted("StretchDIBits_540to1080")) {
        HMODULE gdi32 = LoadLibraryW(L"gdi32.dll");
        HDC (WINAPI *pCreateCompatibleDC)(HDC) = gdi32 ? (void *)GetProcAddress(gdi32, "CreateCompatibleDC") : NULL;
        HBITMAP (WINAPI *pCreateCompatibleBitmap)(HDC, int, int) = gdi32 ? (void *)GetProcAddress(gdi32, "CreateCompatibleBitmap") : NULL;
        HGDIOBJ (WINAPI *pSelectObject)(HDC, HGDIOBJ) = gdi32 ? (void *)GetProcAddress(gdi32, "SelectObject") : NULL;
        pStretchDIBits = gdi32 ? (void *)GetProcAddress(gdi32, "StretchDIBits") : NULL;
        stretch_bits = HeapAlloc(GetProcessHeap(), 0, 960 * 540 * 4);
        if (pCreateCompatibleDC && pCreateCompatibleBitmap && pSelectObject && pStretchDIBits && stretch_bits) {
            HBITMAP ddb;
            memset(stretch_bits, 0x5a, 960 * 540 * 4);
            memset(&stretch_info, 0, sizeof stretch_info);
            stretch_info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            stretch_info.bmiHeader.biWidth = 960;
            stretch_info.bmiHeader.biHeight = -540;
            stretch_info.bmiHeader.biPlanes = 1;
            stretch_info.bmiHeader.biBitCount = 32;
            stretch_info.bmiHeader.biCompression = BI_RGB;
            blt_to = pCreateCompatibleDC(NULL);
            ddb = pCreateCompatibleBitmap(blt_to, 1920, 1080);
            if (ddb) {
                pSelectObject(blt_to, ddb);
                measure_batch("StretchDIBits_540to1080", stretch_dib, 20);
            } else printf("StretchDIBits_540to1080\t-\t建不了位图\n");
        } else printf("StretchDIBits_540to1080\t-\t找不到入口\n");
    }
    if (wanted("LineTo_dib_1080p")) {
        HMODULE gdi32 = LoadLibraryW(L"gdi32.dll");
        HDC (WINAPI *pCreateCompatibleDC)(HDC) = gdi32 ? (void *)GetProcAddress(gdi32, "CreateCompatibleDC") : NULL;
        HBITMAP (WINAPI *pCreateDIBSection)(HDC, const BITMAPINFO *, UINT, void **, HANDLE, DWORD) =
            gdi32 ? (void *)GetProcAddress(gdi32, "CreateDIBSection") : NULL;
        HGDIOBJ (WINAPI *pSelectObject)(HDC, HGDIOBJ) = gdi32 ? (void *)GetProcAddress(gdi32, "SelectObject") : NULL;
        pMoveToEx = gdi32 ? (void *)GetProcAddress(gdi32, "MoveToEx") : NULL;
        pLineTo = gdi32 ? (void *)GetProcAddress(gdi32, "LineTo") : NULL;
        if (pCreateCompatibleDC && pCreateDIBSection && pSelectObject && pMoveToEx && pLineTo) {
            BITMAPINFO bi;
            void *bits = NULL;
            HBITMAP dib;
            memset(&bi, 0, sizeof bi);
            bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            bi.bmiHeader.biWidth = 1920;
            bi.bmiHeader.biHeight = -1080;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            line_dc = pCreateCompatibleDC(NULL);
            dib = pCreateDIBSection(line_dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
            if (dib && bits) {
                memset(bits, 0xff, 1920 * 1080 * 4);
                pSelectObject(line_dc, dib);
                measure_batch("LineTo_dib_1080p", line_dib, 20);
            } else printf("LineTo_dib_1080p\t-\t建不了位图\n");
        } else printf("LineTo_dib_1080p\t-\t找不到入口\n");
    }
    if (wanted("TextOut_dib_1080p")) {
        HMODULE gdi32 = LoadLibraryW(L"gdi32.dll");
        HDC (WINAPI *pCreateCompatibleDC)(HDC) = gdi32 ? (void *)GetProcAddress(gdi32, "CreateCompatibleDC") : NULL;
        HBITMAP (WINAPI *pCreateDIBSection)(HDC, const BITMAPINFO *, UINT, void **, HANDLE, DWORD) =
            gdi32 ? (void *)GetProcAddress(gdi32, "CreateDIBSection") : NULL;
        HGDIOBJ (WINAPI *pSelectObject)(HDC, HGDIOBJ) = gdi32 ? (void *)GetProcAddress(gdi32, "SelectObject") : NULL;
        HFONT (WINAPI *pCreateFontW)(int, int, int, int, int, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, const WCHAR *) =
            gdi32 ? (void *)GetProcAddress(gdi32, "CreateFontW") : NULL;
        int (WINAPI *pSetBkMode)(HDC, int) = gdi32 ? (void *)GetProcAddress(gdi32, "SetBkMode") : NULL;
        pTextOutW = gdi32 ? (void *)GetProcAddress(gdi32, "TextOutW") : NULL;
        if (pCreateCompatibleDC && pCreateDIBSection && pSelectObject && pCreateFontW && pSetBkMode && pTextOutW) {
            static const char words[] = "The quick brown fox jumps over the lazy dog. ";
            BITMAPINFO bi;
            void *bits = NULL;
            HBITMAP dib;
            int i;
            for (i = 0; i < 120; i++) text_line[i] = (WCHAR)words[i % (sizeof words - 1)];
            memset(&bi, 0, sizeof bi);
            bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            bi.bmiHeader.biWidth = 1920;
            bi.bmiHeader.biHeight = -1080;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            text_dc = pCreateCompatibleDC(NULL);
            dib = pCreateDIBSection(text_dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
            if (dib && bits) {
                memset(bits, 0xff, 1920 * 1080 * 4);
                pSelectObject(text_dc, dib);
                pSelectObject(text_dc, pCreateFontW(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Arial"));
                pSetBkMode(text_dc, TRANSPARENT);
                measure_batch("TextOut_dib_1080p", text_dib, 5);
            } else printf("TextOut_dib_1080p\t-\t建不了位图\n");
        } else printf("TextOut_dib_1080p\t-\t找不到入口\n");
    }

    if (key) { RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\KeainieBench"); RegCloseKey((HKEY)key); }
    pNtClose(event);
    printf("END\tok\n");
    return 0;
}
