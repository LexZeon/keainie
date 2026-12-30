// SPDX-License-Identifier: MIT
/* 窗口、菜单、类没有的时候：答几、错误号几、给的缓冲区里剩下什么（以前拿没清过的内存当标题答出去）。另问别的进程的窗口的标题，
   各种长度的缓冲区，和没有名字的原子。库：-luser32
   create/low_atom 对不上：建成了的 CreateWindow 在真 Windows 上把错误号清成 0，底座不动。 */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static char a[64]; static WCHAR w[64];
static void fill(void) { memset(a, 'x', sizeof a); for (int i = 0; i < 64; i++) w[i] = 'x'; a[63] = 0; w[63] = 0; SetLastError(77); }
static const char *show(void) { static char t[256]; int k = 0; for (int i = 0; i < 16; i++) { unsigned char c = a[i]; if (c >= 32 && c < 127) t[k++] = c; else k += sprintf(t + k, "\\%x", c); } t[k] = 0; return t; }
static const char *showw(void) { static char t[256]; int k = 0; for (int i = 0; i < 16; i++) { WCHAR c = w[i]; if (c >= 32 && c < 127) t[k++] = (char)c; else k += sprintf(t + k, "\\%x", c); } t[k] = 0; return t; }
#define A(name, call) do { fill(); long r = (long)(call); DWORD e = GetLastError(); printf("%s\t%ld\t%lu\t%s\n", name, r, e, show()); } while (0)
#define W(name, call) do { fill(); long r = (long)(call); DWORD e = GetLastError(); printf("%s\t%ld\t%lu\t%s\n", name, r, e, showw()); } while (0)
#define N(name, call) do { fill(); long r = !!(call); DWORD e = GetLastError(); printf("%s\t%ld\t%lu\n", name, r, e); } while (0)
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM x, LPARAM y) { return DefWindowProcA(h, m, x, y); }
/* 收到 WM_SETTEXT 答多少由外面定 */
static LRESULT says;
static LRESULT CALLBACK answers(HWND h, UINT m, WPARAM x, LPARAM y) { return m == WM_SETTEXT || m == BM_SETCHECK ? says : DefWindowProcA(h, m, x, y); }
/* 要一个空堆块、写满、还回去：下一个同样大的多半就是它，里头是 x */
static void dirty(void) { void *p[40]; for (int i = 0; i < 40; i++) memset(p[i] = HeapAlloc(GetProcessHeap(), 0, 128), 'x', 128); for (int i = 0; i < 40; i++) HeapFree(GetProcessHeap(), 0, p[i]); }
int main(int c, char **v)
{
    HINSTANCE me = GetModuleHandleA(0);
    WNDCLASSA k = { .lpfnWndProc = proc, .lpszClassName = "KkDeadWin", .hInstance = me };
    RegisterClassA(&k);
    if (c > 1 && !strcmp(v[1], "child")) {
        HWND x = CreateWindowA("KkDeadWin", "Hello world", WS_POPUP, 0, 0, 1, 1, 0, 0, me, 0), y = CreateWindowA("KkDeadWin", "", WS_POPUP, 0, 0, 1, 1, 0, 0, me, 0);
        HWND z = CreateWindowW(L"KkDeadWin", L"\x00e9t\x00e9 \x4e2d", WS_POPUP, 0, 0, 1, 1, 0, 0, me, 0);
        HANDLE go = OpenEventA(EVENT_ALL_ACCESS, 0, "Local\\kk-deadwin-go"), done = OpenEventA(EVENT_ALL_ACCESS, 0, "Local\\kk-deadwin-done");
        SetPropA(x, "KkOne", (HANDLE)1); SetPropA(y, "KkTwo", (HANDLE)1); SetPropA(z, "KkThree", (HANDLE)1);
        SetEvent(go);
        MSG m;
        while (MsgWaitForMultipleObjects(1, &done, 0, 20000, QS_ALLINPUT) == 1) while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
        return 0;
    }
    setvbuf(stdout, 0, _IONBF, 0);
    HWND gone = CreateWindowA("KkDeadWin", "was here", WS_POPUP, 0, 0, 1, 1, 0, 0, me, 0);
    DestroyWindow(gone);
    HWND here = CreateWindowA("KkDeadWin", "", WS_POPUP, 0, 0, 1, 1, 0, 0, me, 0);
    struct { const char *n; HWND h; } dead[] = { { "none", 0 }, { "bad", (HWND)0xdead0 }, { "gone", gone } };
    char t[64];
    for (int i = 0; i < 3; i++) {
        HWND h = dead[i].h;
#define T(x) (sprintf(t, "%s/%s", dead[i].n, x), t)
        dirty(); A(T("text_a"), GetWindowTextA(h, a, 40));
        dirty(); A(T("text_a_1"), GetWindowTextA(h, a, 1));
        dirty(); A(T("text_a_64"), GetWindowTextA(h, a, 64));
        W(T("text_w"), GetWindowTextW(h, w, 40));
        W(T("text_internal"), InternalGetWindowText(h, w, 40));
        N(T("length_a"), GetWindowTextLengthA(h));
        N(T("length_w"), GetWindowTextLengthW(h));
        dirty(); A(T("class_a"), GetClassNameA(h, a, 40));
        W(T("class_w"), GetClassNameW(h, w, 40));
        dirty(); A(T("real_class_a"), RealGetWindowClassA(h, a, 40));
        W(T("real_class_w"), RealGetWindowClassW(h, w, 40));
        dirty(); A(T("item_a"), GetDlgItemTextA(h, 5, a, 40));
        W(T("item_w"), GetDlgItemTextW(h, 5, w, 40));
        dirty(); A(T("module_a"), GetWindowModuleFileNameA(h, a, 40));
        N(T("set_a"), SetWindowTextA(h, "q"));
        N(T("set_w"), SetWindowTextW(h, L"q"));
        N(T("long"), GetWindowLongA(h, GWL_STYLE));
        N(T("send"), SendMessageA(h, WM_USER, 0, 0));
        N(T("post"), PostMessageA(h, WM_USER, 0, 0));
    }
    dirty(); A("item_none_a", GetDlgItemTextA(here, 5, a, 40));
    W("item_none_w", GetDlgItemTextW(here, 5, w, 40));
    dirty(); A("menu_bad_a", GetMenuStringA((HMENU)0xdead0, 1, a, 40, 0));
    W("menu_bad_w", GetMenuStringW((HMENU)0xdead0, 1, w, 40, 0));
    HMENU menu = CreateMenu(), under = CreatePopupMenu();
    AppendMenuA(menu, MF_STRING, 10, "Hello"); AppendMenuA(menu, MF_STRING, 11, ""); AppendMenuA(menu, MF_SEPARATOR, 12, 0);
    AppendMenuA(menu, MF_OWNERDRAW, 13, (char *)5); AppendMenuA(menu, MF_POPUP, (UINT_PTR)under, "Sub");
    dirty(); A("menu_item_a", GetMenuStringA(menu, 1, a, 40, 0));
    W("menu_item_w", GetMenuStringW(menu, 1, w, 40, 0));
    for (int i = 0; i < 6; i++) {
        sprintf(t, "menu/%d_a", i); dirty(); A(t, GetMenuStringA(menu, i, a, 40, MF_BYPOSITION));
        sprintf(t, "menu/%d_w", i); W(t, GetMenuStringW(menu, i, w, 40, MF_BYPOSITION));
    }
    A("menu/cut_1", GetMenuStringA(menu, 10, a, 1, 0));
    A("menu/cut_3", GetMenuStringA(menu, 10, a, 3, 0));
    A("menu/cut_0", GetMenuStringA(menu, 10, a, 0, 0));
    A("menu/none_1", GetMenuStringA(menu, 99, a, 1, 0));
    A("menu/none_0", GetMenuStringA(menu, 99, a, 0, 0));
    N("menu/none_null", GetMenuStringA(menu, 99, 0, 0, 0));
    A("text_internal_0", InternalGetWindowText(gone, w, 0));
    dirty(); A("format_a", GetClipboardFormatNameA(0xfffe, a, 40));
    W("format_w", GetClipboardFormatNameW(0xfffe, w, 40));
    dirty(); A("key_a", GetKeyNameTextA(0, a, 40));
    W("key_w", GetKeyNameTextW(0, w, 40));
    dirty(); A("string_a", LoadStringA(me, 999, a, 40));
    W("string_w", LoadStringW(me, 999, w, 40));

    N("item/get", GetDlgItem(here, 5));
    N("item/get_none", GetDlgItem(0, 5));
    N("item/get_gone", GetDlgItem(gone, 5));
    N("item/set", SetDlgItemTextA(here, 5, "q"));
    N("item/set_gone", SetDlgItemTextA(gone, 5, "q"));
    N("item/check", CheckDlgButton(here, 5, 1));
    N("item/checked", IsDlgButtonChecked(here, 5));
    N("item/send", SendDlgItemMessageA(here, 5, WM_USER, 0, 0));
    BOOL fine; N("item/int", GetDlgItemInt(here, 5, &fine, 0));
    N("item/set_int", SetDlgItemInt(here, 5, 1, 0));
    WNDCLASSA k2 = { .lpfnWndProc = answers, .lpszClassName = "KkAnswers", .hInstance = me };
    RegisterClassA(&k2);
    HWND sure = CreateWindowA("KkAnswers", "", WS_POPUP, 0, 0, 1, 1, 0, 0, me, 0), kid = CreateWindowA("KkAnswers", "", WS_CHILD, 0, 0, 1, 1, sure, (HMENU)6, me, 0);
    static const int say[] = { 0, 1, 5, -1, -2 };
    for (int i = 0; i < 5; i++) {
        says = say[i];
        printf("answers/%d\t%d\t%d\t%d\t%d\t%d\t%d\n", say[i], SetWindowTextA(sure, "q"), SetWindowTextW(sure, L"q"), SetDlgItemTextA(sure, 6, "q"),
               SetDlgItemTextW(sure, 6, L"q"), SetDlgItemInt(sure, 6, 1, 0), CheckDlgButton(sure, 6, 1));
    }
    N("answers/lives", SetWindowTextA(here, ""));
    DestroyWindow(kid); DestroyWindow(sure);

    static const int atom[] = { 0, 77, 0xcffe };
    for (int i = 0; i < 3; i++) {
        sprintf(t, "atom/global_%x", atom[i]); dirty(); A(t, GlobalGetAtomNameA(atom[i], a, 40));
        sprintf(t, "atom/global_w_%x", atom[i]); W(t, GlobalGetAtomNameW(atom[i], w, 40));
        sprintf(t, "atom/local_%x", atom[i]); dirty(); A(t, GetAtomNameA(atom[i], a, 40));
        sprintf(t, "atom/format_%x", atom[i]); dirty(); A(t, GetClipboardFormatNameA(atom[i], a, 40));
        sprintf(t, "atom/drop_%x", atom[i]); N(t, GlobalDeleteAtom(atom[i]));
        sprintf(t, "atom/drop_local_%x", atom[i]); N(t, DeleteAtom(atom[i]));
        sprintf(t, "atom/unregister_%x", atom[i]); N(t, UnregisterClassA((char *)(ULONG_PTR)atom[i], me));
        sprintf(t, "atom/info_%x", atom[i]); { WNDCLASSA c; N(t, GetClassInfoA(me, (char *)(ULONG_PTR)atom[i], &c)); }
        sprintf(t, "atom/register_%x", atom[i]); { WNDCLASSA c = { .lpfnWndProc = answers, .lpszClassName = (char *)(ULONG_PTR)atom[i], .hInstance = me }; N(t, RegisterClassA(&c) != 0); }
        sprintf(t, "atom/find_%x", atom[i]); N(t, FindWindowA((char *)(ULONG_PTR)atom[i], 0) != 0);
    }
    N("create/a", CreateWindowExA(0, "KkNothing", "", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/w", CreateWindowExW(0, L"KkNothing", L"", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/atom", CreateWindowExA(0, (char *)0xcffe, "", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/atom_not_class", CreateWindowExA(0, (char *)(ULONG_PTR)RegisterWindowMessageA("KkJustAtom"), "", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/low_atom", CreateWindowExA(0, (char *)77, "", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/bad_parent_good_class", CreateWindowExA(0, "KkDeadWin", "", WS_CHILD, 0, 0, 1, 1, (HWND)0xdead0, 0, me, 0));
    N("create/message", CreateWindowExA(0, "KkNothing", "", 0, 0, 0, 1, 1, HWND_MESSAGE, 0, me, 0));
    N("create/empty", CreateWindowExA(0, "", "", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/null", CreateWindowExA(0, 0, "", 0, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/other_module", CreateWindowExA(0, "KkDeadWin", "", 0, 0, 0, 1, 1, 0, 0, GetModuleHandleA("kernel32"), 0));
    N("create/bad_parent", CreateWindowExA(0, "KkNothing", "", WS_CHILD, 0, 0, 1, 1, (HWND)0xdead0, 0, me, 0));
    N("create/bad_owner", CreateWindowExA(0, "KkNothing", "", WS_POPUP, 0, 0, 1, 1, (HWND)0xdead0, 0, me, 0));
    N("create/bad_owner_good_class", CreateWindowExA(0, "KkDeadWin", "", WS_POPUP, 0, 0, 1, 1, (HWND)0xdead0, 0, me, 0));
    N("create/gone_parent", CreateWindowExW(0, L"KkNothing", L"", WS_CHILD, 0, 0, 1, 1, gone, 0, me, 0));
    N("create/bad_parent_null", CreateWindowExA(0, 0, "", WS_CHILD, 0, 0, 1, 1, (HWND)0xdead0, 0, me, 0));
    N("create/bad_parent_atom", CreateWindowExA(0, (char *)0xcffe, "", WS_CHILD, 0, 0, 1, 1, (HWND)0xdead0, 0, me, 0));
    N("create/child_no_class", CreateWindowExA(0, "KkNothing", "", WS_CHILD, 0, 0, 1, 1, 0, 0, me, 0));
    N("create/child_no_class_here", CreateWindowExA(0, "KkNothing", "", WS_CHILD, 0, 0, 1, 1, here, 0, me, 0));
    N("find_atom", FindWindowA((char *)0xcffe, 0));
    N("create/child_no_parent", CreateWindowExA(0, "KkDeadWin", "", WS_CHILD, 0, 0, 1, 1, 0, 0, me, 0));
    WNDCLASSA got; WNDCLASSEXW gotw = { sizeof gotw };
    N("info/a", GetClassInfoA(me, "KkNothing", &got));
    N("info/w", GetClassInfoExW(me, L"KkNothing", &gotw));
    N("unregister", UnregisterClassA("KkNothing", me));
    N("register_twice", RegisterClassA(&k));
    N("find", FindWindowA("KkNothing", 0));
    N("find_w", FindWindowW(L"KkNothing", 0));
    N("find_title", FindWindowA(0, "kk no such title"));
    N("find_ex", FindWindowExA(0, 0, "KkNothing", 0));
    struct { DLGTEMPLATE d; WORD rest[3]; DLGITEMTEMPLATE i; WCHAR cls[10]; WORD end[2]; } __attribute__((packed)) d;
    memset(&d, 0, sizeof d); d.d.style = WS_POPUP; d.d.cdit = 1; d.i.style = WS_CHILD; d.i.id = 5; memcpy(d.cls, L"KkNothing", 20);
    N("dialog/no_control_class", CreateDialogIndirectParamA(me, &d.d, 0, 0, 0));
    struct { DLGTEMPLATE d; WORD menu; WCHAR cls[10]; WORD title; } __attribute__((packed)) q;
    memset(&q, 0, sizeof q); q.d.style = WS_POPUP; memcpy(q.cls, L"KkNothing", 20);
    N("dialog/no_class", CreateDialogIndirectParamA(me, &q.d, 0, 0, 0));

    /* 别的进程的窗口：照存着的标题答，不发消息 */
    HANDLE go = CreateEventA(0, 1, 0, "Local\\kk-deadwin-go"), done = CreateEventA(0, 1, 0, "Local\\kk-deadwin-done");
    char self[MAX_PATH + 16]; self[0] = '"'; GetModuleFileNameA(0, self + 1, MAX_PATH); strcat(self, "\" child");
    STARTUPINFOA s = { sizeof s }; PROCESS_INFORMATION p;
    if (!CreateProcessA(0, self, 0, 0, 0, 0, 0, 0, &s, &p)) { printf("child\tno\n"); return 1; }
    WaitForSingleObject(go, 20000);
    HWND one = 0, two = 0, three = 0;
    for (HWND h = GetTopWindow(0); h; h = GetWindow(h, GW_HWNDNEXT)) { if (GetPropA(h, "KkOne")) one = h; if (GetPropA(h, "KkTwo")) two = h; if (GetPropA(h, "KkThree")) three = h; }
    static const int most[] = { 1, 2, 6, 11, 12, 40 };
    for (int i = 0; i < 6; i++) {
        sprintf(t, "other/%d_a", most[i]); dirty(); A(t, GetWindowTextA(one, a, most[i]));
        sprintf(t, "other/%d_w", most[i]); W(t, GetWindowTextW(one, w, most[i]));
        sprintf(t, "other/accent_%d_a", most[i]); dirty(); A(t, GetWindowTextA(three, a, most[i]));
    }
    dirty(); A("other/empty_a", GetWindowTextA(two, a, 40));
    dirty(); A("other/empty_1_a", GetWindowTextA(two, a, 1));
    W("other/empty_w", GetWindowTextW(two, w, 40));
    N("other/class", GetClassNameA(one, a, 40));
    SetEvent(done); WaitForSingleObject(p.hProcess, 20000);
    N("other/after", GetWindowTextLengthA(one));
    dirty(); A("other/after_a", GetWindowTextA(one, a, 40));
    return 0;
}
