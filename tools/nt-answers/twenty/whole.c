// SPDX-License-Identifier: LGPL-2.1-or-later
// 程序建好窗口以后才说「整块都归我画」（WM_NCCALCSIZE 不扣边），系统先后发哪些消息、尺寸怎么报。
// 自己画标题栏的程序都走这条路：先照普通窗口建，再接管边框。
// 参数：段名。每步打印收到的消息、窗口和画布的大小。
#include <windows.h>
#include <dwmapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int own, mode, depth, inshow, eats;

static const char *known(UINT m)
{
    switch (m) {
#define N(x) case x: return #x
    N(WM_NCCALCSIZE); N(WM_WINDOWPOSCHANGING); N(WM_WINDOWPOSCHANGED); N(WM_SIZE); N(WM_MOVE); N(WM_SHOWWINDOW);
    N(WM_STYLECHANGING); N(WM_STYLECHANGED); N(WM_GETMINMAXINFO); N(WM_NCCREATE); N(WM_CREATE); N(WM_SETICON);
    N(WM_SETTEXT); N(WM_ERASEBKGND); N(WM_NCPAINT);
#undef N
    }
    return NULL;
}

// 贴着屏幕大小的写成比屏幕多几，各台屏幕不一样大
static const char *near_screen(int value, int screen)
{
    static char text[4][32];
    static int turn;
    char *s = text[turn++ % 4];
    if (abs(value - screen) <= 40) sprintf(s, "屏幕%+d", value - screen);
    else sprintf(s, "%d", value);
    return s;
}
#define WIDE(x) near_screen(x, GetSystemMetrics(SM_CXSCREEN))
#define HIGH(x) near_screen(x, GetSystemMetrics(SM_CYSCREEN))

static void sizes(HWND w, const char *when)
{
    RECT r, c;
    GetWindowRect(w, &r);
    GetClientRect(w, &c);
    printf("  %s 窗口 %sx%s 画布 %sx%s\n", when, WIDE(r.right - r.left), HIGH(r.bottom - r.top), WIDE(c.right), HIGH(c.bottom));
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *name = known(m);
    LRESULT got;
    if (name) {
        printf("  %*s%s", depth * 2, "", name);
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) printf(" %x", ((WINDOWPOS *)lp)->flags & ~SWP_NOZORDER);
        else if (m == WM_NCCALCSIZE || m == WM_SHOWWINDOW) printf(" %d", (int)wp);
        else if (m == WM_SIZE) printf(" %d %sx%s", (int)wp, WIDE(LOWORD(lp)), HIGH(HIWORD(lp)));
        printf("\n");
    }
    if (m == WM_WINDOWPOSCHANGING && eats) return 0;
    depth++;
    if (m == WM_SHOWWINDOW && wp && inshow) {
        RECT r;
        const MARGINS all = {-1};
        if (inshow & 1) DwmExtendFrameIntoClientArea(w, &all);
        GetWindowRect(w, &r);
        if (inshow & 2) MoveWindow(w, r.left, r.top, r.right - r.left, r.bottom - r.top, TRUE);
        if (inshow & 4) MoveWindow(w, r.left, r.top, r.right - r.left + 20, r.bottom - r.top, TRUE);
    }
    if (m == WM_NCCALCSIZE && own) {
        NCCALCSIZE_PARAMS *p = (void *)lp;
        got = 0;
        if (wp && mode) {
            RECT one = {p->rgrc[0].left, p->rgrc[0].top, p->rgrc[0].left + 1, p->rgrc[0].top + 1};
            p->rgrc[1] = p->rgrc[2] = one;
            got = WVR_VALIDRECTS;
        }
    } else
        got = DefWindowProcW(w, m, wp, lp);
    depth--;
    return got;
}

static void pump(void)
{
    MSG m;
    DWORD end = GetTickCount() + 150;
    while ((LONG)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
}

#define STEP(what, call) do { printf("%s\n", what); call; sizes(w, "之后"); } while (0)

int main(int argc, char **argv)
{
    const char *which = argc > 1 ? argv[1] : "frame";
    WNDCLASSW c = {.style = CS_DBLCLKS, .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"whole"};
    const UINT keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    const MARGINS all = {-1};
    BOOL dark = TRUE;
    HWND w;
    setvbuf(stdout, NULL, _IONBF, 0);
    c.hCursor = LoadCursorW(NULL, (WCHAR *)IDC_ARROW);
    RegisterClassW(&c);
    mode = strstr(which, "valid") != NULL;
    w = CreateWindowExW(0, L"whole", L"whole", WS_OVERLAPPEDWINDOW | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, 100, 100, 616, 539, NULL, NULL, c.hInstance, NULL);
    sizes(w, "建好");
    own = 1;
    if (!strncmp(which, "frame", 5)) {
        STEP("藏着时要重算边", SetWindowPos(w, NULL, 0, 0, 0, 0, keep | SWP_FRAMECHANGED));
        STEP("再要一次", SetWindowPos(w, NULL, 0, 0, 0, 0, keep | SWP_FRAMECHANGED));
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
    } else if (!strncmp(which, "quiet", 5)) {
        STEP("藏着时不改大小", SetWindowPos(w, NULL, 0, 0, 0, 0, keep));
        STEP("藏着时挪到原地", MoveWindow(w, 100, 100, 616, 539, TRUE));
        STEP("藏着时挪开", MoveWindow(w, 110, 100, 616, 539, TRUE));
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
    } else if (!strncmp(which, "show", 4)) {
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
        STEP("等一会", pump());
        STEP("显示着要重算边", SetWindowPos(w, NULL, 0, 0, 0, 0, keep | SWP_FRAMECHANGED));
    } else if (!strncmp(which, "inshow", 6)) {
        inshow = atoi(which + 6);
        STEP("显示，半路里动", ShowWindow(w, SW_SHOWNORMAL));
        STEP("等一会", pump());
    } else if (!strncmp(which, "rgn", 3)) {
        STEP("藏着时去掉形状", printf("  return %d\n", SetWindowRgn(w, NULL, TRUE)));
        STEP("再去一次", printf("  return %d\n", SetWindowRgn(w, NULL, TRUE)));
        STEP("不重画地去", printf("  return %d\n", SetWindowRgn(w, NULL, FALSE)));
        STEP("藏着时给形状", printf("  return %d\n", SetWindowRgn(w, CreateRectRgn(0, 0, 300, 300), TRUE)));
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
        // 显示着换形状的不问：那台服务器上带标题栏的窗口有了形状就不画新样子，系统自己又多重算几回
    } else if (!strncmp(which, "eat", 3)) {
        // 最小最大尺寸是默认过程收到 WM_WINDOWPOSCHANGING 才问、才夹的（文档「WM_WINDOWPOSCHANGING」）：自己吃掉的夹不夹
        WINDOWPOS pos = {.hwnd = w, .cx = 10, .cy = 10, .flags = keep & ~SWP_NOSIZE};
        own = 0;
        for (eats = 1; eats >= 0; eats--) {
            printf("-- %s\n", eats ? "自己吃掉" : "交给默认过程");
            STEP("很小", SetWindowPos(w, NULL, 0, 0, 10, 10, keep & ~SWP_NOSIZE));
            STEP("很大", SetWindowPos(w, NULL, 0, 0, 5000, 4000, keep & ~SWP_NOSIZE));
            STEP("不许问的很小", SetWindowPos(w, NULL, 0, 0, 10, 10, (keep & ~SWP_NOSIZE) | SWP_NOSENDCHANGING));
            STEP("不许问的很大", SetWindowPos(w, NULL, 0, 0, 5000, 4000, (keep & ~SWP_NOSIZE) | SWP_NOSENDCHANGING));
            STEP("挪窗口", MoveWindow(w, 100, 100, 20, 20, FALSE));
        }
        eats = 0;
        STEP("默认过程直接问", DefWindowProcW(w, WM_WINDOWPOSCHANGING, 0, (LPARAM)&pos));
        printf("  夹成 %sx%s\n", WIDE(pos.cx), HIGH(pos.cy));
        pos.cx = 5000, pos.cy = 4000;
        DefWindowProcA(w, WM_WINDOWPOSCHANGING, 0, (LPARAM)&pos);
        printf("  夹成 %sx%s\n", WIDE(pos.cx), HIGH(pos.cy));
        pos.cx = pos.cy = 10, pos.flags |= SWP_NOSIZE;
        DefWindowProcW(w, WM_WINDOWPOSCHANGING, 0, (LPARAM)&pos);
        printf("  不改大小的 %dx%d\n", pos.cx, pos.cy);
        for (int i = 0; i < 4; i++) {
            static const DWORD styles[] = {WS_POPUP, WS_POPUP | WS_CAPTION, WS_POPUP | WS_THICKFRAME, WS_POPUP | WS_DLGFRAME};
            own = 0;
            w = CreateWindowExW(0, L"whole", L"other", styles[i], 100, 100, 300, 300, NULL, NULL, c.hInstance, NULL);
            STEP("别的样式，很小", SetWindowPos(w, NULL, 0, 0, 10, 10, keep & ~SWP_NOSIZE));
        }
    } else if (!strncmp(which, "onlyrgn", 7)) {
        STEP("藏着时去掉形状", printf("  return %d\n", SetWindowRgn(w, NULL, TRUE)));
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
        STEP("等一会", pump());
    } else if (!strncmp(which, "dwm", 3)) {
        STEP("藏着时把玻璃铺满", DwmExtendFrameIntoClientArea(w, &all));
        STEP("深色标题栏", DwmSetWindowAttribute(w, 20, &dark, sizeof(dark)));
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
        STEP("显示着再铺", DwmExtendFrameIntoClientArea(w, &all));
        STEP("显示着换深色", (dark = FALSE, DwmSetWindowAttribute(w, 20, &dark, sizeof(dark))));
    } else if (!strncmp(which, "small", 5)) {
        STEP("换图标", SendMessageW(w, WM_SETICON, ICON_BIG, (LPARAM)LoadIconW(NULL, (WCHAR *)IDI_APPLICATION)));
        STEP("换小图标", SendMessageW(w, WM_SETICON, ICON_SMALL, (LPARAM)LoadIconW(NULL, (WCHAR *)IDI_APPLICATION)));
        STEP("换标题", SetWindowTextW(w, L"other"));
        STEP("换成一样的样式", SetWindowLongW(w, GWL_STYLE, GetWindowLongW(w, GWL_STYLE)));
        STEP("去掉最大化", SetWindowLongW(w, GWL_STYLE, GetWindowLongW(w, GWL_STYLE) & ~WS_MAXIMIZEBOX));
        STEP("没有菜单", SetMenu(w, NULL));
        STEP("系统菜单", GetSystemMenu(w, FALSE));
        STEP("显示", ShowWindow(w, SW_SHOWNORMAL));
    }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
