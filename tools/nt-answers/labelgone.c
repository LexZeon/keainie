// SPDX-License-Identifier: MIT
/* 库：-lcomctl32
 * 微软「Subclassing Controls」「WM_DESTROY」「WM_NCDESTROY」和 ansilayer 的 Die 下的 gone：
 * 程序在控件的编辑框上再套一层，撤销、确认、销毁控件时，哪几条收尾消息到了程序这一层？
 * 按 LVM_EDITLABELA/W、TVM_EDITLABELW 建。月历照 MCM_HITTEST 找年份，不认固定坐标。
 * D 是 WM_DESTROY，N 是 WM_NCDESTROY。A、W 用 SetWindowLongPtr，S 用 SetWindowSubclass，
 * M 先装 S 再装 A，小写是 S 那层看到的。另记下刚拿到编辑框时的 IsWindowUnicode。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

static WNDPROC previous;
static char seen[12];
static unsigned count;

static void note(UINT m, BOOL helper)
{
    if ((m == WM_DESTROY || m == WM_NCDESTROY) && count + 1 < sizeof seen)
    {
        seen[count++] = m == WM_DESTROY ? (helper ? 'd' : 'D') : (helper ? 'n' : 'N');
        seen[count] = 0;
    }
}

static LRESULT CALLBACK outer_a(HWND h, UINT m, WPARAM w, LPARAM l)
{
    note(m, FALSE);
    return CallWindowProcA(previous, h, m, w, l);
}

static LRESULT CALLBACK outer_w(HWND h, UINT m, WPARAM w, LPARAM l)
{
    note(m, FALSE);
    return CallWindowProcW(previous, h, m, w, l);
}

static LRESULT CALLBACK outer_sub(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR data)
{
    (void)data;
    note(m, TRUE);
    if (m == WM_NCDESTROY) RemoveWindowSubclass(h, outer_sub, id);
    return DefSubclassProc(h, m, w, l);
}

enum control { LIST_A, LIST_W, TREE, YEAR };

static HWND start(HWND c, enum control kind)
{
    if (kind == YEAR)
    {
        MCHITTESTINFO hit = {0};
        RECT r;
        GetClientRect(c, &r);
        UpdateWindow(c);
        hit.cbSize = sizeof hit;
        for (int y = 2; y < r.bottom / 3; y += 4)
            for (int x = 2; x < r.right; x += 4)
            {
                hit.pt.x = x;
                hit.pt.y = y;
                if (SendMessageW(c, MCM_HITTEST, 0, (LPARAM)&hit) != MCHT_TITLEYEAR) continue;
                SendMessageW(c, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(x, y));
                SendMessageW(c, WM_LBUTTONUP, 0, MAKELPARAM(x, y));
                return FindWindowExW(c, NULL, L"Edit", NULL);
            }
        return NULL;
    }
    if (kind == TREE)
    {
        TVINSERTSTRUCTW row = {0};
        row.item.mask = TVIF_TEXT;
        row.item.pszText = (WCHAR *)L"old";
        LRESULT item = SendMessageW(c, TVM_INSERTITEMW, 0, (LPARAM)&row);
        return (HWND)SendMessageW(c, TVM_EDITLABELW, 0, item);
    }
    LVITEMW row = {0};
    row.mask = LVIF_TEXT;
    row.pszText = (WCHAR *)L"old";
    SendMessageW(c, LVM_INSERTITEMW, 0, (LPARAM)&row);
    SetFocus(c);
    return (HWND)SendMessageW(c, kind == LIST_A ? LVM_EDITLABELA : LVM_EDITLABELW, 0, 0);
}

int main(void)
{
    static const WCHAR *classes[] = { WC_LISTVIEWW, WC_LISTVIEWW, WC_TREEVIEWW, MONTHCAL_CLASSW };
    static const DWORD styles[] = { LVS_LIST | LVS_EDITLABELS, LVS_LIST | LVS_EDITLABELS, TVS_EDITLABELS, 0 };
    static const char *names[] = { "listA", "listW", "tree", "year" };
    static const char *modes[] = { "esc", "enter", "parent" };
    INITCOMMONCONTROLSEX controls = { sizeof controls, ICC_LISTVIEW_CLASSES | ICC_TREEVIEW_CLASSES | ICC_DATE_CLASSES };
    if (!InitCommonControlsEx(&controls)) return 2;
    HWND p = CreateWindowW(L"Static", L"", WS_POPUP | WS_VISIBLE, 20, 20, 340, 300, 0, 0, 0, 0);
    if (!p) return 2;
    int errors = 0;
    for (enum control k = LIST_A; k <= YEAR; k++)
        for (int layer = 0; layer < 4; layer++)
            for (int mode = 0; mode < 3; mode++)
            {
                HWND c = CreateWindowW(classes[k], L"", WS_CHILD | WS_VISIBLE | styles[k],
                                       0, 0, 320, 280, p, (HMENU)1, 0, 0);
                HWND e = c ? start(c, k) : NULL;
                BOOL wide = IsWindowUnicode(e), installed = e != NULL;
                const char *expected = layer == 3 ? "DdNn" : layer == 2 ? "dn" : "DN";
                seen[0] = 0;
                count = 0;
                if (installed && layer >= 2) installed = SetWindowSubclass(e, outer_sub, 1, 0);
                if (installed && layer != 2)
                {
                    previous = (WNDPROC)(layer == 1 ? SetWindowLongPtrW(e, GWLP_WNDPROC, (LONG_PTR)outer_w)
                                               : SetWindowLongPtrA(e, GWLP_WNDPROC, (LONG_PTR)outer_a));
                    installed = previous != NULL;
                }
                if (mode == 2) DestroyWindow(c);
                else if (installed)
                {
                    if (k != YEAR) SetWindowTextW(e, L"new");
                    SendMessageW(e, WM_KEYDOWN, mode ? VK_RETURN : VK_ESCAPE, 1);
                }
                BOOL gone = e && !IsWindow(e);
                printf("LabelGone/%s_%c_%s\twide=%d installed=%d gone=%d seen=%s\n",
                       names[k], "AWSM"[layer], modes[mode], wide, installed, gone, seen);
                fflush(stdout);
                if (!installed || !gone || lstrcmpA(seen, expected)) errors++;
                if (IsWindow(c)) DestroyWindow(c);
            }
    DestroyWindow(p);
    return errors != 0;
}
