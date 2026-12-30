// SPDX-License-Identifier: MIT
// 文档「ImmGetDefaultIMEWnd」和 w_ask.h 的 as_imc：同线程两个顶层、一个子窗口，关掉主人前后。
// 链接时加 -limm32。
#include <windows.h>
#include <imm.h>
#include <stdio.h>
static void ask(int step, HWND a, HWND b, HWND kid) {
    HWND first = ImmGetDefaultIMEWnd(a), second = ImmGetDefaultIMEWnd(b);
    WCHAR name[32] = {0};
    GetClassNameW(second, name, 32);
    printf("ImeWindow/%d\t%d %d %d %d %d %d %d %d\n", step, IsWindow(second), first == second,
           ImmGetDefaultIMEWnd(kid) == second, ImmGetDefaultIMEWnd(NULL) == second, IsWindowVisible(second),
           GetWindow(second, GW_OWNER) == a, GetWindow(second, GW_OWNER) == b, !lstrcmpiW(name, L"IME"));
}
int main(void) {
    printf("ImeWindow/before\t%d\n", ImmGetDefaultIMEWnd(NULL) != NULL);
    HWND a = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0,0,100,100,NULL,NULL,NULL,NULL);
    HWND b = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0,0,100,100,NULL,NULL,NULL,NULL);
    HWND kid = CreateWindowW(L"STATIC", L"", WS_CHILD, 0,0,10,10,a,NULL,NULL,NULL);
    if (!a || !b || !kid) return 1;
    ask(0, a, b, kid);
    DestroyWindow(a);
    ask(1, a, b, kid);
    ImmDisableIME(0);
    ask(2, a, b, kid);
    DestroyWindow(b);
    puts("END");
    return 0;
}
