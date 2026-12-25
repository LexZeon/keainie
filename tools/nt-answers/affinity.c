/* SPDX-License-Identifier: MIT
 * 不让截的窗口（文档「SetWindowDisplayAffinity」「GetWindowDisplayAffinity」）：哪些值收、哪些窗口设得上、错误码。
 * 每行 Affinity/<题>\t<答案>。库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

static void one(const char *name, HWND w, DWORD v)
{
    DWORD now = 0x55, code, code2;
    BOOL set, get;
    SetLastError(777);
    set = SetWindowDisplayAffinity(w, v);
    code = GetLastError();
    SetLastError(777);
    get = GetWindowDisplayAffinity(w, &now);
    code2 = GetLastError();
    printf("Affinity/%s\tset=%d,%lu get=%d,%lu now=%lx\n", name, set, code, get, code2, now);
    fflush(stdout);
}
int main(void)
{
    HWND top = CreateWindowExW(0, L"Static", L"t", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 200, 100, NULL, NULL, NULL, NULL);
    HWND kid = CreateWindowExW(0, L"Static", L"k", WS_CHILD | WS_VISIBLE, 5, 5, 20, 20, top, NULL, NULL, NULL);
    HWND hidden = CreateWindowExW(0, L"Static", L"h", WS_POPUP, 50, 50, 20, 20, NULL, NULL, NULL, NULL);
    HWND layered = CreateWindowExW(WS_EX_LAYERED, L"Static", L"l", WS_POPUP | WS_VISIBLE, 50, 50, 20, 20, NULL, NULL, NULL, NULL);
    DWORD_PTR r;
    one("fresh", top, 0);
    one("monitor", top, 1);
    one("exclude", top, 0x11);
    one("two", top, 2);
    one("ten", top, 0x10);
    one("high", top, 0x80000001);
    one("off", top, 0);
    one("kid", kid, 1);
    one("hidden", hidden, 1);
    one("layered", layered, 1);
    one("message", CreateWindowExW(0, L"Static", L"m", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL), 1);
    one("bad", (HWND)0x1234, 1);
    one("null", NULL, 1);
    one("desktop", GetDesktopWindow(), 1);
    one("shell", GetShellWindow() ? GetShellWindow() : FindWindowW(L"Shell_TrayWnd", NULL), 1);
    SetLastError(777);
    r = GetWindowDisplayAffinity(top, NULL);
    printf("Affinity/nowhere\tget=%d,%lu\n", (int)r, GetLastError());
    return 0;
}
