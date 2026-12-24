/* SPDX-License-Identifier: MIT
 * 图形字体（文档「LOGFONTW」的 lfCharSet、SYMBOL_CHARSET，「DrawFrameControl」说的那些窗口上的小图形）：Marlett、Wingdings、Webdings、
 * Symbol 按名字要不要得到、换了 lfCharSet 还是不是它、列出来几行、字母和 0xF000 往后那一段是不是同一个字形，
 * Marlett 的每个字母画在哪一块（程序拿它画下拉箭头、最大化、关闭、勾）。window.c 在 main 前包含这个文件，调 probe_marlett()。 */
#ifndef W_MARLETT_ROW
#define W_MARLETT_ROW
static void marlett_row(const char *name, const char *fmt, ...)
{
    va_list v; va_start(v, fmt); printf("Window/marlett_%s\t", name); vprintf(fmt, v); printf("\n"); va_end(v);
}
#endif
static HFONT marlett_font(const WCHAR *face, int height, BYTE charset)
{
    LOGFONTW lf = {0};
    lf.lfHeight = height; lf.lfCharSet = charset; lf.lfQuality = NONANTIALIASED_QUALITY; lf.lfWeight = 400;
    lstrcpynW(lf.lfFaceName, face, LF_FACESIZE);
    return CreateFontIndirectW(&lf);
}
struct marlett_seen { char text[400]; int n; };
static int CALLBACK marlett_each(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM to)
{
    struct marlett_seen *s = (struct marlett_seen *)to; int k = (int)strlen(s->text);
    if (s->n++ < 6)
        snprintf(s->text + k, sizeof s->text - k, " %ls/%ls/%ls cs%d t%lu pf%x", lf->lfFaceName, ((const ENUMLOGFONTEXW *)lf)->elfStyle,
                 ((const ENUMLOGFONTEXW *)lf)->elfScript, tm->tmCharSet, type, tm->tmPitchAndFamily);
    return 1;
}
static void probe_marlett(void)
{
    static const WCHAR *const faces[] = {L"Marlett", L"Wingdings", L"Webdings", L"Symbol", L"KeainieNoSuchFont"};
    static const char *const names[] = {"marlett", "wingdings", "webdings", "symbol", "missing"};
    static const BYTE sets[] = {DEFAULT_CHARSET, ANSI_CHARSET, SYMBOL_CHARSET, SHIFTJIS_CHARSET};
    static const char marks[] = "0123456789abcdefghijklmnopqrstuvwxyz";
    HDC dc = CreateCompatibleDC(NULL); BITMAPINFO info = {0}; DWORD *bits = NULL; HBITMAP dib; char name[64]; int i, k;
    info.bmiHeader.biSize = sizeof info.bmiHeader; info.bmiHeader.biWidth = 96; info.bmiHeader.biHeight = -96;
    info.bmiHeader.biPlanes = 1; info.bmiHeader.biBitCount = 32;
    dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    SelectObject(dc, dib);
    for (i = 0; i < 5; i++) {
        struct marlett_seen seen = {{0}, 0}; LOGFONTW lf = {0};
        for (k = 0; k < 4; k++) {
            HFONT font = marlett_font(faces[i], -32, sets[k]); HGDIOBJ old = SelectObject(dc, font);
            WCHAR face[LF_FACESIZE] = {0}; TEXTMETRICW tm = {0};
            GetTextFaceW(dc, LF_FACESIZE, face); GetTextMetricsW(dc, &tm);
            snprintf(name, sizeof name, "%s_cs%d", names[i], sets[k]);
            /* 没有这个名字的换成哪个字体，两边装的不一样，只看字符集 */
            marlett_row(name, "%ls cs%d", i == 4 ? L"-" : face, tm.tmCharSet);
            SelectObject(dc, old); DeleteObject(font);
        }
        lf.lfCharSet = DEFAULT_CHARSET; lstrcpynW(lf.lfFaceName, faces[i], LF_FACESIZE);
        EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)marlett_each, (LPARAM)&seen, 0);
        snprintf(name, sizeof name, "%s_listed", names[i]);
        marlett_row(name, "%d%s", seen.n, seen.text);
        lf.lfCharSet = SYMBOL_CHARSET; seen.n = 0; seen.text[0] = 0;
        EnumFontFamiliesExW(dc, &lf, (FONTENUMPROCW)marlett_each, (LPARAM)&seen, 0);
        snprintf(name, sizeof name, "%s_listed_symbol", names[i]);
        marlett_row(name, "%d%s", seen.n, seen.text);
    }
    for (i = 0; i < 4; i++) {
        HFONT font = marlett_font(faces[i], -32, DEFAULT_CHARSET); HGDIOBJ old = SelectObject(dc, font);
        WCHAR two[] = {'6', 0xf036, 0x4e2d}; WORD g[3] = {0}; SIZE one = {0}, high = {0};
        GetGlyphIndicesW(dc, two, 3, g, GGI_MARK_NONEXISTING_GLYPHS);
        GetTextExtentPoint32W(dc, two, 1, &one); GetTextExtentPoint32W(dc, two + 1, 1, &high);
        snprintf(name, sizeof name, "%s_private_use", names[i]);
        marlett_row(name, "same=%d missing=%d chinese=%x wide=%d", g[0] == g[1], g[0] == 0xffff, g[2], one.cx == high.cx);
        SelectObject(dc, old); DeleteObject(font);
    }
    for (i = 16; i <= 32; i += 16) {
        HFONT font = marlett_font(L"Marlett", -i, SYMBOL_CHARSET); HGDIOBJ old = SelectObject(dc, font);
        TEXTMETRICW tm = {0}; char wide[200] = {0}; int n = 0;
        GetTextMetricsW(dc, &tm);
        snprintf(name, sizeof name, "metrics_%d", i);
        marlett_row(name, "h%ld a%ld d%ld i%ld e%ld ave%ld max%ld", tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmExternalLeading,
                    tm.tmAveCharWidth, tm.tmMaxCharWidth);
        for (k = 0; marks[k]; k++) {
            WCHAR c = marks[k]; SIZE s = {0}; RECT all = {0, 0, 96, 96}; int x, y, l = 96, t = 96, r = -1, b = -1, ink = 0;
            GetTextExtentPoint32W(dc, &c, 1, &s); n += snprintf(wide + n, sizeof wide - n, "%s%ld", k ? "," : "", s.cx);
            if (i != 32) continue;
            FillRect(dc, &all, GetStockObject(WHITE_BRUSH)); SetBkMode(dc, TRANSPARENT); TextOutW(dc, 32, 32, &c, 1); GdiFlush();
            for (y = 0; y < 96; y++) for (x = 0; x < 96; x++) if (!(bits[y * 96 + x] & 0xff)) {
                ink++; if (x < l) l = x; if (x > r) r = x; if (y < t) t = y; if (y > b) b = y;
            }
            snprintf(name, sizeof name, "ink_%c", marks[k]);
            if (r < 0) marlett_row(name, "empty"); else marlett_row(name, "%d,%d,%d,%d n%d", l - 32, t - 32, r - 31, b - 31, ink);
        }
        snprintf(name, sizeof name, "widths_%d", i);
        marlett_row(name, "%s", wide);
        SelectObject(dc, old); DeleteObject(font);
    }
    DeleteDC(dc); DeleteObject(dib);
}
