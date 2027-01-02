/* SPDX-License-Identifier: MIT
 * 「CreateWindowExW」：重叠窗口的 x 给 CW_USEDEFAULT、又说了要显示时，y 就是显示方式。y 的每个值、几种样式、
 * 进程的头一扇窗口和启动参数里的显示方式怎么一起算。WinUI 3 的窗口给的 y 是 0（SW_HIDE），等程序叫 Activate 才亮。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static int quiet = 1; static char log_[4000]; static HWND now;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l)
{
    if (!quiet && w == now || !quiet && m == WM_NCCREATE) { now = w;
        if (m == WM_SHOWWINDOW) sprintf(log_ + strlen(log_), " show%d", (int)a); if (m == WM_ACTIVATE) sprintf(log_ + strlen(log_), " act%x", LOWORD(a));
        if (m == WM_SIZE) sprintf(log_ + strlen(log_), " size%d", (int)a); if (m == WM_WINDOWPOSCHANGING) sprintf(log_ + strlen(log_), " pos%x", ((WINDOWPOS *)l)->flags & 0xffff); }
    return DefWindowProcA(w, m, a, l);
}
static void tell(const char *t, HWND w, HWND back)
{
    printf("%s => %s%s%s %s style %08lx%s\n", t, IsWindowVisible(w) ? "visible" : "hidden", IsIconic(w) ? " iconic" : "", IsZoomed(w) ? " zoomed" : "", GetActiveWindow() == w ? "active" : GetActiveWindow() == back ? "back" : "-", GetWindowLongA(w, GWL_STYLE) & 0xffffffffu, log_);
    log_[0] = 0;
}
static void one(const char *name, DWORD style, int x, int y, HWND parent, HWND back)
{
    char t[120]; HWND w; if (back) SetActiveWindow(back); now = 0; log_[0] = 0; quiet = 0;
    w = CreateWindowExA(0, "defshow", "t", style, x, y, 300, 200, parent, 0, 0, 0); if (y == CW_USEDEFAULT) sprintf(t, "%s y default", name); else sprintf(t, "%s y %d", name, y); tell(t, w, back);
    ShowWindow(w, SW_SHOW); tell("    SW_SHOW", w, back); quiet = 1; DestroyWindow(w);
}
int main(int argc, char **argv)
{
    WNDCLASSA c = {0}; HWND back; int i; const char *k = argc > 1 ? argv[1] : "ways"; static const int ys[] = { CW_USEDEFAULT, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 50, -1, 0x8000, 0x10005 };
    c.lpfnWndProc = proc; c.lpszClassName = "defshow"; RegisterClassA(&c);
    if (!strcmp(k, "first")) {
        static const int shows[] = { -1, 0, 1, 3, 7 }; static const int y2[] = { CW_USEDEFAULT, 0, 5, 3, 60 }; int s, j;
        for (s = 0; s < 5; s++) for (j = 0; j < 5; j++) {
            STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char me[MAX_PATH], cmd[500]; GetModuleFileNameA(0, me, MAX_PATH); sprintf(cmd, "\"%s\" child %d %d", me, y2[j] == 60 ? 60 : CW_USEDEFAULT, y2[j]);
            if (shows[s] >= 0) si.dwFlags = STARTF_USESHOWWINDOW, si.wShowWindow = shows[s];
            printf("startup %d: ", shows[s]); fflush(stdout); if (CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) WaitForSingleObject(pi.hProcess, 8000); else printf("no child\n");
        }
        fflush(stdout); return 0;
    }
    /* 先建看不见的，再叫 ShowWindow：哪些命令换成启动参数里的，用掉一回算不算数 */
    if (!strcmp(k, "asked")) {
        static const int shows[] = { -1, 0, 2, 3, 7 }; static const char *const cmds[] = { "1 1", "5 5", "10 10", "4 5", "8 5", "3 5", "0 5", "9 5", "2 5", "100 5", "200 5", "300 5", "400 5" }; int s, j;
        for (s = 0; s < 5; s++) for (j = 0; j < 13; j++) {
            STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char me[MAX_PATH], cmd[500]; GetModuleFileNameA(0, me, MAX_PATH); sprintf(cmd, "\"%s\" show %s", me, cmds[j]);
            if (shows[s] >= 0) si.dwFlags = STARTF_USESHOWWINDOW, si.wShowWindow = shows[s];
            printf("startup %d: ", shows[s]); fflush(stdout); if (CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) WaitForSingleObject(pi.hProcess, 8000); else printf("no child\n");
        }
        fflush(stdout); return 0;
    }
    if (!strcmp(k, "show")) { /* 100：头一扇是弹出窗口；200：头一扇是亮着建的弹出窗口；300：头一扇只收消息；400：头一扇有主人 */
        int a = atoi(argv[2]), b = atoi(argv[3]); char t[60]; HWND w, o = 0;
        if (a == 300) { CreateWindowExA(0, "defshow", "m", 0, 0, 0, 9, 9, HWND_MESSAGE, 0, 0, 0); }
        if (a == 400) { o = CreateWindowExA(0, "defshow", "o", WS_OVERLAPPEDWINDOW, 0, 0, 90, 90, 0, 0, 0, 0); }
        w = CreateWindowExA(0, "defshow", "t", a == 100 ? WS_POPUP : a == 200 ? WS_POPUP | WS_VISIBLE : WS_OVERLAPPEDWINDOW, 20, 20, 300, 200, o, 0, 0, 0); if (a == 200) { sprintf(t, "ShowWindow none"); } else { int n = a >= 100 ? 5 : a; now = w; quiet = 0; ShowWindow(w, n); quiet = 1; sprintf(t, a >= 100 ? "kind %d ShowWindow 5" : "ShowWindow %d", a); } tell(t, w, 0);
        printf("    then "); w = CreateWindowExA(0, "defshow", "u", WS_OVERLAPPEDWINDOW, 20, 20, 300, 200, 0, 0, 0, 0); now = w; quiet = 0; ShowWindow(w, b); quiet = 1; sprintf(t, "ShowWindow %d", b); tell(t, w, 0);
        printf("    then "); w = CreateWindowExA(0, "defshow", "v", WS_OVERLAPPEDWINDOW, 20, 20, 300, 200, 0, 0, 0, 0); now = w; quiet = 0; ShowWindow(w, 10); quiet = 1; tell("ShowWindow 10", w, 0);
        fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
    }
    if (!strcmp(k, "child")) { one("first", WS_OVERLAPPEDWINDOW | WS_VISIBLE, atoi(argv[2]), atoi(argv[3]), 0, 0); printf("  then "); one("second", WS_OVERLAPPEDWINDOW | WS_VISIBLE, atoi(argv[2]), atoi(argv[3]), 0, 0); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); }
    back = CreateWindowExA(0, "defshow", "b", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 200, 0, 0, 0, 0); ShowWindow(back, SW_SHOW); SetForegroundWindow(back);
    for (i = 0; i < sizeof ys / sizeof *ys; i++) one("plain", WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, ys[i], 0, back);
    { static const int few[] = { CW_USEDEFAULT, 0, 5, 3, 7 }; static const struct { const char *n; DWORD s; int x, kid; } w[] = {
        { "maximize", WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE, CW_USEDEFAULT }, { "minimize", WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MINIMIZE, CW_USEDEFAULT }, { "not visible", WS_OVERLAPPEDWINDOW, CW_USEDEFAULT },
        { "bare", WS_VISIBLE, CW_USEDEFAULT }, { "popup", WS_POPUP | WS_VISIBLE, CW_USEDEFAULT }, { "child", WS_CHILD | WS_VISIBLE, CW_USEDEFAULT, 1 }, { "owned", WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, 1 }, { "x 32768", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0x8000 }, { "x 10", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10 } }; int j;
      for (j = 0; j < sizeof w / sizeof *w; j++) for (i = 0; i < 5; i++) one(w[j].n, w[j].s, w[j].x, few[i], w[j].kid ? back : 0, back); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
