/* SPDX-License-Identifier: MIT
 * 程序自己带来的字体（文档「AddFontMemResourceEx」「RemoveFontMemResourceEx」「AddFontResourceExW」「RemoveFontResourceExW」）：
 * 放在内存里的、放在文件里的，加进来几个、列不列得出来、按名字要不要得到、加之前就建好的 HFONT 算不算、拿走以后怎么样、
 * 和装好的字体重名听谁的、坏数据怎么答。字体是自己造的（fontTools，四个字形：A 是一块 800×700 的方块，宽 1000/1000 em；B 宽 400），
 * 家族名 5 个字，要别的名字就在字节里原地改。window.c 在 main 前包含这个文件，调 probe_memfont()。 */
static const DWORD memfont_bytes[] = {
    0x00000100, 0x80000a00, 0x20000300, 0x322f534f, 0x95522b4a, 0x28010000, 0x60000000, 0x70616d63,
    0x5c007500, 0x98010000, 0x3c000000, 0x66796c67, 0x40b84545, 0xe0010000, 0x4e000000, 0x64616568,
    0xd7429b62, 0xac000000, 0x36000000, 0x61656868, 0x5703a606, 0xe4000000, 0x24000000, 0x78746d68,
    0x96006608, 0x88010000, 0x10000000, 0x61636f6c, 0x27003400, 0xd4010000, 0x0a000000, 0x7078616d,
    0x06000600, 0x08010000, 0x20000000, 0x656d616e, 0xf41c7604, 0x30020000, 0x7c000000, 0x74736f70,
    0x24002e00, 0xac020000, 0x2a000000, 0x00000100, 0x00000100, 0x23bdc198, 0xf53c0f5f, 0xe8030300,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x38ff0000, 0xbc028403, 0x06000000, 0x00000200,
    0x00000000, 0x00000100, 0x38ff2003, 0xe8030000, 0x32000000, 0x01008403, 0x00000000, 0x00000000,
    0x00000000, 0x04000000, 0x00000100, 0x04000400, 0x00000100, 0x02000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x19020300, 0x05009001, 0x00000400, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000100, 0x00000000, 0x00000000,
    0x454b0000, 0x40004941, 0x42002000, 0x38ff2003, 0x84030000, 0x00002c01, 0x00000100, 0xf4010000,
    0x0000bc02, 0x00002000, 0x3200f401, 0x0000fa00, 0x6400e803, 0x00009001, 0x02000000, 0x03000000,
    0x14000000, 0x01000300, 0x14000000, 0x28000400, 0x06000000, 0x01000400, 0x20000200, 0xffff4200,
    0x20000000, 0xffff4100, 0xc1ffe1ff, 0x00000100, 0x00000000, 0x0d000000, 0x1a000d00, 0x00002700,
    0x32000100, 0xc2010000, 0x0300bc02, 0x11330000, 0x01321121, 0xfdbc0290, 0x01000044, 0x00006400,
    0xbc028403, 0x00000300, 0x11211133, 0x02200364, 0x0044fdbc, 0x00000100, 0x2c0138ff, 0x03002c01,
    0x11150000, 0x2c011121, 0xfef401c8, 0x0000000c, 0x06000000, 0x03004e00, 0x09040100, 0x0a000100,
    0x03000000, 0x09040100, 0x0e000200, 0x03000a00, 0x09040100, 0x0a000300, 0x03000000, 0x09040100,
    0x0a000400, 0x03000000, 0x09040100, 0x16000500, 0x03001800, 0x09040100, 0x0a000600, 0x4b000000,
    0x6f005100, 0x65006e00, 0x65005200, 0x75006700, 0x61006c00, 0x56007200, 0x72006500, 0x69007300,
    0x6e006f00, 0x31002000, 0x30002e00, 0x00000200, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000400, 0x24000300, 0x00002500,
};
#define MEMFONT_SIZE 728

static void memfont_make(BYTE *to, const char *family)
{
    static const BYTE old[] = {0, 'K', 0, 'Q', 0, 'o', 0, 'n', 0, 'e'};
    int i, k;
    memcpy(to, memfont_bytes, MEMFONT_SIZE);
    for (i = 0; i + 10 <= MEMFONT_SIZE; i++)
        if (!memcmp(to + i, old, 10)) for (k = 0; k < 5; k++) to[i + 2 * k + 1] = (BYTE)family[k];
}

static int memfont_seen;
static int CALLBACK memfont_each(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM p)
{
    (void)tm; (void)type;
    if (!p || !lstrcmpiW(lf->lfFaceName, (const WCHAR *)p)) memfont_seen++;
    return 1;
}

/* 列得出几条：明着要名字、不给名字 */
static void memfont_list(HDC dc, const WCHAR *name, int *named, int *all)
{
    LOGFONTW lf; memset(&lf, 0, sizeof lf); lf.lfCharSet = DEFAULT_CHARSET;
    lstrcpynW(lf.lfFaceName, name, 32); memfont_seen = 0; EnumFontFamiliesExW(dc, &lf, memfont_each, 0, 0); *named = memfont_seen;
    lf.lfFaceName[0] = 0; memfont_seen = 0; EnumFontFamiliesExW(dc, &lf, memfont_each, (LPARAM)name, 0); *all = memfont_seen;
}

static HFONT memfont_font(const WCHAR *name, int weight)
{
    return CreateFontW(-100, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, name);
}

/* 选进 DC 看是谁：名字、A 多宽、B 多宽（GetCharWidth32W 在程序那边留着旧的宽，字体换了也不变，用 GetTextExtentPoint32W） */
static void memfont_who(HDC dc, const char *id, HFONT f)
{
    WCHAR face[64] = L"?"; SIZE a = {0, 0}, b = {0, 0}; HGDIOBJ old = SelectObject(dc, f); TEXTMETRICW tm; memset(&tm, 0, sizeof tm);
    GetTextFaceW(dc, 64, face); GetTextExtentPoint32W(dc, L"A", 1, &a); GetTextExtentPoint32W(dc, L"B", 1, &b); GetTextMetricsW(dc, &tm); SelectObject(dc, old);
    printf(" %s=%ls:%ld,%ld,%ld", id, face, a.cx, b.cx, tm.tmWeight);
}

static void memfont_name(HDC dc, const char *id, const WCHAR *name, int weight)
{
    HFONT f = memfont_font(name, weight); memfont_who(dc, id, f); DeleteObject(f);
}

static void probe_memfont(void)
{
    static BYTE one[MEMFONT_SIZE], two[MEMFONT_SIZE], arial[MEMFONT_SIZE], bad[MEMFONT_SIZE];
    HDC dc = CreateCompatibleDC(NULL); HFONT early, held; HANDLE h, h2; DWORD n, e, got; int i, k, named, all, ok; WCHAR dir[MAX_PATH], path[MAX_PATH];
    memfont_make(one, "KQone"); memfont_make(two, "KQtwo"); memfont_make(arial, "Arial");
    early = memfont_font(L"KQone", 400);
    printf("Window/memfont_before\t"); memfont_who(dc, "early", early); memfont_list(dc, L"KQone", &named, &all); printf(" named=%d all=%d\n", named, all);

    n = 77; SetLastError(0); h = AddFontMemResourceEx(one, MEMFONT_SIZE, 0, &n); e = GetLastError();
    printf("Window/memfont_add\tok=%d n=%lu err=%lu", h != NULL, n, e); memfont_list(dc, L"KQone", &named, &all); printf(" named=%d all=%d\n", named, all);
    printf("Window/memfont_use\t"); memfont_who(dc, "early", early); memfont_name(dc, "now", L"KQone", 400); memfont_name(dc, "lower", L"kqone", 400);
    memfont_name(dc, "bold", L"KQone", 700); printf("\n");
    /* 数据拷走了：程序那份改了没关系 */
    printf("Window/memfont_copied\t"); memset(one, 0, sizeof one); memfont_name(dc, "now", L"KQone", 400); printf("\n"); memfont_make(one, "KQone");

    held = memfont_font(L"KQone", 400); SelectObject(dc, held);
    { TEXTMETRICW tm; GLYPHMETRICS gm; MAT2 m = {{0, 1}, {0, 0}, {0, 0}, {0, 1}}; OUTLINETEXTMETRICW otm; BYTE head[16] = {0}; SIZE s = {0, 0}; DWORD outline; WORD gi[3] = {9, 9, 9};
      /* 度量也有旧的留着（按字体名、字号），用一个没用过的字号 */
      HFONT fresh = CreateFontW(-50, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, L"KQone");
      SelectObject(dc, fresh); memset(&tm, 0, sizeof tm); GetTextMetricsW(dc, &tm); SelectObject(dc, held); DeleteObject(fresh); memset(&gm, 0, sizeof gm); outline = GetGlyphOutlineW(dc, 'A', GGO_NATIVE, &gm, 0, NULL, &m);
      memset(&otm, 0, sizeof otm); otm.otmSize = sizeof otm; got = GetOutlineTextMetricsW(dc, sizeof otm, &otm);
      GetTextExtentPoint32W(dc, L"AB A", 4, &s); GetGlyphIndicesW(dc, L"ABC", 3, gi, GGI_MARK_NONEXISTING_GLYPHS);
      printf("Window/memfont_metrics\theight=%ld ascent=%ld descent=%ld internal=%ld average=%ld widest=%ld first=%X last=%X default=%X pitch=%X charset=%d overhang=%ld\n", tm.tmHeight,
             tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmAveCharWidth, tm.tmMaxCharWidth, tm.tmFirstChar, tm.tmLastChar, tm.tmDefaultChar, tm.tmPitchAndFamily, tm.tmCharSet, tm.tmOverhang);
      printf("Window/memfont_glyph\toutline=%lu box=%ux%u at=%ld,%ld inc=%d otm=%d em=%u extent=%ldx%ld glyphs=%u,%u,%u\n", outline, gm.gmBlackBoxX, gm.gmBlackBoxY, gm.gmptGlyphOrigin.x,
             gm.gmptGlyphOrigin.y, gm.gmCellIncX, got != 0, otm.otmEMSquare, s.cx, s.cy, gi[0], gi[1], gi[2]);
      n = GetFontData(dc, 0x64616568, 0, head, 16); printf("Window/memfont_data\thead=%lu:%02X%02X%02X%02X whole=%lu\n", n, head[12], head[13], head[14], head[15], GetFontData(dc, 0, 0, NULL, 0)); }
    /* 画出来：A 是一整块 */
    { BITMAPINFO bi; DWORD *px; HBITMAP dib, was; int ink = 0, full = 0, l = 999, t = 999, r = -1, b = -1; memset(&bi, 0, sizeof bi); bi.bmiHeader.biSize = 40; bi.bmiHeader.biWidth = 200;
      bi.bmiHeader.biHeight = -200; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; dib = CreateDIBSection(NULL, &bi, 0, (void **)&px, NULL, 0); was = SelectObject(dc, dib);
      SetTextColor(dc, RGB(255, 255, 255)); SetBkMode(dc, TRANSPARENT); ok = TextOutW(dc, 10, 20, L"A", 1); GdiFlush();
      for (i = 0; i < 200 * 200; i++) if (px[i] & 0xff) { int x = i % 200, y = i / 200; ink++; full += (px[i] & 0xff) == 255; if (x < l) l = x; if (x > r) r = x; if (y < t) t = y; if (y > b) b = y; }
      printf("Window/memfont_draw\tok=%d ink=%d full=%d box=%d,%d,%d,%d\n", ok, ink, full, l, t, r, b); SelectObject(dc, was); DeleteObject(dib); }

    /* 再加一份一样的；拿走一份还有一份；选着的时候拿走 */
    n = 0; h2 = AddFontMemResourceEx(one, MEMFONT_SIZE, 0, &n);
    printf("Window/memfont_twice\tok=%d n=%lu same=%d", h2 != NULL, n, h2 == h); ok = RemoveFontMemResourceEx(h); printf(" remove=%d", ok); memfont_name(dc, "still", L"KQone", 400); printf("\n");
    SetLastError(0); ok = RemoveFontMemResourceEx(h2); e = GetLastError(); printf("Window/memfont_remove\tok=%d err=%lu", ok, e); memfont_who(dc, "early", early); memfont_who(dc, "held", held);
    memfont_name(dc, "now", L"KQone", 400); printf("\n");
    SelectObject(dc, GetStockObject(SYSTEM_FONT)); printf("Window/memfont_after\t"); memfont_who(dc, "held", held); memfont_name(dc, "now", L"KQone", 400);
    SetLastError(0); ok = RemoveFontMemResourceEx(h2); e = GetLastError(); printf(" again=%d,%lu", ok, e); SetLastError(0); ok = RemoveFontMemResourceEx(NULL); e = GetLastError(); printf(" null=%d,%lu", ok, e);
    SetLastError(0); ok = RemoveFontMemResourceEx((HANDLE)(ULONG_PTR)0x12345678); e = GetLastError(); printf(" wrong=%d,%lu\n", ok, e);
    DeleteObject(held); DeleteObject(early);

    /* 坏的 */
    for (k = 0; k < 7; k++) {
        static const char *const what[] = {"zeros", "text", "cut_half", "cut_tail", "no_size", "no_bytes", "no_count"};
        DWORD size = MEMFONT_SIZE; const BYTE *from = bad; DWORD *count = &n; memcpy(bad, two, sizeof bad);
        if (k == 0) memset(bad, 0, sizeof bad); else if (k == 1) memset(bad, 'x', sizeof bad); else if (k == 2) size = MEMFONT_SIZE / 2; else if (k == 3) size = MEMFONT_SIZE - 8;
        else if (k == 4) size = 0; else if (k == 5) from = NULL; else count = NULL;
        n = 77; SetLastError(0); h = AddFontMemResourceEx((void *)from, size, 0, count); e = GetLastError();
        printf("Window/memfont_bad_%s\tok=%d n=%lu err=%lu", what[k], h != NULL, n, e); memfont_name(dc, "now", L"KQtwo", 400); printf("\n"); if (h) RemoveFontMemResourceEx(h);
    }
    /* 一个 TTC 里两个字体 */
    { static const BYTE head[] = {'t', 't', 'c', 'f', 0, 1, 0, 0, 0, 0, 0, 2}; DWORD at[2] = {20, 20 + MEMFONT_SIZE}; int f, t; static BYTE whole[20 + 2 * MEMFONT_SIZE];
      memcpy(whole, head, 12); for (f = 0; f < 2; f++) for (i = 0; i < 4; i++) whole[12 + 4 * f + i] = (BYTE)(at[f] >> (24 - 8 * i));
      memcpy(whole + at[0], one, MEMFONT_SIZE); memcpy(whole + at[1], two, MEMFONT_SIZE);
      for (f = 0; f < 2; f++) for (t = 0; t < whole[at[f] + 5]; t++) { BYTE *p = whole + at[f] + 12 + 16 * t + 8; DWORD o = ((DWORD)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]) + at[f]; for (i = 0; i < 4; i++) p[i] = (BYTE)(o >> (24 - 8 * i)); }
      n = 77; h = AddFontMemResourceEx(whole, sizeof whole, 0, &n); printf("Window/memfont_ttc\tok=%d n=%lu", h != NULL, n); memfont_name(dc, "one", L"KQone", 400); memfont_name(dc, "two", L"KQtwo", 400);
      if (h) RemoveFontMemResourceEx(h); memfont_name(dc, "gone", L"KQtwo", 400); printf("\n"); }
    /* 和装好的重名 */
    n = 0; h = AddFontMemResourceEx(arial, MEMFONT_SIZE, 0, &n); printf("Window/memfont_arial\tok=%d n=%lu", h != NULL, n); memfont_name(dc, "regular", L"Arial", 400); memfont_name(dc, "bold", L"Arial", 700);
    memfont_name(dc, "unknown", L"KQnon", 400); memfont_list(dc, L"Arial", &named, &all); printf(" named=%d all=%d", named, all); RemoveFontMemResourceEx(h); memfont_name(dc, "back", L"Arial", 400); printf("\n");

    /* 文件里的：FR_PRIVATE 0x10、FR_NOT_ENUM 0x20 */
    GetTempPathW(MAX_PATH, dir); swprintf(path, MAX_PATH, L"%lskqfont%lu.ttf", dir, GetCurrentProcessId());
    { HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, two, MEMFONT_SIZE, &got, NULL); CloseHandle(f); }
    for (k = 0; k < 4; k++) {
        static const DWORD flags[] = {0, 0x10, 0x20, 0x30};
        SetLastError(0); i = AddFontResourceExW(path, flags[k], 0); e = GetLastError(); printf("Window/memfont_file_%lx\tn=%d err=%lu", flags[k], i, i ? 0 : e); memfont_list(dc, L"KQtwo", &named, &all);
        printf(" named=%d all=%d", named, all); memfont_name(dc, "use", L"KQtwo", 400);
        i = AddFontResourceExW(path, flags[k], 0); SetLastError(0); ok = RemoveFontResourceExW(path, flags[k] ^ 0x10, 0); e = GetLastError(); printf(" twice=%d other=%d,%lu", i, ok, e);
        ok = RemoveFontResourceExW(path, flags[k], 0); printf(" first=%d", ok); memfont_name(dc, "still", L"KQtwo", 400); SetLastError(0); ok = RemoveFontResourceExW(path, flags[k], 0); printf(" second=%d", ok);
        memfont_name(dc, "gone", L"KQtwo", 400); SetLastError(0); ok = RemoveFontResourceExW(path, flags[k], 0); e = GetLastError(); printf(" third=%d,%lu", ok, e); ok = DeleteFileW(path); printf(" delete=%d\n", ok);
        if (ok) { HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, two, MEMFONT_SIZE, &got, NULL); CloseHandle(f); }
    }
    i = AddFontResourceExW(path, 0x10, 0); printf("Window/memfont_file_busy\tn=%d delete=%d", i, DeleteFileW(path)); SetLastError(0); ok = RemoveFontResourceExW(path, 0x10, 0); printf(" remove=%d\n", ok);
    DeleteFileW(path); SetLastError(0); i = AddFontResourceExW(path, 0x10, 0); e = GetLastError(); printf("Window/memfont_file_missing\tn=%d err=%lu", i, e);
    /* 上面那个文件没了才拿，拿不走，还占着那条路径；换一个 */
    swprintf(path, MAX_PATH, L"%lskqtext%lu.ttf", dir, GetCurrentProcessId());
    { HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, "not a font at all", 17, &got, NULL); CloseHandle(f); }
    SetLastError(0); i = AddFontResourceExW(path, 0x10, 0); e = GetLastError(); printf(" notfont=%d,%lu", i, e); SetLastError(0); i = AddFontResourceExW(path, 0x40, 0); e = GetLastError(); printf(" flags=%d,%lu\n", i, e);
    DeleteFileW(path); DeleteDC(dc);
}
