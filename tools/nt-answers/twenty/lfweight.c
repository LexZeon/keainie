/* 按 LOGFONT、按粗细挑字体：粗细给 0 和各种数，挑到哪一份（粗细、斜不斜、是不是描粗描斜的） */
#define COBJMACROS
#include <initguid.h>
#include <stdio.h>
#include <windows.h>
#include <dwrite.h>
static IDWriteFactory *fac; static IDWriteGdiInterop *gdi; static IDWriteFontCollection *all;
static void tell(HRESULT hr, IDWriteFont *f)
{
    if (hr || !f) { printf(" %08lx", hr); return; }
    printf(" %d/%d/%d/%d", IDWriteFont_GetWeight(f), IDWriteFont_GetStretch(f), IDWriteFont_GetStyle(f), IDWriteFont_GetSimulations(f)); IDWriteFont_Release(f);
}
int main(int argc, char **argv)
{
    static const WCHAR *const faces[] = { L"Segoe UI", L"Arial", L"Consolas", L"Courier New" };
    static const int weights[] = { 0, 1, 50, 100, 200, 300, 350, 400, 450, 500, 550, 600, 700, 800, 900, 950, 999, 1000, 1001, -1, -400, 65536 };
    int i, k, s; setvbuf(stdout, NULL, _IONBF, 0);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&fac); IDWriteFactory_GetGdiInterop(fac, &gdi); IDWriteFactory_GetSystemFontCollection(fac, &all, FALSE);
    for (i = 0; i < 4; i++)
        for (k = 0; k < (int)(sizeof weights / sizeof *weights); k++)
        {
            if (!strcmp(argv[1], "logfont"))
            {
                printf("%ls %d:", faces[i], weights[k]);
                for (s = 0; s < 2; s++) { LOGFONTW l = {0}; IDWriteFont *f = NULL; HRESULT hr; l.lfHeight = -12; l.lfWeight = weights[k]; l.lfItalic = s; l.lfCharSet = DEFAULT_CHARSET; wcscpy(l.lfFaceName, faces[i]); hr = IDWriteGdiInterop_CreateFontFromLOGFONT(gdi, &l, &f); tell(hr, f); }
                printf("\n");
            }
            else if (!strcmp(argv[1], "family"))
            {
                UINT32 at = 0; BOOL there = 0; IDWriteFontFamily *fam = NULL; printf("%ls %d:", faces[i], weights[k]); IDWriteFontCollection_FindFamilyName(all, faces[i], &at, &there); if (!there) { printf(" none\n"); continue; }
                IDWriteFontCollection_GetFontFamily(all, at, &fam);
                for (s = 0; s < 3; s++) { IDWriteFont *f = NULL; HRESULT hr = IDWriteFontFamily_GetFirstMatchingFont(fam, weights[k], 5, s, &f); tell(hr, f); }
                printf("\n"); IDWriteFontFamily_Release(fam);
            }
            else if (!strcmp(argv[1], "layout"))
            {
                IDWriteTextFormat *t = NULL; IDWriteTextLayout *o = NULL; DWRITE_TEXT_RANGE r = { 0, 2 }; DWRITE_FONT_WEIGHT back = 7; HRESULT hr; if (i) break;
                IDWriteFactory_CreateTextFormat(fac, faces[i], NULL, 400, 0, 5, 12.0f, L"en-us", &t); IDWriteFactory_CreateTextLayout(fac, L"abcd", 4, t, 100, 100, &o);
                hr = IDWriteTextLayout_SetFontWeight(o, weights[k], r); IDWriteTextLayout_GetFontWeight(o, 0, &back, NULL); printf("%d: %08lx %d\n", weights[k], hr, back); IDWriteTextLayout_Release(o); IDWriteTextFormat_Release(t);
            }
            else
            {
                IDWriteTextFormat *t = NULL; HRESULT hr = IDWriteFactory_CreateTextFormat(fac, faces[i], NULL, weights[k], 0, 5, 12.0f, L"en-us", &t);
                printf("%ls %d: %08lx", faces[i], weights[k], hr); if (t) { printf(" %d", IDWriteTextFormat_GetFontWeight(t)); IDWriteTextFormat_Release(t); } printf("\n");
            }
        }
    return 0;
}
