/* SPDX-License-Identifier: MIT */
/* Where a menu item goes when the one it is to stand before is not there. */
#include <windows.h>
#include <stdio.h>

static HMENU sub;

static HMENU make(int kind)
{
    /* 0 空的栏，1 空的弹出，2 有三项的栏（中间一项带子菜单），3 有三项的弹出 */
    HMENU menu = kind & 1 ? CreatePopupMenu() : CreateMenu();
    sub = NULL;
    if (kind >= 2)
    {
        sub = CreatePopupMenu();
        AppendMenuW(sub, MF_STRING, 21, L"in");
        AppendMenuW(sub, MF_STRING, 22, L"in2");
        AppendMenuW(menu, MF_STRING, 1, L"one");
        AppendMenuW(menu, MF_POPUP, (UINT_PTR)sub, L"sub");
        AppendMenuW(menu, MF_STRING, 3, L"three");
    }
    return menu;
}

static void list(HMENU menu)
{
    int i, n = GetMenuItemCount(menu);
    printf("[");
    for (i = 0; i < n; i++)
    {
        WCHAR text[32] = L"";
        GetMenuStringW(menu, i, text, 32, MF_BYPOSITION);
        printf("%s%ls", i ? "," : "", text);
        if (GetSubMenu(menu, i)) list(GetSubMenu(menu, i));
    }
    printf("]");
}

static BOOL insert(int how, HMENU menu, UINT where, BOOL position)
{
    MENUITEMINFOW w = { sizeof(w) };
    MENUITEMINFOA a = { sizeof(a) };
    w.fMask = a.fMask = MIIM_TYPE | MIIM_ID;
    w.fType = a.fType = MFT_STRING;
    w.wID = a.wID = 77;
    w.dwTypeData = (WCHAR *)L"NEW";
    a.dwTypeData = (char *)"NEW";
    switch (how)
    {
    case 0: return InsertMenuItemW(menu, where, position, &w);
    case 1: return InsertMenuItemA(menu, where, position, &a);
    case 2: return InsertMenuW(menu, where, (position ? MF_BYPOSITION : MF_BYCOMMAND) | MF_STRING, 77, L"NEW");
    case 3: return InsertMenuA(menu, where, (position ? MF_BYPOSITION : MF_BYCOMMAND) | MF_STRING, 77, "NEW");
    case 4: return ModifyMenuW(menu, where, (position ? MF_BYPOSITION : MF_BYCOMMAND) | MF_STRING, 77, L"NEW");
    case 5: return SetMenuItemInfoW(menu, where, position, &w);
    case 6: return RemoveMenu(menu, where, position ? MF_BYPOSITION : MF_BYCOMMAND);
    case 7: return DeleteMenu(menu, where, position ? MF_BYPOSITION : MF_BYCOMMAND);
    case 8: return EnableMenuItem(menu, where, MF_GRAYED | (position ? MF_BYPOSITION : MF_BYCOMMAND));
    case 9: return SetMenuDefaultItem(menu, where, position);
    }
    return FALSE;
}

int main(void)
{
    static const char *const names[] = { "InsertMenuItemW", "InsertMenuItemA", "InsertMenuW", "InsertMenuA", "ModifyMenuW",
                                         "SetMenuItemInfoW", "RemoveMenu", "DeleteMenu", "EnableMenuItem", "SetMenuDefaultItem" };
    static const UINT where[] = { 0xffffffff, 999, 0, 1, 3, 22, 0xffff, 0x7fffffff, 0x10001 };
    unsigned how, kind, k, position;

    setvbuf(stdout, NULL, _IONBF, 0);
    for (how = 0; how < ARRAYSIZE(names); how++)
        for (kind = 0; kind < 4; kind++)
            for (position = 0; position < 2; position++)
            {
                printf("%s %u %s", names[how], kind, position ? "位置" : "编号");
                for (k = 0; k < ARRAYSIZE(where); k++)
                {
                    HMENU menu = make(kind);
                    BOOL ret;
                    DWORD error;
                    SetLastError(0xdead);
                    ret = insert(how, menu, where[k], position);
                    error = GetLastError();
                    printf(" %x:%d", where[k], ret);
                    if (error != 0xdead) printf("/%lu", error);
                    list(menu);
                    DestroyMenu(menu);
                }
                printf("\n");
            }
    return 0;
}
