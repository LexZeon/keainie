/* SPDX-License-Identifier: MIT
 * 别的进程的窗口（文档「IsWindow」「GetWindowThreadProcessId」「GetClientRect」「GetWindowLongPtrW」「PostMessageW」这些）：
 * 句柄整个桌面一份，子进程拿着父进程的窗口句柄来问。浏览器的 GPU 进程照这样问浏览器窗口的客户区多大。
 * 父进程开窗口、收消息；参数是 child 时是子进程，后面跟着窗口句柄。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define SAY(name, ...) do { printf("答 XW/" name " "); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
#define E(x) (SetLastError(777), (x))
typedef HWND W;
static W top, kid, owned, hidden, only;
static DWORD parent_pid, parent_tid;
static int got_post, got_user; static WPARAM post_w; static LPARAM post_l; static DWORD in_send_flags;
static int destroyed, sized, texts;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_APP + 1) { got_post++; post_w = w; post_l = l; return 5; }
    if (m == WM_APP + 2) { got_user++; in_send_flags = InSendMessageEx(NULL); return (LRESULT)(w * 1000 + l) | 0x700000000; }
    if (m == WM_APP + 4) return SendMessageW((HWND)w, WM_APP + 5, 3, 4) + 100;
    if (m == WM_APP + 5) return IsWindow(top) ? (LRESULT)(w * 10 + l) : -1;
    if (m == WM_APP + 3) return destroyed * 1000 + sized * 100 + texts;
    if (m == WM_COPYDATA) { COPYDATASTRUCT *c = (COPYDATASTRUCT *)l; return c->dwData == 0x77 && c->cbData == 6 && !memcmp(c->lpData, "hello", 6) && IsWindow((HWND)w) ? 321 : 1; }
    if (m == WM_DESTROY && h == only) destroyed++;
    if (m == WM_SIZE && h == top) sized++;
    if (m == WM_SETTEXT && h == top) texts++;
    return DefWindowProcW(h, m, w, l);
}

static BOOL CALLBACK each(HWND h, LPARAM l) { W *seen = (W *)l; if (h == top) seen[0] = h; if (h == hidden) seen[1] = h; if (h == kid) seen[2] = h; return TRUE; }
static const char *which(HWND h) { return !h ? "none" : h == top ? "top" : h == kid ? "kid" : h == owned ? "owned" : h == hidden ? "hidden" : h == only ? "only" : h == GetDesktopWindow() ? "desktop" : "other"; }
static void rect(const char *name, BOOL ok, RECT r) { DWORD e = GetLastError(); printf("答 XW/%s %d %ld,%ld,%ld,%ld e=%lu\n", name, ok != 0, r.left, r.top, r.right, r.bottom, e); fflush(stdout); }

static int child(char **v)
{
    HWND *at[] = { &top, &kid, &owned, &hidden, &only };
    for (int i = 0; i < 5; i++) *at[i] = (HWND)(ULONG_PTR)strtoull(v[i], NULL, 16);
    parent_pid = strtoul(v[5], NULL, 10); parent_tid = strtoul(v[6], NULL, 10);
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"XwinChild"; RegisterClassW(&c);
    HWND mine = CreateWindowExW(0, L"XwinChild", L"mine", WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, NULL, NULL, c.hInstance, NULL);
    SAY("handle_differs", "%d low=%d", mine && mine != top && mine != kid && mine != owned && mine != hidden && mine != only, LOWORD(mine) != LOWORD(top) && LOWORD(mine) != LOWORD(kid));
    BOOL b; DWORD t, p = 0; RECT r; WCHAR text[64]; LONG_PTR n; int k;
    b = E(IsWindow(top)); SAY("is_window", "%d e=%lu", b, GetLastError());
    b = E(IsWindowVisible(top)); SAY("visible", "%d %d e=%lu", b, IsWindowVisible(hidden), GetLastError());
    b = E(IsWindowEnabled(top)); SAY("enabled", "%d e=%lu", b, GetLastError());
    b = E(IsWindowUnicode(top)); SAY("unicode", "%d e=%lu", b, GetLastError());
    b = E(IsIconic(top)); SAY("iconic", "%d zoomed=%d e=%lu", b, IsZoomed(top), GetLastError());
    t = E(GetWindowThreadProcessId(top, &p)); SAY("thread", "%d pid=%d e=%lu", t == parent_tid, p == parent_pid, GetLastError());
    t = E(GetWindowThreadProcessId(top, NULL)); SAY("thread_no_pid", "%d e=%lu", t == parent_tid, GetLastError());
    memset(&r, 7, sizeof(r)); b = E(GetClientRect(top, &r)); rect("client_rect", b, r);
    memset(&r, 7, sizeof(r)); b = E(GetClientRect(kid, &r)); rect("client_rect_kid", b, r);
    memset(&r, 7, sizeof(r)); b = E(GetWindowRect(top, &r)); rect("window_rect", b, r);
    memset(&r, 7, sizeof(r)); b = E(GetWindowRect(kid, &r)); rect("window_rect_kid", b, r);
    POINT pt = { 3, 4 }; b = E(ClientToScreen(kid, &pt)); SAY("client_to_screen", "%d %ld,%ld e=%lu", b, pt.x, pt.y, GetLastError());
    b = E(ScreenToClient(kid, &pt)); SAY("screen_to_client", "%d %ld,%ld e=%lu", b, pt.x, pt.y, GetLastError());
    k = E(MapWindowPoints(kid, top, &pt, 1)); SAY("map_points", "%x %ld,%ld e=%lu", k, pt.x, pt.y, GetLastError());
    pt.x = 1; pt.y = 1; RECT o; GetClientRect(mine, &o); POINT q = { 0, 0 }; ClientToScreen(mine, &q);
    E(MapWindowPoints(kid, mine, &pt, 1)); SAY("map_points_mine", "%ld,%ld", pt.x + q.x, pt.y + q.y);
    HWND h;
    h = E(GetParent(kid)); SAY("parent_kid", "%s e=%lu", which(h), GetLastError());
    h = E(GetParent(owned)); SAY("parent_owned", "%s e=%lu", which(h), GetLastError());
    h = E(GetParent(top)); SAY("parent_top", "%s e=%lu", which(h), GetLastError());
    h = E(GetAncestor(kid, GA_ROOT)); SAY("ancestor_root", "%s e=%lu", which(h), GetLastError());
    h = E(GetAncestor(kid, GA_PARENT)); SAY("ancestor_parent", "%s e=%lu", which(h), GetLastError());
    h = E(GetAncestor(top, GA_PARENT)); SAY("ancestor_top", "%s e=%lu", which(h), GetLastError());
    h = E(GetWindow(top, GW_CHILD)); SAY("get_child", "%s e=%lu", which(h), GetLastError());
    h = E(GetWindow(owned, GW_OWNER)); SAY("get_owner", "%s e=%lu", which(h), GetLastError());
    b = E(IsChild(top, kid)); SAY("is_child", "%d %d e=%lu", b, IsChild(mine, kid), GetLastError());
    n = E(GetWindowLongPtrW(top, GWL_STYLE)); SAY("style", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetWindowLongPtrW(top, GWL_EXSTYLE)); SAY("ex_style", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetWindowLongPtrW(top, GWLP_USERDATA)); SAY("user_data", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetWindowLongPtrW(top, 0)); SAY("extra", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetWindowLongPtrW(top, 64)); SAY("extra_past", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetWindowLongPtrW(kid, GWLP_ID)); SAY("id", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetWindowLongPtrW(kid, GWLP_HWNDPARENT)); SAY("long_parent", "%s e=%lu", which((HWND)n), GetLastError());
    n = E(GetWindowLongPtrW(top, GWLP_WNDPROC)); SAY("wndproc", "%d e=%lu", n != 0, GetLastError());
    n = E(GetWindowLongPtrA(top, GWLP_WNDPROC)); SAY("wndproc_a", "%d e=%lu", n != 0, GetLastError());
    n = E(GetWindowLongPtrW(top, GWLP_HINSTANCE)); SAY("hinstance", "%d e=%lu", n == (LONG_PTR)c.hInstance, GetLastError());
    n = E(SetWindowLongPtrW(top, GWLP_WNDPROC, (LONG_PTR)proc)); SAY("set_wndproc", "%d e=%lu", n != 0, GetLastError());
    n = E(SetWindowLongPtrW(top, GWLP_USERDATA, 0x1234)); SAY("set_user_data", "%llx e=%lu now=%llx", (unsigned long long)n, GetLastError(), (unsigned long long)GetWindowLongPtrW(top, GWLP_USERDATA));
    n = E(SetWindowLongPtrW(top, 0, 0x99)); SAY("set_extra", "%llx e=%lu now=%llx", (unsigned long long)n, GetLastError(), (unsigned long long)GetWindowLongPtrW(top, 0));
    n = E(GetClassLongPtrW(top, GCL_STYLE)); SAY("class_style", "%llx e=%lu", (unsigned long long)n, GetLastError());
    n = E(GetClassLongPtrW(top, GCLP_WNDPROC)); SAY("class_wndproc", "%d e=%lu", n != 0, GetLastError());
    n = E(GetClassLongPtrW(top, GCW_ATOM)); SAY("class_atom", "%d e=%lu", n != 0, GetLastError());
    text[0] = 0; k = E(GetClassNameW(top, text, 64)); SAY("class_name", "%d %ls e=%lu", k, text, GetLastError());
    text[0] = 0; k = E(GetClassNameW(kid, text, 64)); SAY("class_name_kid", "%d %ls e=%lu", k, text, GetLastError());
    text[0] = 0; k = E(GetWindowTextW(top, text, 64)); SAY("text", "%d %ls e=%lu", k, text, GetLastError());
    k = E(GetWindowTextLengthW(top)); SAY("text_length", "%d e=%lu", k, GetLastError());
    text[0] = 0; k = E(GetWindowTextW(kid, text, 64)); SAY("text_control", "%d %ls e=%lu", k, text, GetLastError());
    text[0] = 0; k = E(InternalGetWindowText(top, text, 64)); SAY("internal_text", "%d %ls e=%lu", k, text, GetLastError());
    text[0] = 0; k = (int)E(SendMessageW(top, WM_GETTEXT, 64, (LPARAM)text)); SAY("send_get_text", "%d %ls e=%lu", k, text, GetLastError());
    text[0] = 0; k = (int)E(SendMessageW(kid, WM_GETTEXT, 64, (LPARAM)text)); SAY("send_get_text_kid", "%d %ls e=%lu", k, text, GetLastError());
    WINDOWPLACEMENT place = { sizeof(place) }; b = E(GetWindowPlacement(top, &place)); SAY("placement", "%d show=%u flags=%x normal=%ld,%ld,%ld,%ld e=%lu", b, place.showCmd, place.flags, place.rcNormalPosition.left, place.rcNormalPosition.top, place.rcNormalPosition.right, place.rcNormalPosition.bottom, GetLastError());
    HANDLE prop = E(GetPropW(top, L"XwinProp")); SAY("prop", "%llx e=%lu", (unsigned long long)(ULONG_PTR)prop, GetLastError());
    b = E(SetPropW(top, L"XwinOther", (HANDLE)0x55)); SAY("set_prop", "%d e=%lu now=%llx", b, GetLastError(), (unsigned long long)(ULONG_PTR)GetPropW(top, L"XwinOther"));
    prop = E(RemovePropW(top, L"XwinOther")); SAY("remove_prop", "%llx e=%lu", (unsigned long long)(ULONG_PTR)prop, GetLastError());
    MONITORINFO mi = { sizeof(mi) }; HMONITOR mon = E(MonitorFromWindow(top, MONITOR_DEFAULTTONULL)); SAY("monitor", "%d e=%lu", mon != NULL && GetMonitorInfoW(mon, &mi), GetLastError());
    k = E(GetDpiForWindow(top)); SAY("dpi", "%d e=%lu", k, GetLastError());
    b = E(GetUpdateRect(kid, NULL, FALSE)); SAY("update_rect", "e=%lu", GetLastError());
    HDC dc = E(GetDC(top)); r.left = -1; int box = GetClipBox(dc, &r); SAY("get_dc", "%d box=%d %ld,%ld e=%lu release=%d", dc != NULL, box, r.right - r.left, r.bottom - r.top, GetLastError(), ReleaseDC(top, dc));
    W seen[3] = { 0 }; E(EnumWindows(each, (LPARAM)seen)); SAY("enum", "top=%d hidden=%d kid=%d", seen[0] != 0, seen[1] != 0, seen[2] != 0);
    memset(seen, 0, sizeof(seen)); EnumChildWindows(top, each, (LPARAM)seen); SAY("enum_children", "kid=%d", seen[2] != 0);
    memset(seen, 0, sizeof(seen)); EnumThreadWindows(parent_tid, each, (LPARAM)seen); SAY("enum_thread", "top=%d hidden=%d", seen[0] != 0, seen[1] != 0);
    h = E(FindWindowW(L"XwinParent", L"xwin top")); SAY("find", "%s e=%lu", which(h), GetLastError());
    h = E(FindWindowW(L"XwinParent", NULL)); SAY("find_class", "%d e=%lu", h != NULL, GetLastError());
    h = E(FindWindowW(NULL, L"xwin top")); SAY("find_title", "%s e=%lu", which(h), GetLastError());
    h = E(FindWindowExW(top, NULL, L"Static", NULL)); SAY("find_child", "%s e=%lu", which(h), GetLastError());
    h = E(FindWindowExW(HWND_MESSAGE, NULL, L"XwinParent", NULL)); SAY("find_message", "%s e=%lu", which(h), GetLastError());
    GUITHREADINFO gi = { sizeof(gi) }; b = E(GetGUIThreadInfo(parent_tid, &gi)); SAY("gui_thread", "%d e=%lu", b, GetLastError());
    b = E(PostMessageW(top, WM_APP + 1, 0x1122334455, -3)); SAY("post", "%d e=%lu", b, GetLastError());
    b = E(PostMessageW(top, WM_SETTEXT, 0, (LPARAM)L"x")); SAY("post_pointer", "%d e=%lu", b, GetLastError());
    b = E(PostThreadMessageW(parent_tid, WM_APP + 9, 1, 2)); SAY("post_thread", "%d e=%lu", b, GetLastError());
    LRESULT lr = E(SendMessageW(top, WM_APP + 2, 7, 8)); SAY("send", "%llx e=%lu", (unsigned long long)lr, GetLastError());
    DWORD_PTR dr = 0; lr = E(SendMessageTimeoutW(top, WM_APP + 2, 9, 1, SMTO_ABORTIFHUNG, 5000, &dr)); SAY("send_timeout", "%lld %llx e=%lu", (long long)lr, (unsigned long long)dr, GetLastError());
    b = E(SendNotifyMessageW(top, WM_APP + 1, 1, 2)); SAY("send_notify", "%d e=%lu", b, GetLastError());
    lr = E(SendMessageW(top, WM_APP + 4, (WPARAM)mine, 0)); SAY("send_back", "%lld e=%lu", (long long)lr, GetLastError());
    COPYDATASTRUCT cd = { 0x77, 6, (void *)"hello" }; lr = E(SendMessageW(top, WM_COPYDATA, (WPARAM)mine, (LPARAM)&cd)); SAY("copy_data", "%lld e=%lu", (long long)lr, GetLastError());
    b = E(SetWindowTextW(top, L"changed")); text[0] = 0; InternalGetWindowText(top, text, 64); SAY("set_text", "%d %ls e=%lu", b, text, GetLastError());
    b = E(SetWindowTextW(kid, L"changed kid")); text[0] = 0; InternalGetWindowText(kid, text, 64); SAY("set_text_control", "%d %ls e=%lu", b, text, GetLastError());
    lr = E(SendMessageW(kid, WM_SETTEXT, 0, (LPARAM)L"sent kid")); text[0] = 0; InternalGetWindowText(kid, text, 64); SAY("send_set_text", "%lld %ls e=%lu", (long long)lr, text, GetLastError());
    b = E(SetWindowPos(hidden, NULL, 30, 40, 310, 220, SWP_NOZORDER | SWP_NOACTIVATE)); GetWindowRect(hidden, &r); rect("set_pos", b, r);
    b = E(MoveWindow(hidden, 35, 45, 300, 200, TRUE)); GetWindowRect(hidden, &r); rect("move", b, r);
    b = E(ShowWindow(hidden, SW_SHOWNOACTIVATE)); SAY("show", "%d now=%d e=%lu", b, IsWindowVisible(hidden), GetLastError());
    b = E(ShowWindow(hidden, SW_HIDE)); SAY("hide", "%d now=%d e=%lu", b, IsWindowVisible(hidden), GetLastError());
    b = E(ShowWindowAsync(hidden, SW_SHOWNA)); DWORD le = GetLastError(); for (k = 0; k < 100 && !IsWindowVisible(hidden); k++) Sleep(20); SAY("show_async", "%d now=%d e=%lu", b, IsWindowVisible(hidden), le);
    b = E(EnableWindow(owned, FALSE)); SAY("enable", "%d now=%d e=%lu", b, IsWindowEnabled(owned), GetLastError());
    b = E(InvalidateRect(top, NULL, TRUE)); SAY("invalidate", "%d e=%lu", b, GetLastError());
    b = E(UpdateWindow(top)); SAY("update", "%d e=%lu", b, GetLastError());
    b = E(RedrawWindow(top, NULL, NULL, RDW_INVALIDATE)); SAY("redraw", "%d e=%lu", b, GetLastError());
    b = E(DestroyWindow(only)); SAY("destroy", "%d still=%d e=%lu", b, IsWindow(only), GetLastError());
    h = E(SetFocus(top)); SAY("set_focus", "%s e=%lu", which(h), GetLastError());
    h = E(SetCapture(top)); SAY("set_capture", "%s e=%lu now=%s", which(h), GetLastError(), which(GetCapture()));
    ULONG_PTR timer = E(SetTimer(top, 5, 1000, NULL)); SAY("set_timer", "%d e=%lu", timer != 0, GetLastError());
    UINT m1 = RegisterWindowMessageW(L"XwinRegistered"); SAY("registered", "%d", m1 == strtoul(v[7], NULL, 10));
    UINT f1 = RegisterClipboardFormatW(L"XwinFormat"); SAY("format", "%d", f1 == strtoul(v[8], NULL, 10));
    ATOM a1 = GlobalFindAtomW(L"XwinAtom"); SAY("global_atom", "%d", a1 == strtoul(v[9], NULL, 10));
    /* 在别的进程的窗口里建子窗口：浏览器的画面窗口这么建 */
    HWND inside = E(CreateWindowExW(WS_EX_NOPARENTNOTIFY, L"XwinChild", L"inside", WS_CHILD | WS_VISIBLE, 5, 6, 50, 40, top, NULL, c.hInstance, NULL));
    SAY("create_inside", "%d e=%lu parent=%s root=%s", inside != NULL, GetLastError(), which(GetParent(inside)), which(GetAncestor(inside, GA_ROOT)));
    if (inside) { GetWindowRect(inside, &r); pt.x = 0; pt.y = 0; ClientToScreen(top, &pt); SAY("inside_rect", "%ld,%ld,%ld,%ld visible=%d", r.left - pt.x, r.top - pt.y, r.right - pt.x, r.bottom - pt.y, IsWindowVisible(inside)); DestroyWindow(inside); }
    h = E(SetParent(mine, top)); SAY("set_parent", "%s e=%lu now=%s", which(h), GetLastError(), which(GetAncestor(mine, GA_PARENT)));
    DestroyWindow(mine);
    b = E(GetClientRect((HWND)(ULONG_PTR)0x7ffe, &r)); SAY("bad_window", "%d e=%lu", b, GetLastError());
    return 0;
}

int main(int argc, char **argv)
{
    if (argc > 10) return child(argv + 2);
    HINSTANCE me = GetModuleHandleW(NULL);
    WNDCLASSW c = { 0 }; c.style = CS_DBLCLKS; c.cbWndExtra = 16; c.lpfnWndProc = proc; c.hInstance = me; c.lpszClassName = L"XwinParent"; RegisterClassW(&c);
    top = CreateWindowExW(0, L"XwinParent", L"xwin top", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 100, 80, 400, 300, NULL, NULL, me, NULL);
    kid = CreateWindowExW(0, L"Static", L"kid text", WS_CHILD | WS_VISIBLE, 10, 20, 90, 30, top, (HMENU)42, me, NULL);
    owned = CreateWindowExW(0, L"XwinParent", L"xwin owned", WS_POPUP, 10, 10, 60, 50, top, NULL, me, NULL);
    hidden = CreateWindowExW(0, L"XwinParent", L"xwin hidden", WS_OVERLAPPEDWINDOW, 10, 10, 300, 200, NULL, NULL, me, NULL);
    only = CreateWindowExW(0, L"XwinParent", L"xwin only", 0, 0, 0, 10, 10, HWND_MESSAGE, NULL, me, NULL);
    SetWindowLongPtrW(top, GWLP_USERDATA, 0x1122334455667788); SetWindowLongPtrW(top, 0, 0x55); SetPropW(top, L"XwinProp", (HANDLE)0x4321);
    ShowWindow(top, SW_SHOWNOACTIVATE);
    char line[600], path[300]; GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" child %llx %llx %llx %llx %llx %lu %lu %u %u %u", path, (ULONG64)(ULONG_PTR)top, (ULONG64)(ULONG_PTR)kid, (ULONG64)(ULONG_PTR)owned, (ULONG64)(ULONG_PTR)hidden, (ULONG64)(ULONG_PTR)only,
             GetCurrentProcessId(), GetCurrentThreadId(), RegisterWindowMessageW(L"XwinRegistered"), RegisterClipboardFormatW(L"XwinFormat"), GlobalAddAtomW(L"XwinAtom"));
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); return 1; }
    /* 父进程先停一下再取消息：子进程发过来的要等着 */
    int thread_message = 0; DWORD until = GetTickCount() + 30000;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 1000, QS_ALLINPUT);
        MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { if (!m.hwnd && m.message == WM_APP + 9) thread_message += (int)(m.wParam * 10 + m.lParam); DispatchMessageW(&m); }
        if (w == WAIT_OBJECT_0) break;
        if (GetTickCount() > until) { SAY("child", "timeout"); TerminateProcess(pi.hProcess, 9); break; }
    }
    DWORD code = 0; WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code);
    SAY("child_exit", "%lu", code);
    SAY("parent_got", "post=%d w=%llx l=%lld user=%d flags=%lx thread=%d destroyed=%d", got_post, (unsigned long long)post_w, (long long)post_l, got_user, in_send_flags, thread_message, destroyed);
    SAY("parent_set_texts", "%d", texts);
    return 0;
}
