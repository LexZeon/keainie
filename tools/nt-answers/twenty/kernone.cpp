// What a font face answers about kerning: which fonts have pairs, and counts of none, one and two.
// SPDX-License-Identifier: LGPL-2.1-or-later
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>

int main()
{
    static const WCHAR *const names[] = {L"Arial", L"Times New Roman", L"Courier New", L"Verdana", L"Segoe UI", L"Segoe UI Variable Text", L"Consolas", L"Microsoft YaHei UI"};
    IDWriteFactory *factory; IDWriteFontCollection *fonts;
    setvbuf(stdout, 0, _IONBF, 0);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown **)&factory);
    factory->GetSystemFontCollection(&fonts, FALSE);
    for (auto name : names)
    {
        IDWriteFontFamily *family; IDWriteFont *font; IDWriteFontFace *face; IDWriteFontFace1 *one; UINT32 i; BOOL found;
        UINT32 text[3] = {'A', 'V', ' '}; UINT16 glyphs[3]; INT32 adjust[3];
        fonts->FindFamilyName(name, &i, &found);
        if (!found) { printf("- %ls: not here\n", name); continue; }
        fonts->GetFontFamily(i, &family); family->GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, &font);
        font->CreateFontFace(&face); face->QueryInterface(__uuidof(IDWriteFontFace1), (void **)&one);
        one->GetGlyphIndices(text, 3, glyphs);
        printf("%ls: pairs %d\n", name, one->HasKerningPairs());
        for (UINT32 count = 0; count < 4; count++)
        {
            for (auto &a : adjust) a = 77;
            HRESULT hr = one->GetKerningPairAdjustments(count, glyphs, adjust);
            printf("  %u: %08lx", count, (unsigned long)hr);
            for (auto a : adjust) printf(" %s", a == 77 ? "left" : a ? "moved" : "0");
            printf("\n");
        }
        for (int which = 0; which < 3; which += 2) // no place for the answer stops the program on Windows
        {
            for (auto &a : adjust) a = 77;
            HRESULT hr = one->GetKerningPairAdjustments(which < 2 ? 2 : 0, which == 0 ? 0 : glyphs, which == 1 ? 0 : adjust);
            printf("  nothing given %d: %08lx", which, (unsigned long)hr);
            for (auto a : adjust) printf(" %s", a == 77 ? "left" : a ? "moved" : "0");
            printf("\n");
        }
    }
    TerminateProcess(GetCurrentProcess(), 0);
}
