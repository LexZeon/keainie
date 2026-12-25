/* SPDX-License-Identifier: MIT
 * 菜单项的图由程序自己画（hbmpItem 是 HBMMENU_CALLBACK，也就是 -1；文档「MENUITEMINFO」），和 MFT_OWNERDRAW 一起给、单给，菜单条上的、弹出菜单里的：
 * 问几回 WM_MEASUREITEM、问哪几项、摆出来多大（GetMenuItemRect），GetMenuItemInfo 读回来是什么。32 位的 -1 是四个字节，64 位的是八个，两种位数各问一份。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
static char text[2000]; static int len;
#define PUT(...) (len += snprintf(text + len, sizeof text - len, __VA_ARGS__))
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_MEASUREITEM) { MEASUREITEMSTRUCT *s = (MEASUREITEMSTRUCT *)l; PUT(" ask(%u,%x)", s->itemID, (unsigned)s->itemData); s->itemWidth = 70; s->itemHeight = 14; return TRUE; }
    return DefWindowProcW(h, m, w, l);
}
static void add(HMENU menu, UINT id, UINT type, HBITMAP picture, const WCHAR *words)
{
    MENUITEMINFOW i = {sizeof i}; i.fMask = MIIM_ID | MIIM_FTYPE | MIIM_BITMAP | MIIM_DATA | (words ? MIIM_STRING : 0); i.wID = id; i.fType = type; i.hbmpItem = picture; i.dwItemData = 0x100 + id; i.dwTypeData = (WCHAR *)words;
    InsertMenuItemW(menu, (UINT)-1, TRUE, &i);
}
static void show(const char *name, HWND w, HMENU bar, HMENU popup)
{
    RECT r, o; int k; HMENU from = popup ? popup : bar; len = 0; text[0] = 0;
    SetMenu(w, bar); ShowWindow(w, SW_SHOWNA); DrawMenuBar(w);
    for (k = 0; k < GetMenuItemCount(from); k++) {
        MENUITEMINFOW i = {sizeof i}; i.fMask = MIIM_BITMAP | MIIM_FTYPE; GetMenuItemInfoW(from, k, TRUE, &i);
        PUT(" %d:pic=%Id type=%x", k, (INT_PTR)i.hbmpItem, i.fType);
        if (!popup) { GetWindowRect(w, &o); GetMenuItemRect(w, from, k, &r); PUT(" %ldx%ld", r.right - r.left, r.bottom - r.top); }
    }
    printf("OwnPicture/%s\t%s\n", name, text + 1); fflush(stdout); SetMenu(w, NULL); DestroyMenu(bar);
}
int main(void)
{
    WNDCLASSW c = {0}; HWND w; HMENU bar, popup; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"P"; RegisterClassW(&c);
    w = CreateWindowExW(0, L"P", L"", WS_OVERLAPPEDWINDOW, 50, 50, 700, 300, NULL, NULL, c.hInstance, NULL);
    bar = CreateMenu(); add(bar, 1, MFT_STRING, HBMMENU_CALLBACK, L"File"); add(bar, 2, MFT_STRING, NULL, L"Edit"); show("bar_words", w, bar, NULL);
    bar = CreateMenu(); add(bar, 1, MFT_STRING, HBMMENU_CALLBACK, NULL); show("bar_bare", w, bar, NULL);
    bar = CreateMenu(); add(bar, 1, MFT_OWNERDRAW, HBMMENU_CALLBACK, L"File"); add(bar, 2, MFT_OWNERDRAW, HBMMENU_CALLBACK, L"Edit"); show("bar_both", w, bar, NULL);
    bar = CreateMenu(); add(bar, 1, MFT_STRING, NULL, L"File"); { MENUITEMINFOW i = {sizeof i}; i.fMask = MIIM_FTYPE | MIIM_DATA | MIIM_BITMAP; i.fType = MFT_OWNERDRAW; i.hbmpItem = HBMMENU_CALLBACK; i.dwItemData = 0x99; SetMenuItemInfoW(bar, 0, TRUE, &i); } show("bar_set", w, bar, NULL);
    bar = CreateMenu(); add(bar, 1, MFT_OWNERDRAW, NULL, L"File"); show("bar_drawn", w, bar, NULL);
    bar = CreateMenu(); popup = CreatePopupMenu(); add(popup, 3, MFT_STRING, HBMMENU_CALLBACK, L"Open"); add(popup, 4, MFT_OWNERDRAW, HBMMENU_CALLBACK, L"Close"); AppendMenuW(bar, MF_POPUP, (UINT_PTR)popup, L"File"); show("popup", w, bar, popup);
    printf("OwnPicture/END\tok\n"); return 0;
}
