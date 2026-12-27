// SPDX-License-Identifier: MIT
// 文档「SetParent」「GetAncestor」「GetWindowRect」「GetDpiForWindow」：把画面接到还没显示的主窗口里，再从画面找主窗口。
// x86_64-w64-mingw32-gcc -O1 -static viewbounds.c -o viewbounds.exe -luser32
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

int main(void) {
    HWND w = CreateWindowW(L"STATIC", L"", WS_POPUP, 10, 10, 500, 600, 0, 0, 0, 0);
    HWND v = CreateWindowW(L"STATIC", L"", WS_CHILD, 0, 0, 20, 20, HWND_MESSAGE, 0, 0, 0);
    printf("答 View/建成\t%d\n", w && v);
    SetParent(v, w);
    HWND root = GetAncestor(v, GA_ROOT);
    printf("答 View/根\t%d\n", root && root == w);
    RECT r = {0};
    int ok = GetWindowRect(root, &r);
    printf("答 View/位置\t%d %ld %ld %ld %ld\n", ok, r.left, r.top, r.right, r.bottom);
    printf("答 View/DPI\t%d\n", GetDpiForWindow(root) != 0);
    DestroyWindow(w);
    if (IsWindow(v)) DestroyWindow(v);
    puts("END");
}
