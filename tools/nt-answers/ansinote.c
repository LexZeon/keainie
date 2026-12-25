// SPDX-License-Identifier: MIT
/* 库：-lcomctl32 -lgdi32
 * A 版、W 版混着用的四件事，每件一组：
 * Own：程序自己的窗口被另一版的子类包着时（SetWindowLongPtr、SetWindowSubclass、带 TTF_SUBCLASS 的提示），公共控件的通知发哪一版
 *   （文档「WM_NOTIFYFORMAT」）、字还对不对。行名：类、用哪一版的 CreateWindowEx 建的、谁包（a、w 是 SetWindowLongPtrA、W，c 是 SetWindowSubclass，t 是提示）。
 * Dlg、Ctl：程序照对话框、照自带的控件自己登记的类（文档「DefDlgProcW」），同样包一层再拆，拆两遍。
 * Common：A 版的程序包 W 版登记的公共控件：照 GetClassInfoA 再做一个类（super）、SetWindowLongPtrA（sub）；字对不对、有没有写到给的地方以外。
 * Get：A 版的过程收到 W 版问来的 WM_GETTEXT 时 wParam 是多少，W 版问长度时怎么数（文档「WM_GETTEXT」「WM_GETTEXTLENGTH」）。
 * Item：列表、下拉框的过程收到另一版问来的 LB_GETTEXTLEN、LB_GETTEXT（CB_ 的一样）时，系统替它多发几条、信谁答的数。
 * 一行：组/题\t答；IsWindowUnicode、过程答的是地址还是句柄另起一行 Kind/组/题。s、c、d 是子类、SetWindowSubclass 的过程、原来的过程，
 * 后面 a、w 是它收到的字是哪一版的 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

typedef BOOL (WINAPI *SETSUB)(HWND, SUBCLASSPROC, UINT_PTR, DWORD_PTR);
typedef BOOL (WINAPI *REMSUB)(HWND, SUBCLASSPROC, UINT_PTR);
typedef LRESULT (WINAPI *DEFSUB)(HWND, UINT, WPARAM, LPARAM);
static SETSUB setsub; static REMSUB remsub; static DEFSUB defsub;
static HINSTANCE me; static WNDPROC old; static HWND tip;
static char seen[400], side[400], title[60];
static struct { int a, w; } list_, tree_, tip_;

static void row(const char *what, char how, int made) { sprintf(title, "%s_%c_%c", what, "AW"[made], how); side[0] = 0; printf("%s\t", title); }
static void end(void) { printf("\n"); if (side[0]) printf("Kind/%s\t%s\n", title, side); fflush(stdout); }
static void saw(char c, UINT m, LPARAM l) { if (m == WM_SETTEXT && l && strlen(seen) < 200) { const BYTE *b = (const BYTE *)l; char t[4] = {c, b[1] ? 'a' : 'w', ' ', 0}; strcat(seen, t); } }
static LRESULT CALLBACK sub_a(HWND h, UINT m, WPARAM w, LPARAM l) { saw('s', m, l); return CallWindowProcA(old, h, m, w, l); }
static LRESULT CALLBACK sub_w(HWND h, UINT m, WPARAM w, LPARAM l) { saw('s', m, l); return CallWindowProcW(old, h, m, w, l); }
static LRESULT CALLBACK sub_c(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR i, DWORD_PTR d) { (void)i; (void)d; saw('c', m, l); return defsub(h, m, w, l); }
static void note(LPARAM l)
{
    switch (((NMHDR *)l)->code)
    {
    case LVN_GETDISPINFOA: list_.a++; break; case LVN_GETDISPINFOW: list_.w++; break; case TVN_GETDISPINFOA: tree_.a++; break; case TVN_GETDISPINFOW: tree_.w++; break;
    case TTN_GETDISPINFOA: tip_.a++; ((NMTTDISPINFOA *)l)->lpszText = "tip"; break; case TTN_GETDISPINFOW: tip_.w++; ((NMTTDISPINFOW *)l)->lpszText = L"tip"; break;
    }
}
static LRESULT CALLBACK own_a(HWND h, UINT m, WPARAM w, LPARAM l) { saw('d', m, l); if (m == WM_NOTIFY) note(l); return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK own_w(HWND h, UINT m, WPARAM w, LPARAM l) { saw('d', m, l); if (m == WM_NOTIFY) note(l); return DefWindowProcW(h, m, w, l); }
static HWND child(int ansi, const char *cls, DWORD style, HWND h)
{
    WCHAR u[40]; MultiByteToWideChar(1252, 0, cls, -1, u, 40);
    return ansi ? CreateWindowExA(0, cls, "", style, 0, 0, 90, 60, h, NULL, me, NULL) : CreateWindowExW(0, u, L"", style, 0, 0, 90, 60, h, NULL, me, NULL);
}
static HWND make_tip(HWND h, int ansi, UINT flags, const char *text)
{
    TOOLINFOA t = {0}; HWND tt = child(ansi, TOOLTIPS_CLASSA, WS_POPUP, h);
    t.cbSize = TTTOOLINFOA_V1_SIZE; t.uFlags = flags; t.hwnd = h; t.uId = 1; t.lpszText = (char *)text; t.rect.right = t.rect.bottom = 9; SendMessageA(tt, TTM_ADDTOOLA, 0, (LPARAM)&t); return tt;
}
/* 装、拆 */
static void put(HWND h, char how)
{
    if (how == 'a') old = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)sub_a);
    if (how == 'w') old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)sub_w);
    if (how == 'c') setsub(h, sub_c, 1, 0);
    if (how == 't') tip = make_tip(h, 1, TTF_SUBCLASS, "tip");
}
static void take(HWND h, char how)
{
    if (how == 'a') SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)old);
    if (how == 'w') SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)old);
    if (how == 'c') remsub(h, sub_c, 1);
    if (how == 't') DestroyWindow(tip);
}
static const char *counts(int a, int w) { return a && w ? "AW" : a ? "A" : w ? "W" : "没有"; }
/* 字到了哪几个过程、存下来对不对；通知问来的是哪一版；新建的列表、树、提示现要字要的是哪一版 */
static void look(const char *when, HWND h, int ansi, int three)
{
    char a[40] = ""; WCHAR u[40] = L""; HWND v; LVCOLUMNA c = {0}; LVITEMA it = {0}; TVINSERTSTRUCTA is = {0}; TVITEMA ti = {0}; TOOLINFOA t = {0};
    seen[0] = 0; SetWindowTextA(h, "tab"); strcat(seen, "/ "); SetWindowTextW(h, L"new"); GetWindowTextA(h, a, 30); GetWindowTextW(h, u, 30); sprintf(side + strlen(side), " %d", IsWindowUnicode(h));
    printf(" %s %s%s 通知 %d %d", when, seen, !strcmp(a, "new") && !lstrcmpW(u, L"new") ? "对" : "错", (int)SendMessageA(h, WM_NOTIFYFORMAT, (WPARAM)h, NF_QUERY), (int)SendMessageW(h, WM_NOTIFYFORMAT, (WPARAM)h, NF_QUERY));
    if (!three) { printf(" ;"); return; }
    memset(&list_, 0, sizeof list_); memset(&tree_, 0, sizeof tree_); memset(&tip_, 0, sizeof tip_);
    v = child(ansi, "SysListView32", WS_CHILD | LVS_REPORT | LVS_OWNERDATA, h); c.mask = LVCF_WIDTH; c.cx = 50; SendMessageA(v, LVM_INSERTCOLUMNA, 0, (LPARAM)&c); SendMessageA(v, LVM_SETITEMCOUNT, 3, 0);
    it.mask = LVIF_TEXT; it.pszText = a; it.cchTextMax = 30; SendMessageA(v, LVM_GETITEMTEXTA, 1, (LPARAM)&it); DestroyWindow(v);
    v = child(ansi, "SysTreeView32", WS_CHILD, h); is.item.mask = TVIF_TEXT; is.item.pszText = LPSTR_TEXTCALLBACKA; ti.hItem = (HTREEITEM)SendMessageA(v, TVM_INSERTITEMA, 0, (LPARAM)&is);
    ti.mask = TVIF_TEXT; ti.pszText = a; ti.cchTextMax = 30; SendMessageA(v, TVM_GETITEMA, 0, (LPARAM)&ti); DestroyWindow(v);
    v = make_tip(h, ansi, 0, LPSTR_TEXTCALLBACKA); t.cbSize = TTTOOLINFOA_V1_SIZE; t.hwnd = h; t.uId = 1; t.lpszText = a; a[0] = 0; SendMessageA(v, TTM_GETTEXTA, 0, (LPARAM)&t); DestroyWindow(v);
    printf(" 列表 %s 树 %s 提示 %s \"%s\" ;", counts(list_.a, list_.w), counts(tree_.a, tree_.w), counts(tip_.a, tip_.w), a);
}
static void owns(void)
{
    int i, j, k; WNDCLASSA a = {0}; WNDCLASSW w = {0};
    a.lpfnWndProc = own_a; a.hInstance = me; a.lpszClassName = "OwnA"; RegisterClassA(&a); w.lpfnWndProc = own_w; w.hInstance = me; w.lpszClassName = L"OwnW"; RegisterClassW(&w);
    for (i = 0; i < 2; i++) for (j = 0; j < 2; j++) for (k = 0; k < 4; k++)
    {
        HWND h = child(!j, i ? "OwnW" : "OwnA", WS_POPUP, NULL); char how = "awct"[k]; row(i ? "Own/OwnW" : "Own/OwnA", how, j);
        look("起先", h, !j, 1); put(h, how); look("装着", h, !j, 1); take(h, how); look("拆了", h, !j, 1); end(); DestroyWindow(h);
    }
}
static char scene; static int maker; static WORD tpl[200], *at;
static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM w, LPARAM l)
{
    int k; (void)w; saw('d', m, l); if (m == WM_NOTIFY) note(l); if (m != WM_INITDIALOG) return 0;
    look("起先", h, !maker, 1); for (k = 0; k < 2; k++) { put(h, scene); look("装着", h, !maker, 1); take(h, scene); look("拆了", h, !maker, 1); }
    EndDialog(h, 1); return 1;
}
static void words(const char *s) { do *at++ = (BYTE)*s; while (*s++); }
/* DdA、DdW 的过程填 DefDlgProcA、W；DlgA、DlgW 照 GetClassInfo 答的 #32770 */
static void dialogs(void)
{
    static const char *const n[] = {"DdA", "DdW", "DlgA", "DlgW"}; int i, j, k; WNDCLASSA a = {0}; WNDCLASSW w = {0};
    a.lpfnWndProc = DefDlgProcA; a.cbWndExtra = DLGWINDOWEXTRA; a.hInstance = me; a.lpszClassName = "DdA"; RegisterClassA(&a); w.lpfnWndProc = DefDlgProcW; w.cbWndExtra = DLGWINDOWEXTRA; w.hInstance = me; w.lpszClassName = L"DdW"; RegisterClassW(&w);
    GetClassInfoA(NULL, (char *)32770, &a); a.lpszClassName = "DlgA"; a.hInstance = me; RegisterClassA(&a); GetClassInfoW(NULL, (WCHAR *)32770, &w); w.lpszClassName = L"DlgW"; w.hInstance = me; RegisterClassW(&w);
    for (i = 0; i < 4; i++) for (j = 0; j < 2; j++) for (k = 0; k < 4; k++)
    {
        char name[20]; sprintf(name, "Dlg/%s", n[i]); scene = "awct"[k]; maker = j; row(name, scene, j);
        memset(tpl, 0, sizeof tpl); *(DWORD *)tpl = WS_POPUP | WS_CAPTION; tpl[7] = 100; tpl[8] = 80; at = tpl + 10; words(n[i]); words("tet");
        if (j) DialogBoxIndirectParamW(me, (LPCDLGTEMPLATEW)tpl, NULL, dialog, 0); else DialogBoxIndirectParamA(me, (LPCDLGTEMPLATEA)tpl, NULL, dialog, 0); end();
    }
}
/* 照自带的控件再做一个类，另一版来包、来拆 */
static void controls(void)
{
    static const char *const n[] = {"Button", "Static", "ListBox", "ComboBox", "Edit"}; int i, j, k;
    for (i = 0; i < 5; i++) for (j = 0; j < 2; j++) for (k = 0; k < 3; k++)
    {
        WNDCLASSA a; WNDCLASSW w; WCHAR u[30], un[40]; char name[40], how = "awc"[k]; HWND h, host = child(1, "Static", WS_POPUP, NULL); MultiByteToWideChar(1252, 0, n[i], -1, u, 30); sprintf(name, "S%s%d%c", n[i], j, how); MultiByteToWideChar(1252, 0, name, -1, un, 40);
        if (j) { GetClassInfoW(NULL, u, &w); w.hInstance = me; w.lpszClassName = un; RegisterClassW(&w); } else { GetClassInfoA(NULL, n[i], &a); a.hInstance = me; a.lpszClassName = name; RegisterClassA(&a); }
        h = child(1, name, WS_CHILD, host); sprintf(name, "Ctl/%s", n[i]); row(name, how, j); look("起先", h, 1, 0); put(h, how); look("装着", h, 1, 0); take(h, how); look("拆了", h, 1, 0); end(); DestroyWindow(host);
    }
}
static WNDPROC base;
static LRESULT CALLBACK super(HWND h, UINT m, WPARAM w, LPARAM l) { saw('s', m, l); return CallWindowProcA(base, h, m, w, l); }
/* 标题存下、只给这么大的地方取：答几个、是什么、后面有没有动 */
static void fetch(HWND h, int room)
{
    char a[80]; WCHAR u[80]; int n, i, dirty = 0; memset(a, '#', sizeof a); n = GetWindowTextA(h, a, room); for (i = room; i < 80; i++) dirty += a[i] != '#'; a[79] = 0; printf(" A%d %d ", room, n); for (i = 0; i < room && a[i] && i < 12; i++) printf("%02x", (BYTE)a[i]); printf(" 过界 %d", dirty);
    memset(u, '#', sizeof u); n = GetWindowTextW(h, u, room); for (dirty = 0, i = room; i < 80; i++) dirty += u[i] != 0x2323; u[79] = 0; printf(" W%d %d ", room, n); for (i = 0; i < room && u[i] && i < 12; i++) printf("%x.", u[i]); printf(" 过界 %d", dirty);
}
static void commons(void)
{
    static const char *const n[] = {"SysListView32", "SysTreeView32", "msctls_statusbar32", "SysHeader32", "ToolbarWindow32", "SysTabControl32", "msctls_progress32"}; int i, j; HWND host = child(1, "Static", WS_POPUP, NULL);
    for (i = 0; i < 7; i++) for (j = 0; j < 2; j++)
    {
        WNDCLASSA a = {0}; char name[40], t[40] = ""; HWND h; int ok = GetClassInfoA(NULL, n[i], &a) != 0; base = a.lpfnWndProc; sprintf(title, "Common/%s_%s", n[i], j ? "sub" : "super"); printf("%s\t", title); sprintf(side, "%s", ((ULONG_PTR)base >> 16 & 0xffff) == 0xffff ? "句柄" : "地址");
        if (!j) { sprintf(name, "C%s", n[i]); a.lpszClassName = name; a.hInstance = me; a.lpfnWndProc = super; ok = ok && RegisterClassA(&a); }
        h = CreateWindowExA(0, j ? n[i] : name, "hello", WS_CHILD | (i ? 0 : LVS_REPORT), 0, 0, 200, 60, host, NULL, me, NULL); if (j) base = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)super);
        printf("%d %d", ok, h != NULL); seen[0] = 0; SetWindowTextA(h, "tab\xe9lon"); strcat(seen, "/ "); printf(" 收到 %s", seen); fetch(h, 20); fetch(h, 4); seen[0] = 0; SetWindowTextW(h, L"n\xe9w"); printf(" 收到 %s", seen); fetch(h, 20); fetch(h, 3); printf(" 长 %d %d", GetWindowTextLengthA(h), GetWindowTextLengthW(h));
        if (!i) { LVITEMA it = {0}; LVCOLUMNA c = {0}; c.mask = LVCF_WIDTH; c.cx = 50; SendMessageA(h, LVM_INSERTCOLUMNA, 0, (LPARAM)&c); it.mask = LVIF_TEXT; it.pszText = "row"; SendMessageA(h, LVM_INSERTITEMA, 0, (LPARAM)&it); it.pszText = t; it.cchTextMax = 30; SendMessageA(h, LVM_GETITEMTEXTA, 0, (LPARAM)&it); printf(" 项 %s", t); }
        if (i == 1) { TVINSERTSTRUCTA is = {0}; TVITEMA ti = {0}; is.item.mask = TVIF_TEXT; is.item.pszText = "node"; ti.hItem = (HTREEITEM)SendMessageA(h, TVM_INSERTITEMA, 0, (LPARAM)&is); ti.mask = TVIF_TEXT; ti.pszText = t; ti.cchTextMax = 30; SendMessageA(h, TVM_GETITEMA, 0, (LPARAM)&ti); printf(" 项 %s", t); }
        sprintf(side + strlen(side), " %d", IsWindowUnicode(h)); end(); DestroyWindow(h);
    }
    DestroyWindow(host);
}
/* 0 照默认的答；1 说有 5 个字，取时一个也不给；2 说有 5 个，取时说给了 50 个；3 说没有，取时有 3 个；4 说 -1；5 双字节的字拆成 'x' 0 */
static int lie, calls; static unsigned long long asked[8];
static LRESULT CALLBACK plain(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_GETTEXT && calls < 8) asked[calls++] = w;
    if (lie && m == WM_GETTEXTLENGTH) return lie == 3 ? 0 : lie == 4 ? -1 : 5;
    if (lie && m == WM_GETTEXT) { if (w && l) *(char *)l = 0; if (lie == 2 && w > 5) memcpy((void *)l, "abcde", 6); if (lie == 3 && w > 3) memcpy((void *)l, "abc", 4); if (lie == 5 && w > 5) memcpy((void *)l, "ab\0de", 6); return lie == 2 ? 50 : lie == 3 ? 3 : lie == 5 ? 5 : 0; }
    return DefWindowProcA(h, m, w, l);
}
static LRESULT CALLBACK mine(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_GETTEXT && calls < 8) asked[calls++] = w; return CallWindowProcA(old, h, m, w, l); }
static void texts(void)
{
    static const struct { int text, room; } n[] = {{200, 260}, {40, 64}, {200, 401}, {40, 41}, {40, 40}, {40, 10}, {0, 20}, {3, 1}}; int i, k, r; WCHAR t[300], g[600]; HWND h, host = child(1, "Static", WS_POPUP, NULL); WNDCLASSA a = {0};
    a.lpfnWndProc = plain; a.hInstance = me; a.lpszClassName = "Plain"; RegisterClassA(&a);
    for (k = 0; k < 2; k++) for (i = 0; i < 8; i++)
    {
        h = child(1, k ? "Edit" : "Plain", WS_CHILD | (k ? ES_AUTOHSCROLL : 0), host); if (k) old = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)mine); for (r = 0; r < n[i].text; r++) t[r] = GetACP() == 1252 ? 0xe9 : 0x4e00 + r; t[r] = 0; SetWindowTextW(h, t); memset(g, 0x23, sizeof g); calls = 0;
        r = GetWindowTextW(h, g, n[i].room); printf("Get/%s_%d_%d\t答 %d 结尾 %d 后面 %x 过程看到", k ? "edit" : "own", n[i].text, n[i].room, r, g[r], g[n[i].room]); for (r = 0; r < calls; r++) printf(" %llu", asked[r]); calls = 0; r = GetWindowTextLengthW(h); printf(" 长 %d 又取字", r); for (r = 0; r < calls; r++) printf(" %llu", asked[r]); printf("\n"); DestroyWindow(h);
    }
    for (lie = 1; lie < 6; lie++)
    {
        h = child(1, "Plain", WS_CHILD, host); calls = 0; r = GetWindowTextLengthW(h); printf("Lie/%d\t长 %d 又取字", lie, r); for (r = 0; r < calls; r++) printf(" %llu", asked[r]);
        if (lie != 2) { memset(g, 0x23, sizeof g); r = GetWindowTextW(h, g, 30); printf(" 取 %d %x %x %x", r, g[0], g[1], g[2]); } printf("\n"); DestroyWindow(h);
    }
    fflush(stdout);
}
/* bend：0 照实；1 长度多答三个；2 长度少答一个；3 取字时多答三个 */
static int bend; static char trail[200];
static LRESULT item(HWND h, UINT m, WPARAM w, LPARAM l, int wide)
{
    LRESULT r; int len = m == LB_GETTEXTLEN || m == CB_GETLBTEXTLEN, get = m == LB_GETTEXT || m == CB_GETLBTEXT;
    if ((len || get) && strlen(trail) < 150) strcat(trail, len ? " 长" : " 字");
    r = wide ? CallWindowProcW(old, h, m, w, l) : CallWindowProcA(old, h, m, w, l);
    return len && bend == 1 ? r + 3 : len && bend == 2 ? r - 1 : get && bend == 3 ? r + 3 : r;
}
static LRESULT CALLBACK item_a(HWND h, UINT m, WPARAM w, LPARAM l) { return item(h, m, w, l, 0); }
static LRESULT CALLBACK item_w(HWND h, UINT m, WPARAM w, LPARAM l) { return item(h, m, w, l, 1); }
static void items(void)
{
    int combo, sub, ask, r; HWND h, host = child(1, "Static", WS_POPUP, NULL); union { char a[80]; WCHAR w[40]; } g;
    for (combo = 0; combo < 2; combo++) for (sub = 0; sub < 2; sub++) for (ask = 0; ask < 2; ask++) for (bend = 0; bend < 4; bend++)
    {
        UINT add = combo ? CB_ADDSTRING : LB_ADDSTRING, get = combo ? CB_GETLBTEXT : LB_GETTEXT, len = combo ? CB_GETLBTEXTLEN : LB_GETTEXTLEN;
        h = child(1, combo ? "ComboBox" : "ListBox", WS_CHILD | (combo ? CBS_DROPDOWNLIST | CBS_HASSTRINGS : LBS_HASSTRINGS), host); SendMessageA(h, add, 0, (LPARAM)"abcde");
        old = (WNDPROC)(sub ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)item_w) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)item_a));
        trail[0] = 0; r = (int)(ask ? SendMessageW(h, len, 0, 0) : SendMessageA(h, len, 0, 0)); printf("Item/%s_%c%c_%d\t长 %d 看到%s", combo ? "combo" : "list", "AW"[sub], "AW"[ask], bend, r, trail);
        trail[0] = 0; memset(&g, 0x23, sizeof g); r = (int)(ask ? SendMessageW(h, get, 0, (LPARAM)g.w) : SendMessageA(h, get, 0, (LPARAM)g.a)); printf(" ; 取 %d", r);
        for (r = 0; r < 10; r++) printf(" %x", ask ? g.w[r] : (BYTE)g.a[r]); printf(" 看到%s\n", trail); DestroyWindow(h);
    }
    fflush(stdout);
}
int main(void)
{
    INITCOMMONCONTROLSEX ic = {sizeof ic, 0xffff}; HMODULE cc = LoadLibraryA("comctl32.dll"); me = GetModuleHandleW(NULL); setvbuf(stdout, NULL, _IOFBF, 1 << 16); SetConsoleOutputCP(CP_UTF8); InitCommonControlsEx(&ic);
    setsub = (SETSUB)GetProcAddress(cc, (char *)410); remsub = (REMSUB)GetProcAddress(cc, (char *)412); defsub = (DEFSUB)GetProcAddress(cc, (char *)413);
    owns(); dialogs(); controls(); commons(); texts(); items(); printf("END/\tok\n"); fflush(stdout); return 0;
}
