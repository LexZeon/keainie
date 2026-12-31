/* SPDX-License-Identifier: MIT */
/* 照轴的值挑字体：IDWriteFontFamily2::GetMatchingFonts、IDWriteFontCollection2::GetMatchingFonts、IDWriteFontList2::GetFontSet（微软文档）。
 * 两边装的字体不一样，只问大家都有的 Arial、Times New Roman、Courier New，打印每一个的粗细、宽窄、斜不斜、是不是装出来的。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>

#define TAG(a, b, c, d) ((DWRITE_FONT_AXIS_TAG)((UINT32)(a) | (UINT32)(b) << 8 | (UINT32)(c) << 16 | (UINT32)(d) << 24))
static IDWriteFactory6 *factory;
static void one(IDWriteFont *f)
{
    printf(" %d/%d/%d/%d", IDWriteFont_GetWeight(f), IDWriteFont_GetStretch(f), IDWriteFont_GetStyle(f), IDWriteFont_GetSimulations(f));
}
static void list(const char *what, HRESULT hr, IDWriteFontList *l, BOOL set)
{
    UINT32 i, n; IDWriteFontList2 *l2 = NULL; IDWriteFontSet1 *s = NULL;
    printf("  %s: %08lx", what, (unsigned long)hr); if (FAILED(hr) || !l) { printf("%s\n", l ? " something" : ""); return; }
    n = IDWriteFontList_GetFontCount(l); printf(" %u:", n);
    for (i = 0; i < n && i < 24; i++) { IDWriteFont *f = NULL; if (SUCCEEDED(IDWriteFontList_GetFont(l, i, &f)) && f) { one(f); IDWriteFont_Release(f); } else printf(" ?"); }
    if (set)
    {
        hr = IDWriteFontList_QueryInterface(l, &IID_IDWriteFontList2, (void **)&l2); printf(" | list2 %08lx", (unsigned long)hr);
        if (l2) { hr = IDWriteFontList2_GetFontSet(l2, &s); printf(" set %08lx", (unsigned long)hr); if (s) { printf(" %u", IDWriteFontSet1_GetFontCount(s)); IDWriteFontSet1_Release(s); } IDWriteFontList2_Release(l2); }
    }
    printf("\n"); IDWriteFontList_Release(l);
}
static void axes(IDWriteFontFamily2 *f, const char *what, const DWRITE_FONT_AXIS_VALUE *v, UINT32 n)
{
    IDWriteFontList2 *l = (void *)0; HRESULT hr = IDWriteFontFamily2_GetMatchingFonts(f, v, n, &l); list(what, hr, (IDWriteFontList *)l, FALSE);
}

int main(void)
{
    static const WCHAR *const names[] = {L"Times New Roman", L"Courier New", L"Arial"}; IDWriteFontCollection2 *c = NULL; HRESULT hr; unsigned m, k; int w, s, st;
    const DWRITE_FONT_AXIS_TAG wght = TAG('w','g','h','t'), wdth = TAG('w','d','t','h'), slnt = TAG('s','l','n','t'), ital = TAG('i','t','a','l'), opsz = TAG('o','p','s','z');
    setvbuf(stdout, NULL, _IONBF, 0);
    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory6, (IUnknown **)&factory); if (FAILED(hr)) { printf("factory %08lx\n", (unsigned long)hr); return 1; }
    for (m = 0; m < 2; m++)
    {
        hr = IDWriteFactory6_GetSystemFontCollection(factory, FALSE, m ? DWRITE_FONT_FAMILY_MODEL_WEIGHT_STRETCH_STYLE : DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC, &c); printf("model %u: %08lx %d\n", m, (unsigned long)hr, c ? IDWriteFontCollection2_GetFontFamilyModel(c) : -1); if (!c) continue;
        for (k = 0; k < (m ? 3 : 2); k++)
        {
            UINT32 at = 0; BOOL there = FALSE; IDWriteFontFamily2 *f = NULL; IDWriteFontList2 *l = NULL; IDWriteFontSet1 *set = NULL;
            hr = IDWriteFontCollection2_FindFamilyName(c, names[k], &at, &there); printf("%ls: %08lx %d\n", names[k], (unsigned long)hr, there); if (!there) continue;
            hr = IDWriteFontCollection2_GetFontFamily(c, at, &f); if (!f) { printf(" family %08lx\n", (unsigned long)hr); continue; }
            { IDWriteFontList *old = NULL; hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 400, 5, 0, &old); list("plain way", hr, old, TRUE); }
            { IDWriteFontList *old = NULL; hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 700, 5, 2, &old); list("plain way, bold italic", hr, old, TRUE); }
            hr = IDWriteFontFamily2_GetFontSet(f, &set); printf("  family's set %08lx %u\n", (unsigned long)hr, set ? IDWriteFontSet1_GetFontCount(set) : 0);
            for (w = 300; w <= 900; w += 200) for (s = 75; s <= 125; s += 25) for (st = 0; st < 4; st++)
            {
                DWRITE_FONT_AXIS_VALUE v[4] = {{wght, (float)w}, {wdth, (float)s}, {ital, st == 1 || st == 3 ? 1.0f : 0.0f}, {slnt, st >= 2 ? -12.0f : 0.0f}}; char what[64];
                if (s != 100 && st) continue;
                sprintf(what, "%d %d %d", w, s, st); axes(f, what, v, 4);
            }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{wght, 700}}; axes(f, "weight alone", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{ital, 1}}; axes(f, "italic alone", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{ital, 0.5f}}; axes(f, "half italic", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{ital, 0.4f}}; axes(f, "less italic", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{slnt, -12}}; axes(f, "slant alone", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{slnt, 12}}; axes(f, "slant the other way", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{wdth, 50}}; axes(f, "width alone", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{opsz, 12}}; axes(f, "optical size alone", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[2] = {{wght, 700}, {wght, 400}}; axes(f, "weight twice", v, 2); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{wght, 5000}}; axes(f, "weight too big", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{wght, 0}}; axes(f, "weight nothing", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{wght, -5}}; axes(f, "weight below", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{wdth, 0}}; axes(f, "width nothing", v, 1); }
            { DWRITE_FONT_AXIS_VALUE v[1] = {{(DWRITE_FONT_AXIS_TAG)0, 5}}; axes(f, "no tag", v, 1); }
            /* 老的两个口子 */
            for (st = 0; st < 3; st++) for (s = 3; s <= 7; s += 2) for (w = 100; w <= 950; w += s == 5 ? 50 : 300)
            {
                IDWriteFontList *old = NULL; IDWriteFont *x = NULL; hr = IDWriteFontFamily_GetFirstMatchingFont((IDWriteFontFamily *)f, w, s, st, &x);
                printf("  old %d %d %d: first %08lx", w, s, st, (unsigned long)hr); if (x) { one(x); IDWriteFont_Release(x); }
                hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, w, s, st, &old); list(" all", hr, old, FALSE);
            }
            { IDWriteFontList *old = NULL; IDWriteFont *x = NULL; hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 0, 5, 0, &old); list("old, weight 0", hr, old, FALSE);
              hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 1000, 5, 0, &old); list("old, weight 1000", hr, old, FALSE); hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 400, 0, 0, &old); list("old, stretch 0", hr, old, FALSE);
              hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 400, 10, 0, &old); list("old, stretch 10", hr, old, FALSE); hr = IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)f, 400, 5, 3, &old); list("old, style 3", hr, old, FALSE);
              hr = IDWriteFontFamily_GetFirstMatchingFont((IDWriteFontFamily *)f, 0, 5, 0, &x); printf("  first, weight 0: %08lx\n", (unsigned long)hr); if (x) IDWriteFont_Release(x); x = NULL; hr = IDWriteFontFamily_GetFirstMatchingFont((IDWriteFontFamily *)f, 400, 5, 3, &x); printf("  first, style 3: %08lx\n", (unsigned long)hr); if (x) IDWriteFont_Release(x); }
            /* 到多粗、多斜才当场描粗、压斜：一格一格问，只记头一个和变了的地方 */
            for (st = 0; st < 3; st++) for (w = 0; w <= 60; w++)
            {
                DWRITE_FONT_AXIS_VALUE v[3] = {{wght, st == 0 ? 400.0f + w * 10 : 400.0f}, {st == 1 ? slnt : ital, st == 0 ? 0.0f : st == 1 ? -(float)w / 2 : w / 60.0f}, {wdth, 100}};
                static char last[256]; char now[256]; int at = 0; UINT32 i, n; IDWriteFontList2 *l = NULL; if (FAILED(IDWriteFontFamily2_GetMatchingFonts(f, v, 3, &l))) continue;
                for (i = 0, n = IDWriteFontList_GetFontCount((IDWriteFontList *)l); i < n && i < 8; i++) { IDWriteFont *x = NULL; if (FAILED(IDWriteFontList_GetFont((IDWriteFontList *)l, i, &x))) continue; at += sprintf(now + at, " %d/%d/%d/%d", IDWriteFont_GetWeight(x), IDWriteFont_GetStretch(x), IDWriteFont_GetStyle(x), IDWriteFont_GetSimulations(x)); IDWriteFont_Release(x); }
                IDWriteFontList2_Release(l); if (!w || strcmp(now, last)) printf("  step %d from %d:%s\n", st, w, now); strcpy(last, now);
            }
            axes(f, "no values", NULL, 0); axes(f, "values missing", NULL, 2);
            { DWRITE_FONT_AXIS_VALUE v[2] = {{wght, 700}, {ital, 1}}; hr = IDWriteFontCollection2_GetMatchingFonts(c, names[k], v, 2, &l); list("from the collection", hr, (IDWriteFontList *)l, TRUE); l = NULL;
              hr = IDWriteFontCollection2_GetMatchingFonts(c, names[k], NULL, 0, &l); list("from the collection, no values", hr, (IDWriteFontList *)l, FALSE); }
        }
        { DWRITE_FONT_AXIS_VALUE v[1] = {{wght, 700}}; IDWriteFontList2 *l = NULL; hr = IDWriteFontCollection2_GetMatchingFonts(c, L"No Such Family", v, 1, &l); list("no such family", hr, (IDWriteFontList *)l, TRUE); }
    }
    printf("done\n"); return 0;
}
