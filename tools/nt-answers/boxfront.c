/* 干活的线程弹的消息框排在主窗口上面还是下面（文档「MessageBox」、「SetForegroundWindow」）。每一样各起一个进程，次序不互相影响。
   touch：主窗口出来以前，那条线程碰过消息队列没有；owner：框的主人是不是主窗口；busy：弹框以前主窗口先弹过一个自己的框、关掉了 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
static HWND win, box; static int owner, answer; static HANDLE go, ready;
static BOOL CALLBACK pick(HWND w, LPARAM p) { char c[32]; DWORD id; GetWindowThreadProcessId(w, &id); GetClassNameA(w, c, 32); if (id == GetCurrentProcessId() && !lstrcmpA(c, "#32770") && IsWindowVisible(w)) { *(HWND *)p = w; return FALSE; } return TRUE; }
static BOOL CALLBACK order(HWND w, LPARAM p) { char *s = (char *)p; if (w == win) lstrcatA(s, "w"); if (w == box) lstrcatA(s, "b"); return TRUE; }
static DWORD WINAPI work(void *touch) { MSG m; if (touch) PeekMessageA(&m, 0, 0, 0, PM_NOREMOVE); SetEvent(ready); WaitForSingleObject(go, INFINITE); answer = MessageBoxA(owner ? win : NULL, "text", "box", MB_YESNO | MB_ICONEXCLAMATION); return 0; }
static void pump(int ms) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < (DWORD)ms) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageA(&m); } Sleep(5); } }
static void CALLBACK shut(HWND a, UINT b, UINT_PTR c, DWORD d) { HWND w = NULL; (void)a; (void)b; (void)d; KillTimer(NULL, c); EnumWindows(pick, (LPARAM)&w); if (w) PostMessageA(w, WM_COMMAND, IDNO, 0); }
static void one(int touch, int own, int busy, int late)
{
    HANDLE t = NULL; char s[16] = ""; WNDCLASSA k; HWND fore; int i;
    owner = own; go = CreateEventA(0, 0, 0, 0); ready = CreateEventA(0, 0, 0, 0);
    if (!late) { t = CreateThread(0, 0, work, (void *)(INT_PTR)touch, 0, 0); WaitForSingleObject(ready, INFINITE); }
    memset(&k, 0, sizeof k); k.lpfnWndProc = DefWindowProcA; k.lpszClassName = "main"; k.hbrBackground = (HBRUSH)6; RegisterClassA(&k);
    win = CreateWindowA("main", "main", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 500, 400, 0, 0, 0, 0);
    pump(300);
    if (busy) { SetTimer(NULL, 0, 300, shut); MessageBoxA(win, "ask", "ask", MB_YESNO); pump(200); }
    if (late) { t = CreateThread(0, 0, work, (void *)(INT_PTR)touch, 0, 0); WaitForSingleObject(ready, INFINITE); }
    fore = GetForegroundWindow(); SetEvent(go);
    for (i = 0; i < 20 && !box; i++) { pump(100); EnumWindows(pick, (LPARAM)&box); }
    pump(300); EnumWindows(order, (LPARAM)s);
    printf("late %d touch %d owner %d busy %d: before %s, order %s, front %s\n", late, touch, own, busy, fore == win ? "main" : "other", s, GetForegroundWindow() == box ? "box" : GetForegroundWindow() == win ? "main" : "other");
    if (box) PostMessageA(box, WM_COMMAND, IDNO, 0);
    pump(300); (void)t;
}
int main(int c, char **v)
{
    int i; char me[MAX_PATH], line[400]; STARTUPINFOA si; PROCESS_INFORMATION pi;
    if (c > 1) { i = atoi(v[1]); one(i & 1, i >> 1 & 1, i >> 2 & 1, i >> 3 & 1); fflush(stdout); return 0; }
    GetModuleFileNameA(0, me, MAX_PATH);
    for (i = 0; i < 16; i++) { memset(&si, 0, sizeof si); si.cb = sizeof si; snprintf(line, sizeof line, "\"%s\" %d", me, i); if (CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) { WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); } }
    return 0;
}
