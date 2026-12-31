/* SPDX-License-Identifier: MIT */
/* 用过的字体再照它要描粗、压斜的那一份，放掉以后原来那份还好不好用：副本不能把原件的字符表一起带走、一起放掉。
 * 依据：微软文档 IDWriteFont::HasCharacter、IDWriteFontFamily::GetMatchingFonts、GetFirstMatchingFont。 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
int main(void)
{
    IDWriteFactory *f; IDWriteFontCollection *c; UINT32 n, i, tried = 0, lost = 0, bad = 0; HRESULT hr; int k; setvbuf(stdout, 0, _IONBF, 0);
    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&f); printf("factory %08lx\n", hr); hr = IDWriteFactory_GetSystemFontCollection(f, &c, FALSE); printf("collection %08lx\n", hr); n = IDWriteFontCollection_GetFontFamilyCount(c);
    for (i = 0; i < n && tried < 30; i++)
    {
        IDWriteFontFamily *family; IDWriteFont *font, *other; IDWriteFontList *list; BOOL has = 0; IDWriteFontCollection_GetFontFamily(c, i, &family);
        if (FAILED(IDWriteFontFamily_GetFirstMatchingFont(family, 400, 5, DWRITE_FONT_STYLE_NORMAL, &font))) { IDWriteFontFamily_Release(family); continue; }
        IDWriteFont_HasCharacter(font, 'A', &has); if (!has) { IDWriteFont_Release(font); IDWriteFontFamily_Release(family); continue; } tried++;
        for (k = 0; k < 4; k++)
        {
            if (SUCCEEDED(IDWriteFontFamily_GetFirstMatchingFont(family, k & 1 ? 700 : 400, 5, k & 2 ? DWRITE_FONT_STYLE_ITALIC : DWRITE_FONT_STYLE_NORMAL, &other))) { has = 0; IDWriteFont_HasCharacter(other, 'A', &has); if (!has) lost++; IDWriteFont_Release(other); } else bad++;
            if (SUCCEEDED(IDWriteFontFamily_GetMatchingFonts(family, k & 1 ? 700 : 400, 5, k & 2 ? DWRITE_FONT_STYLE_ITALIC : DWRITE_FONT_STYLE_NORMAL, &list))) { UINT32 j, m = IDWriteFontList_GetFontCount(list); for (j = 0; j < m; j++) if (SUCCEEDED(IDWriteFontList_GetFont(list, j, &other))) { has = 0; IDWriteFont_HasCharacter(other, 'A', &has); if (!has) lost++; IDWriteFont_Release(other); } IDWriteFontList_Release(list); } else bad++;
            has = 0; IDWriteFont_HasCharacter(font, 'A', &has); if (!has) lost++;
        }
        IDWriteFont_Release(font); IDWriteFontFamily_Release(family);
    }
    printf("some families %d, letters lost %u, failures %u\n", tried > 5, lost, bad); return 0;
}
