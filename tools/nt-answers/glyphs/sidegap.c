// SPDX-License-Identifier: MIT
/* 接 edit/margin。文档 EM_SETMARGINS、WM_SETFONT、GetTextCharsetInfo、GetFontData，
 * OpenType hhea。只问全字体最小左右边距两个公开度量，和控件设置字体、恢复默认时的留白比。
 * 不显示窗口。库 -lgdi32 -luser32。 */
#include <windows.h>
#include <stdio.h>

static const char *const families[] = {
    "Courier New", "SimSun", "MS Gothic", "Consolas", "Verdana", "Georgia",
    "Arial", "MS PGothic", "Segoe UI", "Tahoma", "Microsoft Sans Serif"
};

static int ask(HWND parent, const char *family, int size, BYTE charset, BOOL wide)
{
    TEXTMETRICW tm;
    SIZE extent;
    FONTSIGNATURE fs;
    char face[128];
    BYTE sides[4];
    DWORD reset, assigned;
    int cs, ok = 0;
    HFONT font = CreateFontA(-size, 0, 0, 0, 400, 0, 0, 0, charset, 0, 0, NONANTIALIASED_QUALITY, 0, family);
    HWND edit = wide ? CreateWindowW(L"EDIT", L"", WS_CHILD, 0, 0, 10000, 80, parent, NULL, NULL, NULL)
                     : CreateWindowA("EDIT", "", WS_CHILD, 0, 0, 10000, 80, parent, NULL, NULL, NULL);
    HDC dc = edit ? GetDC(edit) : NULL;
    HGDIOBJ old = dc && font ? SelectObject(dc, font) : NULL;
    if (!old || !GetTextMetricsW(dc, &tm) || !GetTextFaceA(dc, sizeof face, face) ||
        !GetTextExtentPoint32W(dc, L"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ", 52, &extent)) goto done;
    cs = GetTextCharsetInfo(dc, &fs, 0);
    printf("%s %d cs%u %c -> %s cs%d tm%u ave%ld abc%ld", family, size, charset, wide ? 'W' : 'A',
           face, cs, tm.tmCharSet, tm.tmAveCharWidth, extent.cx);
    if (GetFontData(dc, 0x61656868, 12, sides, sizeof sides) == sizeof sides)
        printf(" sides%d,%d", (SHORT)(sides[0]*256 + sides[1]), (SHORT)(sides[2]*256 + sides[3]));
    else printf(" sides-");
    SelectObject(dc, old);
    old = NULL;
    ReleaseDC(edit, dc);
    dc = NULL;
    SendMessageW(edit, WM_SETFONT, (WPARAM)font, 0);
    assigned = SendMessageW(edit, EM_GETMARGINS, 0, 0);
    SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(5, 6));
    SendMessageW(edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(EC_USEFONTINFO, EC_USEFONTINFO));
    reset = SendMessageW(edit, EM_GETMARGINS, 0, 0);
    printf(" set%u,%u reset%u,%u\n", LOWORD(assigned), HIWORD(assigned), LOWORD(reset), HIWORD(reset));
    ok = 1;
done:
    if (old) SelectObject(dc, old);
    if (dc) ReleaseDC(edit, dc);
    if (edit) DestroyWindow(edit);
    if (font) DeleteObject(font);
    return ok;
}

int main(void)
{
    static const int sizes[] = {13, 24, 96, 2048};
    static const BYTE charsets[] = {DEFAULT_CHARSET, ANSI_CHARSET, SHIFTJIS_CHARSET, GB2312_CHARSET};
    HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 1, 1, NULL, NULL, NULL, NULL);
    unsigned i, j, k;
    int bad = 0;
    if (!parent) return 1;
    for (i = 0; i < ARRAYSIZE(families); ++i)
        for (j = 0; j < ARRAYSIZE(sizes); ++j)
            for (k = 0; k < ARRAYSIZE(charsets); ++k)
            {
                bad += !ask(parent, families[i], sizes[j], charsets[k], TRUE);
                if (sizes[j] == 24) bad += !ask(parent, families[i], sizes[j], charsets[k], FALSE);
            }
    DestroyWindow(parent);
    return bad != 0;
}
