// SPDX-License-Identifier: MIT
/* 据微软 EM_SCROLLCARET、EM_POSFROMCHAR、EM_CHARFROMPOS 和 WM_PRINTCLIENT，
 * 接 edit/scrollmargin。长行中跳过 32767 和 65535 像素，再往回跳，
 * 对照插入符、反查命中、选区和内存位图。库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { width = 160, height = 48, columns = 10000 };

/* 不读屏。只问第一行有无字，选区底色有没有画在插入符旁边。 */
static int paint(HWND e, int x, int reverse)
{
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO info = { .bmiHeader = { .biSize = sizeof(BITMAPINFOHEADER), .biWidth = width,
        .biHeight = -height, .biPlanes = 1, .biBitCount = 32, .biCompression = BI_RGB } };
    DWORD *pixels = NULL;
    if (!dc) return 0;
    HBITMAP bm = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&pixels, NULL, 0);
    if (!bm) { DeleteDC(dc); return 0; }
    HGDIOBJ old = SelectObject(dc, bm);
    if (!old) { DeleteObject(bm); DeleteDC(dc); return 0; }
    PatBlt(dc, 0, 0, width, height, WHITENESS);
    SendMessageW(e, WM_PRINTCLIENT, (WPARAM)dc, PRF_CLIENT);
    GdiFlush();
    COLORREF c = GetSysColor(COLOR_HIGHLIGHT);
    DWORD selection = RGB(GetBValue(c), GetGValue(c), GetRValue(c));
    int ink = 0, marked = 0, left = reverse ? x : x - 16;
    for (int y = 0; y < 16; ++y)
    for (int i = 0; i < width; ++i) {
        DWORD color = pixels[y * width + i] & 0xffffff;
        if (color != (pixels[0] & 0xffffff)) ink = 1;
        if (i >= left && i < left + 16 && color == selection) marked = 1;
    }
    printf(" ink%d mark%d", ink, marked);
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    return 1;
}

static int observe(HWND e, int version, int multi, int k, const char *op, int draw)
{
    DWORD start, end;
    POINT pt;
    if (!GetCaretPos(&pt)) return 0;
    SendMessageW(e, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    int left = (short)SendMessageW(e, EM_POSFROMCHAR, 0, 0);
    int hit = -1;
    if (pt.x >= 0 && pt.x < width && pt.y >= 0 && pt.y < height)
        hit = LOWORD(SendMessageW(e, EM_CHARFROMPOS, 0, MAKELPARAM(pt.x, pt.y)));
    printf("Far/v%d_%d_%d_%s sel%lu,%lu left%d caret%ld,%ld hit%d",
           version, multi, k, op, start, end, left, pt.x, pt.y, hit);
    if (draw && !paint(e, pt.x, draw < 0)) return 0;
    puts("");
    return 1;
}

static int run(HWND parent, HFONT font, int version)
{
    static WCHAR text[2 * columns + 3];
    static const int stops[] = { 4095, 4096, 5000, 8192, 9000 };
    for (int i = 0; i < columns; ++i) text[i] = text[columns + 2 + i] = 'M';
    for (int multi = 0; multi <= 1; ++multi) {
        DWORD style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL;
        if (multi) style |= ES_MULTILINE | ES_AUTOVSCROLL;
        text[columns] = multi ? '\r' : 0;
        text[columns + 1] = '\n';
        HWND e = CreateWindowW(L"EDIT", L"", style, 0, 0, width, height, parent, NULL, NULL, NULL);
        if (!e) return 1;
        SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
        SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
        if (!SetWindowTextW(e, text) || GetWindowTextLengthW(e) != (multi ? 2 * columns + 2 : columns)) return 1;
        SetFocus(e);
        if (GetFocus() != e) return 1;
        for (unsigned i = 0; i < sizeof(stops) / sizeof(stops[0]); ++i) {
            int k = stops[i];
            SendMessageW(e, EM_SETSEL, k, k);
            if (!observe(e, version, multi, k, "sel", 0)) return 1;
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            if (!observe(e, version, multi, k, "show", 1)) return 1;
            SendMessageW(e, EM_SETSEL, k - 2, k);
            if (!observe(e, version, multi, k, "mark", 1)) return 1;
            SendMessageW(e, EM_SETSEL, k, k - 2);
            if (!observe(e, version, multi, k, "reverse", -1)) return 1;
            SendMessageW(e, EM_SETSEL, 0, 0);
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            if (!observe(e, version, multi, k, "back", 0)) return 1;
            if (multi) {
                SendMessageW(e, EM_SETSEL, k, k);
                SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1);
                if (!observe(e, version, multi, k, "down", 0)) return 1;
                SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
                if (!observe(e, version, multi, k, "up", 0)) return 1;
                SendMessageW(e, WM_KEYDOWN, VK_HOME, 1);
                if (!observe(e, version, multi, k, "home", 0)) return 1;
                SendMessageW(e, EM_SETSEL, k, k);
                SendMessageW(e, WM_KEYDOWN, VK_NEXT, 1);
                if (!observe(e, version, multi, k, "next", 0)) return 1;
                SendMessageW(e, WM_KEYDOWN, VK_PRIOR, 1);
                if (!observe(e, version, multi, k, "prior", 0)) return 1;
                SendMessageW(e, WM_KEYDOWN, VK_HOME, 1);
            }
        }
        if (multi) {
            /* 行也能离开屏幕几万点。先跳到下面再选已经滚到上面的行。 */
            for (int i = 0; i < 4100; ++i) {
                text[4 * i] = text[4 * i + 1] = 'a';
                text[4 * i + 2] = '\r';
                text[4 * i + 3] = '\n';
            }
            text[4 * 4100] = 0;
            if (!SetWindowTextW(e, text)) return 1;
            SendMessageW(e, EM_SETSEL, 4 * 4096 + 1, 4 * 4096 + 1);
            if (!observe(e, version, multi, 4096, "below", 0)) return 1;
            SendMessageW(e, EM_SCROLLCARET, 0, 0);
            if (!observe(e, version, multi, 4096, "visible", 0)) return 1;
            SendMessageW(e, EM_SETSEL, 4 * 4093 + 1, 4 * 4093 + 1);
            SendMessageW(e, WM_KEYDOWN, VK_END, 1);
            if (!observe(e, version, multi, 4093, "end", 0)) return 1;
            SendMessageW(e, EM_SETSEL, 5, 5);
            SendMessageW(e, WM_KEYDOWN, VK_HOME, 1);
            if (!observe(e, version, multi, 1, "above", 0)) return 1;
        }
        if (!DestroyWindow(e)) return 1;
    }
    return 0;
}

/* 真机 scrollmargin 的 kind1、kind2 在零边距时各差一格。用同一个编辑框
 * 逐点改宽，分别从头往右跳、往左跳，问整格取舍和边框有没有关系。 */
static int steps(HWND parent, int version)
{
    static const int stops[] = { 15, 5, 30, 10 };
    static const int sizes[] = { 11, 13, 16 };
    for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        HFONT f = CreateFontW(-sizes[i], 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                              NONANTIALIASED_QUALITY, 0, L"Courier New");
        if (!f) return 1;
        for (int edge = 0; edge < 2; ++edge) {
            HWND e = CreateWindowExW(edge ? WS_EX_CLIENTEDGE : 0, L"EDIT", L"",
                                    WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOHSCROLL,
                                    0, 0, width, height, parent, NULL, NULL, NULL);
            if (!e) return 1;
            SendMessageW(e, WM_SETFONT, (WPARAM)f, 0);
            SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
            if (!SetWindowTextW(e, L"abcdefghij klmn opqr stuv and a long line")) return 1;
            SetFocus(e);
            if (GetFocus() != e) return 1;
            for (int w = 48; w <= 84; ++w) {
                RECT r;
                SendMessageW(e, EM_SETSEL, 0, 0);
                SendMessageW(e, EM_SCROLLCARET, 0, 0);
                if (!MoveWindow(e, 0, 0, w, height, FALSE)) return 1;
                SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r);
                int unit = (short)SendMessageW(e, EM_POSFROMCHAR, 1, 0) -
                           (short)SendMessageW(e, EM_POSFROMCHAR, 0, 0);
                printf("Step/v%d_%d_%d_%d unit%d rect%ld,%ld", version, sizes[i], edge, w, unit, r.left, r.right);
                for (unsigned j = 0; j < sizeof(stops) / sizeof(stops[0]); ++j) {
                    POINT pt;
                    SendMessageW(e, EM_SETSEL, stops[j], stops[j]);
                    SendMessageW(e, EM_SCROLLCARET, 0, 0);
                    if (!GetCaretPos(&pt)) return 1;
                    printf(" %d:%d,%ld", stops[j], (short)SendMessageW(e, EM_POSFROMCHAR, 0, 0), pt.x);
                }
                puts("");
            }
            if (!DestroyWindow(e)) return 1;
        }
        DeleteObject(f);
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
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"efc", 0, path)) return 0;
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

int main(int argc, char **argv)
{
    HWND p = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE, 0, 0, 240, 200, NULL, NULL, NULL, NULL);
    if (!p) return 1;
    if (argc == 2 && !strcmp(argv[1], "steps"))
        return steps(p, 5) || !six() || steps(p, 6) || !DestroyWindow(p);
    if (argc != 1) return 2;
    HFONT f = CreateFontW(-13, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                          NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!f || run(p, f, 5) || !six() || run(p, f, 6)) return 1;
    DeleteObject(f);
    return !DestroyWindow(p);
}
