// SPDX-License-Identifier: MIT
// 微软「BeginDeferWindowPos」「EndDeferWindowPos」「WM_WINDOWPOSCHANGING」。
// 留住第一批，让最后一批交还一个名额，再看第一批能不能摆窗、摆窗时能不能另开一批。
// 默认只留四批。--full 只在隔离桌面跑，至多问到底座的最后一个奇数号再多一份。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HDWP held[32769];
static int watching, asked, nested, ended;
static DWORD nested_error;

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (watching && m == WM_WINDOWPOSCHANGING) {
        ++asked;
        SetLastError(0xdead);
        HDWP d = BeginDeferWindowPos(0);
        nested_error = GetLastError();
        nested = d != NULL;
        if (d) ended = !!EndDeferWindowPos(d);
    }
    return DefWindowProcW(w, m, wp, lp);
}

int main(int argc, char **argv)
{
    int full = argc == 2 && !strcmp(argv[1], "--full");
    if (argc != 1 && !full) return 1;
    WNDCLASSW cls = { .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"BatchLimit" };
    if (!RegisterClassW(&cls)) return 2;
    HWND w = CreateWindowW(cls.lpszClassName, L"", WS_POPUP, 10, 20, 60, 50, NULL, NULL, cls.hInstance, NULL);
    if (!w) return 3;
    HDWP first = BeginDeferWindowPos(1);
    if (!first) return 4;
    held[0] = DeferWindowPos(first, w, NULL, 70, 80, 0, 0, SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE);
    if (!held[0]) return 5;

    int n = 1, limit = full ? 32769 : 4;
    DWORD error = 0;
    while (n < limit) {
        SetLastError(0xdead);
        held[n] = BeginDeferWindowPos(0);
        if (!held[n]) {
            error = GetLastError();
            break;
        }
        ++n;
    }
    printf("DeferFull/open\tcount=%d stopped=%d error=%lu\n", n, n < limit, error);
    if (n > 1) {
        int freed = !!EndDeferWindowPos(held[--n]);
        SetLastError(0xdead);
        held[n] = BeginDeferWindowPos(0);
        error = GetLastError();
        printf("DeferFull/reuse\tend=%d open=%d error=%lu\n", freed, held[n] != NULL, error);
        if (held[n]) ++n;
    }
    fflush(stdout);
    watching = 1;
    int ok = !!EndDeferWindowPos(held[0]);
    watching = 0;
    int left = 0;
    for (int i = 1; i < n; ++i) if (!EndDeferWindowPos(held[i])) ++left;
    RECT r = {0};
    int got = !!GetWindowRect(w, &r);
    printf("DeferFull/first\tend=%d ask=%d nested=%d,%lu,%d rect=%d,%ld,%ld failed=%d\n",
           ok, asked, nested, nested_error, ended, got, r.left, r.top, left);
    DestroyWindow(w);
    return 0;
}
