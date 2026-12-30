/* SPDX-License-Identifier: MIT
 * 据 OpenType cmap、maxp 和 Window/memfont_glyph。资源 1 是仓库的 KQone。
 * 分开问原版、A 和 B 的字形号一起加一的版本。编法见 docs/research/questions-for-windows.md。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int probe(BYTE *data, DWORD size, const char *name)
{
    DWORD count = 0, length, result, i, error;
    DWORD buffer[65536 + 4];
    GLYPHSET *set = (GLYPHSET *)buffer;
    WCHAR face[LF_FACESIZE];
    WORD ids[3] = {0};
    HFONT font, old;
    HDC dc;
    HANDLE added;
    SetLastError(0xdead);
    added = AddFontMemResourceEx(data, size, NULL, &count);
    error = GetLastError();
    printf("Cmap/%s\tadd=%d count=%lu err=%lx", name, added != NULL, count, error);
    if (!added) { putchar('\n'); return 0; }

    dc = CreateCompatibleDC(NULL);
    font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"KQone");
    if (!dc || !font || !(old = SelectObject(dc, font))) return 2;
    printf(" selected=%d", GetTextFaceW(dc, LF_FACESIZE, face) > 0 && !wcscmp(face, L"KQone"));
    result = GetGlyphIndicesW(dc, L" AB", 3, ids, GGI_MARK_NONEXISTING_GLYPHS);
    printf(" glyphs=%lu:%u,%u,%u", result, ids[0], ids[1], ids[2]);
    length = GetFontUnicodeRanges(dc, NULL);
    printf(" size=%lu", length);
    if (length >= 16 && length <= sizeof(buffer) && GetFontUnicodeRanges(dc, set) == length)
    {
        printf(" chars=%lu runs=%lu", set->cGlyphsSupported, set->cRanges);
        for (i = 0; i < set->cRanges && i < (length - 16) / 4 && i < 3; ++i)
            printf(" %04x+%u", set->ranges[i].wcLow, set->ranges[i].cGlyphs);
    }
    putchar('\n');
    SelectObject(dc, old);
    DeleteObject(font);
    DeleteDC(dc);
    return RemoveFontMemResourceEx(added) ? 0 : 3;
}

int main(void)
{
    HRSRC res = FindResourceA(NULL, MAKEINTRESOURCEA(1), RT_RCDATA);
    BYTE bytes[728];
    const void *src;
    if (!res || SizeofResource(NULL, res) != sizeof(bytes) ||
        !(src = LockResource(LoadResource(NULL, res)))) return 4;
    memcpy(bytes, src, sizeof(bytes));
    /* 只改这一版自制字体。OpenType 校验和：idDelta 位于大端 DWORD 的低半，
     * 该字和目录里的 cmap 校验和各加 1，head.checkSumAdjustment 减 2。 */
    if (memcmp(bytes + 28, "cmap\x00\x75\x00\x5c", 8) ||
        memcmp(bytes + 180, "\x98\xc1\xbd\x23", 4) ||
        memcmp(bytes + 458, "\xff\xc1", 2)) return 5;
    if (probe(bytes, sizeof(bytes), "original")) return 6;
    ++bytes[459];
    ++bytes[35];
    bytes[183] -= 2;
    return probe(bytes, sizeof(bytes), "limit");
}
