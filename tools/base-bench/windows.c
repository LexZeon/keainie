/* SPDX-License-Identifier: MIT
 * B138。照文档 CreateWindowExW、DestroyWindow、ShowWindow、SetWindowPos、
 * QueryPerformanceCounter。默认只建隐藏窗口，真 Windows 也能直接量。编译加 -O2 -luser32 -lgdi32。
 * headless 另量显隐和挪画面，只给 KEAINIE_BASE_HEADLESS=1 的底座用。
 * msgspeed 量同线程消息和隐藏窗口，msgsplit 在各段之间停下来给 count 取差（B184）。
 * split 也只给不开 Mac 窗口的底座用。在每一段前后留一秒多，给底座的 count 表取差（首尾的计时和睡眠另算）。
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

/* 对照项只差几纳秒时，把这一段单独拉长再看。 */
#ifndef RECT_SAMPLES
#define RECT_SAMPLES 300000
#endif
#ifndef KEY_SAMPLES
#define KEY_SAMPLES 500000
#endif

static LARGE_INTEGER hz;
static HINSTANCE instance;
static const WCHAR name[] = L"BenchWindow";

static LONGLONG ticks(void)
{
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}

static void report(const char *label, LONGLONG elapsed, int n)
{
    printf("%s\t%.1f\t%d\n", label, (double)elapsed * 1e9 / hz.QuadPart / n, n);
}

static HWND make(HWND parent, int width, int height)
{
    return CreateWindowExW(0, name, L"test", parent ? WS_CHILD : WS_POPUP,
                           0, 0, width, height, parent, NULL, instance, NULL);
}

/* 一扇一扇建、关。另量一次留下 300 个控件的情形。 */
static HWND small(HWND parent)
{
    return CreateWindowW(L"STATIC", L"", parent ? WS_CHILD : WS_POPUP, 0, 0, 32, 32, parent, NULL, NULL, NULL);
}

static int life(HWND parent, int n, int split)
{
    LONGLONG created = 0, destroyed = 0;
    HWND w;
    for (int i = 0; i < n; ++i) {
        LONGLONG a = ticks();
        w = small(parent);
        LONGLONG b = ticks();
        if (!w || !DestroyWindow(w)) return 0;
        created += b - a;
        destroyed += ticks() - b;
    }
    report(parent ? "child.create" : "popup.create", created, n);
    report(parent ? "child.destroy" : "popup.destroy", destroyed, n);
    report(parent ? "child.pair" : "popup.pair", created + destroyed, n);
    if (parent || split) {
        HWND group[300];
        int rounds = split ? 1 : 12;
        created = destroyed = 0;
        for (int r = 0; r < rounds; ++r) {
            if (split) Sleep(1500);
            LONGLONG a = ticks();
            for (int i = 0; i < 300; ++i)
                if (!(group[i] = small(parent))) return 0;
            created += ticks() - a;
            if (split) Sleep(1500);
            a = ticks();
            for (int i = 0; i < 300; ++i)
                if (!DestroyWindow(group[i])) return 0;
            destroyed += ticks() - a;
            if (split) Sleep(1500);
        }
        report(parent ? "children.create" : "popups.create", created, 300 * rounds);
        report(parent ? "children.destroy" : "popups.destroy", destroyed, 300 * rounds);
    }
    return 1;
}

static int visible(int split)
{
    HWND top = make(NULL, 1840, 940);
    if (!top) return 0;
    ShowWindow(top, SW_SHOWNOACTIVATE);
    if (!ShowWindow(top, SW_HIDE)) return 0;
    if (split) Sleep(1500);
    LONGLONG start = ticks();
    int n = split ? 300 : 10000;
    for (int i = 0; i < n; ++i)
        if (ShowWindow(top, SW_SHOWNOACTIVATE) || !ShowWindow(top, SW_HIDE)) return 0;
    report("show.hide", ticks() - start, n);
    if (split) {
        Sleep(1500);
        return DestroyWindow(top);
    }
    ShowWindow(top, SW_SHOWNOACTIVATE);
    HWND child = make(top, 1800, 900);
    if (!child) return 0;
    ShowWindow(child, SW_SHOWNOACTIVATE);
    HDC dc = GetDC(child);
    if (!dc || !PatBlt(dc, 0, 0, 1800, 900, BLACKNESS) || !ReleaseDC(child, dc)) return 0;
    for (int i = -2; i < 500; ++i) {
        if (!i) start = ticks();
        int pos = i % 2 ? 0 : 10;
        if (!ValidateRect(top, NULL) || !ValidateRect(child, NULL) ||
            !SetWindowPos(child, NULL, pos, pos, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)) return 0;
    }
    report("move.1800x900", ticks() - start, 500);
    dc = GetDC(child);
    if (!dc || GetPixel(dc, 1799, 899) != 0 || !ReleaseDC(child, dc)) return 0;
    return DestroyWindow(top);
}

/* 照文档 PeekMessageW、SendMessageW、PostMessageW、GetMessageW、GetClientRect、SetTimer。
 * 不派发投递的消息。计时器用同一扇窗同一个号，量重设，不把到期和撤销算进去。 */
static int messages(HWND window, int split)
{
    MSG msg;
    RECT rect;
    int n = split ? 300 : 100000;
    int moves = split ? 300 : 4000;
    LONGLONG start;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE))
        if (msg.message == WM_QUIT) return 0;
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < n; ++i)
        if (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) return 0;
    report("PeekMessageW_empty", ticks() - start, n);
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < n; ++i)
        if (SendMessageW(window, WM_NULL, 0, 0)) return 0;
    report("SendMessageW_null", ticks() - start, n);
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < n; ++i)
        if (!PostMessageW(window, WM_APP, i, 0) || GetMessageW(&msg, NULL, 0, 0) <= 0 ||
            msg.hwnd != window || msg.message != WM_APP || msg.wParam != (WPARAM)i) return 0;
    report("PostMessageW+GetMessageW", ticks() - start, n);
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < moves; ++i) {
        int pos = i % 2 ? 0 : 10;
        if (!SetWindowPos(window, NULL, pos, pos, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)) return 0;
    }
    report("SetWindowPos", ticks() - start, moves);
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < n; ++i)
        if (!GetWindowRect(window, &rect)) return 0;
    report("GetWindowRect", ticks() - start, n);
    if (rect.left || rect.top || rect.right != 400 || rect.bottom != 300) return 0;
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < n; ++i)
        if (!GetClientRect(window, &rect)) return 0;
    report("GetClientRect", ticks() - start, n);
    if (rect.left || rect.top || rect.right != 400 || rect.bottom != 300) return 0;
    if (!SetTimer(window, 1, 60000, NULL)) return 0;
    if (split) Sleep(1300);
    start = ticks();
    for (int i = 0; i < n; ++i)
        if (!SetTimer(window, 1, 60000, NULL)) return 0;
    report("SetTimer", ticks() - start, n);
    if (split) Sleep(1300);
    return KillTimer(window, 1) && life(NULL, moves, split);
}

int main(int argc, char **argv)
{
    int split = argc == 2 && !strcmp(argv[1], "split");
    int more = argc == 2 && !strcmp(argv[1], "headless");
    int detail = argc == 2 && !strcmp(argv[1], "msgsplit");
    int speed = argc == 2 && !strcmp(argv[1], "msgspeed");
    if (argc > 1 && !split && !more && !detail && !speed) return 2;
    WNDCLASSW wc = {0};
    instance = wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = name;
    if (!QueryPerformanceFrequency(&hz) || !RegisterClassW(&wc)) return 1;
    HWND parent = make(NULL, 400, 300);
    if (!parent) return 1;
    for (int i = 0; i < 100; ++i) {
        HWND w = small(i % 2 ? parent : NULL);
        if (!w || !DestroyWindow(w)) return 1;
    }
    if (detail || speed) {
        if (!messages(parent, detail) || !DestroyWindow(parent)) return 1;
        puts("END");
        return 0;
    }
    RECT rect;
    LONGLONG start = ticks();
    for (int i = 0; i < RECT_SAMPLES; ++i)
        if (!GetWindowRect(parent, &rect)) return 1;
    report("GetWindowRect", ticks() - start, RECT_SAMPLES);
    start = ticks();
    for (int i = 0; i < KEY_SAMPLES; ++i) GetAsyncKeyState(VK_SHIFT);
    report("GetAsyncKeyState", ticks() - start, KEY_SAMPLES);
    if (!life(NULL, split ? 10 : 4000, split) || !life(parent, split ? 10 : 4000, split)
        || !DestroyWindow(parent) || ((more || split) && !visible(split))) return 1;
    puts("END");
    return 0;
}
