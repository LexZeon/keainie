// SPDX-License-Identifier: MIT
/* 库：-lcomctl32 -lgdi32
 * A 版、W 版的对话框里：控件算哪一版，公共控件的通知发哪一版（文档「WM_NOTIFYFORMAT」：照父窗口是不是 Unicode 的），字对不对 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
static int wide, ready; static char log_[2000]; static WORD tpl[600]; static int len;
static void put(const char *f, ...) { va_list v; va_start(v, f); vsprintf(log_ + strlen(log_), f, v); va_end(v); }
static void w16(WORD x) { tpl[len++] = x; } static void w32(DWORD x) { w16(LOWORD(x)); w16(HIWORD(x)); } static void str(const char *s) { do w16((BYTE)*s); while (*s++); } static void al(void) { if (len & 1) len++; }
static void item(DWORD style, int id, const char *cls, const char *text) { al(); w32(style | WS_CHILD | WS_VISIBLE); w32(0); w16(5); w16((WORD)(id * 12)); w16(90); w16(40); w16((WORD)id); str(cls); str(text); w16(0); tpl[4]++; }
static INT_PTR CALLBACK dlg(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_NOTIFYFORMAT) { put(" nf(%ld,%d)", (long)l, (int)GetDlgCtrlID((HWND)w)); return 0; }
    if (m == WM_NOTIFY)
    {
        NMHDR *n = (NMHDR *)l;
        if (n->code == TVN_GETDISPINFOA || n->code == TVN_GETDISPINFOW) { NMTVDISPINFOA *t = (NMTVDISPINFOA *)l; put(" tv%s", n->code == TVN_GETDISPINFOA ? "A" : "W"); if (n->code == TVN_GETDISPINFOA) strcpy(t->item.pszText, "node"); else wcscpy((WCHAR *)t->item.pszText, L"node"); }
        if (n->code == LVN_GETDISPINFOA || n->code == LVN_GETDISPINFOW) { NMLVDISPINFOA *t = (NMLVDISPINFOA *)l; put(" lv%s", n->code == LVN_GETDISPINFOA ? "A" : "W"); if (n->code == LVN_GETDISPINFOA) strcpy(t->item.pszText, "row"); else wcscpy((WCHAR *)t->item.pszText, L"row"); }
        return 0;
    }
    if (m == WM_SETTEXT) put(" 标题 %s", ((BYTE *)l)[1] ? "a" : "w");
    if (m == WM_COMMAND && HIWORD(w) == EN_CHANGE && ready) put(" change");
    if (m == WM_INITDIALOG)
    {
        char t[60]; int i; TVINSERTSTRUCTA tv; TVITEMA ti; HTREEITEM it; LVITEMA li; WCHAR u[60];
        ready = 1; put(" 对话框 %d", IsWindowUnicode(h)); for (i = 1; i <= 7; i++) put(" %d:%d", i, IsWindowUnicode(GetDlgItem(h, i)));
        SetDlgItemTextA(h, 1, "typed"); memset(t, 0, 60); GetDlgItemTextA(h, 1, t, 50); put(" 编辑 %s", t); memset(u, 0, 120); GetDlgItemTextW(h, 1, u, 50); put(" %ls", u);
        SendDlgItemMessageA(h, 2, LB_ADDSTRING, 0, (LPARAM)"pear"); SendDlgItemMessageA(h, 2, LB_ADDSTRING, 0, (LPARAM)"fig"); SendDlgItemMessageA(h, 2, LB_GETTEXT, 0, (LPARAM)t); put(" 列表 %s", t);
        SendDlgItemMessageA(h, 3, CB_ADDSTRING, 0, (LPARAM)"kiwi"); SendDlgItemMessageA(h, 3, CB_SETCURSEL, 0, 0); GetDlgItemTextA(h, 3, t, 50); put(" 下拉 %s 里头的编辑框 %d", t, IsWindowUnicode(GetWindow(GetDlgItem(h, 3), GW_CHILD)));
        memset(&tv, 0, sizeof tv); tv.item.mask = TVIF_TEXT; tv.item.pszText = LPSTR_TEXTCALLBACKA; it = (HTREEITEM)SendDlgItemMessageA(h, 4, TVM_INSERTITEMA, 0, (LPARAM)&tv); memset(&ti, 0, sizeof ti); ti.mask = TVIF_TEXT; ti.hItem = it; ti.pszText = t; ti.cchTextMax = 50; t[0] = 0; SendDlgItemMessageA(h, 4, TVM_GETITEMA, 0, (LPARAM)&ti); put(" 树 %s fmt %d", ti.pszText, (int)SendDlgItemMessageA(h, 4, TVM_GETUNICODEFORMAT, 0, 0));
        memset(&li, 0, sizeof li); li.mask = LVIF_TEXT; li.pszText = LPSTR_TEXTCALLBACKA; SendDlgItemMessageA(h, 5, LVM_INSERTITEMA, 0, (LPARAM)&li); li.pszText = t; li.cchTextMax = 50; t[0] = 0; SendDlgItemMessageA(h, 5, LVM_GETITEMTEXTA, 0, (LPARAM)&li); put(" 表 %s fmt %d", li.pszText, (int)SendDlgItemMessageA(h, 5, LVM_GETUNICODEFORMAT, 0, 0));
        GetDlgItemTextA(h, 6, t, 50); put(" 静态 %s", t); GetDlgItemTextA(h, 7, t, 50); put(" 按钮 %s", t); SetWindowTextA(h, "title"); GetWindowTextA(h, t, 50); put(" 标题栏 %s", t);
        PostMessageW(GetDlgItem(h, 1), WM_CHAR, 'z', 1); PostMessageW(h, WM_COMMAND, IDOK, 0); return FALSE;
    }
    if (m == WM_COMMAND && LOWORD(w) == IDOK && !HIWORD(w)) { char t[60]; GetDlgItemTextA(h, 1, t, 50); put(" 打字后 %s", t); EndDialog(h, 7); return TRUE; }
    return FALSE;
}
int main(void)
{
    INITCOMMONCONTROLSEX ic = {sizeof ic, ICC_TREEVIEW_CLASSES | ICC_LISTVIEW_CLASSES}; int r; SetConsoleOutputCP(CP_UTF8); InitCommonControlsEx(&ic);
    for (wide = 0; wide < 2; wide++)
    {
        len = 0; memset(tpl, 0, sizeof tpl); w32(WS_POPUP | WS_CAPTION); w32(0); w16(0); w16(0); w16(0); w16(200); w16(200); w16(0); w16(0); str("start");
        item(ES_AUTOHSCROLL, 1, "Edit", "abc"); item(LBS_SORT, 2, "ListBox", ""); item(CBS_DROPDOWN, 3, "ComboBox", ""); item(0, 4, "SysTreeView32", ""); item(LVS_REPORT, 5, "SysListView32", ""); item(0, 6, "Static", "label"); item(0, 7, "Button", "push");
        log_[0] = 0; ready = 0; r = (int)(wide ? DialogBoxIndirectParamW(GetModuleHandleW(NULL), (LPCDLGTEMPLATEW)tpl, NULL, dlg, 0) : DialogBoxIndirectParamA(GetModuleHandleW(NULL), (LPCDLGTEMPLATEA)tpl, NULL, dlg, 0)); printf("Dialog/%c\t答 %d%s\n", "AW"[wide], r, log_);
    }
    printf("END/\tok\n"); return 0;
}
