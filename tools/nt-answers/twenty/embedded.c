/* SPDX-License-Identifier: MIT
 * A program that keeps a window of another process inside its own (terminals in tabs, previewers, browsers in panes):
 * who finds the window, and what happens to it when the one around it moves, scrolls and is drawn again. */
#include <stdio.h>
#include <string.h>
#include <windows.h>

static struct shared { LONG count; HWND inside; char text[6000]; } *shared;
static HWND top, pane, own;
static const char *name_of(HWND w) { return !w ? "-" : w == top ? "top" : w == pane ? "pane" : w == own ? "own" : w == shared->inside ? "inside" : w == GetDesktopWindow() ? "desktop" : "another"; }

static void note(const char *what) { char line[200]; sprintf(line, "%s ", what); if (strlen(shared->text) + strlen(line) < sizeof(shared->text)) strcat(shared->text, line); }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char line[200]; RECT r;
    if (GetWindowLongPtrW(w, GWLP_USERDATA) == 1 || m == WM_NCCREATE && ((CREATESTRUCTW *)lp)->lpCreateParams == (void *)1)
    {
        if (m == WM_NCCREATE) SetWindowLongPtrW(w, GWLP_USERDATA, 1);
        if (m == WM_SIZE) { sprintf(line, "size(%d,%d,%d)", (int)wp, LOWORD(lp), HIWORD(lp)); note(line); }
        else if (m == WM_MOVE) { sprintf(line, "move(%d,%d)", (short)LOWORD(lp), (short)HIWORD(lp)); note(line); }
        else if (m == WM_SHOWWINDOW) { sprintf(line, "show(%d,%d)", (int)wp, (int)lp); note(line); }
        else if (m == WM_UPDATEUISTATE) { sprintf(line, "uistate(%x)", (int)wp); note(line); }
        else if (m == WM_INPUTLANGCHANGE) note("language");
        else if (m == WM_PRINT || m == WM_PRINTCLIENT) { sprintf(line, "print%s(%x)", m == WM_PRINTCLIENT ? "client" : "", (int)lp); note(line); }
        else if (m == WM_ENABLE) note("enable");
        else if (m == WM_DESTROY) { note("destroy"); PostQuitMessage(0); }
        else if (m == WM_COMMAND) note("command");
    }
    if (m == WM_PAINT)
    {
        PAINTSTRUCT ps; HDC dc = BeginPaint(w, &ps); HBRUSH b = CreateSolidBrush(GetWindowLongPtrW(w, GWLP_USERDATA) == 1 ? RGB(0, 200, 0) : w == own ? RGB(0, 0, 200) : RGB(200, 200, 0)); GetClientRect(w, &r); FillRect(dc, &r, b); DeleteObject(b);
        if (GetWindowLongPtrW(w, GWLP_USERDATA) == 1) { sprintf(line, "paint(%ld,%ld,%ld,%ld)", ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom); note(line); }
        EndPaint(w, &ps); return 0;
    }
    if (m == WM_ERASEBKGND) return 1;
    return DefWindowProcW(w, m, wp, lp);
}
static DWORD WINAPI watch(void *ms) { Sleep((DWORD)(ULONG_PTR)ms); fflush(stdout); TerminateProcess(GetCurrentProcess(), 9); return 0; }
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; while ((int)(end - GetTickCount()) > 0) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); MsgWaitForMultipleObjects(0, 0, 0, 10, QS_ALLINPUT); } }
static void told(const char *step) { pump(400); printf("%s / inside got %s\n", step, shared->text[0] ? shared->text : "-"); shared->text[0] = 0; }
static void where(const char *step)
{
    RECT r, p; HDC dc = GetDC(0); int x, y; char row[40]; int n = 0; GetWindowRect(shared->inside, &r); GetWindowRect(pane, &p);
    for (y = 10; y < 190; y += 60) { for (x = 10; x < 280; x += 60) { COLORREF c = GetPixel(dc, p.left + x, p.top + y); row[n++] = c == RGB(0, 200, 0) ? 'i' : c == RGB(0, 0, 200) ? 'o' : c == RGB(200, 200, 0) ? '.' : '?'; } row[n++] = ' '; } row[n] = 0; ReleaseDC(0, dc);
    printf("%s: inside at %ld,%ld %ldx%ld visible %d, looks %s\n", step, r.left - p.left, r.top - p.top, r.right - r.left, r.bottom - r.top, IsWindowVisible(shared->inside), row);
}
static BOOL CALLBACK each(HWND w, LPARAM p) { strcat((char *)p, name_of(w)); strcat((char *)p, " "); return TRUE; }

int main(int argc, char **argv)
{
    WNDCLASSW c = { 0, proc, 0, 0, GetModuleHandleW(0), 0, LoadCursorW(0, (void *)IDC_ARROW), 0, 0, L"embedded test" }; HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, sizeof(*shared), L"embedded-test-shared"); char line[400]; MSG m; POINT at;
    setvbuf(stdout, 0, _IONBF, 0); CreateThread(0, 0, watch, (void *)45000, 0, 0);
    shared = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if (argc > 2 && !strcmp(argv[1], "kid"))
    {
        HWND parent = (HWND)(ULONG_PTR)strtoul(argv[2], 0, 10); HWND w; c.lpszClassName = L"Embedded Guest"; RegisterClassW(&c);
        w = CreateWindowExW(0, c.lpszClassName, L"guest title", WS_CHILD | WS_VISIBLE, 40, 30, 100, 80, parent, (HMENU)77, c.hInstance, (void *)1); shared->inside = w;
        { HWND mine = FindWindowExW(parent, 0, L"Embedded Guest", 0), other = FindWindowExW(parent, 0, L"embedded test", 0), titled = FindWindowExW(parent, 0, 0, L"own title"), after = FindWindowExW(parent, other, 0, 0);
          sprintf(line, "guest finds itself %d, the other %d, by its title %d, itself after it %d, nothing %d;", mine == w, other && other != w, titled == other, after == w, !FindWindowExW(parent, 0, L"embedded test", L"no")); note(line); }
        InterlockedIncrement(&shared->count);
        while (GetMessageW(&m, 0, 0, 0) > 0) { TranslateMessage(&m); DispatchMessageW(&m); } return 0;
    }
    memset(shared, 0, sizeof(*shared)); RegisterClassW(&c); SetCursorPos(1000, 700);
    top = CreateWindowExW(WS_EX_TOPMOST, L"embedded test", L"outer", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 100, 100, 400, 300, 0, 0, c.hInstance, 0);
    pane = CreateWindowExW(0, L"embedded test", L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, 20, 20, 300, 200, top, (HMENU)5, c.hInstance, 0);
    own = CreateWindowExW(0, L"embedded test", L"own title", WS_CHILD | WS_VISIBLE, 200, 130, 60, 40, pane, (HMENU)6, c.hInstance, 0); pump(200);
    { STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; char exe[MAX_PATH]; int i; GetModuleFileNameA(0, exe, MAX_PATH); sprintf(line, "\"%s\" kid %lu", exe, (unsigned long)(ULONG_PTR)pane); CreateProcessA(0, line, 0, 0, FALSE, 0, 0, 0, &si, &pi); for (i = 0; i < 100 && !shared->count; i++) pump(50); }
    told("made"); where("made");
    printf("first child of pane %s, next %s, top of pane %s\n", name_of(GetWindow(pane, GW_CHILD)), name_of(GetWindow(GetWindow(pane, GW_CHILD), GW_HWNDNEXT)), name_of(GetTopWindow(pane)));
    printf("find any %s, after inside %s, after own %s\n", name_of(FindWindowExW(pane, 0, 0, 0)), name_of(FindWindowExW(pane, shared->inside, 0, 0)), name_of(FindWindowExW(pane, own, 0, 0)));
    printf("find by class %s, other case %s, by title %s, by both %s, wrong title %s, own class %s, A %s\n", name_of(FindWindowExW(pane, 0, L"Embedded Guest", 0)), name_of(FindWindowExW(pane, 0, L"EMBEDDED guest", 0)), name_of(FindWindowExW(pane, 0, 0, L"guest title")), name_of(FindWindowExW(pane, 0, L"Embedded Guest", L"Guest Title")), name_of(FindWindowExW(pane, 0, L"Embedded Guest", L"no")), name_of(FindWindowExW(pane, 0, L"embedded test", 0)), name_of(FindWindowExA(pane, 0, "Embedded Guest", "guest title")));
    printf("item 77 %s, item 6 %s\n", name_of(GetDlgItem(pane, 77)), name_of(GetDlgItem(pane, 6)));
    line[0] = 0; EnumChildWindows(top, each, (LPARAM)line); printf("children of top %s\n", line);
    { POINT p = { 50, 40 }, q = { 210, 140 }, o = { 5, 5 }; printf("at inside %s, at own %s, at pane %s; real %s; skipping disabled %s\n", name_of(ChildWindowFromPoint(pane, p)), name_of(ChildWindowFromPoint(pane, q)), name_of(ChildWindowFromPoint(pane, o)), name_of(RealChildWindowFromPoint(pane, p)), name_of(ChildWindowFromPointEx(pane, p, CWP_SKIPDISABLED))); ClientToScreen(pane, &p); printf("under the point %s\n", name_of(WindowFromPoint(p))); }
    shared->text[0] = 0; printf("move it %d\n", MoveWindow(shared->inside, 0, 0, 180, 120, TRUE)); told("moved"); where("moved");
    printf("move top %d\n", SetWindowPos(top, 0, 160, 130, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)); told("top moved"); where("top moved");
    printf("move pane %d\n", MoveWindow(pane, 30, 40, 300, 200, TRUE)); told("pane moved"); where("pane moved");
    printf("size pane %d\n", MoveWindow(pane, 30, 40, 340, 230, TRUE)); told("pane sized"); where("pane sized");
    InvalidateRect(pane, 0, TRUE); told("pane invalid");
    RedrawWindow(pane, 0, 0, RDW_INVALIDATE | RDW_ALLCHILDREN); told("redraw all");
    RedrawWindow(top, 0, 0, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW); told("redraw top now");
    ScrollWindowEx(pane, 10, 15, 0, 0, 0, 0, SW_SCROLLCHILDREN | SW_INVALIDATE); told("scrolled"); where("scrolled");
    { HDWP d = BeginDeferWindowPos(2); d = DeferWindowPos(d, shared->inside, 0, 5, 5, 150, 100, SWP_NOZORDER); d = DeferWindowPos(d, own, 0, 220, 150, 60, 40, SWP_NOZORDER); printf("deferred %d\n", d ? EndDeferWindowPos(d) : -1); } told("deferred"); where("deferred");
    { HDC dc = GetDC(0), mem = CreateCompatibleDC(dc); HBITMAP b = CreateCompatibleBitmap(dc, 400, 300); SelectObject(mem, b); PatBlt(mem, 0, 0, 400, 300, WHITENESS); SendMessageW(pane, WM_PRINT, (WPARAM)mem, PRF_CHILDREN | PRF_CLIENT | PRF_ERASEBKGND); told("printed"); printf("printed: in it %06lx, in own %06lx\n", GetPixel(mem, 20, 20), GetPixel(mem, 230, 160)); }
    SendMessageW(pane, WM_UPDATEUISTATE, MAKELONG(UIS_SET, UISF_HIDEFOCUS), 0); told("ui state");
    SendMessageW(pane, WM_INPUTLANGCHANGE, 0, (LPARAM)GetKeyboardLayout(0)); told("language");
    ShowWindow(pane, SW_HIDE); told("pane hidden"); where("pane hidden"); ShowWindow(pane, SW_SHOW); told("pane shown"); where("pane shown");
    printf("raise own %d\n", SetWindowPos(own, HWND_TOP, 100, 60, 0, 0, SWP_NOSIZE)); told("own over"); where("own over"); printf("first %s\n", name_of(GetTopWindow(pane)));
    printf("raise inside %d\n", SetWindowPos(shared->inside, HWND_TOP, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE)); told("inside over"); where("inside over"); printf("first %s\n", name_of(GetTopWindow(pane)));
    at.x = 10; at.y = 10; printf("map %d", MapWindowPoints(shared->inside, top, &at, 1)); printf(" %ld,%ld\n", at.x, at.y);
    printf("ancestor %s root %s parent %s is child %d\n", name_of(GetAncestor(shared->inside, GA_PARENT)), name_of(GetAncestor(shared->inside, GA_ROOT)), name_of(GetParent(shared->inside)), IsChild(top, shared->inside));
    ShowWindow(shared->inside, SW_HIDE); told("inside hidden"); where("inside hidden"); ShowWindow(shared->inside, SW_SHOW); told("inside shown");
    DestroyWindow(pane); told("pane destroyed"); printf("inside alive %d\n", IsWindow(shared->inside)); DestroyWindow(top); fflush(stdout); return 0;
}
