// SPDX-License-Identifier: MIT
// 微软「DM_GETDEFID」「DM_SETDEFID」「IsDialogMessageW」「GetNextDlgTabItem」「WM_NEXTDLGCTL」。
// 隐藏的无模式对话框。对照 Tab 能走到的控件、焦点、默认外框、回车发的命令。链接 user32。
#include <windows.h>
#include <stdio.h>

static int command, clicks, source;
static INT_PTR CALLBACK dialog(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_COMMAND && HIWORD(wp) == BN_CLICKED) {
        ++clicks;
        command = LOWORD(wp);
        source = (HWND)lp == GetDlgItem(w, command);
        return TRUE;
    }
    return m == WM_INITDIALOG;
}

static int id(HWND w) { return w ? GetDlgCtrlID(w) : 0; }

static void look(HWND dlg, const char *name, int handled)
{
    LRESULT def = SendMessageW(dlg, DM_GETDEFID, 0, 0);
    HWND focus = GetFocus();
    printf("HandsDlg/%s\tok=%d focus=%d prev=%d next=%d def=%u,%d style=%ld,%ld click=%d,%d,%d\n",
           name, handled, id(focus), id(GetNextDlgTabItem(dlg, focus, TRUE)),
           id(GetNextDlgTabItem(dlg, focus, FALSE)), LOWORD(def), HIWORD(def) == DC_HASDEFID,
           GetWindowLongW(GetDlgItem(dlg, 11), GWL_STYLE) & BS_TYPEMASK,
           GetWindowLongW(GetDlgItem(dlg, 15), GWL_STYLE) & BS_TYPEMASK, clicks, command, source);
    clicks = command = source = 0;
}

static void key(HWND dlg, const char *name, UINT vk)
{
    MSG msg = {0};
    msg.hwnd = GetFocus();
    msg.message = WM_KEYDOWN;
    msg.wParam = vk;
    msg.lParam = 1 | ((LPARAM)MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) << 16);
    look(dlg, name, IsDialogMessageW(dlg, &msg));
}

int main(void)
{
    // DLGTEMPLATE 后三个空 WORD（菜单、类、标题），开头按 DWORD 对齐。
    static const struct { DLGTEMPLATE dlg; WORD menu, cls, title; } t = {
        { WS_POPUP | WS_CAPTION, 0, 0, 10, 10, 200, 100 }, 0, 0, 0
    };
    HINSTANCE app = GetModuleHandleW(NULL);
    HWND d = CreateDialogIndirectParamW(app, &t.dlg, NULL, dialog, 0);
    if (!d) { printf("HandsDlg/error\t%lu\n", GetLastError()); return 1; }
    for (int i = 11; i <= 16; ++i) {
        DWORD style = WS_CHILD | WS_TABSTOP | WS_VISIBLE;
        if (i == 11) style |= BS_DEFPUSHBUTTON;
        if (i == 12) style &= ~WS_VISIBLE;
        if (i == 13) style |= WS_DISABLED;
        if (i == 16) style &= ~WS_TABSTOP;
        if (!CreateWindowW(i == 14 ? L"EDIT" : L"BUTTON", L"x", style, 8, 20 * (i - 11), 70, 18,
                           d, (HMENU)(INT_PTR)i, app, NULL)) return 2;
    }
    SendMessageW(d, DM_SETDEFID, 11, 0);
    SendMessageW(d, WM_NEXTDLGCTL, (WPARAM)GetDlgItem(d, 11), TRUE);
    look(d, "start", 1);
    key(d, "tab_edit", VK_TAB);
    key(d, "enter_edit", VK_RETURN);
    key(d, "tab_button", VK_TAB);
    key(d, "enter_button", VK_RETURN);
    key(d, "wrap", VK_TAB);
    SendMessageW(d, WM_NEXTDLGCTL, TRUE, FALSE);
    look(d, "previous", 1);
    SendMessageW(d, WM_NEXTDLGCTL, (WPARAM)GetDlgItem(d, 14), TRUE);
    look(d, "change", (int)SendMessageW(d, DM_SETDEFID, 15, 0));
    key(d, "enter_new", VK_RETURN);
    EnableWindow(GetDlgItem(d, 15), FALSE);
    key(d, "disabled", VK_RETURN);
    key(d, "skip_disabled", VK_TAB);
    DestroyWindow(d);
    puts("END");
    return 0;
}
