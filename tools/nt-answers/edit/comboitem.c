// SPDX-License-Identifier: MIT
/* 下拉框里头各块在哪（GetComboBoxInfo）、扩展样式留下什么。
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
    static const DWORD st[] = { 0, 1, 2, 3, 0x12, 0x13, 0x23, 0x213, 0x43 }, ex[] = { 0, WS_EX_RIGHT, WS_EX_LEFTSCROLLBAR, WS_EX_LAYOUTRTL, WS_EX_CLIENTEDGE }; static const int wd[][2] = { { 300, 200 }, { 100, 60 }, { 30, 20 }, { 10, 10 }, { 0, 0 } }; int v6, s, x, w, f; HWND p, h;
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    for (v6 = 0; v6 < 2; v6++) { if (v6) six();
        for (s = 0; s < 9; s++) for (x = 0; x < 5; x++) for (w = 0; w < 5; w++) for (f = 0; f < 2; f++) { COMBOBOXINFO b = { sizeof b }; RECT r, e = { 0 }; HFONT o = CreateFontA(-24, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, "Arial");
            if ((x || f) && w > 1) continue;
            h = CreateWindowExW(ex[x], L"COMBOBOX", L"hello", WS_CHILD | st[s], 30, 40, wd[w][0], wd[w][1], p, (HMENU)7, 0, 0); if (f) SendMessageW(h, WM_SETFONT, (WPARAM)o, 0);
            GetClientRect(h, &r); GetComboBoxInfo(h, &b); if (b.hwndItem) { GetWindowRect(b.hwndItem, &e); MapWindowPoints(0, h, (POINT *)&e, 2); }
            printf("%d s%lx x%lx w%d f%d client %ldx%ld item %ld,%ld,%ld,%ld btn %ld,%ld,%ld,%ld state %lx combo %d itemwnd %s list %d edit %ld,%ld,%ld,%ld h %ld,%ld style %08lx\n", v6 + 5, st[s], ex[x], w, f, r.right, r.bottom, b.rcItem.left, b.rcItem.top, b.rcItem.right, b.rcItem.bottom, b.rcButton.left, b.rcButton.top, b.rcButton.right, b.rcButton.bottom, b.stateButton, b.hwndCombo == h, !b.hwndItem ? "0" : b.hwndItem == h ? "self" : "other", b.hwndList != 0, e.left, e.top, e.right, e.bottom, (long)SendMessageW(h, CB_GETITEMHEIGHT, -1, 0), (long)SendMessageW(h, CB_GETITEMHEIGHT, 0, 0), GetWindowLongW(h, GWL_STYLE));
            DestroyWindow(h); DeleteObject(o); } fflush(stdout); }
    return 0;
}
