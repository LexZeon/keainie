// SPDX-License-Identifier: MIT
// Mac 真输入题（ADR 0272）：开一个窗口，按顺序打出收到的每条键盘、鼠标消息，最后打线程看到的几个键和光标。
// 底座照 macinput/script.txt 往 AppKit 的事件队列放造好的事件（环境变量 KEAINIE_BASE_FAKE_INPUT），和真的键盘鼠标走同一条路；
// 打出的和 macinput/expected.tsv 比（macinput.sh）。期望的消息照 ADR 0271 里真 Windows 答过的规矩写：
// Mac 的键按美式键盘的同一个位置换成虚拟键、扫描码，Option 当 Alt。
// 普通窗口：底座在顶层窗口显示时建 Mac 那一半（ADR 0275；以前只给 D3D 的建，这里要建 D3D11 交换链）。
// 最多等 10 秒（SetTimer、GetMessage，ADR 0273）。脚本最后点关闭按钮（ADR 0276）：收到 WM_SYSCOMMAND(SC_CLOSE)、WM_CLOSE，
// 程序不关；再按两次 Cmd-Q（ADR 0279）：程序对 WM_QUERYENDSESSION 一律答 FALSE（有的游戏就这样）。第一次收到 WM_ENDSESSION(FALSE)，
// 接着跑；第二次紧跟着按，底座强制：照样问，再发 WM_ENDSESSION(TRUE)、WM_CLOSE（真 Windows 的重启管理器强制关一个程序时这样），
// 这次交给 DefWindowProc 关掉，WM_DESTROY 时 PostQuitMessage，程序自己退、退出码 0。线程看到的几个键和光标在第一次问的时候打。
// 关以前按两次 F11（ADR 0280）：照程序切无边框全屏的常见写法（GetWindowPlacement 记下位置、GetMonitorInfo 拿显示器的矩形、
// SetWindowLong 去掉 WS_OVERLAPPEDWINDOW、SetWindowPos 盖满屏带 SWP_FRAMECHANGED）切过去，再切回来；
// 脚本的 frame 读 Mac 窗口的样式、盖没盖满屏、程序的 presentationOptions（盖满屏时藏起菜单栏和 Dock）。
// 再按 F 把光标关在客户区 (10,10)-(110,60) 里、藏起来（ClipCursor、ShowCursor，ADR 0287），脚本造只带移动量的鼠标事件，
// 光标要夹在那块里（右下不含）；按 G 打光标在哪、关在哪，放开、显示。
// 再按 M（松开时）弹出错框 MessageBoxW（MB_OK | MB_ICONERROR，ADR 0290）：脚本的 dialog 读最新那个 Mac 窗口的标题、画面上有没有字，
// 再在框的客户区 (104,62)（另一条线程打到 stderr 的确定按钮中心）点一下，MessageBoxW 答 IDOK（1）；光标挪回 (13,12)，后面打的光标位置和屏幕多大无关。
// 按下 M 的 WM_CHAR 在弹以前就到了，松开时队列里没有别的消息。
//
// 编译（mingw-w64）：x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o macinput.exe macinput.c -luser32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>

static int seen, queries, closes;
static POINT origin;
static WINDOWPLACEMENT before;

static void state(void) {
    POINT at;
    GetCursorPos(&at);
    printf("MacInput/state\tshift=%04x menu=%04x a=%04x cursor=%ld,%ld\n", (unsigned short)GetKeyState(VK_SHIFT),
           (unsigned short)GetKeyState(VK_MENU), (unsigned short)GetKeyState('A'), at.x - origin.x, at.y - origin.y);
    fflush(stdout);
}

static void say(const char *what, const char *format, ...) {
    char text[128];
    va_list args;
    va_start(args, format);
    vsnprintf(text, sizeof text, format, args);
    va_end(args);
    printf("MacInput/%02d\t%s %s\n", ++seen, what, text);
    fflush(stdout);
}

// 切无边框全屏、切回来（常见写法，ADR 0280）
static void toggle_full(HWND hwnd) {
    DWORD style = (DWORD)GetWindowLongW(hwnd, GWL_STYLE);
    if (style & WS_OVERLAPPEDWINDOW) {
        MONITORINFO mi;
        ZeroMemory(&mi, sizeof(mi));
        mi.cbSize = sizeof(mi);
        before.length = sizeof(before);
        if (GetWindowPlacement(hwnd, &before) && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mi)) {
            SetWindowLongW(hwnd, GWL_STYLE, (LONG)(style & ~WS_OVERLAPPEDWINDOW));
            SetWindowPos(hwnd, HWND_TOP, mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right - mi.rcMonitor.left,
                         mi.rcMonitor.bottom - mi.rcMonitor.top, SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
            RECT r;
            GetClientRect(hwnd, &r);
            say("full", "on %d", r.right == GetSystemMetrics(SM_CXSCREEN) && r.bottom == GetSystemMetrics(SM_CYSCREEN));
        } else {
            say("full", "failed");
        }
    } else {
        SetWindowLongW(hwnd, GWL_STYLE, (LONG)(style | WS_OVERLAPPEDWINDOW));
        SetWindowPlacement(hwnd, &before);
        SetWindowPos(hwnd, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        RECT r;
        GetWindowRect(hwnd, &r);
        say("full", "off %ld,%ld %ldx%ld", r.left, r.top, r.right - r.left, r.bottom - r.top);
    }
}

// 关光标（ADR 0287）：F 关、藏；G 打在哪、关在哪（客户区坐标），放开、显示
// 出错框出来以后找到它；确定按钮中心在框的客户区哪一点打到 stderr（脚本的 click 照它点；摆法是借来的 user32 排的，不进期望）
static DWORD WINAPI find_box(void *unused) {
    int i;
    (void)unused;
    for (i = 0; i < 300; i++) {
        HWND box = FindWindowW(L"#32770", L"Keainie box");
        HWND button = box ? FindWindowExW(box, NULL, L"Button", NULL) : NULL;
        RECT r;
        if (button && IsWindowVisible(box) && GetWindowRect(button, &r)) {
            POINT center = {(r.left + r.right) / 2, (r.top + r.bottom) / 2};
            ScreenToClient(box, &center);
            printf("MacInput/boxbutton\tfound\n");
            fflush(stdout);
            fprintf(stderr, "确定按钮在出错框客户区的 %ld,%ld\n", center.x, center.y);
            return 0;
        }
        Sleep(10);
    }
    printf("MacInput/boxbutton\tnone\n");
    fflush(stdout);
    return 0;
}

static void clip(BOOL on) {
    POINT at;
    RECT r;
    if (on) {
        SetRect(&r, origin.x + 10, origin.y + 10, origin.x + 110, origin.y + 60);
        say("clip", "%d hide=%d", ClipCursor(&r), ShowCursor(FALSE));
        return;
    }
    GetCursorPos(&at);
    GetClipCursor(&r);
    say("clipped", "%ld,%ld in %ld,%ld,%ld,%ld", at.x - origin.x, at.y - origin.y, r.left - origin.x, r.top - origin.y,
        r.right - origin.x, r.bottom - origin.y);
    say("unclip", "%d show=%d", ClipCursor(NULL), ShowCursor(TRUE));
}

static LRESULT CALLBACK proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    short x = (short)LOWORD(lparam), y = (short)HIWORD(lparam);
    switch (message) {
    case WM_KEYDOWN:
    case WM_KEYUP:
    case WM_SYSKEYDOWN:
    case WM_SYSKEYUP:
        say("key", "%04x:%x:%08lx", message, (unsigned)wparam, (unsigned long)lparam);
        if (message == WM_KEYDOWN && wparam == VK_F11)
            toggle_full(hwnd);
        if (message == WM_KEYDOWN && (wparam == 'F' || wparam == 'G'))
            clip(wparam == 'F');
        if (message == WM_KEYUP && wparam == 'M') {
            HANDLE finder = CreateThread(NULL, 0, find_box, NULL, 0, NULL);
            int answer = MessageBoxW(hwnd, L"Something went wrong.", L"Keainie box", MB_OK | MB_ICONERROR);
            say("msgbox", "%d", answer);
            if (finder) {
                WaitForSingleObject(finder, 5000);
                CloseHandle(finder);
            }
        }
        return 0;
    case WM_CHAR:
    case WM_SYSCHAR:
        say("char", "%04x:%x", message, (unsigned)wparam);
        return 0;
    case WM_MOUSEMOVE:
    case WM_LBUTTONDOWN:
    case WM_LBUTTONUP:
    case WM_RBUTTONDOWN:
    case WM_RBUTTONUP:
    case WM_MBUTTONDOWN:
    case WM_MBUTTONUP:
        say("mouse", "%04x:%x:%d,%d", message, (unsigned)wparam, x, y);
        return 0;
    case WM_SYSCOMMAND:
        say("command", "%04x", (unsigned)(wparam & 0xfff0));
        break;
    case WM_CLOSE:
        // 点关闭按钮那一次不交给 DefWindowProc：窗口留着，后面按 Cmd-Q；结束会话发来的那一次照默认的关
        say("close", "%s", "ok");
        if (++closes == 1)
            return 0;
        break;
    case WM_QUERYENDSESSION:
        if (queries == 0)
            state();
        say("query", "%08lx", (unsigned long)lparam);
        queries++;
        return FALSE;
    case WM_ENDSESSION:
        say("endsession", "%u:%08lx", (unsigned)wparam, (unsigned long)lparam);
        return 0;
    case WM_DESTROY:
        say("destroy", "%s", "ok");
        PostQuitMessage(0);
        return 0;
    case WM_PAINT: {
        // 画两块（ADR 0277）：脚本的 picture 在 Mac 窗口的画面上读回来，背景是类的白画刷
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        RECT black = {10, 10, 60, 40}, gray = {60, 10, 110, 40};
        FillRect(dc, &black, (HBRUSH)GetStockObject(BLACK_BRUSH));
        FillRect(dc, &gray, (HBRUSH)GetStockObject(GRAY_BRUSH));
        // 在内存里画好再一次拷上屏（ADR 0281）：程序自己写 DIB section 的像素，BitBlt 到客户区
        {
            BITMAPINFO bi;
            void *bits = NULL;
            HDC memory = CreateCompatibleDC(dc);
            HBITMAP dib;
            ZeroMemory(&bi, sizeof bi);
            bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            bi.bmiHeader.biWidth = 20;
            bi.bmiHeader.biHeight = -10;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            dib = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
            if (dib && bits) {
                DWORD *px = (DWORD *)bits;
                int i;
                for (i = 0; i < 20 * 10; i++) px[i] = 0x00123456;
                SelectObject(memory, dib);
                BitBlt(dc, 110, 10, 20, 10, memory, 0, 0, SRCCOPY);
            }
            DeleteDC(memory);
            if (dib) DeleteObject(dib);
        }
        EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_MOUSEWHEEL:
        // 滚轮的坐标是屏幕上的：减去客户区左上角，和窗口摆在哪无关
        say("wheel", "%d:%x:%d,%d", (short)HIWORD(wparam), LOWORD(wparam), x - origin.x, y - origin.y);
        return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

int main(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieMacInput";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH);
    if (!RegisterClassW(&wc)) {
        printf("MacInput/error\tregister %lu\n", GetLastError());
        return 1;
    }
    HWND hwnd = CreateWindowExW(0, wc.lpszClassName, L"Keainie Mac input", WS_OVERLAPPEDWINDOW, 100, 100, 400, 300, NULL,
                                NULL, wc.hInstance, NULL);
    if (!hwnd) {
        printf("MacInput/error\tcreate %lu\n", GetLastError());
        return 1;
    }
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    ClientToScreen(hwnd, &origin);
    printf("MacInput/origin\t%ld,%ld\n", origin.x, origin.y);
    fflush(stdout);
    // 第二次 Cmd-Q 以后关窗口、结束等待（macinput/script.txt）；10 秒还没结束算没做成，期望里没有 timeout 那一行
    SetTimer(hwnd, 1, 10000, NULL);
    MSG msg;
    while (GetMessageW(&msg, NULL, 0, 0) > 0) {
        if (msg.message == WM_TIMER && msg.hwnd == hwnd && msg.wParam == 1) {
            printf("MacInput/timeout\tok\n");
            break;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    KillTimer(hwnd, 1);
    printf("END\tok\n");
    fflush(stdout);
    DestroyWindow(hwnd);
    return 0;
}
