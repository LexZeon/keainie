/* SPDX-License-Identifier: MIT
 * ADR 0328。文档「QueryPerformanceCounter」：不装事件钩子，每项每轮给一次的纳秒数。
 * 依次是报事件、改标题、挪位置、显示再藏、建再销毁。第一轮热身。 */
#include <windows.h>
#include <stdio.h>

#define TIME(n, action) do { \
    QueryPerformanceCounter(&a); \
    for (int i = 0; i < (n); i++) { action; } \
    QueryPerformanceCounter(&b); \
    printf(" %.1f", (b.QuadPart - a.QuadPart) * 1e9 / f.QuadPart / (n)); \
} while (0)

int main(void) {
    LARGE_INTEGER a, b, f;
    QueryPerformanceFrequency(&f);
    HWND w = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 32, 32, NULL, NULL, NULL, NULL);
    if (!w) return 1;
    for (int j = 0; j < 6; j++) {
        TIME(40000, NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, w, 0, 0));
        TIME(4000, SetWindowTextW(w, i % 2 ? L"a" : L"b"));
        TIME(1000, SetWindowPos(w, NULL, i % 2, 0, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER));
        TIME(200, ShowWindow(w, SW_SHOWNOACTIVATE); ShowWindow(w, SW_HIDE));
        TIME(200, DestroyWindow(CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 32, 32, NULL, NULL, NULL, NULL)));
        puts("");
    }
    DestroyWindow(w);
    return 0;
}
