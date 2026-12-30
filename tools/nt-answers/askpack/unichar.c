// SPDX-License-Identifier: MIT
// 微软 WM_UNICHAR、DefWindowProc、IsWindowUnicode 和 keyedges.c 的六个输入。
// 只给自己的隐藏窗口发送一条。A、W 和每个标量各自启动，s 表示同步、q 表示回队。
#include <windows.h>
#include <stdio.h>

static char phase = 's';

static LRESULT CALLBACK record(HWND w, UINT m, WPARAM key, LPARAM flags)
{
    if (m == WM_CHAR || m == WM_UNICHAR || m == WM_DEADCHAR || m == WM_SYSCHAR || m == WM_SYSDEADCHAR) {
        printf(" %c:%x,%lx,%lx", phase, m, (ULONG)key, (ULONG)flags);
        if (m == WM_CHAR || m == WM_SYSCHAR) return 0;
    }
    return IsWindowUnicode(w) ? DefWindowProcW(w, m, key, flags) : DefWindowProcA(w, m, key, flags);
}

int main(int argc, char **argv)
{
    static const unsigned values[] = {UNICODE_NOCHAR, 'q', 0x20ac, 0x1f600, 0xd800, 0x110000};
    if (argc != 2 || strlen(argv[1]) != 2 || !strchr("AW", argv[1][0]) ||
        argv[1][1] < '0' || argv[1][1] > '5') return 1;
    HINSTANCE app = GetModuleHandleW(NULL);
    WNDCLASSW wc = {0};
    WNDCLASSA ac = {0};
    wc.lpfnWndProc = ac.lpfnWndProc = record;
    wc.hInstance = ac.hInstance = app;
    wc.lpszClassName = L"KeysW";
    ac.lpszClassName = "KeysA";
    ATOM atom = argv[1][0] == 'W' ? RegisterClassW(&wc) : RegisterClassA(&ac);
    if (!atom) return 2;
    HWND w = CreateWindowW((LPCWSTR)(ULONG_PTR)atom, L"", WS_OVERLAPPEDWINDOW,
                           0, 0, 100, 80, NULL, NULL, app, NULL);
    if (!w) return 3;
    unsigned value = values[argv[1][1] - '0'];
    printf("Uni/%s value=%x", argv[1], value);
    LRESULT ret = SendMessageW(w, WM_UNICHAR, value, 0x401e0003);
    printf(" ret=%lld", (long long)ret);
    phase = 'q';
    MSG msg;
    while (PeekMessageW(&msg, w, WM_CHAR, WM_UNICHAR, PM_REMOVE)) DispatchMessageW(&msg);
    puts("");
    DestroyWindow(w);
    return 0;
}
