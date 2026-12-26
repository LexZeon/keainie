// SPDX-License-Identifier: MIT
/* 下拉框的高、CB_GETITEMHEIGHT、CB_SETITEMHEIGHT、WM_MEASUREITEM。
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
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_MEASUREITEM) { MEASUREITEMSTRUCT *s = (void *)l; printf("[measure %d %u]", (int)s->itemID, s->itemHeight); if ((int)s->itemID == -1) s->itemHeight = 25; return TRUE; } return DefWindowProcW(h, m, w, l); }
int main(void)
{
    static const DWORD st[] = { 1, 2, 3, 0x12, 0x13, 0x23, 0x213 }; static const int hs[] = { 0, 5, 16, 18, 30, 60, 32768 }; int v6, s, i; HWND p, h; WNDCLASSW c = { 0 };
    c.lpfnWndProc = proc; c.lpszClassName = L"cbh"; RegisterClassW(&c); p = CreateWindowW(L"cbh", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    for (v6 = 0; v6 < 2; v6++) { if (v6) six();
        for (s = 0; s < 7; s++) { RECT r; HFONT o = CreateFontA(-24, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, "Arial"); printf("%d s%lx ", v6 + 5, st[s]); h = CreateWindowExW(0, L"COMBOBOX", L"hello", WS_CHILD | st[s], 30, 40, 300, 200, p, (HMENU)7, 0, 0); GetWindowRect(h, &r);
            printf(" new %d,%d h%ld", (int)SendMessageW(h, CB_GETITEMHEIGHT, -1, 0), (int)SendMessageW(h, CB_GETITEMHEIGHT, 0, 0), r.bottom - r.top); SendMessageW(h, WM_SETFONT, (WPARAM)o, 0); GetWindowRect(h, &r); printf(" font %d,%d h%ld", (int)SendMessageW(h, CB_GETITEMHEIGHT, -1, 0), (int)SendMessageW(h, CB_GETITEMHEIGHT, 0, 0), r.bottom - r.top);
            for (i = 0; i < 7; i++) { int a = SendMessageW(h, CB_SETITEMHEIGHT, -1, hs[i]); GetWindowRect(h, &r); printf(" set%d=%d %d h%ld", hs[i], a, (int)SendMessageW(h, CB_GETITEMHEIGHT, -1, 0), r.bottom - r.top); }
            for (i = 1; i < 7; i++) { int a = SendMessageW(h, CB_SETITEMHEIGHT, 0, hs[i]); printf(" item%d=%d %d", hs[i], a, (int)SendMessageW(h, CB_GETITEMHEIGHT, 0, 0)); } printf("\n"); DestroyWindow(h); DeleteObject(o); } fflush(stdout); }
    return 0;
}
