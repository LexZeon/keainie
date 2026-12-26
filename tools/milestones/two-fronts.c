/* SPDX-License-Identifier: MIT
 * 两个进程各开一扇带编辑框的窗口（tools/milestones/two-fronts.py 开它）。F2 把前台给对面，F3 关掉自己的，F4 不关窗口直接退，F6 再开一个对面。
 * 前台换了、字变了就打一行：谁 前台是谁 自己框里的字 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
static const char *me, *other; static HWND top, edit; static WNDPROC before;
static HWND find(const char *n) { char t[20]; snprintf(t, sizeof(t), "two-fronts %s", n); return FindWindowA("TwoFronts", t); }
static void tell(void)
{
    static char last[400]; char now[400], text[200]; HWND f = GetForegroundWindow();
    GetWindowTextA(edit, text, sizeof(text));
    snprintf(now, sizeof(now), "%s front=%s focus=%d text=%s", me, f == top ? me : f && f == find(other) ? other : f ? "?" : "0", GetFocus() == edit, text);
    if (strcmp(now, last)) { strcpy(last, now); printf("%s\n", now); fflush(stdout); }
}
static BOOL open_other(void)
{
    char path[300], line[400]; GetModuleFileNameA(NULL, path, sizeof(path)); snprintf(line, sizeof(line), "\"%s\" child", path);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    return CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
}
static LRESULT CALLBACK typed(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_KEYDOWN && w == VK_F2) { BOOL b = SetForegroundWindow(find(other)); printf("%s gives %d\n", me, b); fflush(stdout); return 0; }
    if (m == WM_KEYDOWN && w == VK_F4) { printf("%s gone\n", me); fflush(stdout); ExitProcess(0); }
    if (m == WM_KEYDOWN && w == VK_F6) { open_other(); return 0; }
    if (m == WM_KEYDOWN && w == VK_F3) { PostMessageA(top, WM_CLOSE, 0, 0); return 0; }
    return CallWindowProcA(before, h, m, w, l);
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    switch (m) {
    case WM_SETFOCUS: SetFocus(edit); return 0;
    case WM_ACTIVATE: printf("%s active=%d\n", me, LOWORD(w)); fflush(stdout); break;
    case WM_TIMER: case WM_COMMAND: tell(); return 0;
    case WM_SIZE: MoveWindow(edit, 0, 0, LOWORD(l), HIWORD(l), TRUE); return 0;
    case WM_DESTROY: printf("%s gone\n", me); fflush(stdout); PostQuitMessage(0); return 0;
    }
    return DefWindowProcA(h, m, w, l);
}
int main(int argc, char **argv)
{
    int child = argc > 1; me = child ? "C" : "P"; other = child ? "P" : "C";
    WNDCLASSA c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleA(NULL); c.lpszClassName = "TwoFronts"; c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); c.hCursor = LoadCursorA(NULL, IDC_ARROW); RegisterClassA(&c);
    char t[20]; snprintf(t, sizeof(t), "two-fronts %s", me);
    top = CreateWindowExA(0, "TwoFronts", t, WS_OVERLAPPEDWINDOW, child ? 620 : 120, child ? 260 : 160, 420, 260, NULL, NULL, c.hInstance, NULL);
    edit = CreateWindowExA(0, "EDIT", "", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL, 0, 0, 400, 200, top, (HMENU)1, c.hInstance, NULL);
    before = (WNDPROC)SetWindowLongPtrA(edit, GWLP_WNDPROC, (LONG_PTR)typed);
    ShowWindow(top, SW_SHOW); UpdateWindow(top); SetTimer(top, 1, 20, NULL);
    printf("%s pid=%lu\n", me, GetCurrentProcessId()); fflush(stdout);
    if (!child) { Sleep(500); if (!open_other()) return 1; }
    MSG m; while (GetMessageA(&m, NULL, 0, 0) > 0) { TranslateMessage(&m); DispatchMessageA(&m); }
    return 0;
}
