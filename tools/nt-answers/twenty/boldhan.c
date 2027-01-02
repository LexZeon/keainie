/* SPDX-License-Identifier: MIT
 * bold text can be written with the same letters as regular text */
#include <stdio.h>
#include <windows.h>
#pragma comment(lib, "gdi32.lib")
int main(void)
{
    static const WCHAR text[] = { 0x4f60, 0x597d, 0x5011, 0x5979, 0x5417, 0x4e48, 0x8fd9, 0x9019, 0x56fd, 0x570b, 0x3042, 0x30ab, 0xac00, 0x20ac, 0 };
    static const WCHAR *names[] = { L"Yu Gothic", L"Yu Gothic UI", L"MS Gothic", L"Microsoft YaHei", L"Microsoft JhengHei", L"Malgun Gothic", L"SimSun", L"Segoe UI", L"Arial" };
    static const int weights[] = { 400, 600, 700, 900 };
    HDC dc = CreateCompatibleDC(0); int i, w, k;

    for (i = 0; i < sizeof(names) / sizeof(names[0]); i++)
    {
        unsigned count[4] = { 0 }; char has[4][20]; WCHAR face[40]; int there = 1;
        for (w = 0; w < 4; w++)
        {
            HFONT font = CreateFontW(-40, 0, 0, 0, weights[w], 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, names[i]), old = SelectObject(dc, font);
            WORD g[16]; unsigned c;
            GetTextFaceW(dc, 40, face); if (lstrcmpiW(face, names[i])) there = 0;
            GetGlyphIndicesW(dc, text, 14, g, GGI_MARK_NONEXISTING_GLYPHS);
            for (k = 0; k < 14; k++) has[w][k] = g[k] == 0xffff ? '-' : 'x';
            has[w][14] = 0;
            for (c = 0x4e00; c < 0x9fa6; c++) { WCHAR ch = c; GetGlyphIndicesW(dc, &ch, 1, g, GGI_MARK_NONEXISTING_GLYPHS); count[w] += g[0] != 0xffff; }
            SelectObject(dc, old); DeleteObject(font);
        }
        if (!there) { printf("%ls: not here\n", names[i]); continue; }
        for (w = 1; w < 4; w++) printf("%ls %d: same letters %d, same number of ideographs %d\n", names[i], weights[w], !strcmp(has[w], has[0]), count[w] == count[0]);
    }
    return 0;
}
