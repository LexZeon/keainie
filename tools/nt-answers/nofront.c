/* 自己的窗口都藏起来以后，前台窗口是谁、是哪个程序的（文档「GetForegroundWindow」、「GetShellWindow」、「GetWindowThreadProcessId」）。
   截屏的程序先藏自己再问前台是谁、它的进程叫什么 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static int brief; /* 轮到别人的，是谁看这台机器上还开着什么，只看有没有 */
static void who(const char *when, HWND w)
{
    char c[64] = "-", t[64] = "", p[MAX_PATH] = "-", *n; DWORD id = 0, size = MAX_PATH, tid; HANDLE h; RECT r = {0};
    tid = w ? GetWindowThreadProcessId(w, &id) : 0; if (w) { GetClassNameA(w, c, 64); GetWindowTextA(w, t, 64); GetWindowRect(w, &r); }
    h = id ? OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id) : NULL; if (h) { QueryFullProcessImageNameA(h, 0, p, &size); CloseHandle(h); }
    n = strrchr(p, '\\'); n = n ? n + 1 : p;
    if (id == GetCurrentProcessId()) n = "self";
    if (brief) printf("%s: window %d thread %d\n", when, w != NULL, tid != 0);
    else printf("%s: window %d class %s title [%s] process %s visible %d thread %d whole screen %d\n", when, w != NULL, c, t, n, IsWindowVisible(w), tid != 0, r.right >= GetSystemMetrics(SM_CXSCREEN));
}
static void pump(int ms) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < (DWORD)ms) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); } }
int main(void)
{
    WNDCLASSA k; HWND w;
    memset(&k, 0, sizeof k); k.lpfnWndProc = DefWindowProcA; k.lpszClassName = "mine"; RegisterClassA(&k);
    who("shell", GetShellWindow()); who("desktop", GetDesktopWindow());
    w = CreateWindowA("mine", "mine", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, 0, 0, 0, 0); pump(300);
    who("shown", GetForegroundWindow()); ShowWindow(w, SW_HIDE); brief = 1; who("hidden at once", GetForegroundWindow()); pump(300); who("hidden later", GetForegroundWindow()); brief = 0;
    ShowWindow(w, SW_SHOW); pump(200); who("shown again", GetForegroundWindow()); ShowWindow(w, SW_MINIMIZE); pump(300); brief = 1; who("minimized", GetForegroundWindow()); brief = 0;
    SetForegroundWindow(GetShellWindow()); pump(200); who("shell asked", GetForegroundWindow());
    DestroyWindow(w); pump(200); who("destroyed", GetForegroundWindow());
    return 0;
}
