/* SPDX-License-Identifier: MIT */
/* 排版里一段一段设字体轴的值：IDWriteTextLayout4::SetFontAxisValues、GetFontAxisValueCount、GetFontAxisValues，
 * IDWriteTextFormat3 的同名几样（微软文档）。看它和老的 SetFontWeight 那几样互相管不管，宽度变没变。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
#define TAG(a, b, c, d) ((DWRITE_FONT_AXIS_TAG)((UINT32)(a) | (UINT32)(b) << 8 | (UINT32)(c) << 16 | (UINT32)(d) << 24))
static IDWriteFactory6 *factory; static float plain, bold, italic;
static const char *kind(IDWriteTextLayout *l)
{
    DWRITE_TEXT_METRICS m; HRESULT hr = IDWriteTextLayout_GetMetrics(l, &m); if (FAILED(hr)) return "no metrics";
    return m.width == plain ? "as plain" : m.width == bold ? "as bold" : m.width == italic ? "as italic" : "another";
}
static void range(const char *what, IDWriteTextLayout4 *l, UINT32 at)
{
    IDWriteTextLayout *o = (IDWriteTextLayout *)l; DWRITE_TEXT_RANGE r = {77, 77}, r2 = {77, 77}; DWRITE_FONT_AXIS_VALUE v[8]; UINT32 n = IDWriteTextLayout4_GetFontAxisValueCount(l, at), i; HRESULT hr; DWRITE_FONT_WEIGHT w = 1; DWRITE_FONT_STYLE s = 7; DWRITE_FONT_STRETCH st = 0;
    memset(v, 0, sizeof(v)); hr = IDWriteTextLayout4_GetFontAxisValues(l, at, v, 8, &r); printf("  %s at %u: count %u, %08lx [%u %u]", what, at, n, (unsigned long)hr, r.startPosition, r.length);
    for (i = 0; i < n && i < 8; i++) printf(" %.4s=%g", (char *)&v[i].axisTag, v[i].value);
    IDWriteTextLayout_GetFontWeight(o, at, &w, &r2); IDWriteTextLayout_GetFontStyle(o, at, &s, NULL); IDWriteTextLayout_GetFontStretch(o, at, &st, NULL); printf(" | old %d %d %d [%u %u] %s\n", w, st, s, r2.startPosition, r2.length, kind(o));
}
static IDWriteTextLayout4 *fresh(IDWriteTextFormat *tf)
{
    IDWriteTextLayout *l = NULL; IDWriteTextLayout4 *l4 = NULL; HRESULT hr = IDWriteFactory_CreateTextLayout((IDWriteFactory *)factory, L"Handgloves mmm", 14, tf, 1000, 100, &l);
    if (FAILED(hr)) { printf("layout %08lx\n", (unsigned long)hr); return NULL; } hr = IDWriteTextLayout_QueryInterface(l, &IID_IDWriteTextLayout4, (void **)&l4); if (FAILED(hr)) printf("layout4 %08lx\n", (unsigned long)hr); return l4;
}
int main(void)
{
    const DWRITE_FONT_AXIS_TAG wght = TAG('w','g','h','t'), wdth = TAG('w','d','t','h'), slnt = TAG('s','l','n','t'), ital = TAG('i','t','a','l'), opsz = TAG('o','p','s','z');
    const DWRITE_TEXT_RANGE whole = {0, 0xffffffff}, part = {2, 3}; IDWriteTextFormat *tf = NULL; IDWriteTextFormat3 *t3 = NULL; IDWriteTextLayout4 *l; HRESULT hr; DWRITE_TEXT_METRICS m;
    DWRITE_FONT_AXIS_VALUE b[1] = {{wght, 700}}, it[2] = {{ital, 1}, {slnt, -12}}, five[5] = {{wght, 700}, {wdth, 100}, {slnt, 0}, {ital, 0}, {opsz, 12}}, two[2] = {{wght, 700}, {wght, 300}}, odd[1] = {{TAG('x','y','z','w'), 5}};
    setvbuf(stdout, NULL, _IONBF, 0);
    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory6, (IUnknown **)&factory); if (FAILED(hr)) { printf("factory %08lx\n", (unsigned long)hr); return 1; }
    IDWriteFactory_CreateTextFormat((IDWriteFactory *)factory, L"Times New Roman", NULL, 400, 0, 5, 20, L"en-US", &tf);
    l = fresh(tf); if (!l) return 1; IDWriteTextLayout_GetMetrics((IDWriteTextLayout *)l, &m); plain = m.width; range("nothing set", l, 0);
    IDWriteTextLayout_SetFontWeight((IDWriteTextLayout *)l, 700, whole); IDWriteTextLayout_GetMetrics((IDWriteTextLayout *)l, &m); bold = m.width; range("old way bold", l, 0);
    IDWriteTextLayout_SetFontWeight((IDWriteTextLayout *)l, 400, whole); IDWriteTextLayout_SetFontStyle((IDWriteTextLayout *)l, 2, whole); IDWriteTextLayout_GetMetrics((IDWriteTextLayout *)l, &m); italic = m.width; range("old way italic", l, 0);
    printf("three widths differ %d\n", plain != bold && bold != italic && plain != italic);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, b, 1, whole); printf("bold by axis %08lx\n", (unsigned long)hr); range("bold", l, 0); range("bold", l, 13); range("bold", l, 20);
    IDWriteTextLayout_SetFontWeight((IDWriteTextLayout *)l, 400, whole); range("then old way plain", l, 0);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, it, 2, whole); printf("italic by axis %08lx\n", (unsigned long)hr); range("italic", l, 0);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, five, 5, whole); printf("all five %08lx\n", (unsigned long)hr); range("five", l, 0);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, b, 1, part); printf("part %08lx\n", (unsigned long)hr); range("part", l, 0); range("part", l, 2); range("part", l, 4); range("part", l, 5);
    hr = IDWriteTextLayout4_SetFontAxisValues(l, it, 2, whole); printf("over the part %08lx\n", (unsigned long)hr); range("over", l, 0); range("over", l, 2);
    hr = IDWriteTextLayout4_SetFontAxisValues(l, NULL, 0, whole); printf("none %08lx\n", (unsigned long)hr); range("none", l, 0); range("none", l, 2);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, NULL, 2, whole); printf("missing %08lx\n", (unsigned long)hr); range("missing", l, 0);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, two, 2, whole); printf("twice %08lx\n", (unsigned long)hr); range("twice", l, 0);
    l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, odd, 1, whole); printf("odd tag %08lx\n", (unsigned long)hr); range("odd", l, 0);
    l = fresh(tf); IDWriteTextLayout_SetFontWeight((IDWriteTextLayout *)l, 700, whole); hr = IDWriteTextLayout4_SetFontAxisValues(l, odd, 1, whole); printf("old bold, then odd %08lx\n", (unsigned long)hr); range("old bold, then odd", l, 0);
    /* 放的地方给小了，真 Windows 当场退出，不问 */
    { DWRITE_TEXT_RANGE r = {0, 0}; l = fresh(tf); hr = IDWriteTextLayout4_SetFontAxisValues(l, b, 1, r); printf("empty range %08lx\n", (unsigned long)hr); range("empty range", l, 0); r.startPosition = 100; r.length = 5; hr = IDWriteTextLayout4_SetFontAxisValues(l, b, 1, r); printf("past the end %08lx\n", (unsigned long)hr); range("past", l, 100); }
    hr = IDWriteTextFormat_QueryInterface(tf, &IID_IDWriteTextFormat3, (void **)&t3); printf("format3 %08lx\n", (unsigned long)hr);
    if (t3)
    {
        IDWriteTextFormat *nf = NULL; IDWriteTextFormat3 *made = NULL; DWRITE_FONT_AXIS_VALUE v[8]; UINT32 i, n;
        printf("format count %u\n", IDWriteTextFormat3_GetFontAxisValueCount(t3)); hr = IDWriteTextFormat3_SetFontAxisValues(t3, b, 1); printf("format set %08lx count %u weight %d\n", (unsigned long)hr, IDWriteTextFormat3_GetFontAxisValueCount(t3), IDWriteTextFormat_GetFontWeight(tf));
        l = fresh(tf); range("from the format", l, 0);
        IDWriteTextFormat3_SetFontAxisValues(t3, it, 2); printf("format italic: weight %d style %d\n", IDWriteTextFormat_GetFontWeight(tf), IDWriteTextFormat_GetFontStyle(tf)); l = fresh(tf); range("from the italic format", l, 0);
        hr = IDWriteFactory6_CreateTextFormat(factory, L"Times New Roman", NULL, five, 5, 20, L"en-US", &made); printf("made with axes %08lx\n", (unsigned long)hr); if (made) { nf = (IDWriteTextFormat *)made; memset(v, 0, sizeof(v)); n = IDWriteTextFormat3_GetFontAxisValueCount(made); hr = IDWriteTextFormat3_GetFontAxisValues(made, v, 8); printf(" count %u %08lx", n, (unsigned long)hr); for (i = 0; i < n && i < 8; i++) printf(" %.4s=%g", (char *)&v[i].axisTag, v[i].value); printf(" weight %d stretch %d style %d\n", IDWriteTextFormat_GetFontWeight(nf), IDWriteTextFormat_GetFontStretch(nf), IDWriteTextFormat_GetFontStyle(nf)); l = fresh(nf); range("from the made one", l, 0); }
        hr = IDWriteFactory6_CreateTextFormat(factory, L"Times New Roman", NULL, NULL, 0, 20, L"en-US", &made); printf("made with none %08lx count %u weight %d\n", (unsigned long)hr, made ? IDWriteTextFormat3_GetFontAxisValueCount(made) : 99, made ? IDWriteTextFormat_GetFontWeight((IDWriteTextFormat *)made) : 0);
    }
    printf("done\n"); return 0;
}
