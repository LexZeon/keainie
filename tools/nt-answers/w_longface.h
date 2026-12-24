/* SPDX-License-Identifier: MIT
 * 名字有 32 个字和更长的字体（LF_FACESIZE 是 32，连结尾的 0）：列出来叫什么、拿截短的和整个的名字找不找得到。
 * 用 Windows 自带的 Bahnschrift（家族名「Bahnschrift SemiLight SemiCondensed」35 个字）问。
 * window.c 在 main 前包含这个文件，调 probe_longface()。 */
static int lf_count;
static WCHAR lf_first[40], lf_full[80];
static int CALLBACK lf_each(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM p)
{
    (void)tm; (void)type; (void)p;
    if (!lf_count++) { memcpy(lf_first, lf->lfFaceName, 64); lf_first[32] = 0; lstrcpynW(lf_full, ((const ENUMLOGFONTEXW *)lf)->elfFullName, 64); }
    return 1;
}

static void probe_longface(void)
{
    static const struct { const char *name; const WCHAR *face; } asks[] = {
        {"cut", L"Bahnschrift SemiLight SemiConde"},          /* 31 个字，列表里就是这个 */
        {"cut32", L"Bahnschrift SemiLight SemiConden"},       /* 32 个字，放不下结尾的 0 */
        {"shorter", L"Bahnschrift SemiLight SemiCond"},       /* 30 个字 */
        {"other_case", L"BAHNSCHRIFT SEMILIGHT SEMICONDE"},
        {"plain", L"Bahnschrift"}};
    HDC dc = CreateCompatibleDC(NULL);
    unsigned i;
    for (i = 0; i < sizeof asks / sizeof *asks; i++) {
        LOGFONTW lf;
        WCHAR face[80] = L"";
        HFONT font, old;
        int len;
        memset(&lf, 0, sizeof lf);
        memcpy(lf.lfFaceName, asks[i].face, min(32, lstrlenW(asks[i].face) + 1) * sizeof(WCHAR));
        lf.lfCharSet = DEFAULT_CHARSET; lf.lfHeight = -20;
        lf_count = 0; lf_first[0] = lf_full[0] = 0;
        EnumFontFamiliesExW(dc, &lf, lf_each, 0, 0);
        font = CreateFontIndirectW(&lf); old = SelectObject(dc, font);
        len = GetTextFaceW(dc, 80, face);
        printf("Window/longface_%s\tlisted=%d first=%ls full=%ls | made=%d %ls\n", asks[i].name, lf_count > 0, lf_first, lf_full, len, face);
        SelectObject(dc, old); DeleteObject(font);
    }
    { /* CreateFontW 给整个的名字（它自己截） */
        WCHAR face[80] = L"";
        HFONT font = CreateFontW(-20, 0, 0, 0, 0, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Bahnschrift SemiLight SemiCondensed"), old = SelectObject(dc, font);
        int len = GetTextFaceW(dc, 80, face);
        printf("Window/longface_create_full\t%d made=%d %ls\n", font != NULL, len, face);
        SelectObject(dc, old); DeleteObject(font);
    }
    DeleteDC(dc);
}
