// SPDX-License-Identifier: MIT
/* 父窗口藏着、自己藏着时滚不滚；显示出来以后补不补滚；换字体、改大小以后
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
/* 换成第 6 版公共控件（写在清单里的那种） */
static BOOL six(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char dir[MAX_PATH], path[MAX_PATH]; FILE *f; ACTCTXA c = { .cbSize = sizeof c }; HANDLE k; ULONG_PTR cookie; HMODULE m; void (WINAPI *init)(void);
    DWORD len = GetTempPathA(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameA(dir, "hch", 0, path)) return FALSE;
    if (!(f = fopen(path, "wb"))) { DeleteFileA(path); return FALSE; }
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path);
    if (k == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = ActivateActCtx(k, &cookie);
    ReleaseActCtx(k);
    if (!ok) return FALSE;
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControls"); if (!init) return FALSE;
    init(); return TRUE;
}
static HWND p; static HFONT f;
static void at(HWND e, const char *w) { DWORD x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" %s:%d,%d,%d", w, (short)LOWORD(x), (short)HIWORD(x), (int)SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0)); }
static void body(const char *v, int margins)
{
    static const struct { const char *n; DWORD s; } al[] = { { "single_auto", ES_AUTOHSCROLL }, { "multi", ES_MULTILINE | ES_AUTOVSCROLL }, { "multi_auto", ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL } }; int i, h; HWND e;
    for (i = 0; i < 3; i++) for (h = 0; h < 4; h++) {
        ShowWindow(p, h & 1 ? SW_HIDE : SW_SHOW); e = CreateWindowW(L"EDIT", L"", WS_CHILD | (h & 2 ? 0 : WS_VISIBLE) | al[i].s, 10, 10, 60, 50, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0);
        /* 真机 edit/margin 的 -13 cs1 W，单行框左右各 2、1。另跑这一卷把字体侧距的差别分开。 */
        if (margins && !i) SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELONG(2, 1));
        SetWindowTextW(e, al[i].s & 4 ? L"abcdefghij klmn opqr stuv\r\n1\r\n2\r\n3\r\n4\r\n5 and a long line at the end" : L"abcdefghij klmn opqr stuv and a long line"); printf("%s %s parent_hidden%d hidden%d", v, al[i].n, h & 1, h >> 1);
        SendMessageW(e, EM_SETSEL, 14, 14); at(e, "sel"); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "scroll"); SendMessageW(e, EM_SETSEL, 40, 40); SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"new words"); at(e, "replace"); SendMessageW(e, EM_SETSEL, 200, 200); SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"\r\nnew line"); at(e, "append"); SendMessageW(e, WM_CHAR, 'x', 1); at(e, "type"); SendMessageW(e, EM_LINESCROLL, 1, 1); at(e, "linescroll"); SendMessageW(e, WM_VSCROLL, SB_BOTTOM, 0); at(e, "bottom"); SendMessageW(e, EM_SETSEL, 0, 0); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "home"); SendMessageW(e, EM_SETSEL, 200, 200); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "end");
        ShowWindow(p, SW_SHOW); at(e, "pshow"); ShowWindow(e, SW_SHOW); at(e, "show"); SetFocus(e); at(e, "focus"); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "scroll"); MoveWindow(e, 10, 10, 100, 60, 1); at(e, "move"); SetFocus(0);
        printf("\n"); fflush(stdout); DestroyWindow(e); }
}
/* 接真机 single_auto 的 type。在再次选字之前直接显示，分别问当时能点到哪个字、
 * 末尾的字画出来没有。按微软 WM_CHAR、EN_UPDATE、EN_CHANGE，在通知里再动窗口。 */
static HWND edit;
static int active, pending;

static int origin(HWND e)
{
    return (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 0, 0));
}

static LRESULT CALLBACK parent(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    if (active && msg == WM_COMMAND && (HWND)l == edit &&
        (HIWORD(w) == EN_UPDATE || HIWORD(w) == EN_CHANGE)) {
        int action = pending;
        pending = 0;
        printf(" %c%d", HIWORD(w) == EN_UPDATE ? 'U' : 'C', origin(edit));
        switch (action) {
        case 1: ShowWindow(h, SW_SHOWNA); ShowWindow(edit, SW_SHOWNA); break;
        case 2: ShowWindow(edit, SW_HIDE); break;
        case 3: SendMessageW(edit, EM_SCROLLCARET, 0, 0); break;
        case 4: SendMessageW(edit, WM_CHAR, 'Y', 1); break;
        case 5: DestroyWindow(edit); break;
        }
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

/* 只画在白底内存位图里，前面全是空格。 */
static int ink(HWND e)
{
    BITMAPINFO info = { .bmiHeader = { .biSize = sizeof(BITMAPINFOHEADER),
        .biWidth = 60, .biHeight = -32, .biPlanes = 1, .biBitCount = 32, .biCompression = BI_RGB } };
    HDC dc = CreateCompatibleDC(NULL);
    void *bits = NULL;
    if (!dc) return -1;
    HBITMAP bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    if (!bmp) { DeleteDC(dc); return -1; }
    HGDIOBJ old = SelectObject(dc, bmp);
    int black = -1;
    if (bits && old) {
        memset(bits, 255, 60 * 32 * sizeof(DWORD));
        SetTextColor(dc, RGB(0, 0, 0));
        SendMessageW(e, WM_PRINTCLIENT, (WPARAM)dc, PRF_CLIENT);
        GdiFlush();
        black = 0;
        for (int i = 0; i < 60 * 32; ++i)
            if (!(((DWORD *)bits)[i] & 0xffffff)) ++black;
        SelectObject(dc, old);
    }
    DeleteObject(bmp);
    DeleteDC(dc);
    return black;
}

static int steps(int version, int hidden, int action)
{
    static const WCHAR spaces[] = L"                    ";
    WCHAR text[32] = {0};
    DWORD start = 0, end = 0;
    ShowWindow(p, hidden & 1 ? SW_HIDE : SW_SHOWNA);
    edit = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_AUTOHSCROLL | (hidden & 2 ? 0 : WS_VISIBLE),
                         10, 10, 60, 32, p, (HMENU)7, NULL, NULL);
    if (!edit) return 0;
    SendMessageW(edit, WM_SETFONT, (WPARAM)f, 0);
    SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELONG(2, 1));
    SendMessageW(edit, EM_REPLACESEL, FALSE, (LPARAM)spaces);
    /* 另两组在打字前先要焦点，或选中末尾五格。 */
    if (action == 6) SetFocus(edit);
    if (action == 7) SendMessageW(edit, EM_SETSEL, 15, 20);
    printf("HiddenChar/v%d_%d_%d focus%d before%d", version, hidden, action, GetFocus() == edit, origin(edit));
    fflush(stdout);
    pending = action;
    active = 1;
    SendMessageW(edit, WM_CHAR, 'X', 1);
    active = 0;
    if (!IsWindow(edit)) {
        puts(" gone");
        return action == 5;
    }
    SendMessageW(edit, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    int len = GetWindowTextW(edit, text, ARRAYSIZE(text));
    printf(" type%d n%d sel%lu-%lu", origin(edit), len, start, end);
    ShowWindow(p, SW_SHOWNA);
    ShowWindow(edit, SW_SHOWNA);
    int first = ink(edit);
    printf(" show%d hit%d ink%d", origin(edit),
           LOWORD(SendMessageW(edit, EM_CHARFROMPOS, 0, MAKELPARAM(10, 5))), first);
    SendMessageW(edit, EM_SCROLLCARET, 0, 0);
    int last = ink(edit);
    printf(" scroll%d hit%d ink%d", origin(edit),
           LOWORD(SendMessageW(edit, EM_CHARFROMPOS, 0, MAKELPARAM(10, 5))), last);
    SendMessageW(edit, EM_UNDO, 0, 0);
    int prefix = action == 7 ? 15 : 20;
    printf(" undo%d text%d\n", GetWindowTextLengthW(edit),
           !wcsncmp(text, spaces, prefix) && !wcscmp(text + prefix, action == 4 ? L"XY" : L"X"));
    DestroyWindow(edit);
    return first >= 0 && last >= 0;
}

int main(int argc, char **argv)
{
    int margins = argc == 2 && !strcmp(argv[1], "margins");
    int probe = argc == 2 && !strcmp(argv[1], "steps");
    WNDCLASSW c = { .lpfnWndProc = parent, .lpszClassName = L"HiddenChar", .hInstance = GetModuleHandleW(NULL) };
    if (probe && !RegisterClassW(&c)) return 1;
    p = CreateWindowW(probe ? c.lpszClassName : L"#32770", L"r", WS_POPUP, 0, 0, 500, 400, 0, 0, c.hInstance, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!p || !f) return 1;
    for (int v = 5; v <= 6; ++v) {
        if (v == 6 && !six()) return 2;
        if (!probe) body(v == 5 ? "v5" : "v6", margins);
        else for (int h = 0; h < 4; ++h)
            for (int a = 0; a < 8; ++a)
                if (!steps(v, h, a)) return 3;
    }
    DestroyWindow(p);
    DeleteObject(f);
    return 0;
}
