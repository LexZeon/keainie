/* SPDX-License-Identifier: MIT
 * 据 Learn「GetFontUnicodeRanges」「GLYPHSET」「WCRANGE」「GetGlyphIndicesW」。
 * 资源 1 是仓库的 kqone.ttf。把连续段拆开，逐字与不借字的查询对照。编法见 docs/research/font-ranges.md。 */
#include <windows.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

static int probe(HDC dc, const char *tag, int tiny)
{
    static DWORD room[65536 + 6], again[65536 + 6], arial[65536 + 6];
    static BYTE listed[65536];
    GLYPHSET *set = (GLYPHSET *)(room + 1);
    WCHAR codes[512];
    WORD ids[512];
    DWORD size, got, i, j, end = 0, count = 0, extra = 0, missing = 0, last;
    SetLastError(0xdead);
    size = GetFontUnicodeRanges(dc, NULL);
    last = GetLastError();
    printf("Ranges/%s\tsize=%lu err=%lx", tag, size, last);
    if (!size) { putchar('\n'); return 0; }
    if (size < offsetof(GLYPHSET, ranges) || size > sizeof(room) - 8 || size % 4) goto fail;
    memset(room, 0xa5, sizeof(room));
    memset(again, 0x55, sizeof(again));
    got = GetFontUnicodeRanges(dc, set);
    printf(" got=%lu bytes=%lu flags=%lx chars=%lu runs=%lu", got, set->cbThis, set->flAccel,
           set->cGlyphsSupported, set->cRanges);
    if (got != size || set->cbThis != size ||
        set->cRanges != (size - offsetof(GLYPHSET, ranges)) / sizeof(WCRANGE) ||
        room[0] != 0xa5a5a5a5 || room[1 + size / 4] != 0xa5a5a5a5 ||
        GetFontUnicodeRanges(dc, (GLYPHSET *)(again + 1)) != size || memcmp(room + 1, again + 1, size)) goto fail;
    /* Window/memfont_remove：撤掉字体后，原来的 HFONT 也换回 Arial。 */
    if (!strcmp(tag, "arial")) memcpy(arial, set, size);
    if (!strcmp(tag, "held") && memcmp(arial, set, size)) goto fail;
    memset(listed, 0, sizeof(listed));
    for (i = 0; i < set->cRanges; ++i)
    {
        DWORD low = set->ranges[i].wcLow, n = set->ranges[i].cGlyphs;
        if (i < 3) printf(" %04lx+%lu", low, n);
        if (!n || low < end || low + n > 65536) goto fail;
        memset(listed + low, 1, n);
        count += n;
        end = low + n;
    }
    if (count != set->cGlyphsSupported) goto fail;
    for (i = 0; i < 65536; i += ARRAYSIZE(codes))
    {
        for (j = 0; j < ARRAYSIZE(codes); ++j) codes[j] = (WCHAR)(i + j);
        if (GetGlyphIndicesW(dc, codes, ARRAYSIZE(codes), ids, GGI_MARK_NONEXISTING_GLYPHS) != ARRAYSIZE(codes)) goto fail;
        for (j = 0; j < ARRAYSIZE(codes); ++j)
        {
            int has = ids[j] != 0xffff && ids[j] != 0;
            extra += listed[i+j] && !has;
            missing += !listed[i+j] && has;
        }
    }
    printf(" extra=%lu missing=%lu\n", extra, missing);
    return !extra && !missing && (!tiny || (count == 3 && listed[32] && listed[65] && listed[66]));
fail:
    puts(" failed");
    return 0;
}

int main(void)
{
    static const struct { const char *tag; const WCHAR *name; } fonts[] = {
        {"arial", L"Arial"}, {"song", L"SimSun"}, {"emoji", L"Segoe UI Emoji"},
        {"icons", L"Segoe MDL2 Assets"}, {"tiny", L"KQone"}, {"symbol", L"Symbol"}
    };
    HRSRC res = FindResourceA(NULL, MAKEINTRESOURCEA(1), RT_RCDATA);
    HDC dc = CreateCompatibleDC(NULL);
    DWORD n = 0, i, bad, error;
    HANDLE added;
    HFONT font, old;
    int passed = 0, restored = 0;
    if (!dc || !res) return 2;
    added = AddFontMemResourceEx(LockResource(LoadResource(NULL, res)), SizeofResource(NULL, res), NULL, &n);
    if (!added || n != 1) return 3;
    SetLastError(0xdead);
    bad = GetFontUnicodeRanges(NULL, NULL);
    error = GetLastError();
    printf("Ranges/bad\tsize=%lu err=%lx\n", bad, error);
    probe(dc, "stock", 0);
    for (i = 0; i < ARRAYSIZE(fonts); ++i)
    {
        font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, fonts[i].name);
        if (!font || !(old = SelectObject(dc, font))) return 4;
        if (probe(dc, fonts[i].tag, i == 4) && i < 5) ++passed;
        if (i == 4)
        {
            if (!RemoveFontMemResourceEx(added)) return 5;
            restored = probe(dc, "held", 0);
        }
        SelectObject(dc, old);
        DeleteObject(font);
    }
    DeleteDC(dc);
    printf("outline=%d/5 restored=%d\n", passed, restored);
    return bad || passed != 5 || !restored;
}
