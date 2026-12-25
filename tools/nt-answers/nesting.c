/* SPDX-License-Identifier: MIT
 * 窗口回调一层套一层，真 Windows 到第几层不再往下发、那时调用答什么。答案（64 位、32 位）在 nesting/。库：-luser32 */
#include <windows.h>
#include <stdio.h>
static int kind, depth, deepest, stops; static DWORD first_err; static long first_ret; static HWND w; static char *base, *low;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp)
{
    char here; int was; long r = 0; static int limit = 200000;
    if (!kind || !(m == WM_SIZE || m == WM_USER || m == WM_STYLECHANGED || m == WM_SETTEXT || m == WM_ENABLE)) return DefWindowProcW(h, m, wp, lp);
    if ((kind == 2 || kind == 5) && m != WM_USER) return DefWindowProcW(h, m, wp, lp);
    if ((kind == 1 || kind == 3 || kind == 4) && m != WM_SIZE) return DefWindowProcW(h, m, wp, lp);
    if (kind == 6 && m != WM_STYLECHANGED) return DefWindowProcW(h, m, wp, lp);
    if (kind == 7 && m != WM_ENABLE) return DefWindowProcW(h, m, wp, lp);
    if (depth >= limit || stops) return 0;
    depth++; if (depth > deepest) { deepest = depth; if (&here < low) low = &here; }
    was = deepest; SetLastError(0xdead);
    switch (kind) {
    case 1: r = SetWindowPos(h, NULL, 0, 0, 100 + depth % 50, 50, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); break;
    case 2: r = (long)SendMessageW(h, WM_USER, 0, 0); break;
    case 3: r = ShowScrollBar(h, SB_VERT, !(GetWindowLongW(h, GWL_STYLE) & WS_VSCROLL)); break;
    case 4: r = MoveWindow(h, 0, 0, 100 + depth % 50, 50, FALSE); break;
    case 5: r = (long)SendMessageA(h, WM_USER, 0, 0); break;
    case 6: r = SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) ^ 1); break;
    case 7: r = EnableWindow(h, depth & 1); break;
    }
    if (deepest == was && !stops) { stops = depth; first_ret = r; first_err = GetLastError(); }
    depth--; return 0;
}
static DWORD WINAPI go(void *arg)
{
    WNDCLASSW c = {0}; HWND top; char here; (void)arg; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"deep"; RegisterClassW(&c);
    for (int k = 1; k < 8; k++) {
        top = CreateWindowExW(0, L"deep", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 400, 300, NULL, NULL, GetModuleHandleW(NULL), NULL);
        w = CreateWindowExW(0, L"deep", L"", WS_CHILD | WS_VISIBLE, 0, 0, 200, 100, top, NULL, GetModuleHandleW(NULL), NULL);
        depth = deepest = stops = 0; first_ret = -1; low = base = &here; kind = k;
        if (k == 2) SendMessageW(w, WM_USER, 0, 0); else if (k == 5) SendMessageA(w, WM_USER, 0, 0); else if (k == 6) SetWindowLongW(w, GWL_STYLE, GetWindowLongW(w, GWL_STYLE) ^ 1); else if (k == 7) EnableWindow(w, FALSE); else SetWindowPos(w, NULL, 0, 0, 99, 50, SWP_NOMOVE | SWP_NOZORDER);
        kind = 0; printf("kind %d deepest %d ret %ld err %lx stack %ld each %ld\n", k, deepest, first_ret, first_err, (long)(base - low), deepest ? (long)((base - low) / deepest) : 0); fflush(stdout); DestroyWindow(top);
    }
    return 0;
}
int main(void) { HANDLE t = CreateThread(NULL, sizeof(void *) == 8 ? 0x40000000 : 0x20000000, go, NULL, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL); WaitForSingleObject(t, 50000); printf("end\n"); return 0; }
