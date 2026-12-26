// SPDX-License-Identifier: MIT
/* 库：-lgdi32
 * 一条带字的消息从 A 版送到 W 版的过程（行名里的 AW）、从 W 版送到 A 版的过程（WA），系统怎么换字（文档「Conventions for Function Prototypes」「CallWindowProcW」）。
 * 收的过程照剧本答，写下它看到了什么；发的那边写下拿回来什么。底座的 user32 两张表（WINPROC_CallProcAtoW、WINPROC_CallProcWtoA）照这份的答案一行行对过，表在 tools/nt-answers/ansimap/README.md。
 * In：带去的字。Out：取字，给多少地方、答的数怎么算。Item：取一项。Line：EM_GETLINE。Len：问长度。Char：一个字放在 wParam 里。Code：WM_GETDLGCODE 里的消息。Name：建窗口时的名字，有资源号。
 * Huge：WM_GETTEXT 说有很大的地方。Mdi：WM_MDICREATE。Dlg：对话框的过程。看到的写成 消息(wParam)字，字照它那一版一个个十六进制；「原」是发的人给的指针没换。取回来的缓冲原来全是 '#'，答得比真放的多的那几行（说50、说500 这些）后面是没填过的地方，只写前五个 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HINSTANCE me; static HWND host; static WNDPROC old;
static char seen[900]; static int armed, taker;             /* taker：收的过程是 W 版的 */
static const void *given;
/* 剧本：长度答多少、取时给哪几个字、答几（-99 是照给的字数答） */
static LRESULT len_answer, get_answer; static const WCHAR *give;
static const char *name(UINT m)
{
    static const struct { UINT m; const char *n; } t[] = {{WM_SETTEXT, "SETTEXT"}, {WM_GETTEXT, "GETTEXT"}, {WM_GETTEXTLENGTH, "GETTEXTLENGTH"}, {WM_ASKCBFORMATNAME, "ASKCBFORMATNAME"}, {WM_SETTINGCHANGE, "SETTINGCHANGE"}, {WM_DEVMODECHANGE, "DEVMODECHANGE"}, {CB_ADDSTRING, "CB_ADDSTRING"}, {CB_INSERTSTRING, "CB_INSERTSTRING"},
        {CB_FINDSTRING, "CB_FINDSTRING"}, {CB_FINDSTRINGEXACT, "CB_FINDSTRINGEXACT"}, {CB_SELECTSTRING, "CB_SELECTSTRING"}, {CB_DIR, "CB_DIR"}, {CB_GETLBTEXT, "CB_GETLBTEXT"}, {CB_GETLBTEXTLEN, "CB_GETLBTEXTLEN"}, {LB_ADDSTRING, "LB_ADDSTRING"}, {LB_INSERTSTRING, "LB_INSERTSTRING"}, {LB_FINDSTRING, "LB_FINDSTRING"}, {LB_FINDSTRINGEXACT, "LB_FINDSTRINGEXACT"},
        {LB_SELECTSTRING, "LB_SELECTSTRING"}, {LB_DIR, "LB_DIR"}, {LB_ADDFILE, "LB_ADDFILE"}, {LB_GETTEXT, "LB_GETTEXT"}, {LB_GETTEXTLEN, "LB_GETTEXTLEN"}, {EM_REPLACESEL, "EM_REPLACESEL"}, {EM_GETLINE, "EM_GETLINE"}, {EM_SETPASSWORDCHAR, "EM_SETPASSWORDCHAR"}, {EM_GETPASSWORDCHAR, "EM_GETPASSWORDCHAR"}, {WM_CHAR, "CHAR"}, {WM_DEADCHAR, "DEADCHAR"},
        {WM_SYSCHAR, "SYSCHAR"}, {WM_SYSDEADCHAR, "SYSDEADCHAR"}, {WM_IME_CHAR, "IME_CHAR"}, {WM_CHARTOITEM, "CHARTOITEM"}, {WM_MENUCHAR, "MENUCHAR"}, {WM_UNICHAR, "UNICHAR"}, {WM_GETDLGCODE, "GETDLGCODE"}, {WM_NCCREATE, "NCCREATE"}, {WM_CREATE, "CREATE"}, {WM_MDICREATE, "MDICREATE"}};
    unsigned i; for (i = 0; i < sizeof t / sizeof *t; i++) if (t[i].m == m) return t[i].n;
    return "?";
}
static void add(const char *f, unsigned long long v) { if (strlen(seen) < 800) sprintf(seen + strlen(seen), f, v); }
static void letters(const void *s, int wide, int most)
{
    int i; if (!s) { add("空", 0); return; } if (IS_INTRESOURCE(s)) { add("#%llx", (ULONG_PTR)s); return; } if (s == given) add("原", 0);
    for (i = 0; i < most; i++) { unsigned c = wide ? ((const WCHAR *)s)[i] : ((const BYTE *)s)[i]; add(i ? ".%llx" : "%llx", c); if (!c) break; }
}
static LRESULT forward(HWND h, UINT m, WPARAM w, LPARAM l, int wide) { return old ? (wide ? CallWindowProcW(old, h, m, w, l) : CallWindowProcA(old, h, m, w, l)) : wide ? DefWindowProcW(h, m, w, l) : DefWindowProcA(h, m, w, l); }
/* 照收的那一版放字：放得下几个放几个，答放了几个（不算结尾） */
static int put(void *to, int wide, unsigned long long room)
{
    WCHAR u[8]; char a[8]; int i, n = lstrlenW(give); lstrcpyW(u, give); for (i = 0; i <= n; i++) a[i] = (char)give[i];
    if (!room) return 0;
    if ((unsigned long long)n >= room) n = (int)room - 1;
    for (i = 0; i <= n; i++) { if (wide) ((WCHAR *)to)[i] = i < n ? u[i] : 0; else ((char *)to)[i] = i < n ? a[i] : 0; }
    return n;
}
static LRESULT take(HWND h, UINT m, WPARAM w, LPARAM l, int wide)
{
    int n;
    if (!armed || !strcmp(name(m), "?") || (armed == 2 && m != WM_GETTEXT) || (armed == 1 && (m == WM_NCCREATE || m == WM_CREATE))) return forward(h, m, w, l, wide);
    if (strlen(seen) > 750) return 0;
    strcat(seen, " "); strcat(seen, name(m)); add("(%llx)", w);
    switch (m)
    {
    case WM_GETTEXTLENGTH: case LB_GETTEXTLEN: case CB_GETLBTEXTLEN: return len_answer;
    case WM_GETTEXT: if (armed == 2) return forward(h, m, w, l, wide); /* fall through */
    case WM_ASKCBFORMATNAME: n = put((void *)l, wide, w); return get_answer == -99 ? n : get_answer;
    case LB_GETTEXT: case CB_GETLBTEXT: if (!l) return 0; if (l == (LPARAM)given) add("原", 0); if (give) n = put((void *)l, wide, 100); else { *(int *)l = 0x44332211; n = 4; } return get_answer == -99 ? n : get_answer;
    case EM_GETLINE: { WORD room = *(WORD *)l; add("[%llx]", room); n = put((void *)l, wide, room); return get_answer == -99 ? n : get_answer; }
    case WM_GETDLGCODE: if (l) add("[%llx]", ((MSG *)l)->wParam); return 0;
    case EM_GETPASSWORDCHAR: return get_answer;
    case WM_CHAR: case WM_DEADCHAR: case WM_SYSCHAR: case WM_SYSDEADCHAR: case WM_IME_CHAR: case WM_CHARTOITEM: case WM_MENUCHAR: case WM_UNICHAR: case EM_SETPASSWORDCHAR: return 0;
    case WM_NCCREATE: case WM_CREATE: letters(((CREATESTRUCTA *)l)->lpszName, wide, 6); return forward(h, m, w, l, wide);
    case WM_MDICREATE: { MDICREATESTRUCTA *c = (MDICREATESTRUCTA *)l; add(l == (LPARAM)given ? "原" : "", 0); letters(c->szTitle, wide, 6); add("/", 0); letters(c->szClass, wide, 6); return 0; }
    }
    letters((const void *)l, wide, 8); return 0;
}
static LRESULT CALLBACK take_a(HWND h, UINT m, WPARAM w, LPARAM l) { return take(h, m, w, l, 0); }
static LRESULT CALLBACK take_w(HWND h, UINT m, WPARAM w, LPARAM l) { return take(h, m, w, l, 1); }
/* kind：0 自己的类；1、2 套着自带的控件，存字的、不存字的 */
static HWND make(int kind, UINT m)
{
    int combo = m >= CB_GETEDITSEL && m < 0x180, edit = m >= 0xb0 && m < 0xe0; HWND h; DWORD style = WS_CHILD | (edit ? ES_MULTILINE : combo ? CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | (kind == 1 ? CBS_HASSTRINGS : 0) : LBS_OWNERDRAWFIXED | (kind == 1 ? LBS_HASSTRINGS : 0));
    armed = 0; old = NULL;
    if (!kind) { h = taker ? CreateWindowExW(0, L"MapW", L"", WS_CHILD, 0, 0, 90, 90, host, NULL, me, NULL) : CreateWindowExA(0, "MapA", "", WS_CHILD, 0, 0, 90, 90, host, NULL, me, NULL); }
    else { h = CreateWindowExA(0, edit || m < 0xb0 ? "Edit" : combo ? "ComboBox" : "ListBox", "", edit || m < 0xb0 ? WS_CHILD | ES_AUTOHSCROLL : style, 0, 0, 90, 90, host, NULL, me, NULL); old = (WNDPROC)(taker ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)take_w) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)take_a)); }
    armed = 1; seen[0] = 0; return h;
}
static LRESULT post(HWND h, UINT m, WPARAM w, const void *l) { given = l; return taker ? SendMessageA(h, m, w, (LPARAM)l) : SendMessageW(h, m, w, (LPARAM)l); }
static const char *way(void) { return taker ? "AW" : "WA"; }
static const char *const kinds[] = {"自己的", "存字的", "不存字的"};
static void texts_in(void)
{
    static const UINT all[] = {WM_SETTEXT, WM_SETTINGCHANGE, WM_DEVMODECHANGE, EM_REPLACESEL, CB_DIR, LB_DIR, LB_ADDFILE, CB_ADDSTRING, CB_INSERTSTRING, CB_FINDSTRING, CB_FINDSTRINGEXACT, CB_SELECTSTRING, LB_ADDSTRING, LB_INSERTSTRING, LB_FINDSTRING, LB_FINDSTRINGEXACT, LB_SELECTSTRING}; unsigned i; int k;
    for (i = 0; i < sizeof all / sizeof *all; i++) for (k = 0; k < (i < 7 ? 1 : 3); k++)
    {
        HWND h = make(k, all[i]); post(h, all[i], 0, taker ? (const void *)"a\xe9z" : (const void *)L"a\xe9z"); strcat(seen, " ;"); post(h, all[i], 0, NULL);
        printf("In/%s_%s_%s\t%s\n", way(), name(all[i]), kinds[k], seen); armed = 0; DestroyWindow(h);
    }
}
/* 缓冲前面留几个字节，看有没有被写到 */
static struct { char before[16]; union { char a[2048]; WCHAR w[1024]; } buffer; } box = {"###############"};
#define g box.buffer
static void show(LRESULT r, int units)
{
    int i; printf("%s ; 答 %d 缓冲", seen, (int)r); for (i = 0; i < units; i++) printf(" %x", taker ? (BYTE)g.a[i] : g.w[i]);
    for (i = units * (taker ? 1 : 2); i < (int)sizeof g; i++) if (g.a[i] != '#') break;
    printf("%s", i < (int)sizeof g ? " 后面动过" : ""); for (i = 0; i < 15; i++) if (box.before[i] != '#') { printf(" 前面动过"); break; }
    memset(box.before, '#', 15); printf("\n"); fflush(stdout);
}
static void texts_out(void)
{
    static const UINT all[] = {WM_GETTEXT, WM_ASKCBFORMATNAME}; static const int rooms[] = {0, 1, 2, 4, 5, 100}; static const int lies[] = {0, 50, 2000, -1}; int i, j;
    for (i = 0; i < 2; i++)
    {
        for (j = 0; j < 6; j++) { HWND h = make(0, all[i]); LRESULT r; give = L"a\xe9zz"; get_answer = -99; memset(&g, '#', sizeof g); r = post(h, all[i], rooms[j], &g); printf("Out/%s_%s_%d\t", way(), name(all[i]), rooms[j]); show(r, 7); armed = 0; DestroyWindow(h); }
        for (j = 0; j < 4; j++) { HWND h = make(0, all[i]); LRESULT r; give = L"a\xe9zz"; get_answer = lies[j]; memset(&g, '#', sizeof g); r = post(h, all[i], 60, &g); printf("Out/%s_%s_60_说%d\t", way(), name(all[i]), lies[j]); show(r, 5); armed = 0; DestroyWindow(h); }
    }
}
static void items(void)
{
    static const UINT get[] = {LB_GETTEXT, CB_GETLBTEXT}, len[] = {LB_GETTEXTLEN, CB_GETLBTEXTLEN}; int i, k, j;
    for (i = 0; i < 2; i++) for (k = 0; k < 3; k++)
    {
        static const struct { const char *n; int len, get; } lies[] = {{"照实", 4, -99}, {"长0", 0, -99}, {"长-1", -1, -99}, {"取-1", 4, -1}, {"取0", 4, 0}};
        for (j = 0; j < (k ? 1 : 5); j++) { HWND h = make(k, get[i]); LRESULT r; give = k == 2 ? NULL : L"a\xe9zz"; len_answer = lies[j].len; get_answer = lies[j].get; memset(&g, '#', sizeof g); r = post(h, get[i], 3, &g); printf("Item/%s_%s_%s_%s\t", way(), name(get[i]), kinds[k], lies[j].n); show(r, 7); armed = 0; DestroyWindow(h); }
        for (j = 0; j < 5; j++) { HWND h = make(k, get[i]); LRESULT r; give = k == 2 ? NULL : L"a\xe9zz"; len_answer = lies[j].len; get_answer = lies[j].get; r = post(h, len[i], 3, NULL); printf("Len/%s_%s_%s_%s\t%s ; 答 %d\n", way(), name(len[i]), kinds[k], lies[j].n, seen, (int)r); armed = 0; DestroyWindow(h); }
        { HWND h = make(k, get[i]); LRESULT r; give = k == 2 ? NULL : L"a\xe9zz"; len_answer = 4; get_answer = -99; r = post(h, get[i], 3, NULL); printf("Item/%s_%s_%s_空\t%s ; 答 %d\n", way(), name(get[i]), kinds[k], seen, (int)r); armed = 0; DestroyWindow(h); }
    }
    for (j = 0; j < 5; j++) { static const int says[] = {4, 0, -1, 9, 300}; HWND h = make(0, WM_GETTEXTLENGTH); LRESULT r; give = L"a\xe9zz"; len_answer = says[j]; get_answer = -99; r = post(h, WM_GETTEXTLENGTH, 0, NULL); printf("Len/%s_GETTEXTLENGTH_说%d\t%s ; 答 %d\n", way(), says[j], seen, (int)r); armed = 0; DestroyWindow(h); }
}
static void lines(void)
{
    static const int rooms[] = {0, 1, 2, 4, 5, 100, 0x7fff, 0x8000}; int j;
    for (j = 0; j < 10; j++) { HWND h = make(0, EM_GETLINE); LRESULT r; WORD room = (WORD)(j < 8 ? rooms[j] : 100); static union { char a[70000 * 2]; } wide; give = L"a\xe9zz"; get_answer = j < 8 ? -99 : j == 8 ? 0 : 500; memset(&wide, '#', sizeof wide); *(WORD *)&wide = room; r = post(h, EM_GETLINE, 0, &wide); memcpy(&g, &wide, sizeof g); printf("Line/%s_%x%s\t", way(), room, j < 8 ? "" : j == 8 ? "_说0" : "_说500"); show(r, j < 9 ? 7 : 5); armed = 0; DestroyWindow(h); }
}
static void chars(void)
{
    static const UINT all[] = {WM_CHAR, WM_DEADCHAR, WM_SYSCHAR, WM_SYSDEADCHAR, WM_IME_CHAR, WM_CHARTOITEM, WM_MENUCHAR, WM_UNICHAR, EM_SETPASSWORDCHAR}; static const unsigned a[] = {'a', 0xe9, 0x95, 0x6162, 0x50061, 0x700e9}, w[] = {'a', 0xe9, 0x2022, 0x4e2d, 0x50061, 0x700e9}; unsigned i, j;
    for (i = 0; i < 9; i++) { HWND h = make(0, all[i]); for (j = 0; j < 6; j++) post(h, all[i], (taker ? a : w)[j], (void *)1);
        printf("Char/%s_%s\t%s\n", way(), name(all[i]), seen); armed = 0; DestroyWindow(h); }
    for (i = 0; i < 7; i++) { HWND h = make(0, all[i]); MSG m = {0}; m.hwnd = h; m.message = all[i]; m.lParam = 1; for (j = 0; j < 6; j++) { m.wParam = (taker ? a : w)[j]; post(h, WM_GETDLGCODE, 0, &m); } printf("Code/%s_%s\t%s\n", way(), name(all[i]), seen); armed = 0; DestroyWindow(h); }
    { HWND h = make(0, EM_GETPASSWORDCHAR); static const int c[] = {'a', 0xe9, 0x25cf, 0x2022, 0x95}; LRESULT r[5]; for (j = 0; j < 5; j++) { get_answer = c[j]; r[j] = post(h, EM_GETPASSWORDCHAR, 0, NULL); } printf("Pass/%s\t答 %x %x %x %x %x\n", way(), (int)r[0], (int)r[1], (int)r[2], (int)r[3], (int)r[4]); armed = 0; DestroyWindow(h); }
}
/* 建窗口的半路（HCBT_CREATEWND）套上收的那一版的过程，里面用同一版的 CallWindowProc 往下传：它看到的名字、最底下看到的名字 */
static WNDPROC below; static int hooked; static char bottom[200];
static void low(const void *s, int wide) { char keep[900]; strcpy(keep, seen); seen[0] = 0; letters(s, wide, 6); if (strlen(bottom) < 100) { strcat(bottom, " "); strcat(bottom, seen); } strcpy(seen, keep); }
static LRESULT CALLBACK base_a(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_NCCREATE || m == WM_CREATE) low(((CREATESTRUCTA *)l)->lpszName, 0); return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK base_w(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_NCCREATE || m == WM_CREATE) low(((CREATESTRUCTW *)l)->lpszName, 1); return DefWindowProcW(h, m, w, l); }
static LRESULT CALLBACK layer(HWND h, UINT m, WPARAM w, LPARAM l) { old = below; return take(h, m, w, l, taker); }
static LRESULT CALLBACK cbt(int c, WPARAM w, LPARAM l) { if (c == HCBT_CREATEWND && hooked) { hooked = 0; below = (WNDPROC)(taker ? SetWindowLongPtrW((HWND)w, GWLP_WNDPROC, (LONG_PTR)layer) : SetWindowLongPtrA((HWND)w, GWLP_WNDPROC, (LONG_PTR)layer)); } return CallNextHookEx(NULL, c, w, l); }
static void names(void)
{
    static const WCHAR *const u[] = {NULL, L"", L"a\xe9z", L"\xffff\x0065", L"\xffff\x1234", L"\xffff\x0100", L"\xffff\x0001", L"\xffff"}; static const char *const a[] = {NULL, "", "a\xe9z", "\xff\x65", "\xff\x34\x12", "\xff\x00\x01", "\xff\x01", "\xff\x00\x00"}; int i, maker, base; HHOOK k = SetWindowsHookExA(WH_CBT, cbt, NULL, GetCurrentThreadId());
    for (base = 0; base < 2; base++) for (maker = 0; maker < 2; maker++) for (i = 0; i < 8; i++)
    {
        HWND h; armed = 3; given = NULL; hooked = 1; seen[0] = bottom[0] = 0; h = maker ? CreateWindowExW(0, base ? L"LowW" : L"LowA", u[i], WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL) : CreateWindowExA(0, base ? "LowW" : "LowA", a[i], WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL);
        printf("Name/%s_底下%c_%c建_%d\t%s ; 底下%s\n", way(), "AW"[base], "AW"[maker], i, seen, bottom); fflush(stdout); armed = 0; DestroyWindow(h);
    }
    UnhookWindowsHookEx(k);
}
static void mdis(void)
{
    int i; for (i = 0; i < 4; i++)
    {
        HWND h = make(0, WM_MDICREATE); MDICREATESTRUCTA a = {0}; MDICREATESTRUCTW w = {0}; a.szTitle = i == 1 ? NULL : i == 2 ? "\xff\x65" : "t\xe9"; a.szClass = i == 3 ? (char *)0xc123 : "c\xe9"; w.szTitle = i == 1 ? NULL : i == 2 ? L"\xffff\x0065" : L"t\xe9"; w.szClass = i == 3 ? (WCHAR *)0xc123 : L"c\xe9";
        post(h, WM_MDICREATE, 0, taker ? (void *)&a : (void *)&w); printf("Mdi/%s_%d\t%s\n", way(), i, seen); armed = 0; DestroyWindow(h);
    }
}
/* 对话框的过程：处理了答 TRUE，真的答案放 DWLP_MSGRESULT（文档「DLGPROC」） */
static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM w, LPARAM l)
{
    LRESULT r; if (m == WM_INITDIALOG) return 1; if (armed != 1 || (m != WM_GETTEXT && m != WM_GETTEXTLENGTH && m != LB_GETTEXT && m != LB_GETTEXTLEN && m != EM_GETLINE)) return 0;
    r = take(h, m, w, l, taker); SetWindowLongPtrW(h, DWLP_MSGRESULT, r); return 1;
}
static void dialogs(void)
{
    static WORD t[20]; static const UINT all[] = {WM_GETTEXT, WM_GETTEXTLENGTH, LB_GETTEXT, LB_GETTEXTLEN, EM_GETLINE}; int i; HWND h; *(DWORD *)t = WS_POPUP; t[7] = t[8] = 50; armed = 0; h = taker ? CreateDialogIndirectParamW(me, (LPCDLGTEMPLATEW)t, NULL, dialog, 0) : CreateDialogIndirectParamA(me, (LPCDLGTEMPLATEA)t, NULL, dialog, 0);
    for (i = 0; i < 5; i++) { LRESULT r; seen[0] = 0; armed = 1; give = L"a\xe9zz"; len_answer = 4; get_answer = -99; memset(&g, '#', sizeof g); *(WORD *)&g = i == 4 ? 60 : *(WORD *)&g; r = post(h, all[i], i ? 0 : 60, i & 1 ? NULL : &g); armed = 0; printf("Dlg/%s_%s\t", way(), name(all[i])); show(r, 7); }
    DestroyWindow(h);
}
/* 说有很大的地方（文档「WM_GETTEXT」没说上限），字有 600 个 */
static void huges(void)
{
    int i, j; static WCHAR big[601];
    for (i = 0; i < 600; i++) big[i] = 'a' + i % 26;
    for (j = 0; j < 4; j++)
    {
        static const unsigned long long huge[] = {0x7fffffff, 0x80000000, 0xffffffff, ~0ull}; HWND h = make(1, WM_GETTEXT); LRESULT r; int same = 1; armed = 0; SendMessageW(h, WM_SETTEXT, 0, (LPARAM)big); armed = 2; memset(&g, '#', sizeof g); r = post(h, WM_GETTEXT, (WPARAM)huge[j], &g);
        for (i = 0; i < 601; i++) same &= (taker ? (BYTE)g.a[i] : g.w[i]) == big[i];
        printf("Huge/%s_%llx\t答 %d 字对 %d\n", way(), huge[j], (int)r, same); fflush(stdout); armed = 0; DestroyWindow(h);
    }
}
int main(void)
{
    WNDCLASSA a = {0}; WNDCLASSW w = {0}; me = GetModuleHandleW(NULL); setvbuf(stdout, NULL, _IOFBF, 1 << 16); SetConsoleOutputCP(CP_UTF8); SetErrorMode(3);
    a.hInstance = me; a.lpfnWndProc = take_a; a.lpszClassName = "MapA"; RegisterClassA(&a); a.lpfnWndProc = base_a; a.lpszClassName = "LowA"; RegisterClassA(&a); w.hInstance = me; w.lpfnWndProc = take_w; w.lpszClassName = L"MapW"; RegisterClassW(&w); w.lpfnWndProc = base_w; w.lpszClassName = L"LowW"; RegisterClassW(&w);
    host = CreateWindowExA(0, "Static", "", WS_POPUP, 0, 0, 200, 200, NULL, NULL, me, NULL);
    for (taker = 1; taker >= 0; taker--) { texts_in(); texts_out(); items(); lines(); chars(); names(); mdis(); dialogs(); }
    for (taker = 1; taker >= 0; taker--) huges();
    printf("END/\tok\n"); fflush(stdout); return 0;
}
