/* SPDX-License-Identifier: MIT
 * The keyboard and a window of another process kept inside one's own ("SetForegroundWindow", "SetFocus", "AttachThreadInput"):
 * the program around it hands the keyboard over by making the inner window the foreground one, or the person clicks in it. */
#include <stdio.h>
#include <string.h>
#include <stdarg.h>
#include <windows.h>

static struct shared { LONG ready; int takes; HWND inside; DWORD thread; int order; int result; char text[2][3000]; } *s;
static HWND top, pane, own, second; static int me;
static const char *name_of(HWND w) { return !w ? "-" : w == s->inside ? "inside" : w == top ? "top" : w == pane ? "pane" : w == own ? "own" : w == second ? "second" : "other"; }
static void note(const char *f, ...) { char line[100]; va_list v; va_start(v, f); vsnprintf(line, sizeof(line), f, v); va_end(v); if (strlen(s->text[me]) + strlen(line) < sizeof(s->text[0]) - 1) strcat(s->text[me], line); }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *n = name_of(w);
    switch (m)
    {
    case WM_ACTIVATEAPP: note(" %s:app%d", n, (int)wp); break;
    case WM_ACTIVATE: note(" %s:active%d", n, LOWORD(wp)); break;
    case WM_NCACTIVATE: note(" %s:frame%d", n, (int)wp); break;
    case WM_SETFOCUS: note(" %s:focus", n); break;
    case WM_KILLFOCUS: note(" %s:blur", n); break;
    case WM_MOUSEACTIVATE: note(" %s:ask(%s)", n, name_of((HWND)wp)); break;
    case WM_PARENTNOTIFY: note(" %s:told%x", n, LOWORD(wp)); break;
    case WM_LBUTTONDOWN: note(" %s:down", n); if (w == s->inside && s->takes) { SetFocus(w); } break;
    case WM_LBUTTONUP: note(" %s:up", n); break;
    case WM_KEYDOWN: note(" %s:key%c", n, (char)wp); break;
    case WM_APP: if (me && wp == 1) s->result = SetForegroundWindow(w); else if (me && wp == 2) { s->result = SetFocus(w) != 0; } return 7;
    }
    return DefWindowProcW(w, m, wp, lp);
}
static DWORD WINAPI watch(void *ms) { Sleep((DWORD)(ULONG_PTR)ms); TerminateProcess(GetCurrentProcess(), 9); return 0; }
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; while ((int)(end - GetTickCount()) > 0) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } MsgWaitForMultipleObjects(0, 0, 0, 10, QS_ALLINPUT); } }
static void state(const char *step)
{
    GUITHREADINFO a = { sizeof(a) }, b = { sizeof(b) }; pump(350); GetGUIThreadInfo(GetCurrentThreadId(), &a); GetGUIThreadInfo(s->thread, &b);
    printf("%s: front %s, outer active %s focus %s, inner active %s focus %s\n   outer got%s\n   inner got%s\n", step, name_of(GetForegroundWindow()), name_of(a.hwndActive), name_of(a.hwndFocus), name_of(b.hwndActive), name_of(b.hwndFocus), s->text[0][0] ? s->text[0] : " -", s->text[1][0] ? s->text[1] : " -"); s->text[0][0] = s->text[1][0] = 0;
}
static void key(char c) { INPUT k[2]; memset(k, 0, sizeof(k)); k[0].type = k[1].type = INPUT_KEYBOARD; k[0].ki.wVk = k[1].ki.wVk = c; k[1].ki.dwFlags = KEYEVENTF_KEYUP; SendInput(2, k, sizeof(*k)); pump(300); printf("   key %c: outer%s, inner%s\n", c, s->text[0][0] ? s->text[0] : " -", s->text[1][0] ? s->text[1] : " -"); s->text[0][0] = s->text[1][0] = 0; }
static void click(HWND w, int x, int y) { POINT p = { x, y }; INPUT k[2]; memset(k, 0, sizeof(k)); ClientToScreen(w, &p); SetCursorPos(p.x, p.y); pump(100); k[0].type = k[1].type = INPUT_MOUSE; k[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN; k[1].mi.dwFlags = MOUSEEVENTF_LEFTUP; SendInput(2, k, sizeof(*k)); }

int main(int argc, char **argv)
{
    WNDCLASSW c = { 0, proc, 0, 0, GetModuleHandleW(0), 0, LoadCursorW(0, (void *)IDC_ARROW), (HBRUSH)(COLOR_WINDOW + 1), 0, L"embedded focus" }; HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, sizeof(*s), L"embedded-focus-shared"); char line[400]; MSG m; int r;
    setvbuf(stdout, 0, _IONBF, 0); CreateThread(0, 0, watch, (void *)45000, 0, 0); s = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0); RegisterClassW(&c);
    if (argc > 2 && !strcmp(argv[1], "kid"))
    {
        me = 1; s->thread = GetCurrentThreadId(); s->inside = CreateWindowExW(0, c.lpszClassName, L"guest", WS_CHILD | WS_VISIBLE, 40, 30, 100, 80, (HWND)(ULONG_PTR)strtoul(argv[2], 0, 10), 0, c.hInstance, 0); s->ready = 1;
        while (GetMessageW(&m, 0, 0, 0) > 0) { TranslateMessage(&m); DispatchMessageW(&m); } return 0;
    }
    memset(s, 0, sizeof(*s));
    second = CreateWindowExW(0, c.lpszClassName, L"second", WS_POPUP | WS_VISIBLE, 600, 100, 200, 200, 0, 0, c.hInstance, 0);
    top = CreateWindowExW(0, c.lpszClassName, L"outer", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 420, 340, 0, 0, c.hInstance, 0);
    pane = CreateWindowExW(0, c.lpszClassName, L"", WS_CHILD | WS_VISIBLE, 20, 20, 300, 200, top, 0, c.hInstance, 0);
    own = CreateWindowExW(0, c.lpszClassName, L"own", WS_CHILD | WS_VISIBLE, 200, 130, 60, 40, pane, 0, c.hInstance, 0); pump(200); click(own, 10, 10); SetForegroundWindow(top); SetFocus(own); pump(200);
    { STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; char exe[MAX_PATH]; int i; GetModuleFileNameA(0, exe, MAX_PATH); sprintf(line, "\"%s\" kid %lu", exe, (unsigned long)(ULONG_PTR)pane); s->text[0][0] = 0; CreateProcessA(0, line, 0, 0, FALSE, 0, 0, 0, &si, &pi); for (i = 0; i < 100 && !s->ready; i++) pump(50); }
    state("made"); key('A');
    r = SetForegroundWindow(s->inside); printf("outer makes inside front %d\n", r); state("handed over"); key('B');
    SetFocus(own); state("outer takes focus back"); key('C');
    r = SetForegroundWindow(own); printf("outer makes own front %d\n", r); state("own made front"); key('D');
    SetForegroundWindow(second); state("second in front"); key('E');
    r = SetForegroundWindow(s->inside); printf("outer makes inside front %d\n", r); state("handed over from second"); key('F');
    SetForegroundWindow(second); SetFocus(second); state("second again"); r = SetForegroundWindow(own); printf("outer makes own front %d\n", r); state("own front from second"); key('G');
    r = SetForegroundWindow(pane); printf("outer makes pane front %d\n", r); state("pane made front"); key('H');
    SetFocus(own); pump(200); s->text[0][0] = s->text[1][0] = 0; click(s->inside, 30, 30); state("clicked inside"); key('I');
    s->takes = 1; click(s->inside, 30, 30); state("clicked inside that takes focus"); key('J');
    click(own, 10, 10); state("clicked own"); key('K'); SetFocus(own); state("own focused"); key('L');
    SendMessageW(s->inside, WM_APP, 1, 0); printf("inside makes itself front %d\n", s->result); state("inside made itself front"); key('M');
    SetFocus(own); pump(200); s->text[0][0] = s->text[1][0] = 0; SendMessageW(s->inside, WM_APP, 2, 0); printf("inside focuses itself %d\n", s->result); state("inside focused itself"); key('N');
    SetFocus(own); pump(200); s->text[0][0] = s->text[1][0] = 0; SetLastError(0); r = SetFocus(s->inside) != 0; printf("outer focuses inside %d error %lu\n", r, GetLastError()); state("outer focused inside"); key('O');
    SetForegroundWindow(second); SetFocus(second); pump(200); s->text[0][0] = s->text[1][0] = 0; s->takes = 0; click(s->inside, 30, 30); state("clicked inside from second"); key('P');
    SetForegroundWindow(second); SetFocus(second); pump(200); s->text[0][0] = s->text[1][0] = 0; SendMessageW(s->inside, WM_APP, 1, 0); printf("inside makes itself front %d\n", s->result); state("inside made itself front from second"); key('Q');
    SetForegroundWindow(second); SetFocus(second); pump(200); s->text[0][0] = s->text[1][0] = 0; s->takes = 1; click(s->inside, 30, 30); state("clicked inside that takes focus from second"); key('R');
    SetForegroundWindow(second); SetFocus(second); pump(200); s->text[0][0] = s->text[1][0] = 0; state("second over the focused inside"); SetForegroundWindow(top); state("top back after inside had focus"); key('S');
    SetForegroundWindow(second); SetFocus(second); pump(200); s->text[0][0] = s->text[1][0] = 0; SendMessageW(s->inside, WM_APP, 2, 0); printf("inside focuses itself %d\n", s->result); state("inside focused itself from second"); key('T');
    DestroyWindow(top); pump(200); fflush(stdout); return 0;
}
