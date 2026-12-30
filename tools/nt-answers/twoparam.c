// SPDX-License-Identifier: MIT
// 文档「SetWindowLongPtrW」「GetWindowLongPtrW」「CreateDialogIndirectParamW」。
// 借来的 user32/win.c 的 set_dialog_proc 走子号 9。用隐藏对话框问换过程前后的读数。
#include <windows.h>
#include <stdio.h>

static INT_PTR CALLBACK first(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    (void)w; (void)wp; (void)lp;
    return m == WM_INITDIALOG;
}
static INT_PTR CALLBACK next(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_APP) return TRUE;
    return first(w, m, wp, lp);
}
int main(void) {
    struct { DLGTEMPLATE dialog; WORD menu, cls, title; } form = {0};
    form.dialog.style = WS_POPUP;
    form.dialog.cx = form.dialog.cy = 50;
    HWND w = CreateDialogIndirectParamW(GetModuleHandleW(NULL), &form.dialog, NULL, first, 0);
    if (!w) return 1;
    LONG_PTR old = SetWindowLongPtrW(w, DWLP_DLGPROC, (LONG_PTR)next);
    printf("TwoParam/change\t%d %d %d\n", old == (LONG_PTR)first,
           GetWindowLongPtrW(w, DWLP_DLGPROC) == (LONG_PTR)next,
           GetWindowLongPtrA(w, DWLP_DLGPROC) == (LONG_PTR)next);
    LONG_PTR back = SetWindowLongPtrW(w, DWLP_DLGPROC, old);
    printf("TwoParam/restore\t%d %d\n", back == (LONG_PTR)next,
           GetWindowLongPtrW(w, DWLP_DLGPROC) == (LONG_PTR)first);
    DestroyWindow(w);
    puts("END");
    return 0;
}
