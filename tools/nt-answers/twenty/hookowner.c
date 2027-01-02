/* SPDX-License-Identifier: MIT
 * 挂钩子的线程退了，它给别的线程挂的、给自己挂的钩子还在不在。 */
#include <windows.h>
#include <stdio.h>
static HHOOK h[3]; static int seen; static DWORD first;
static LRESULT CALLBACK call(int c, WPARAM w, LPARAM l) { if (c >= 0) seen++; return CallNextHookEx(0, c, w, l); }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) { return m == WM_USER ? 5 : DefWindowProcA(w, m, a, l); }
static DWORD WINAPI hooker(void *p) { h[0] = SetWindowsHookExA(WH_CALLWNDPROC, call, 0, first); h[1] = SetWindowsHookExA(WH_GETMESSAGE, call, 0, first); SetEvent(((HANDLE *)p)[0]); WaitForSingleObject(((HANDLE *)p)[1], INFINITE); return 0; }
int main(void)
{
    WNDCLASSA c = {0}; HWND w; HANDLE e[2] = { CreateEventA(0, 0, 0, 0), CreateEventA(0, 0, 0, 0) }, t; MSG m; int r;
    first = GetCurrentThreadId(); c.lpfnWndProc = proc; c.lpszClassName = "hookowner"; RegisterClassA(&c); w = CreateWindowExA(0, "hookowner", "", 0, 0, 0, 9, 9, HWND_MESSAGE, 0, 0, 0);
    t = CreateThread(0, 0, hooker, e, 0, 0); WaitForSingleObject(e[0], INFINITE); printf("hooked %d %d\n", !!h[0], !!h[1]);
    seen = 0; SendMessageA(w, WM_USER, 0, 0); printf("thread alive, sent: %d\n", seen); seen = 0; PostMessageA(w, WM_USER, 0, 0); while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); printf("thread alive, posted: %d\n", seen != 0);
    SetEvent(e[1]); WaitForSingleObject(t, INFINITE); Sleep(100);
    seen = 0; SendMessageA(w, WM_USER, 0, 0); printf("thread gone, sent: %d\n", seen); seen = 0; PostMessageA(w, WM_USER, 0, 0); while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); printf("thread gone, posted: %d\n", seen != 0);
    SetLastError(777); r = UnhookWindowsHookEx(h[0]); printf("unhook %d error %lu\n", r, r ? 0 : GetLastError()); SetLastError(777); r = UnhookWindowsHookEx(h[1]); printf("unhook %d error %lu\n", r, r ? 0 : GetLastError());
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
