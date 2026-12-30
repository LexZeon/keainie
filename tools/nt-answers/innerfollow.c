// SPDX-License-Identifier: MIT
/* procinner.c 只枚举了子窗。按 PropertySheet、CreatePropertySheetPage、
 * CBEM_GETCOMBOCONTROL、CBEM_GETEDITCONTROL 和 GetComboBoxInfo，再问外层。
 * 第 5 版公共控件，库 -lcomctl32。 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

static INT_PTR CALLBACK page_proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    (void)h; (void)w; (void)l;
    return m == WM_INITDIALOG;
}

static int sheet(int page_w, int outer_w)
{
    /* DLGTEMPLATE 后的菜单、类、标题各一个零字。 */
    static DWORD blank[8];
    DLGTEMPLATE *tpl = (DLGTEMPLATE *)blank;
    HINSTANCE app = GetModuleHandleW(NULL);
    PROPSHEETPAGEA a = {0};
    PROPSHEETPAGEW w = {0};
    PROPSHEETHEADERA ha = {0};
    PROPSHEETHEADERW hw = {0};
    HPROPSHEETPAGE p;
    HWND h, child;
    tpl->style = WS_CHILD | DS_CONTROL;
    tpl->cx = 120; tpl->cy = 80;
    a.dwSize = sizeof(a); w.dwSize = sizeof(w);
    a.dwFlags = w.dwFlags = PSP_DLGINDIRECT;
    a.pResource = w.pResource = tpl;
    a.hInstance = w.hInstance = app;
    a.pfnDlgProc = w.pfnDlgProc = page_proc;
    p = page_w ? CreatePropertySheetPageW(&w) : CreatePropertySheetPageA(&a);
    if (!p) return 0;
    ha.dwSize = sizeof(ha); hw.dwSize = sizeof(hw);
    ha.dwFlags = hw.dwFlags = PSH_MODELESS;
    ha.hInstance = hw.hInstance = app;
    ha.pszCaption = "hello"; hw.pszCaption = L"hello";
    ha.nPages = hw.nPages = 1;
    ha.phpage = hw.phpage = &p;
    h = (HWND)(outer_w ? PropertySheetW(&hw) : PropertySheetA(&ha));
    if (!IsWindow(h)) return 0;
    child = PropSheet_GetCurrentPageHwnd(h);
    printf("Sheet/%d%d outer%d page%d button%d tab%d\n", page_w, outer_w,
           IsWindowUnicode(h), IsWindowUnicode(child), IsWindowUnicode(GetDlgItem(h, IDOK)),
           IsWindowUnicode(PropSheet_GetTabControl(h)));
    DestroyWindow(h);
    return 1;
}

int main(void)
{
    INITCOMMONCONTROLSEX init = {sizeof(init), ICC_USEREX_CLASSES | ICC_TAB_CLASSES};
    HWND parent = CreateWindowW(L"Static", L"", WS_POPUP, 0, 0, 300, 300, NULL, NULL, NULL, NULL);
    if (!parent || !InitCommonControlsEx(&init)) return 1;
    for (int wide = 0; wide < 2; ++wide) {
        if (!sheet(0, wide) || !sheet(1, wide)) return 2;
        for (DWORD style = CBS_SIMPLE; style <= CBS_DROPDOWNLIST; ++style) {
            COMBOBOXINFO info = {0};
            HWND h, combo, edit;
            if (wide) h = CreateWindowW(WC_COMBOBOXEXW, L"", WS_CHILD | style, 0, 0, 200, 120, parent, NULL, NULL, NULL);
            else h = CreateWindowA(WC_COMBOBOXEXA, "", WS_CHILD | style, 0, 0, 200, 120, parent, NULL, NULL, NULL);
            if (!h) return 3;
            combo = (HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0);
            edit = (HWND)SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0);
            info.cbSize = sizeof(info);
            if (!GetComboBoxInfo(combo, &info)) return 4;
            SetWindowTextW(h, L"abc");
            printf("ComboEx/%d_%lu style%lx edit%d same%d listchild%d lengths%d,%d,%d\n", wide, style,
                   GetWindowLongW(combo, GWL_STYLE) & CBS_DROPDOWNLIST, !!edit,
                   edit && edit == info.hwndItem, IsChild(combo, info.hwndList),
                   GetWindowTextLengthW(h), GetWindowTextLengthW(combo), edit ? GetWindowTextLengthW(edit) : -1);
            DestroyWindow(h);
        }
    }
    DestroyWindow(parent);
    return 0;
}
