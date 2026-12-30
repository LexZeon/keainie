// SPDX-License-Identifier: MIT
/* 库：-lcomctl32
 * 微软「LVN_BEGINLABELEDIT」「LVN_ENDLABELEDIT」「LVM_GETEDITCONTROL」「DestroyWindow」。
 * 改第一行，结束通知里另开第二行，等第一行收尾后再确认第二行。分别接受、拒绝第一行。
 * 另试在开始或结束通知里直接关列表，开始时只关编辑框。两版控件分别跑，第 6 版用 labelgone.rc。
 * 只记录结果，不预设 Windows 是否允许重开。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

enum action { NEXT, DROP_EDIT, DROP_BEGIN, DROP_END };
static enum action action;
static BOOL allow_edit;
static UINT edit_message;
static HWND second;
static int begin_count, end_count;
static BOOL acted;

static HWND start(HWND list, int row)
{
    SetFocus(list);
    return (HWND)SendMessageW(list, edit_message, row, 0);
}

static LRESULT CALLBACK host(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_NOTIFYFORMAT) return NFR_UNICODE;
    if (msg == WM_NOTIFY)
    {
        NMHDR *h = (NMHDR *)lp;
        BOOL begin = h->code == LVN_BEGINLABELEDITW || h->code == LVN_BEGINLABELEDITA;
        BOOL end = h->code == LVN_ENDLABELEDITW || h->code == LVN_ENDLABELEDITA;
        if (begin) begin_count++;
        if (end) end_count++;
        if (!acted && ((action == DROP_BEGIN || action == DROP_EDIT) ? begin : end))
        {
            acted = TRUE;
            if (action == NEXT) second = start(h->hwndFrom, 1);
            else if (action == DROP_EDIT)
                acted = DestroyWindow((HWND)SendMessageW(h->hwndFrom, LVM_GETEDITCONTROL, 0, 0));
            else DestroyWindow(h->hwndFrom);
            return begin ? !allow_edit : allow_edit;
        }
        if (begin || end) return end;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static char text(HWND list, int row)
{
    WCHAR buf[8] = {0};
    LVITEMW item = {0};
    item.pszText = buf;
    item.cchTextMax = ARRAYSIZE(buf);
    if (!IsWindow(list) || !SendMessageW(list, LVM_GETITEMTEXTW, row, (LPARAM)&item)) return '-';
    return (char)buf[0];
}

static void finish(HWND edit, const WCHAR *value)
{
    if (!IsWindow(edit)) return;
    SetWindowTextW(edit, value);
    SendMessageW(edit, WM_KEYDOWN, VK_RETURN, 1);
}

static int probe(HWND parent, int wide)
{
    static const char *names[] = { "next", "edit", "begin", "end" };
    HWND list = CreateWindowW(WC_LISTVIEWW, L"", WS_CHILD | WS_VISIBLE | LVS_LIST | LVS_EDITLABELS,
                              0, 0, 300, 200, parent, (HMENU)1, 0, 0);
    if (!list) return 2;
    for (int i = 0; i < 2; i++)
    {
        LVITEMW item = {0};
        item.mask = LVIF_TEXT;
        item.iItem = i;
        item.pszText = (WCHAR *)(i ? L"b" : L"a");
        if (SendMessageW(list, LVM_INSERTITEMW, 0, (LPARAM)&item) != i) return 2;
    }
    edit_message = wide ? LVM_EDITLABELW : LVM_EDITLABELA;
    second = NULL;
    acted = FALSE;
    begin_count = end_count = 0;
    HWND first = start(list, 0);
    finish(first, L"x");
    BOOL opened = second != NULL, live = IsWindow(second);
    BOOL current = live && (HWND)SendMessageW(list, LVM_GETEDITCONTROL, 0, 0) == second;
    finish(second, L"y");
    BOOL left = IsWindow(list) && SendMessageW(list, LVM_GETEDITCONTROL, 0, 0) != 0;
    char a = text(list, 0), b = text(list, 1);
    printf("LabelAgain/%c_%s_%d\tacted=%d list=%d first=%d second=%d%d%d notify=%d/%d left=%d rows=%c%c\n",
           "AW"[wide], names[action], allow_edit, acted, IsWindow(list), first != NULL, opened, live, current,
           begin_count, end_count, left, a, b);
    fflush(stdout);
    if (IsWindow(list)) DestroyWindow(list);
    return 0;
}

int main(void)
{
    INITCOMMONCONTROLSEX controls = { sizeof controls, ICC_LISTVIEW_CLASSES };
    WNDCLASSW cls = {0};
    cls.lpfnWndProc = host;
    cls.hInstance = GetModuleHandleW(NULL);
    cls.lpszClassName = L"LabelAgain";
    if (!InitCommonControlsEx(&controls) || !RegisterClassW(&cls)) return 2;
    HWND parent = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 320, 240,
                                NULL, NULL, cls.hInstance, NULL);
    if (!parent) return 2;
    for (action = NEXT; action <= DROP_END; action++)
        for (int wide = 0; wide <= 1; wide++)
            for (allow_edit = FALSE; allow_edit <= TRUE; allow_edit++)
                if (probe(parent, wide)) return 2;
    DestroyWindow(parent);
    puts("END");
    return 0;
}
