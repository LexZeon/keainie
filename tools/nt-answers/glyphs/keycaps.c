// SPDX-License-Identifier: MIT
/* 接 glyphs/families。微软 IDWriteFontFallback::MapCharacters、IDWriteFont::HasCharacter。
 * 问键帽在独立、缺选择符、有选择符、夹在正文中时如何分段，选中的字体本身有没有附标。
 * 只用 DirectWrite，不创建窗口。库 -ldwrite -luuid。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
#include "analysis-source.h"

static void describe(IDWriteFont *font)
{
    IDWriteFontFamily *family = NULL;
    IDWriteLocalizedStrings *names = NULL;
    WCHAR name[128] = {0};
    BOOL present = FALSE;
    if (SUCCEEDED(IDWriteFont_GetFontFamily(font, &family))) {
        if (SUCCEEDED(IDWriteFontFamily_GetFamilyNames(family, &names))) {
            if (FAILED(IDWriteLocalizedStrings_GetString(names, 0, name, ARRAYSIZE(name)))) name[0] = 0;
            IDWriteLocalizedStrings_Release(names);
        }
        IDWriteFontFamily_Release(family);
    }
    printf(" %ls", name);
    if (SUCCEEDED(IDWriteFont_HasCharacter(font, 0x20e3, &present))) printf(" mark=%d", present);
}

static void ask(IDWriteFontFallback *fallback, IDWriteFontCollection *all,
                const WCHAR *locale, const WCHAR *base, const WCHAR *text)
{
    Source source = {{&source_table}, text, (UINT32)lstrlenW(text), locale};
    UINT32 i, at = 0;
    printf("%ls %ls", locale, base ? base : L"-");
    for (i = 0; i < source.length; ++i) printf(" %04x", text[i]);
    while (at < source.length) {
        UINT32 count = 0;
        IDWriteFont *font = NULL;
        float scale = 0;
        HRESULT hr = IDWriteFontFallback_MapCharacters(fallback, &source.iface, at, source.length - at,
                 all, base, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL,
                 &count, &font, &scale);
        printf(" | %u+%u hr=%lx", at, count, hr);
        if (font) {
            describe(font);
            IDWriteFont_Release(font);
        }
        if (FAILED(hr) || !count || count > source.length - at) break;
        at += count;
    }
    putchar('\n');
}

int main(void)
{
    static const WCHAR *const locales[] = {L"en-US", L"zh-CN"};
    static const WCHAR *const bases[] = {NULL, L"Segoe UI", L"Segoe UI Emoji", L"Arial"};
    static const WCHAR *const other[] = {L"\x20e3", L"\xfe0f\x20e3", L"1\x20e3", L"1\xfe0e\x20e3",
        L"A\xfe0f\x20e3", L"1\xfe0f\x20e3\x20e3", L"a1\xfe0f\x20e3" L"b", L"0\xfe0f\x20e3" L"9\xfe0f\x20e3"};
    static const WCHAR keys[] = L"0123456789#*";
    IDWriteFactory3 *factory = NULL;
    IDWriteFontCollection *all = NULL;
    IDWriteFontFallback *fallback = NULL;
    unsigned i, j, k;
    int result = 1;
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory3, (IUnknown **)&factory))) return 1;
    if (FAILED(IDWriteFactory_GetSystemFontCollection((IDWriteFactory *)factory, &all, FALSE))) goto done;
    if (FAILED(IDWriteFactory3_GetSystemFontFallback(factory, &fallback))) goto done;
    for (i = 0; i < ARRAYSIZE(locales); ++i) for (j = 0; j < ARRAYSIZE(bases); ++j) {
        for (k = 0; keys[k]; ++k) {
            WCHAR seq[] = {keys[k], 0xfe0f, 0x20e3, 0};
            ask(fallback, all, locales[i], bases[j], seq);
        }
        for (k = 0; k < ARRAYSIZE(other); ++k) ask(fallback, all, locales[i], bases[j], other[k]);
    }
    result = 0;
done:
    if (fallback) IDWriteFontFallback_Release(fallback);
    if (all) IDWriteFontCollection_Release(all);
    IDWriteFactory3_Release(factory);
    return result;
}
