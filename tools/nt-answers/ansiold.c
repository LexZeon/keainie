// SPDX-License-Identifier: MIT
/* 库：-lcomctl32 -lgdi32
 * 老程序用 A 版、W 版过程的几种写法，字、通知、图标还对不对（文档「IsWindowUnicode」「CallWindowProcW」「WM_NOTIFYFORMAT」「WM_MDICREATE」「CBTProc」「SetWindowSubclass」）。
 * Pick：子类过程照 IsWindowUnicode 挑 CallWindowProcA 还是 W，平常的五种写法；缓冲后面有没有被多写。Mdi：多文档子窗口里的树、列表发哪一版的通知。
 * Icon：建窗口的半路（HCBT_CREATEWND）套了 A 版子类，用资源号写的图标、位图还在不在。Unsub：先套一层 W 版的，再 SetWindowSubclass、RemoveWindowSubclass。
 * Combo：下拉框带大小写样式，加一项、插一项，程序自己的字动不动，不存字的数还是不是那个数；直接叫 GetWindowLongPtrA 答的地址的也跑；Combo6 是带清单用新版控件的（文档「Enabling Visual Styles」），那份直接叫 A 版的地址真 Windows 也崩，不跑。Edit：直接叫，WM_GETTEXT 说有很大的地方。Ex：ComboBoxEx32。
 * Tip：提示（TTF_SUBCLASS）给窗口装的子类，工具删了、提示关了以后还在不在（看 IsWindowUnicode）；一个提示两个工具，两个提示各一个。
 * Zero：列表、下拉框的过程写了字却答 0。Quiet：对话框过程没理会的消息，问的人给的缓冲动不动（头一个字母是对话框的版本，第二个是发的函数的；swap 是过程用另一版的函数换上去的）。Label：新版的列表里改着一项的名字，发 LVM_CANCELEDITLABEL（文档：第 6 版才有）；编辑框没套子类、套了 A 版子类。
 * 一行：题\t答 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
BOOL WINAPI SetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR, DWORD_PTR); BOOL WINAPI RemoveWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR); LRESULT WINAPI DefSubclassProc(HWND, UINT, WPARAM, LPARAM);

static HINSTANCE me; static HWND host; static WNDPROC old;
static LRESULT CALLBACK own_a(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK own_w(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }
static HWND make(int wide, const char *cls, DWORD style)
{
    WCHAR c[40]; int i; for (i = 0; (c[i] = (BYTE)cls[i]); i++) {}
    return wide ? CreateWindowExW(0, c, L"", WS_CHILD | style, 0, 0, 90, 90, host, (HMENU)9, me, NULL) : CreateWindowExA(0, cls, "", WS_CHILD | style, 0, 0, 90, 90, host, (HMENU)9, me, NULL);
}
/* how：0 装和叫都照 IsWindowUnicode；1 装的时候记下；2 固定 A 版装、叫的时候照 IsWindowUnicode；3 A 版装、A 版叫；4 固定 W 版装、叫的时候照 IsWindowUnicode */
static int how; static BOOL kept;
static LRESULT CALLBACK pick(HWND h, UINT m, WPARAM w, LPARAM l) { BOOL u = how == 1 ? kept : how == 3 ? FALSE : IsWindowUnicode(h); return u ? CallWindowProcW(old, h, m, w, l) : CallWindowProcA(old, h, m, w, l); }
static void picks(void)
{
    static const char *cls[] = {"OldA", "OldW", "Edit", "Static", "Button", "ListBox", "ComboBox", "RichEdit20A", "RichEdit20W", "msctls_statusbar32"}; int i, k;
    for (i = 0; i < 10; i++) for (how = 0; how < 5; how++)
    {
        HWND h = make(0, cls[i], i == 6 ? CBS_DROPDOWNLIST : 0); int list = i == 5 ? LB_ADDSTRING : i == 6 ? CB_ADDSTRING : 0, wide, n, got, over = 0; char src[101]; BYTE b[1000]; WCHAR back[120] = {0};
        kept = IsWindowUnicode(h); wide = how < 2 ? kept : how == 4; for (k = 0; k < 100; k++) src[k] = 'a' + k % 26; src[100] = 0;
        if (list) SendMessageA(h, list, 0, (LPARAM)src); else SetWindowTextA(h, src);
        old = (WNDPROC)(wide ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)pick) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)pick));
        memset(b, 0xcc, sizeof b); n = list ? (int)SendMessageA(h, i == 5 ? LB_GETTEXTLEN : CB_GETLBTEXTLEN, 0, 0) : GetWindowTextLengthA(h); got = list ? (int)SendMessageA(h, i == 5 ? LB_GETTEXT : CB_GETLBTEXT, 0, (LPARAM)b) : GetWindowTextA(h, (char *)b, n + 1);
        for (k = n + 1; k < 1000; k++) over += b[k] != 0xcc;
        printf("Pick/%s_%d\t长 %d 取 %d 一样 %d 多写 %d", cls[i], how, n, got, !memcmp(b, src, 101), over); memset(back, 0, sizeof back);
        if (list) { SendMessageW(h, list, 0, (LPARAM)L"again again"); SendMessageW(h, i == 5 ? LB_GETTEXT : CB_GETLBTEXT, 1, (LPARAM)back); } else { SetWindowTextA(h, "again again"); GetWindowTextW(h, back, 120); }
        printf(" 再设 %d\n", !lstrcmpW(back, L"again again")); printf("Kind/%s_%d\t%d\n", cls[i], how, IsWindowUnicode(h)); fflush(stdout); DestroyWindow(h);
    }
}

static HWND client, tree, list; static int codes[99], ncodes;
static LRESULT CALLBACK kid(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_CREATE) { tree = CreateWindowExA(0, "SysTreeView32", "", WS_CHILD | WS_VISIBLE | TVS_HASBUTTONS | TVS_LINESATROOT | TVS_EDITLABELS, 0, 0, 200, 200, h, (HMENU)5, me, 0); list = CreateWindowExA(0, "SysListView32", "", WS_CHILD | WS_VISIBLE | LVS_REPORT | LVS_EDITLABELS, 0, 200, 200, 100, h, (HMENU)6, me, 0); }
    if (m == WM_NOTIFY && ncodes < 99) { NMLVDISPINFOA *n = (NMLVDISPINFOA *)l; codes[ncodes++] = (int)n->hdr.code; if ((int)n->hdr.code == -150 && n->item.mask & LVIF_TEXT) lstrcpynA(n->item.pszText, "row text", n->item.cchTextMax); }
    return DefMDIChildProcA(h, m, w, l);
}
static LRESULT CALLBACK frame(HWND h, UINT m, WPARAM w, LPARAM l) { return DefFrameProcA(h, client, m, w, l); }
static LRESULT CALLBACK pass_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(old, h, m, w, l); }
static LRESULT CALLBACK pass_w(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW(old, h, m, w, l); }
static int got(int code) { int i, n = 0; for (i = 0; i < ncodes; i++) n += codes[i] == code; return n; }
static void mdis(void)
{
    static const char *ways[] = {"sendA", "sendW", "function", "createA", "subA_sendA", "subW_sendA"}; WNDCLASSA c = {0}; int cl, way; HWND f; c.hInstance = me; c.lpfnWndProc = frame; c.lpszClassName = "OldFrame"; RegisterClassA(&c); c.lpfnWndProc = kid; c.lpszClassName = "OldKid"; RegisterClassA(&c);
    f = CreateWindowExA(0, "OldFrame", "f", WS_OVERLAPPEDWINDOW, 0, 0, 600, 500, 0, 0, me, 0);
    for (cl = 0; cl < 2; cl++)
    {
        CLIENTCREATESTRUCT cc = {0}; cc.idFirstChild = 100; client = cl ? CreateWindowExW(0, L"MDICLIENT", 0, WS_CHILD | WS_VISIBLE, 0, 0, 500, 400, f, (HMENU)1, me, &cc) : CreateWindowExA(0, "MDICLIENT", 0, WS_CHILD | WS_VISIBLE, 0, 0, 500, 400, f, (HMENU)1, me, &cc);
        for (way = 0; way < 6; way++)
        {
            MDICREATESTRUCTA a = {"OldKid", "title", me, 0, 0, 300, 350, 0, 7}; MDICREATESTRUCTW w = {L"OldKid", L"title", me, 0, 0, 300, 350, 0, 7}; TVINSERTSTRUCTA t = {0}; HTREEITEM root, leaf; LVCOLUMNA lc = {0}; LVITEMA it = {0}; char text[40] = ""; HWND h, e;
            if (way >= 4) old = (WNDPROC)(way == 4 ? SetWindowLongPtrA(client, GWLP_WNDPROC, (LONG_PTR)pass_a) : SetWindowLongPtrW(client, GWLP_WNDPROC, (LONG_PTR)pass_w));
            h = way == 1 ? (HWND)SendMessageW(client, WM_MDICREATE, 0, (LPARAM)&w) : way == 2 ? CreateMDIWindowA("OldKid", "title", 0, 0, 0, 300, 350, client, me, 7) : way == 3 ? CreateWindowExA(WS_EX_MDICHILD, "OldKid", "title", 0, 0, 0, 300, 350, client, 0, me, 0) : (HWND)SendMessageA(client, WM_MDICREATE, 0, (LPARAM)&a);
            printf("Mdi/%c_%s\t格式 %d", "AW"[cl], ways[way], (int)SendMessageA(h, WM_NOTIFYFORMAT, (WPARAM)h, NF_QUERY));
            t.hInsertAfter = TVI_LAST; t.item.mask = TVIF_TEXT | TVIF_CHILDREN; t.item.pszText = "root"; t.item.cChildren = 1; root = (HTREEITEM)SendMessageA(tree, TVM_INSERTITEMA, 0, (LPARAM)&t); t.hParent = root; t.item.cChildren = 0; leaf = (HTREEITEM)SendMessageA(tree, TVM_INSERTITEMA, 0, (LPARAM)&t);
            ncodes = 0; SendMessageA(tree, TVM_SELECTITEM, TVGN_CARET, (LPARAM)root); SendMessageA(tree, TVM_EXPAND, TVE_EXPAND, (LPARAM)root); SendMessageA(tree, TVM_SELECTITEM, TVGN_CARET, (LPARAM)leaf);
            e = (HWND)SendMessageA(tree, TVM_EDITLABELA, 0, (LPARAM)root); if (e) SetWindowTextA(e, "new"); SendMessageA(tree, TVM_ENDEDITLABELNOW, 0, 0); SendMessageA(tree, TVM_DELETEITEM, 0, (LPARAM)leaf);
            /* 换选中、展开、改名的开始和结束、删：A 版的几次、W 版的几次 */
            printf(" 树 A %d %d %d %d %d W %d %d %d %d %d", got(-402) > 0, got(-406), got(-410), got(-411) > 0, got(-409), got(-451) > 0, got(-455), got(-459), got(-460) > 0, got(-458));
            ncodes = 0; lc.mask = LVCF_TEXT | LVCF_WIDTH; lc.cx = 50; lc.pszText = "c"; SendMessageA(list, LVM_INSERTCOLUMNA, 0, (LPARAM)&lc); it.mask = LVIF_TEXT; it.pszText = LPSTR_TEXTCALLBACKA; SendMessageA(list, LVM_INSERTITEMA, 0, (LPARAM)&it); it.pszText = text; it.cchTextMax = 40; SendMessageA(list, LVM_GETITEMTEXTA, 0, (LPARAM)&it);
            printf(" 列表 [%s] A %d W %d\n", text, got(-150) > 0, got(-177) > 0); fflush(stdout); SendMessageA(client, WM_MDIDESTROY, (WPARAM)h, 0);
            if (way >= 4) { if (way == 4) SetWindowLongPtrA(client, GWLP_WNDPROC, (LONG_PTR)old); else SetWindowLongPtrW(client, GWLP_WNDPROC, (LONG_PTR)old); }
        }
        DestroyWindow(client);
    }
    DestroyWindow(f);
}

/* 图标用系统自带的号（IDI_APPLICATION，32512）；底下：自己的 W 版类在 WM_NCCREATE、WM_CREATE 里看到的名字 */
static int hooked; static char bottom[99]; static WNDPROC super;
static LRESULT CALLBACK layer_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA((WNDPROC)GetPropA(h, "o"), h, m, w, l); }
static LRESULT CALLBACK layer_w(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW((WNDPROC)GetPropA(h, "o"), h, m, w, l); }
static LRESULT CALLBACK super_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(super, h, m, w, l); }
static LRESULT CALLBACK low(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_NCCREATE || m == WM_CREATE) { const WCHAR *n = ((CREATESTRUCTW *)l)->lpszName; if (n && strlen(bottom) < 60) sprintf(bottom + strlen(bottom), " %x.%x", n[0], n[0] ? n[1] : 0); } return DefWindowProcW(h, m, w, l); }
static LRESULT CALLBACK cbt(int c, WPARAM w, LPARAM l)
{
    if (c == HCBT_CREATEWND && hooked) { HWND h = (HWND)w; char n[40] = ""; GetClassNameA(h, n, 40); if (strcmp(n, "#32770") && !strstr(n, "IME")) { SetPropA(h, "o", (HANDLE)(hooked == 1 ? GetWindowLongPtrA(h, GWLP_WNDPROC) : GetWindowLongPtrW(h, GWLP_WNDPROC))); if (hooked == 1) SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)layer_a); else SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)layer_w); } }
    return CallNextHookEx(0, c, w, l);
}
static INT_PTR CALLBACK dlg(HWND h, UINT m, WPARAM w, LPARAM l) { return m == WM_INITDIALOG; }
static WORD form[300], *at;
static void put(const WCHAR *t) { while (*t) *at++ = *t++; *at++ = 0; }
static void item(const WCHAR *cls, DWORD style, int number, int id) { if ((ULONG_PTR)at & 2) at++; *(DWORD *)at = style | WS_CHILD | WS_VISIBLE; at += 2; *(DWORD *)at = 0; at += 2; *at++ = 5; *at++ = 5; *at++ = 40; *at++ = 40; *at++ = (WORD)id; put(cls); *at++ = 0xffff; *at++ = (WORD)number; *at++ = 0; }
static void icons(void)
{
    WNDCLASSA c = {0}; WNDCLASSW cw = {0}; int wide; HHOOK k; GetClassInfoA(0, "Static", &c); super = c.lpfnWndProc; c.lpfnWndProc = super_a; c.hInstance = me; c.lpszClassName = "OldStatic"; RegisterClassA(&c); cw.hInstance = me; cw.lpfnWndProc = low; cw.lpszClassName = L"OldLow"; RegisterClassW(&cw);
    k = SetWindowsHookExA(WH_CBT, cbt, 0, GetCurrentThreadId());
    for (wide = 0; wide < 2; wide++) for (hooked = 0; hooked < 3; hooked++)
    {
        HWND d; RECT r; WCHAR name[3] = {0xffff, 0x100, 0}; at = form; *(DWORD *)at = WS_POPUP; at += 2; *(DWORD *)at = 0; at += 2; *at++ = 3; *at++ = 0; *at++ = 0; *at++ = 200; *at++ = 200; *at++ = 0; *at++ = 0; put(L"d"); item(L"Static", SS_ICON, 32512, 10); item(L"OldStatic", SS_ICON, 32512, 11); item(L"OldLow", 0, 0x3e9, 12);
        bottom[0] = 0; d = wide ? CreateDialogIndirectParamW(me, (void *)form, 0, dlg, 0) : CreateDialogIndirectParamA(me, (void *)form, 0, dlg, 0); GetWindowRect(GetDlgItem(d, 10), &r);
        printf("Icon/%c_%d\t图标 %d 包一层的类 %d 大小 %dx%d 底下%s", "AW"[wide], hooked, SendDlgItemMessageA(d, 10, STM_GETICON, 0, 0) != 0, SendDlgItemMessageA(d, 11, STM_GETICON, 0, 0) != 0, (int)(r.right - r.left), (int)(r.bottom - r.top), bottom); DestroyWindow(d);
        bottom[0] = 0; d = CreateWindowExW(0, L"OldLow", name, WS_CHILD, 0, 0, 9, 9, host, 0, me, 0); printf(" 直接建%s 标题 %d 个字\n", bottom, GetWindowTextLengthW(d)); fflush(stdout); DestroyWindow(d);
    }
    hooked = 0; UnhookWindowsHookEx(k);
}

static int wide_seen;
static LRESULT CALLBACK look_w(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_SETTEXT) wide_seen = ((BYTE *)l)[1] == 0; return CallWindowProcW(old, h, m, w, l); }
static LRESULT CALLBACK sub(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR r) { if (m == WM_APP) RemoveWindowSubclass(h, sub, id); return DefSubclassProc(h, m, w, l); }
static void unsubs(void)
{
    static const char *cls[] = {"OldA", "OldW", "Edit", "RichEdit20A"}; int i, order;
    for (i = 0; i < 4; i++) for (order = 0; order < 4; order++)
    {
        HWND h = make(0, cls[i], 0); WCHAR w[60] = {0}; char a[60] = "";
        if (order != 1) old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)look_w);
        SetWindowSubclass(h, sub, 1, 0); if (order == 2) SetWindowSubclass(h, sub, 2, 0);
        if (order == 3) SendMessageA(h, WM_APP, 0, 0); else RemoveWindowSubclass(h, sub, 1);
        if (order == 1) old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)look_w);
        wide_seen = -1; SetWindowTextA(h, "caption of it"); GetWindowTextW(h, w, 60); printf("Unsub/%s_%d\tA 设：W 版的字 %d 对 %d", cls[i], order, wide_seen, !lstrcmpW(w, L"caption of it"));
        wide_seen = -1; SetWindowTextW(h, L"title"); GetWindowTextA(h, a, 60); printf(" W 设：W 版的字 %d 对 %d\n", wide_seen, !strcmp(a, "title")); fflush(stdout); DestroyWindow(h);
    }
}

static LRESULT CALLBACK direct(HWND h, UINT m, WPARAM w, LPARAM l) { return ((WNDPROC)GetPropA(h, "o"))(h, m, w, l); }
static void go_direct(HWND h) { SetPropA(h, "o", (HANDLE)GetWindowLongPtrA(h, GWLP_WNDPROC)); SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)direct); }
static void combos(const char *which)
{
    static const DWORD styles[] = {0, CBS_UPPERCASE, CBS_LOWERCASE, CBS_UPPERCASE | CBS_HASSTRINGS | CBS_OWNERDRAWFIXED, CBS_UPPERCASE | CBS_OWNERDRAWFIXED, CBS_LOWERCASE | CBS_OWNERDRAWFIXED, CBS_UPPERCASE | CBS_SORT}; static const char *ways[] = {"A", "W", "direct"}; int way, i, ins;
    for (way = 0; way < (which[5] ? 2 : 3); way++) for (i = 0; i < 7; i++) for (ins = 0; ins < 2; ins++)
    {
        HWND h = make(way == 1, "ComboBox", CBS_DROPDOWNLIST | styles[i]); char a[20] = "Mine", t[2][20] = {"", ""}; WCHAR w[20] = L"Mine", w2[20] = L"Const"; UINT m = ins ? CB_INSERTSTRING : CB_ADDSTRING; int k, own = i == 4 || i == 5; void *mine = way == 1 ? (void *)w : (void *)a;
        if (way == 2) go_direct(h);
        printf("%s/%s_%x_%s\t", which, ways[way], (int)styles[i], ins ? "insert" : "add"); fflush(stdout);
        if (way == 1) { SendMessageW(h, m, 0, (LPARAM)w); SendMessageW(h, m, 0, (LPARAM)w2); WideCharToMultiByte(CP_ACP, 0, w, -1, a, 20, 0, 0); } else { SendMessageA(h, m, 0, (LPARAM)a); SendMessageA(h, m, 0, (LPARAM)"Const"); }
        printf("自己的 %s", a); fflush(stdout);
        if (own) { int pointer = 0, number = 0; if (way == 1) SendMessageW(h, m, 0, 'q'); else SendMessageA(h, m, 0, 'q'); for (k = 0; k < 3; k++) { LRESULT d = SendMessageA(h, CB_GETITEMDATA, k, 0); pointer += d == (LPARAM)mine; number += d == 'q'; } printf(" 指针 %d 数 %d\n", pointer, number); }
        else { for (k = 0; k < 2; k++) SendMessageA(h, CB_GETLBTEXT, k, (LPARAM)t[k]); printf(" 项 %s %s\n", t[0], t[1]); }
        fflush(stdout); DestroyWindow(h);
    }
}

static void edits(void)
{
    static const unsigned long long rooms[] = {5, 100, 0x7fffffff, 0x80000000, 0xffffffff, ~0ull}; static const char *ways[] = {"plain", "call", "direct"}; int way, i, k;
    for (way = 0; way < 3; way++) for (i = 0; i < 6; i++)
    {
        HWND h = make(0, "Edit", ES_AUTOHSCROLL); BYTE b[200]; int n, before = 0, after = 0; SetWindowTextA(h, "ten char.."); if (way == 1) old = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)pass_a); if (way == 2) go_direct(h);
        memset(b, 0x55, sizeof b); n = (int)SendMessageA(h, WM_GETTEXT, (WPARAM)rooms[i], (LPARAM)(b + 100)); for (k = 0; k < 100; k++) before += b[k] != 0x55; for (k = i ? 111 : 105; k < 200; k++) after += b[k] != 0x55;
        b[199] = 0; printf("Edit/%s_%llx\t答 %d [%s] 前面动了 %d 后面动了 %d\n", ways[way], rooms[i], n, n > 0 ? (char *)b + 100 : "", before, after); fflush(stdout); DestroyWindow(h);
    }
}

static int say; static LRESULT CALLBACK told(HWND h, UINT m, WPARAM w, LPARAM l) { return m == WM_NOTIFYFORMAT && say ? say : DefWindowProcA(h, m, w, l); }
static void exs(void)
{
    WNDCLASSA c = {0}; int p, k, f; HWND keep = host; HHOOK hk; c.hInstance = me; c.lpfnWndProc = told; c.lpszClassName = "OldTold"; RegisterClassA(&c);
    for (say = 0; say < 3; say++) for (p = 0; p < 2; p++) { HWND h; host = p ? CreateWindowExW(0, L"OldTold", L"", WS_POPUP, 0, 0, 200, 200, 0, 0, me, 0) : CreateWindowExA(0, "OldTold", "", WS_POPUP, 0, 0, 200, 200, 0, 0, me, 0); h = make(p, "ComboBoxEx32", CBS_DROPDOWNLIST); printf("Ex/format_%d_%c\t%d\n", say, "AW"[p], (int)SendMessageA(h, CBEM_GETUNICODEFORMAT, 0, 0)); DestroyWindow(host); }
    host = keep; say = 0; hk = SetWindowsHookExA(WH_CBT, cbt, 0, GetCurrentThreadId());
    for (k = 0; k < 2; k++)
    {
        HWND h; COMBOBOXEXITEMA it = {0}; hooked = k; h = make(0, "ComboBoxEx32", CBS_DROPDOWNLIST); hooked = 0; it.mask = CBEIF_TEXT; it.pszText = "hello"; it.iItem = -1; SendMessageA(h, CBEM_INSERTITEMA, 0, (LPARAM)&it);
        for (f = -1; f < 2; f++) { char a[40] = ""; WCHAR w[40] = {0}; int na, nw; if (f >= 0) SendMessageA(h, CBEM_SETUNICODEFORMAT, f, 0); na = (int)SendMessageA(h, CB_GETLBTEXT, 0, (LPARAM)a); nw = (int)SendMessageW(h, CB_GETLBTEXT, 0, (LPARAM)w); printf("Ex/text_%d_%d\tA %d [%s] W %d 对 %d 长 %d %d\n", k, f, na, a, nw, !lstrcmpW(w, L"hello"), (int)SendMessageA(h, CB_GETLBTEXTLEN, 0, 0), (int)SendMessageW(h, CB_GETLBTEXTLEN, 0, 0)); }
        fflush(stdout); DestroyWindow(h);
    }
    UnhookWindowsHookEx(hk);
}
static HWND tip(HWND h) { return CreateWindowExA(0, TOOLTIPS_CLASSA, NULL, WS_POPUP, 0, 0, 0, 0, h, 0, me, 0); }
static void tool(HWND t, HWND h, UINT m, UINT id) { TOOLINFOA i = {0}; i.cbSize = TTTOOLINFOA_V1_SIZE; i.uFlags = TTF_SUBCLASS; i.hwnd = h; i.uId = id; i.lpszText = (char *)"t"; SetRect(&i.rect, 0, 0, 20, 20); SendMessageA(t, m, 0, (LPARAM)&i); }
static void tips(void)
{
    static const char *cls[] = {"OldA", "OldW", "Button", "Edit"}; int i, k, wide; char b[40];
    for (i = 0; i < 4; i++) for (wide = 0; wide < 2; wide++) for (k = 0; k < 4; k++)
    {
        HWND h = make(wide, cls[i], 0), t = tip(h), t2 = tip(h); int u[4]; u[0] = IsWindowUnicode(h);
        if (k < 2) { tool(t, h, TTM_ADDTOOLA, 1); tool(t, h, TTM_ADDTOOLA, 2); u[1] = IsWindowUnicode(h); tool(t, h, TTM_DELTOOLA, 1 + k); u[2] = IsWindowUnicode(h); tool(t, h, TTM_DELTOOLA, 2 - k); u[3] = IsWindowUnicode(h); }
        else { tool(t, h, TTM_ADDTOOLA, 1); tool(t2, h, TTM_ADDTOOLA, 1); u[1] = IsWindowUnicode(h); DestroyWindow(k == 2 ? t : t2); u[2] = IsWindowUnicode(h); DestroyWindow(k == 2 ? t2 : t); u[3] = IsWindowUnicode(h); }
        memset(b, 0, sizeof b); SetWindowTextA(h, "caption"); GetWindowTextA(h, b, 40); printf("Tip/%s_%c_%d\t起先 %d 加了 %d 少一个 %d 都没了 %d 字 %s\n", cls[i], "AW"[wide], k, u[0], u[1], u[2], u[3], b); fflush(stdout); DestroyWindow(h);
    }
}
/* 过程写了字，可是答 0 */
static LRESULT zero(UINT m, LPARAM l, int wide)
{
    if (m == LB_GETTEXTLEN || m == CB_GETLBTEXTLEN) return 3;
    if (wide) lstrcpyW((WCHAR *)l, L"abc"); else lstrcpyA((char *)l, "abc");
    return 0;
}
static int zeroing(UINT m) { return m == LB_GETTEXTLEN || m == CB_GETLBTEXTLEN || m == LB_GETTEXT || m == CB_GETLBTEXT; }
static LRESULT CALLBACK zero_a(HWND h, UINT m, WPARAM w, LPARAM l) { return zeroing(m) ? zero(m, l, 0) : DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK zero_w(HWND h, UINT m, WPARAM w, LPARAM l) { return zeroing(m) ? zero(m, l, 1) : DefWindowProcW(h, m, w, l); }
static void zeros(void)
{
    WNDCLASSA a = {0}; WNDCLASSW w = {0}; int i, k; a.hInstance = w.hInstance = me; a.lpfnWndProc = zero_a; a.lpszClassName = "ZeroA"; RegisterClassA(&a); w.lpfnWndProc = zero_w; w.lpszClassName = L"ZeroW"; RegisterClassW(&w);
    for (i = 0; i < 2; i++) for (k = 0; k < 2; k++)
    {
        HWND h = make(!i, i ? "ZeroA" : "ZeroW", 0); UINT m = k ? CB_GETLBTEXT : LB_GETTEXT; WCHAR u[8] = L"#######"; char b[8] = "#######";
        int v = (int)(i ? SendMessageW(h, m, 0, (LPARAM)u) : SendMessageA(h, m, 0, (LPARAM)b)); printf("Zero/%s_%d\t答 %d 头一个字 %x\n", i ? "WA" : "AW", k, v, i ? u[0] : b[0]);
        fflush(stdout); DestroyWindow(h);
    }
}
static INT_PTR CALLBACK quiet(HWND h, UINT m, WPARAM w, LPARAM l) { (void)h; (void)m; (void)w; (void)l; return 0; }
static void unanswered(void)
{
    static const UINT ms[] = {WM_GETTEXT, WM_ASKCBFORMATNAME, EM_GETLINE, LB_GETTEXT, CB_GETLBTEXT}; WORD t[64]; int wide, i, to, other;
    memset(t, 0, sizeof t); *(DWORD *)t = WS_POPUP; t[7] = 100; t[8] = 80; t[11] = 'q'; t[12] = 'z';
    for (other = 0; other < 2; other++) for (wide = 0; wide < 2; wide++) for (to = 0; to < 2; to++) for (i = 0; i < 5; i++)
    {
        HWND h = wide ? CreateDialogIndirectParamW(me, (LPCDLGTEMPLATEW)t, NULL, quiet, 0) : CreateDialogIndirectParamA(me, (LPCDLGTEMPLATEA)t, NULL, quiet, 0); BYTE b[80]; int v, d; memset(b, '#', sizeof b); if (i == 2) *(WORD *)b = 20;
        if (other) { if (wide) SetWindowLongPtrA(h, DWLP_DLGPROC, (LONG_PTR)quiet); else SetWindowLongPtrW(h, DWLP_DLGPROC, (LONG_PTR)quiet); }
        v = (int)(to ? SendMessageW(h, ms[i], i < 2 ? 20 : 0, (LPARAM)b) : SendMessageA(h, ms[i], i < 2 ? 20 : 0, (LPARAM)b)); for (d = 79; d >= 0 && b[d] == '#'; d--) {}
        printf("Quiet/%c%c%s_%x\t答 %d 动了 %d 个字节 头四个 %02x %02x %02x %02x\n", "AW"[wide], "AW"[to], other ? "_swap" : "", ms[i], v, d + 1, b[0], b[1], b[2], b[3]); fflush(stdout); DestroyWindow(h);
    }
}
static WNDPROC edit_old; static int ended[2]; static WCHAR final[20];
static LRESULT CALLBACK edit_sub(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(edit_old, h, m, w, l); }
static LRESULT CALLBACK label_host(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_NOTIFYFORMAT) return NFR_UNICODE;
    if (m == WM_NOTIFY && ((NMHDR *)l)->code == LVN_ENDLABELEDITW) { const WCHAR *u = ((NMLVDISPINFOW *)l)->item.pszText; ended[1]++; lstrcpynW(final, u ? u : L"-", 20); return TRUE; }
    if (m == WM_NOTIFY && ((NMHDR *)l)->code == LVN_ENDLABELEDITA) ended[0]++;
    return DefWindowProcW(h, m, w, l);
}
static void labels(void)
{
    WNDCLASSW w = {0}; int sub, change; w.hInstance = me; w.lpfnWndProc = label_host; w.lpszClassName = L"LabelHost"; RegisterClassW(&w);
    for (sub = 0; sub < 2; sub++) for (change = 0; change < 2; change++)
    {
        HWND p = CreateWindowExW(0, L"LabelHost", L"", WS_POPUP | WS_VISIBLE, 0, 0, 200, 200, 0, 0, me, 0), v = CreateWindowExW(0, WC_LISTVIEWW, L"", WS_CHILD | WS_VISIBLE | LVS_LIST | LVS_EDITLABELS, 0, 0, 200, 200, p, 0, me, 0), e; LVITEMW it = {0}; WCHAR u[20] = L"?"; int i;
        it.mask = LVIF_TEXT; it.pszText = (WCHAR *)L"old"; SendMessageW(v, LVM_INSERTITEMW, 0, (LPARAM)&it); SetFocus(v); e = (HWND)SendMessageW(v, LVM_EDITLABELW, 0, 0); ended[0] = ended[1] = 0; lstrcpyW(final, L"?");
        if (sub && e) edit_old = (WNDPROC)SetWindowLongPtrA(e, GWLP_WNDPROC, (LONG_PTR)edit_sub);
        if (change) SetWindowTextW(e, L"n\x4e2d\x6587");
        SendMessageW(v, LVM_CANCELEDITLABEL, 0, 0); it.pszText = u; it.cchTextMax = 20; SendMessageW(v, LVM_GETITEMTEXTW, 0, (LPARAM)&it);
        printf("Label/%s_%s\t编辑框 %d 通知 A%d W%d 说", sub ? "subA" : "-", change ? "change" : "same", e != NULL, ended[0], ended[1]); for (i = 0; final[i]; i++) printf(" %x", final[i]); printf(" 项"); for (i = 0; u[i]; i++) printf(" %x", u[i]); printf("\n"); fflush(stdout); DestroyWindow(p);
    }
}
/* 换成新版的控件：照文档写一份清单，开一个激活上下文 */
static int themed(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; ACTCTXA c = {0}; HANDLE k; ULONG_PTR cookie; HMODULE m; void (WINAPI *init)(void); FILE *f;
    GetTempPathA(MAX_PATH - 20, path); lstrcatA(path, "ansiold.manifest"); if (!(f = fopen(path, "wb"))) return 0;
    fputs(text, f); fclose(f); c.cbSize = sizeof c; c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path); if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return 0;
    m = LoadLibraryA("comctl32.dll"); init = (void (WINAPI *)(void))(void *)GetProcAddress(m, "InitCommonControls"); if (init) init();
    return 1;
}
int main(void)
{
    WNDCLASSA a = {0}; WNDCLASSW w = {0}; INITCOMMONCONTROLSEX i = {sizeof i, ICC_USEREX_CLASSES | ICC_WIN95_CLASSES}; SetConsoleOutputCP(CP_UTF8); setvbuf(stdout, NULL, _IOFBF, 1 << 16); SetErrorMode(3); me = GetModuleHandleW(NULL); InitCommonControlsEx(&i); LoadLibraryA("riched20.dll");
    a.hInstance = w.hInstance = me; a.lpfnWndProc = own_a; a.lpszClassName = "OldA"; RegisterClassA(&a); w.lpfnWndProc = own_w; w.lpszClassName = L"OldW"; RegisterClassW(&w); host = CreateWindowExA(0, "Static", "", WS_POPUP, 0, 0, 300, 300, 0, 0, me, 0);
    picks(); mdis(); icons(); unsubs(); exs(); combos("Combo"); edits(); tips(); zeros(); unanswered(); if (themed()) { combos("Combo6"); labels(); } printf("END/\tok\n"); fflush(stdout); return 0;
}
