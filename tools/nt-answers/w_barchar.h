/* SPDX-License-Identifier: MIT
 * 菜单栏的助记键（文档「WM_MENUCHAR」「WM_SYSCOMMAND」的 SC_KEYMENU、「Keyboard Access to Menus」）：按了哪项的字、没有哪项认得的字，
 * 一开始就按的（Alt+字）和 F10 以后按的；窗口的四种回答各怎么样。用 w_menutall.h 的 mt_log、mt_popup 和 w_menubar.h 的 bar_*。
 * window.c 的后半卷调 probe_barchar()。 */
static HWND bc_window;
static HMENU bc_bar, bc_sub;
static int bc_on, bc_answer, bc_f10;
static WORD bc_key;

static LRESULT CALLBACK bc_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (!bc_on) return DefWindowProcW(w, m, wp, lp);
    if (m == WM_MENUCHAR) {
        mt_log("char:%x,%x,%s", LOWORD(wp), HIWORD(wp), (HMENU)lp == bc_bar ? "bar" : (HMENU)lp == bc_sub ? "sub" : lp ? "other" : "0");
        return bc_answer;
    }
    if (m == WM_INITMENUPOPUP) mt_log("popup:%s", (HMENU)wp == bc_sub ? "sub" : "other");
    if (m == WM_ENTERMENULOOP) mt_log("enter");
    if (m == WM_INITMENU) mt_log("init:%s", (HMENU)wp == bc_bar ? "bar" : wp ? "other" : "0");
    if (m == WM_EXITMENULOOP) mt_log("exit");
    if (m == WM_COMMAND) mt_log("command:%u", (unsigned)LOWORD(wp));
    if (m == WM_MENUSELECT) mt_log("sel:%x:%x", LOWORD(wp), HIWORD(wp));
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD WINAPI bc_type(void *unused)
{
    (void)unused;
    Sleep(40);
    if (bc_f10) { bar_tap(VK_F10); Sleep(50); bar_tap(bc_key); }
    else { bar_key(VK_MENU, 0); bar_tap(bc_key); bar_key(VK_MENU, KEYEVENTF_KEYUP); }
    Sleep(120); mt_log("%s", mt_popup() ? "open" : "shut");
    PostMessageW(bc_window, WM_CANCELMODE, 0, 0);
    SetEvent(mt_done);
    return 0;
}

static void bc_letter(const char *name, int f10, WORD key, int answer)
{
    HANDLE t;
    MSG m;
    bc_f10 = f10; bc_key = key; bc_answer = answer; bc_on = 1; mt_text[0] = 0;
    mt_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    t = CreateThread(NULL, 0, bc_type, NULL, 0, NULL);
    while (WaitForSingleObject(mt_done, 0) != WAIT_OBJECT_0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(5);
    }
    bar_pump(50); bc_on = 0;
    if (t) { WaitForSingleObject(t, 3000); CloseHandle(t); }
    CloseHandle(mt_done);
    printf("Window/barchar_%s\t%s\n", name, mt_text); mt_text[0] = 0;
}

static HWND bc_open(HMENU bar)
{
    HWND w = CreateWindowW(L"KeainieBarChar", L"bar", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 500, 220, NULL, bar, GetModuleHandleW(NULL), NULL);
    SetForegroundWindow(w); bar_pump(80);
    return w;
}

static void probe_barchar(void)
{
    WNDCLASSW wc = {0};
    int f10;
    wc.lpfnWndProc = bc_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieBarChar"; wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    bc_bar = CreateMenu(); bc_sub = CreatePopupMenu();
    AppendMenuW(bc_sub, MF_STRING, 11, L"&Open"); AppendMenuW(bc_sub, MF_STRING, 12, L"&Close");
    AppendMenuW(bc_bar, MF_POPUP, (UINT_PTR)bc_sub, L"&File"); AppendMenuW(bc_bar, MF_STRING, 21, L"&Help"); AppendMenuW(bc_bar, MF_STRING | MF_GRAYED, 22, L"&Gray");
    bc_window = bc_open(bc_bar);
    for (f10 = 0; f10 < 2; f10++) { /* 哪项的字，没有哪项认得的字 */
#define BC(name, key, answer) bc_letter(f10 ? "f10_" name : "alt_" name, f10, key, answer)
        BC("file", 'F', 0); BC("command", 'H', 0); BC("gray", 'G', 0); BC("ignore", 'Z', MAKELRESULT(0, MNC_IGNORE)); BC("close", 'Z', MAKELRESULT(0, MNC_CLOSE)); BC("run", 'Z', MAKELRESULT(0, MNC_EXECUTE));
        BC("run_command", 'Z', MAKELRESULT(1, MNC_EXECUTE)); BC("run_gray", 'Z', MAKELRESULT(2, MNC_EXECUTE)); BC("run_missing", 'Z', MAKELRESULT(9, MNC_EXECUTE));
        BC("select", 'Z', MAKELRESULT(1, MNC_SELECT)); BC("select_missing", 'Z', MAKELRESULT(9, MNC_SELECT)); BC("digit", '7', 0);
#undef BC
    }
    DestroyWindow(bc_window); bar_pump(30);
    /* 没有菜单栏的窗口按 Alt+Z */
    bc_bar = NULL; bc_window = bc_open(NULL); bc_letter("no_menu", 0, 'Z', 0); DestroyWindow(bc_window); bar_pump(30);
}
