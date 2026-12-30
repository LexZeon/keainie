// SPDX-License-Identifier: MIT
/* 接真机 edit/breakproc 的 hebrew_*。按 EM_POSFROMCHAR、EM_CHARFROMPOS、GetCaretPos、
 * GetUpdateRgn，问可见编辑框的行首、左右边界、Home 和换字后的重画。库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>

static int pos(HWND e, int i)
{
    return (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, i, 0));
}

static int run(HWND parent, HFONT font, int version)
{
    static const struct { const char *name; const WCHAR *text; } cases[] = {
        {"latin", L"abc def ghi"},
        {"mixed", L"\x05d0\x05d1\x05d2 \x05d3\x05d4\x05d5\x05d6 \x05d7\x05d8 abc"},
        {"pure", L"\x05d0\x05d1\x05d2"},
        {"marks", L"\x05d1\x05b0\x05d1\x05b0\x05d1\x05b0"},
        {"arabic", L"\x0628\x064e\x0628\x064e \x0628\x064e"},
        {"blank", L"\r\n\x05d0\x05d1\x05d2\r\n\r\nxyz"}
    };
    for (unsigned i = 0; i < sizeof(cases) / sizeof(*cases); ++i)
    for (int mode = 0; mode < 4; ++mode) {
        DWORD style = WS_CHILD | WS_VISIBLE | ES_AUTOVSCROLL | ES_MULTILINE;
        RECT r = {mode == 2 ? 5 : 0, 0, mode == 0 ? 48 : 72, 144};
        if (mode == 3) style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL;
        HWND e = CreateWindowW(L"EDIT", L"", style, 0, 0, 96, 144, parent, NULL, NULL, NULL);
        if (!e) return 1;
        SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
        SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
        if (mode != 3) SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r);
        if (!SetWindowTextW(e, cases[i].text)) return 1;
        SetFocus(e);
        if (GetFocus() != e) return 1;
        SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r);
        printf("Edge/v%d_%s_%d rect=%ld,%ld lines=", version, cases[i].name, mode, r.left, r.right);
        int lines = SendMessageW(e, EM_GETLINECOUNT, 0, 0);
        for (int j = 0; j < lines; ++j) {
            int at = SendMessageW(e, EM_LINEINDEX, j, 0);
            printf("%d:%d,", at, pos(e, at));
        }
        SendMessageW(e, EM_SETSEL, 0, 0);
        POINT caret;
        if (!GetCaretPos(&caret)) return 1;
        printf(" caret=%ld,%ld hit=", caret.x, caret.y);
        for (int j = -1; j <= 1; ++j)
            printf("%x,", (unsigned)SendMessageW(e, EM_CHARFROMPOS, 0, MAKELPARAM(r.left + j, 4)));
        SendMessageW(e, EM_SETSEL, 2, 2);
        SendMessageW(e, WM_KEYDOWN, VK_HOME, 1);
        printf(" home=%x", (unsigned)SendMessageW(e, EM_GETSEL, 0, 0));

        /* 换第一个字。先清除选区留下的重画区，只问这次换字欠的部分。 */
        SendMessageW(e, EM_SETSEL, 0, 1);
        if (!ValidateRect(e, NULL)) return 1;
        SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"\x05d3");
        HRGN changed = CreateRectRgn(0, 0, 0, 0);
        if (!changed || GetUpdateRgn(e, changed, FALSE) == ERROR) return 1;
        printf(" dirty=%d,%d new=%d\n", PtInRegion(changed, r.left, 4),
               PtInRegion(changed, r.left + 12, 4), pos(e, 0));
        DeleteObject(changed);
        if (!DestroyWindow(e)) return 1;
    }
    return 0;
}

static int six(void)
{
    static const char xml[] =
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
        "</dependentAssembly></dependency></assembly>";
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    ACTCTXW ctx = { .cbSize = sizeof(ctx), .lpSource = path };
    ULONG_PTR cookie;
    DWORD len = GetTempPathW(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"ebd", 0, path)) return 0;
    FILE *file = _wfopen(path, L"wb");
    if (!file) { DeleteFileW(path); return 0; }
    fputs(xml, file);
    fclose(file);
    HANDLE handle = CreateActCtxW(&ctx);
    DeleteFileW(path);
    if (handle == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = ActivateActCtx(handle, &cookie);
    ReleaseActCtx(handle);
    return ok && LoadLibraryW(L"comctl32.dll") != NULL;
}

int main(void)
{
    HWND p = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE, 0, 0, 240, 200, NULL, NULL, NULL, NULL);
    HFONT f = CreateFontW(-13, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                          NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!p || !f || run(p, f, 5) || !six() || run(p, f, 6)) return 1;
    DeleteObject(f);
    return !DestroyWindow(p);
}
