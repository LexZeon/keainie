// SPDX-License-Identifier: MIT
/* 自带的类直接当顶层窗口、子窗口、弹出窗口建，各种边框：样式留下什么、多大、里头的框在哪。
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
/* 换成第 6 版公共控件（写在清单里的那种） */
static BOOL six(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie; HMODULE m; BOOL (WINAPI *init)(void);
    GetTempPathA(MAX_PATH - 20, path); strcat(path, "editsix.manifest");
    if (!(f = fopen(path, "wb"))) return FALSE;
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path);
    if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControls"); if (!init) return FALSE;
    init(); return TRUE;
}
int main(void)
{
    static const struct { const WCHAR *c; DWORD s; } cls[] = { { L"EDIT", 0 }, { L"EDIT", ES_MULTILINE }, { L"LISTBOX", 0 }, { L"LISTBOX", LBS_NOINTEGRALHEIGHT }, { L"LISTBOX", LBS_OWNERDRAWVARIABLE }, { L"LISTBOX", LBS_MULTICOLUMN }, { L"COMBOBOX", 0 }, { L"COMBOBOX", 1 }, { L"COMBOBOX", 2 }, { L"COMBOBOX", 3 }, { L"COMBOBOX", 0x13 }, { L"COMBOBOX", 0x23 }, { L"COMBOBOX", 0x401 }, { L"BUTTON", 0 }, { L"STATIC", 0 }, { L"SCROLLBAR", 0 }, { L"ComboLBox", 0 } };
    static const DWORD kind[] = { WS_OVERLAPPED, WS_CHILD, WS_POPUP }, fr[] = { 0, WS_BORDER, WS_DLGFRAME, WS_CAPTION, WS_THICKFRAME, WS_BORDER | WS_THICKFRAME, WS_CAPTION | WS_THICKFRAME, WS_CAPTION | WS_SYSMENU, WS_OVERLAPPEDWINDOW, WS_VSCROLL | WS_BORDER, WS_VSCROLL | WS_CAPTION };
    static const DWORD ex[] = { 0, WS_EX_CLIENTEDGE, WS_EX_STATICEDGE }; int v6, i, k, f, x; HWND p;
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    for (v6 = 0; v6 < 2; v6++) { if (v6) six();
        for (i = 0; i < 17; i++) for (k = 0; k < 3; k++) for (f = 0; f < 11; f++) for (x = 0; x < 3; x++) { RECT r = { 0 }, c = { 0 }; HWND h; if (x && (i > 11 || i == 5 || (i + k + f) % 3)) continue;
            h = CreateWindowExW(ex[x], cls[i].c, L"hello", kind[k] | fr[f] | cls[i].s, 30, 40, 300, 200, kind[k] == WS_CHILD ? p : 0, kind[k] == WS_CHILD ? (HMENU)7 : 0, 0, 0);
            GetWindowRect(h, &r); GetClientRect(h, &c); printf("%d %ls_%lx k%d f%08lx x%lx made %d %08lx %08lx %ldx%ld client %ldx%ld", v6 + 5, cls[i].c, cls[i].s, k, fr[f], ex[x], h != 0, GetWindowLongW(h, GWL_STYLE), GetWindowLongW(h, GWL_EXSTYLE), r.right - r.left, r.bottom - r.top, c.right, c.bottom);
            if (i == 0 || i == 1) { RECT q = { 0 }; SendMessageW(h, EM_GETRECT, 0, (LPARAM)&q); printf(" fmt %ld,%ld,%ld,%ld", q.left, q.top, q.right, q.bottom); }
            if (i >= 6 && i <= 12) { COMBOBOXINFO b = { sizeof b }; GetComboBoxInfo(h, &b); printf(" item %ld,%ld,%ld,%ld btn %ld,%ld,%ld,%ld kids %d%d", b.rcItem.left, b.rcItem.top, b.rcItem.right, b.rcItem.bottom, b.rcButton.left, b.rcButton.top, b.rcButton.right, b.rcButton.bottom, b.hwndItem != 0, b.hwndList != 0); }
            printf("\n"); if (h) DestroyWindow(h); }
        /* 看得见的、没有父窗口的 */
        for (i = 0; i < 11; i++) for (k = 0; k < 2; k++) { static const struct { const WCHAR *c; DWORD s; } seen[] = { { L"EDIT", 0 }, { L"EDIT", ES_MULTILINE | WS_VSCROLL }, { L"BUTTON", 0 }, { L"LISTBOX", 0 }, { L"STATIC", 0 }, { L"#32770", 0 }, { L"SCROLLBAR", 0 }, { L"COMBOBOX", 0 }, { L"COMBOBOX", CBS_SIMPLE }, { L"COMBOBOX", CBS_DROPDOWN }, { L"COMBOBOX", CBS_DROPDOWNLIST } };
            RECT r = { 0 }; HWND h = CreateWindowExW(0, seen[i].c, L"hello", (k ? WS_POPUP : WS_OVERLAPPEDWINDOW) | WS_VISIBLE | seen[i].s, 80, 90, 300, 200, 0, 0, 0, 0);
            GetWindowRect(h, &r); printf("%d seen %ls_%lx k%d made %d visible %d %08lx %08lx %ldx%ld\n", v6 + 5, seen[i].c, seen[i].s, k, h != 0, IsWindowVisible(h), GetWindowLongW(h, GWL_STYLE), GetWindowLongW(h, GWL_EXSTYLE), r.right - r.left, r.bottom - r.top); if (h) DestroyWindow(h); }
        fflush(stdout); }
    return 0;
}
