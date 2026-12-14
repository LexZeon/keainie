/* SPDX-License-Identifier: MIT
 * 探路（ADR 0214）：GitHub 上的真 Windows 能不能开窗口、窗口过程收到哪些消息、次序稳不稳。不算分，答案在 window/。
 * 开一个普通的顶层窗口，分段记下窗口过程收到的消息号：建窗口、显示、画一次、收 200 毫秒的消息、销毁。
 * 只打和机器无关的：消息号的次序、几个稳定的参数（客户区多大、显示的标志），不打句柄和屏幕上的位置；
 * 注册的窗口消息（0xC000 以上，号是动态分的，同一台机器两次都可能不一样）打成 reg。
 * 系统指标（GetSystemMetrics 0～99，文档「GetSystemMetrics」）原样打：底座照这个答和机器无关的那些，和屏幕有关的照 Mac 的显示器。
 * 系统颜色（文档「GetSysColor」「GetSysColorBrush」「GetObject」「LOGBRUSH」）：0～30 号加几个超范围的，颜色原样打；
 * 画刷只打有没有、是不是纯色、颜色和 GetSysColor 的一不一样（不打句柄）。题单照 Codex T-249 的题稿。
 * 依据：文档「CreateWindowExW」「ShowWindow」「UpdateWindow」「DestroyWindow」「Window Messages」；
 * 环境（会话、窗口站、桌面）：「ProcessIdToSessionId」「GetUserObjectInformationW」「Window Stations」。
 * 20 秒还没完就自己退出（卡在等别的进程答消息时，不拖住整个工作流）。
 * 编译：answers.sh build-window <输出.exe> */
#include <windows.h>
#include <stdio.h>
#include <limits.h>

#define MOST 512
static UINT seen[MOST];
static WPARAM seen_w[MOST];
static LPARAM seen_l[MOST];
static int count;
static HWND main_window;

static LRESULT CALLBACK record(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (count < MOST) { seen[count] = msg; seen_w[count] = wp; seen_l[count] = lp; count++; }
    if (msg == WM_PAINT) { PAINTSTRUCT ps; BeginPaint(w, &ps); EndPaint(w, &ps); return 0; }
    return DefWindowProcW(w, msg, wp, lp);
}

/* 这一段收到的消息号，一个接一个；WM_SIZE 带上客户区大小，WM_SHOWWINDOW、WM_ACTIVATE、WM_ACTIVATEAPP 带上第一个参数 */
static void phase(const char *name)
{
    int i;
    printf("Window/%s\t", name);
    for (i = 0; i < count; i++) {
        if (seen[i] >= 0xC000) printf(i ? " reg" : "reg");
        else printf(i ? " %04x" : "%04x", seen[i]);
        if (seen[i] == WM_SIZE) printf("(%lu:%ux%u)", (unsigned long)seen_w[i], LOWORD(seen_l[i]), HIWORD(seen_l[i]));
        if (seen[i] == WM_SHOWWINDOW || seen[i] == WM_ACTIVATE || seen[i] == WM_ACTIVATEAPP || seen[i] == WM_NCACTIVATE)
            printf("(%lu)", (unsigned long)(seen_w[i] & 0xffff));
    }
    if (count >= MOST) printf(" …");
    printf("\n");
    count = 0;
}

static void where(const char *name)
{
    RECT c = {0}, r = {0};
    GetClientRect(main_window, &c); GetWindowRect(main_window, &r);
    printf("Window/%s\tclient=%ldx%ld window=%ldx%ld visible=%d foreground=%d focus=%d active=%d\n", name, c.right - c.left,
           c.bottom - c.top, r.right - r.left, r.bottom - r.top, IsWindowVisible(main_window) != 0,
           GetForegroundWindow() == main_window, GetFocus() == main_window, GetActiveWindow() == main_window);
}

static DWORD WINAPI watchdog(void *p)
{
    (void)p; Sleep(20000);
    printf("Window/watchdog\tgave_up\n"); fflush(stdout);
    ExitProcess(0xEE);
}

int main(void)
{
    WNDCLASSEXW wc = {0}; DWORD session = 0; WCHAR text[64]; DWORD need; USEROBJECTFLAGS flags = {0};
    HWINSTA station = GetProcessWindowStation(); HDESK desk = GetThreadDesktop(GetCurrentThreadId()); MSG m; DWORD start;
    setvbuf(stdout, NULL, _IONBF, 0);
    CloseHandle(CreateThread(NULL, 0, watchdog, NULL, 0, NULL));

    /* 在哪个会话、窗口站、桌面上；窗口站看不看得见（WSF_VISIBLE）；屏幕多大、几个显示器 */
    ProcessIdToSessionId(GetCurrentProcessId(), &session);
    printf("Window/session\t%lu\n", (unsigned long)session);
    text[0] = 0; GetUserObjectInformationW(station, UOI_NAME, text, sizeof(text), &need);
    printf("Window/station\t%ls\n", text);
    GetUserObjectInformationW(station, UOI_FLAGS, &flags, sizeof(flags), &need);
    printf("Window/station_visible\t%d\n", (flags.dwFlags & WSF_VISIBLE) != 0);
    text[0] = 0; GetUserObjectInformationW(desk, UOI_NAME, text, sizeof(text), &need);
    printf("Window/desktop\t%ls\n", text);
    printf("Window/screen\t%dx%d monitors=%d\n", GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_CMONITORS));
    { int i; for (i = 0; i < 100; i++) printf("Window/metric_%02d\t%d\n", i, GetSystemMetrics(i)); }
    {
        static const int beyond[] = {-1, 31, 32, 255, 65536, INT_MAX, INT_MIN};
        int i;
        for (i = 0; i < 31 + (int)(sizeof(beyond) / sizeof(beyond[0])); i++) {
            int index = i < 31 ? i : beyond[i - 31];
            union { LOGBRUSH b; ULONGLONG align; } u;
            DWORD color = GetSysColor(index);
            HBRUSH brush = GetSysColorBrush(index);
            int got = brush ? GetObjectW(brush, sizeof(u.b), &u.b) : 0;
            printf("Window/color_%d\t%06lX brush=%d", index, (unsigned long)color, brush != NULL);
            if (got == (int)sizeof(u.b))
                printf(" solid=%d same=%d\n", u.b.lbStyle == BS_SOLID, u.b.lbStyle == BS_SOLID && u.b.lbColor == color);
            else
                printf(" object=%d\n", got);
        }
    }

    wc.cbSize = sizeof(wc); wc.lpfnWndProc = record; wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.lpszClassName = L"KeainieWindowProbe";
    printf("Window/register\t%d\n", RegisterClassExW(&wc) != 0);

    main_window = CreateWindowExW(0, wc.lpszClassName, L"Keainie", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240, NULL, NULL, wc.hInstance, NULL);
    printf("Window/created\t%d error=%lu\n", main_window != NULL, main_window ? 0 : (unsigned long)GetLastError());
    if (!main_window) return 0;
    phase("create");
    where("after_create");
    ShowWindow(main_window, SW_SHOWNORMAL);
    phase("show");
    UpdateWindow(main_window);
    phase("update");
    where("after_show");
    for (start = GetTickCount(); GetTickCount() - start < 200;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(10);
    }
    phase("pump");
    SetWindowPos(main_window, NULL, 0, 0, 400, 300, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    phase("resize");
    where("after_resize");
    DestroyWindow(main_window);
    phase("destroy");
    printf("Window/after_destroy\talive=%d\n", IsWindow(main_window) != 0);
    printf("END\tok\n");
    return 0;
}
