// SPDX-License-Identifier: MIT
// 抄屏幕（GetDC(0) + BitBlt）抄得到别的程序的窗口：截图、取色、录屏的软件都这样看桌面。
// 自己开两个 capture.exe：B 是红绿两半的窗口，C 是半透明的蓝窗口、一扇看不见的窗口；A 也开一扇盖住 B 的一角。
// 每个点抄四种：BitBlt、BitBlt 带 CAPTUREBLT、GetPixel、CreateCompatibleBitmap 整块抄再取。
// 编：x86_64-w64-mingw32-gcc -O2 -o capture.exe capture.c -luser32 -lgdi32
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define X 200
#define Y 200
static COLORREF one = RGB(200, 16, 32), two = RGB(8, 180, 40);

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        RECT r, half;
        HDC dc = BeginPaint(w, &ps);
        HBRUSH left = CreateSolidBrush(one), right = CreateSolidBrush(two);
        GetClientRect(w, &r);
        half = r;
        half.right /= 2;
        FillRect(dc, &half, left);
        half.left = half.right;
        half.right = r.right;
        FillRect(dc, &half, right);
        DeleteObject(left);
        DeleteObject(right);
        EndPaint(w, &ps);
        return 0;
    }
    if (m == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcA(w, m, a, b);
}

static HWND window(const char *name, DWORD ex, int x, int y, int cx, int cy, BOOL shown)
{
    WNDCLASSA c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleA(0), .lpszClassName = "capture" };
    RegisterClassA(&c);
    HWND w = CreateWindowExA(ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "capture", name, WS_POPUP, x, y, cx, cy, 0, 0,
                             c.hInstance, 0);
    if (ex & WS_EX_LAYERED) SetLayeredWindowAttributes(w, 0, 128, LWA_ALPHA);
    if (shown) {
        ShowWindow(w, SW_SHOWNOACTIVATE);
        UpdateWindow(w);
    }
    return w;
}

static void pump(DWORD ms)
{
    DWORD until = GetTickCount() + ms;
    for (MSG m; (int)(until - GetTickCount()) > 0; MsgWaitForMultipleObjects(0, 0, FALSE, 20, QS_ALLINPUT))
        while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
}

static HANDLE start(const char *name)
{
    char exe[MAX_PATH], line[MAX_PATH + 8];
    STARTUPINFOA si = { sizeof si };
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(0, exe, sizeof exe);
    sprintf(line, "\"%s\" %s", exe, name);
    if (!CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) ExitProcess(9);
    return pi.hProcess;
}

static COLORREF taken(HDC screen, int x, int y, DWORD rop)
{
    HDC dc = CreateCompatibleDC(screen);
    HBITMAP bitmap = CreateCompatibleBitmap(screen, 5, 5);
    HGDIOBJ old = SelectObject(dc, bitmap);
    BitBlt(dc, 0, 0, 5, 5, screen, x - 2, y - 2, rop);
    COLORREF color = GetPixel(dc, 2, 2);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    return color;
}

static void look(const char *what, int x, int y)
{
    HDC screen = GetDC(0);
    HDC dc = CreateCompatibleDC(screen);
    HBITMAP bitmap = CreateCompatibleBitmap(screen, 400, 300);
    HGDIOBJ old = SelectObject(dc, bitmap);
    BitBlt(dc, 0, 0, 400, 300, screen, X, Y, SRCCOPY | CAPTUREBLT);
    printf("%-22s blt %06lx with %06lx pixel %06lx whole %06lx\n", what, taken(screen, x, y, SRCCOPY),
           taken(screen, x, y, SRCCOPY | CAPTUREBLT), GetPixel(screen, x, y), GetPixel(dc, x - X, y - Y));
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(0, screen);
}

static HWND wait_for(const char *name)
{
    HWND w = 0;
    for (int i = 0; i < 500 && !w; i++) {
        pump(20);
        w = FindWindowA("capture", name);
    }
    return w;
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "B")) {
        window("B", 0, X, Y, 200, 100, TRUE);
    } else if (argc > 1 && !strcmp(argv[1], "C")) {
        one = two = RGB(0, 0, 250);
        window("hidden", 0, X, Y, 200, 100, FALSE);
        window("C", WS_EX_LAYERED, X + 20, Y + 60, 160, 100, TRUE);
    } else {
        // 底下垫一扇自己的，颜色就不看桌面是什么
        one = two = RGB(240, 240, 240);
        window("under", 0, X - 20, Y - 20, 300, 260, TRUE);
        pump(200);
        HANDLE b = start("B");
        HWND his = wait_for("B");
        HANDLE c = start("C");
        HWND other = wait_for("C");
        pump(1500);
        look("his left", X + 30, Y + 30);
        look("his right", X + 170, Y + 30);
        look("beside him", X + 230, Y + 30);
        look("faint over his left", X + 50, Y + 80);
        look("faint over his right", X + 150, Y + 80);
        look("faint over mine", X + 50, Y + 130);
        one = two = RGB(16, 32, 64);
        HWND mine = window("over", 0, X + 10, Y + 10, 60, 40, TRUE);
        pump(500);
        look("mine over his", X + 30, Y + 30);
        look("his beside mine", X + 80, Y + 30);
        SetWindowPos(his, 0, X, Y + 5, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        pump(500);
        look("he moved: above", X + 90, Y + 2);
        look("he moved: in", X + 90, Y + 102);
        ShowWindow(mine, SW_HIDE);
        ShowWindow(his, SW_HIDE);
        pump(500);
        look("he hid", X + 30, Y + 30);
        look("faint alone", X + 50, Y + 80);
        PostMessageA(his, WM_CLOSE, 0, 0);
        PostMessageA(other, WM_CLOSE, 0, 0);
        printf("gone %lu %lu\n", WaitForSingleObject(b, 5000), WaitForSingleObject(c, 5000));
        return 0;
    }
    for (MSG m; GetMessageA(&m, 0, 0, 0) > 0;) DispatchMessageA(&m);
    return 0;
}
