/* SPDX-License-Identifier: MIT
 * 程序第一次开窗多等多久（BACKLOG B119，ADR 0274）：注册类、建窗口、第一次显示加画、
 * 消息循环里最长的一次卡顿、第二扇窗口的建和显示，各段用 QueryPerformanceCounter 量，单位毫秒。
 *
 *   firstwin.exe          照常
 *   firstwin.exe noime    建窗口前 ImmDisableIME(0)：这个线程不起输入法，和照常的比就是输入法那一份
 *   firstwin.exe refresh  只在 Wine 上用：显示完再调 3 次 Wine 的 win32u!NtUserCallNoParam(6)，
 *                         就是 Mac 驱动在程序每次被激活时做的「显示器变了」（强制重查显示设备、给桌面窗口发 WM_DISPLAYCHANGE），
 *                         量每次多久。6 是 Wine 的 include/ntuser.h 里 NtUserCallNoParam_DisplayModeChanged 的号，和 Windows 不兼容
 *
 * 打一行：create show pump_longest pump_longest_at display_change second_create second_show foreground ime
 */
#include <windows.h>
#include <imm.h>
#include <stdio.h>
#include <string.h>

static LARGE_INTEGER freq, start;
static double longest, longest_at;
static double refresh_ms[3];
static int display_changes;

static double now_ms(void)
{
    LARGE_INTEGER n;
    QueryPerformanceCounter(&n);
    return (double)(n.QuadPart - start.QuadPart) * 1000.0 / (double)freq.QuadPart;
}

static LRESULT CALLBACK proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_DISPLAYCHANGE) display_changes++;
    if (msg == WM_PAINT)
    {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        FillRect(dc, &ps.rcPaint, (HBRUSH)(COLOR_WINDOW + 1));
        EndPaint(hwnd, &ps);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

/* 转消息到 until 毫秒；记下一次取完队列里所有消息花得最久的那一次 */
static void pump(double until)
{
    MSG msg;
    while (now_ms() < until)
    {
        double a = now_ms(), b;
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE))
        {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        b = now_ms();
        if (b - a > longest)
        {
            longest = b - a;
            longest_at = a;
        }
        MsgWaitForMultipleObjects(0, NULL, FALSE, 5, QS_ALLINPUT);
    }
}

static HWND make(const wchar_t *title, int x)
{
    return CreateWindowExW(0, L"firstwin", title, WS_OVERLAPPEDWINDOW, x, 100, 320, 200, NULL, NULL,
                           GetModuleHandleW(NULL), NULL);
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    double t_create, t_show, t_create2, t_show2, show_at;
    HWND a, b;
    int noime = argc > 1 && !strcmp(argv[1], "noime");
    int refresh = argc > 1 && !strcmp(argv[1], "refresh");

    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&start);
    if (noime) ImmDisableIME(0);

    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"firstwin";
    RegisterClassW(&wc);

    t_create = now_ms();
    a = make(L"firstwin a", 100);
    t_create = now_ms() - t_create;

    show_at = now_ms();
    ShowWindow(a, SW_SHOW);
    UpdateWindow(a);
    t_show = now_ms() - show_at;

    pump(show_at + 1500);
    if (refresh)
    {
        typedef ULONG_PTR(WINAPI * call_no_param)(ULONG);
        call_no_param call = (call_no_param)(void *)GetProcAddress(GetModuleHandleW(L"win32u.dll"), "NtUserCallNoParam");
        for (int i = 0; call && i < 3; i++)
        {
            double t = now_ms();
            call(6);
            refresh_ms[i] = now_ms() - t;
            pump(now_ms() + 300);
        }
    }

    t_create2 = now_ms();
    b = make(L"firstwin b", 460);
    t_create2 = now_ms() - t_create2;
    t_show2 = now_ms();
    ShowWindow(b, SW_SHOW);
    UpdateWindow(b);
    t_show2 = now_ms() - t_show2;
    pump(now_ms() + 200);

    printf("create=%.1f show=%.1f pump_longest=%.1f pump_longest_at=%.0f display_change=%d second_create=%.1f "
           "second_show=%.1f foreground=%d ime=%s refresh=%.1f,%.1f,%.1f\n",
           t_create, t_show, longest, longest_at - show_at, display_changes, t_create2, t_show2,
           GetForegroundWindow() == a || GetForegroundWindow() == b, noime ? "off" : "on", refresh_ms[0], refresh_ms[1],
           refresh_ms[2]);
    fflush(stdout);
    DestroyWindow(b);
    DestroyWindow(a);
    return 0;
}
