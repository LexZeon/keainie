/* SPDX-License-Identifier: MIT
 * 几条线程各用各的 DirectWrite 工厂，一起反复建字体、量字、放掉（文档「IDWriteFactory」：工厂可以几条线程一起用；网页的排版线程就这么做）。
 * 只看做没做完、量的一样不一样：各条线程量同一个字体的同一批字，答案该都一样 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#include <stdio.h>
#define say(id, ...) (printf("答 DF/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
#define THREADS 8
#define ROUNDS 3000
static LONG made, failed, odd, seen;
static HANDLE go;
static DWORD WINAPI work(void *arg)
{
    IDWriteFactory *factory = NULL; IDWriteFontCollection *all = NULL; (void)arg;
    WaitForSingleObject(go, INFINITE);
    if (DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&factory) || IDWriteFactory_GetSystemFontCollection(factory, &all, FALSE)) { InterlockedAdd(&failed, ROUNDS); return 1; }
    UINT32 at = 0; BOOL there = FALSE; IDWriteFontCollection_FindFamilyName(all, L"Arial", &at, &there); if (!there) at = 0;
    for (int i = 0; i < ROUNDS; i++) {
        IDWriteFontFamily *family = NULL; IDWriteFont *font = NULL; IDWriteFontFace *face = NULL; UINT32 text[] = { 'A', 'g', 'W', '1' }; UINT16 glyphs[4]; DWRITE_GLYPH_METRICS m[4]; LONG sum = 0;
        if (IDWriteFontCollection_GetFontFamily(all, at, &family) || IDWriteFontFamily_GetFirstMatchingFont(family, i & 1 ? 700 : 400, 5, i & 2 ? 2 : 0, &font) || IDWriteFont_CreateFontFace(font, &face) ||
            IDWriteFontFace_GetGlyphIndices(face, text, 4, glyphs) || IDWriteFontFace_GetDesignGlyphMetrics(face, glyphs, 4, m, FALSE)) InterlockedIncrement(&failed);
        else { InterlockedIncrement(&made); for (int k = 0; k < 4; k++) sum = sum * 31 + m[k].advanceWidth; if (!(i & 3)) { LONG first = InterlockedCompareExchange(&seen, sum, 0); if (first && first != sum) InterlockedIncrement(&odd); } }
        if (face) IDWriteFontFace_Release(face);
        if (font) IDWriteFont_Release(font);
        if (family) IDWriteFontFamily_Release(family);
    }
    IDWriteFontCollection_Release(all); IDWriteFactory_Release(factory); return 0;
}
int main(void)
{
    HANDLE t[THREADS]; go = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < THREADS; i++) t[i] = CreateThread(NULL, 0, work, NULL, 0, NULL);
    SetEvent(go); DWORD w = WaitForMultipleObjects(THREADS, t, TRUE, 50000);
    say("threads", "wait=%lu made=%ld failed=%ld different=%ld measured=%d", w, made, failed, odd, seen != 0); return 0;
}
