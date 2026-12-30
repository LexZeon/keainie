/* SPDX-License-Identifier: MIT
 * 据微软 TVM_ENDEDITLABELNOW、TVN_ENDLABELEDIT 和 ansiold 的 Mdi。
 * 一次改名结束，父窗会收到几次通知？取消会不会又把新字送回来？
 * 链接 -lcomctl32，第 6 版另加 labelgone.rc。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

enum way { ACCEPT, CANCEL, RETURN_KEY, ESCAPE_KEY, MOVE_FOCUS, IN_NOTIFY };
static enum way way;
static int begins, ends, with_text;

static LRESULT CALLBACK host(HWND window, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_NOTIFYFORMAT) return NFR_UNICODE;
    if (msg == WM_NOTIFY) {
        NMTVDISPINFOW *n = (NMTVDISPINFOW *)lp;
        if (n->hdr.code == TVN_BEGINLABELEDITW) {
            ++begins;
            return FALSE;
        }
        if (n->hdr.code == TVN_ENDLABELEDITW) {
            ++ends;
            if (n->item.pszText) ++with_text;
            if (way == IN_NOTIFY && ends == 1) SetFocus(window);
            return TRUE;
        }
    }
    return DefWindowProcW(window, msg, wp, lp);
}

static int run(HWND parent)
{
    static const char *names[] = { "accept", "cancel", "return", "escape", "move", "notify" };
    HWND tree = CreateWindowW(WC_TREEVIEWW, L"", WS_CHILD | WS_VISIBLE | TVS_EDITLABELS,
                              0, 0, 260, 120, parent, (HMENU)1, NULL, NULL);
    TVINSERTSTRUCTW row = {0};
    WCHAR text[16] = {0};
    begins = ends = with_text = 0;
    if (!tree) return 1;
    row.item.mask = TVIF_TEXT;
    row.item.pszText = (WCHAR *)L"old";
    LRESULT item = SendMessageW(tree, TVM_INSERTITEMW, 0, (LPARAM)&row);
    SetFocus(tree);
    HWND edit = (HWND)SendMessageW(tree, TVM_EDITLABELW, 0, item);
    if (!item || !edit || GetFocus() != edit || !SetWindowTextW(edit, L"new")) return 1;
    if (way == MOVE_FOCUS) SetFocus(parent);
    else if (way == RETURN_KEY || way == ESCAPE_KEY)
        SendMessageW(edit, WM_KEYDOWN, way == RETURN_KEY ? VK_RETURN : VK_ESCAPE, 1);
    else SendMessageW(tree, TVM_ENDEDITLABELNOW, way == CANCEL, 0);
    row.item.hItem = (HTREEITEM)item;
    row.item.pszText = text;
    row.item.cchTextMax = 16;
    if (!SendMessageW(tree, TVM_GETITEMW, 0, (LPARAM)&row.item)) return 1;
    printf("TreeEnd/%s\tbegin=%d end=%d text=%d gone=%d label=%s\n", names[way],
           begins, ends, with_text, !IsWindow(edit),
           !lstrcmpW(text, L"old") ? "old" : !lstrcmpW(text, L"new") ? "new" : "?");
    fflush(stdout);
    DestroyWindow(tree);
    return 0;
}

int main(void)
{
    INITCOMMONCONTROLSEX controls = { sizeof controls, ICC_TREEVIEW_CLASSES };
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = host;
    wc.lpszClassName = L"TreeEnd";
    if (!InitCommonControlsEx(&controls) || !RegisterClassW(&wc)) return 1;
    HWND p = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 300, 150, NULL, NULL, NULL, NULL);
    if (!p) return 1;
    for (way = ACCEPT; way <= IN_NOTIFY; ++way)
        if (run(p)) return 1;
    DestroyWindow(p);
    return 0;
}
