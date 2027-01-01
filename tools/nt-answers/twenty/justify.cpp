// SPDX-License-Identifier: LGPL-2.1-or-later
// 控制符用哪个字体、两端对齐怎么摊开。参数 map / lines / chances / spread / layout。库 dwrite ole32
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <dwrite_2.h>
#ifdef __GNUC__   // 不链 C++ 运行库也编得过
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void *_ZTVN10__cxxabiv121__vmi_class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
static IDWriteFactory2 *f; static IDWriteTextAnalyzer1 *an;
static const WCHAR *const controls = L"\x01\x07\x08\t\n\x0b\x0c\r\x0e\x1b\x1c\x1d\x1e\x1f \x7f\x80\x85\x9f\xa0\xad\x34f\x61c\x180e\x2000\x2003\x2007\x200a\x200b\x200c\x200d\x200e\x200f\x2028\x2029\x202a\x202c\x202e\x202f\x205f\x2060\x2063\x2066\x2069\x206a\x206f\x3000\xfe0f\xfeff\xfff9\xfffb\xfffc\xfffd";
struct Source : IDWriteTextAnalysisSource, IDWriteTextAnalysisSink
{
    const WCHAR *s; UINT n; DWRITE_SCRIPT_ANALYSIS script;
    STDMETHODIMP QueryInterface(REFIID, void **o) { *o = 0; return E_NOINTERFACE; } STDMETHODIMP_(ULONG) AddRef() { return 2; } STDMETHODIMP_(ULONG) Release() { return 1; }
    STDMETHODIMP GetTextAtPosition(UINT32 p, WCHAR const **t, UINT32 *l) { *t = p < n ? s + p : 0; *l = p < n ? n - p : 0; return S_OK; }
    STDMETHODIMP GetTextBeforePosition(UINT32 p, WCHAR const **t, UINT32 *l) { *t = p && p <= n ? s : 0; *l = p && p <= n ? p : 0; return S_OK; }
    STDMETHODIMP_(DWRITE_READING_DIRECTION) GetParagraphReadingDirection() { return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
    STDMETHODIMP GetLocaleName(UINT32 p, UINT32 *l, WCHAR const **o) { *l = n - p; *o = L"en-us"; return S_OK; }
    STDMETHODIMP GetNumberSubstitution(UINT32 p, UINT32 *l, IDWriteNumberSubstitution **o) { *l = n - p; *o = 0; return S_OK; }
    STDMETHODIMP SetScriptAnalysis(UINT32 p, UINT32, DWRITE_SCRIPT_ANALYSIS const *a) { if (!p) script = *a; return S_OK; }
    STDMETHODIMP SetLineBreakpoints(UINT32, UINT32, DWRITE_LINE_BREAKPOINT const *) { return S_OK; } STDMETHODIMP SetBidiLevel(UINT32, UINT32, UINT8, UINT8) { return S_OK; } STDMETHODIMP SetNumberSubstitution(UINT32, UINT32, IDWriteNumberSubstitution *) { return S_OK; }
};
static Source src;
static void family(IDWriteFont *font) { IDWriteFontFamily *m = 0; IDWriteLocalizedStrings *s = 0; WCHAR w[64] = L"-"; if (font) { font->GetFontFamily(&m); m->GetFamilyNames(&s); s->GetString(0, w, 64); } printf("%ls", w); }
static IDWriteFontFace *face(const WCHAR *name) { IDWriteFontCollection *c; f->GetSystemFontCollection(&c); UINT i; BOOL e = 0; c->FindFamilyName(name, &i, &e); if (!e) return 0; IDWriteFontFamily *m; IDWriteFont *t; IDWriteFontFace *r = 0; c->GetFontFamily(i, &m); m->GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, &t); t->CreateFontFace(&r); return r; }
static IDWriteTextLayout *layout(const WCHAR *s, float w, int align, int read, const WCHAR *name = L"Arial") { IDWriteTextFormat *m = 0; IDWriteTextLayout *l = 0; f->CreateTextFormat(name, 0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20, L"en-us", &m); m->SetTextAlignment((DWRITE_TEXT_ALIGNMENT)align); m->SetReadingDirection((DWRITE_READING_DIRECTION)read); f->CreateTextLayout(s, lstrlenW(s), m, w, 300, &l); return l; }
static void lines(IDWriteTextLayout *l) { DWRITE_LINE_METRICS m[12]; UINT n = 0; l->GetLineMetrics(m, 12, &n); for (UINT i = 0; i < n && i < 12; i++) printf(" [%u %u %u %.2f %.2f]", m[i].length, m[i].trailingWhitespaceLength, m[i].newlineLength, m[i].height + .0001, m[i].baseline + .0001); }
int main(int c, char **v)
{
    const char *k = c > 1 ? v[1] : "map"; setvbuf(stdout, 0, _IONBF, 0); DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory2), (IUnknown **)&f); IDWriteTextAnalyzer *a0; f->CreateTextAnalyzer(&a0); a0->QueryInterface(__uuidof(IDWriteTextAnalyzer1), (void **)&an);
    if (!strcmp(k, "map")) { IDWriteFontFallback *fb = 0; f->GetSystemFontFallback(&fb); for (const WCHAR *base : {L"Arial", L"Segoe UI", L"Consolas", L"Segoe UI Emoji", L"No Such Font"}) for (const WCHAR *p = controls; *p; p++) for (int way = 0; way < 3; way++)
    {
        WCHAR t[3] = {way == 1 ? L'a' : *p, way == 1 ? *p : way == 2 ? L'a' : (WCHAR)0, 0}; src.s = t; src.n = lstrlenW(t); IDWriteFont *font = 0; UINT got = 99; float scale = -1; HRESULT hr = fb->MapCharacters(&src, 0, src.n, 0, base, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, &got, &font, &scale);
        printf("%s%ls %04x %s: %08lx %u %.2f ", way ? "  " : "", base, *p, way == 1 ? "after a" : way ? "before a" : "alone", hr, got, scale); family(font); printf("\n");
    } }
    if (!strcmp(k, "lines")) for (const WCHAR *p = controls; *p; p++) for (int way = 0; way < 3; way++)
    {
        WCHAR t[4] = {way ? L'a' : *p, way ? *p : (WCHAR)0, way == 2 ? L'b' : (WCHAR)0, 0}; IDWriteTextLayout *l = layout(t, 300, 0, 0); DWRITE_CLUSTER_METRICS m[4]; UINT n = 0; l->GetClusterMetrics(m, 4, &n); printf("%04x %s:", *p, way == 2 ? "between" : way ? "after" : "alone"); lines(l);
        for (UINT i = 0; i < n && i < 4; i++) printf(" %.2f/%u%u%u%u%u%u", m[i].width + .0001, m[i].length, m[i].canWrapLineAfter, m[i].isWhitespace, m[i].isNewline, m[i].isSoftHyphen, m[i].isRightToLeft); printf("\n");
    }
    static const struct { const WCHAR *font, *s; } parts[] = {{L"Arial", L"one two, a-b (c) 12.5%"}, {L"Arial", L"a\x301 x\xa0y\x2003z\x2009w\tq"}, {L"Arial", L"\x5e9\x5dc\x5d5\x5dd \x5d0\x5d1"}, {L"Arial", L"\x643\x62a\x627\x628 \x628\x633\x645"}, {L"Arial", L"\x41f\x440\x438 \x3b1\x3b2"}, {L"MS Gothic", L"\x65e5\x672c\x8a9e\x3001\x304b\x306a\x3002\x30ab\x3000" L"ab c"}, {L"Consolas", L"if (x) y"}, {L"Arial", L"office fi"}};
    if (!strcmp(k, "chances") || !strcmp(k, "spread")) for (auto &t : parts)
    {
        IDWriteFontFace *ff = face(t.font); UINT n = lstrlenW(t.s), glyphs = 0; printf("%ls %u:%s\n", t.font, n, ff ? "" : " none"); if (!ff) continue; src.s = t.s; src.n = n; an->AnalyzeScript(&src, 0, n, &src);
        UINT16 map[64], g[64]; DWRITE_SHAPING_TEXT_PROPERTIES tp[64]; DWRITE_SHAPING_GLYPH_PROPERTIES gp[64]; float adv[64]; DWRITE_GLYPH_OFFSET off[64]; BOOL rtl = t.s[0] >= 0x590 && t.s[0] < 0x700;
        HRESULT hr = an->GetGlyphs(t.s, n, ff, FALSE, rtl, &src.script, L"en-us", 0, 0, 0, 0, 64, map, tp, g, gp, &glyphs); hr = an->GetGlyphPlacements(t.s, map, tp, n, g, gp, glyphs, ff, 20, FALSE, rtl, &src.script, L"en-us", 0, 0, 0, adv, off);
        DWRITE_JUSTIFICATION_OPPORTUNITY o[64]; memset(o, 0, sizeof o); hr = an->GetJustificationOpportunities(ff, 20, src.script, n, glyphs, t.s, map, gp, o);
        if (*k == 'c') { printf("  hr %08lx, %u glyphs\n", hr, glyphs); for (UINT i = 0; i < glyphs; i++) { UINT ch = 0; while (ch + 1 < n && map[ch] != i) ch++; printf("  %u %04x j%u: %.2f %.2f %.2f pri %u %u residual %u%u edges %u%u\n", i, map[ch] == i ? t.s[ch] : 0, gp[i].justification, o[i].expansionMinimum + .0001, o[i].expansionMaximum > 1e6 ? -1. : o[i].expansionMaximum + .0001, o[i].compressionMaximum + .0001, o[i].expansionPriority, o[i].compressionPriority, o[i].allowResidualExpansion, o[i].allowResidualCompression, o[i].applyToLeadingEdge, o[i].applyToTrailingEdge); } continue; }
        float sum = 0; for (UINT i = 0; i < glyphs; i++) sum += adv[i];
        for (float d : {-60.f, -15.f, -4.f, 0.f, 3.f, 12.f, 40.f, 100.f, 400.f}) { float ja[64]; DWRITE_GLYPH_OFFSET jo[64]; memset(ja, 0, sizeof ja); memset(jo, 0, sizeof jo); hr = an->JustifyGlyphAdvances(sum + d, glyphs, o, adv, off, ja, jo); printf("  %+.0f: %08lx", d, hr); for (UINT i = 0; i < glyphs; i++) { printf(" %.2f", ja[i] - adv[i] + .0001); if (jo[i].advanceOffset != off[i].advanceOffset) printf("(%.2f)", jo[i].advanceOffset - off[i].advanceOffset + .0001); } printf("\n"); }
    }
    static const struct { const char *name; const WCHAR *s; int read; } text[] = {{"words", L"one two three four five six", 0}, {"breaks", L"one two\nthree four five six\n\nseven eight", 0}, {"long", L"extraordinarily big words", 0}, {"spaces", L"one  two   three  four ", 0}, {"tabs", L"one\ttwo three\tfour five", 0}, {"hebrew", L"\x5e9\x5dc\x5d5\x5dd \x5d0\x5d1 \x5d2\x5d3\x5d4 \x5d5\x5d6", 1}, {"mixed", L"ab \x5e9\x5dc\x5d5\x5dd cd \x5d0\x5d1 ef gh", 0}, {"kana", L"\x65e5\x672c\x8a9e\x3001\x304b\x306a\x3002\x30ab\x30bf\x30ab\x30ca\x65e5\x672c", 0}};
    if (!strcmp(k, "layout")) for (auto &t : text) for (float w : {75.f, 100.f, 130.f, 210.f})
    {
        IDWriteTextLayout *l = layout(t.s, w, 3, t.read, *t.name == 'k' ? L"MS Gothic" : L"Arial"); DWRITE_TEXT_METRICS m; l->GetMetrics(&m); printf("%s %.0f: %.2f %.2f %.2f %.2f %u lines", t.name, w, m.left + .0001, m.width + .0001, m.widthIncludingTrailingWhitespace + .0001, m.height + .0001, m.lineCount); lines(l); printf("\n ");
        DWRITE_CLUSTER_METRICS cm[64]; UINT n = 0; l->GetClusterMetrics(cm, 64, &n); for (UINT i = 0; i < n; i++) printf(" %.2f", cm[i].width + .0001); printf("\n ");
        for (UINT p = 0; p < (UINT)lstrlenW(t.s); p++) { float x, y; DWRITE_HIT_TEST_METRICS h; l->HitTestTextPosition(p, 0, &x, &y, &h); printf(" %.2f+%.2f", h.left + .0001, h.width + .0001); } printf("\n");
    }
    if (!strcmp(k, "classes"))   // 每个字单独问：撑多少、收多少、先后、两边
    {
        IDWriteFontFace *ff = face(L"Arial"); char last[96] = "", now[96]; UINT from = 0;
        for (UINT u = 1; u <= 0x10000; u++)
        {
            WCHAR t[2] = {(WCHAR)u, 0}; now[0] = 0;
            if (u < 0x10000 && (u < 0xd800 || u > 0xdfff)) { src.s = t; src.n = 1; memset(&src.script, 0, sizeof src.script); an->AnalyzeScript(&src, 0, 1, &src); UINT16 map[8], g[8]; UINT n = 0; DWRITE_SHAPING_TEXT_PROPERTIES tp[8]; DWRITE_SHAPING_GLYPH_PROPERTIES gp[8]; DWRITE_JUSTIFICATION_OPPORTUNITY o[8]; memset(o, 0, sizeof o); memset(gp, 0, sizeof gp);
                HRESULT hr = an->GetGlyphs(t, 1, ff, FALSE, FALSE, &src.script, L"en-us", 0, 0, 0, 0, 8, map, tp, g, gp, &n); hr = an->GetJustificationOpportunities(ff, 20, src.script, 1, n, t, map, gp, o);
                sprintf(now, "%08lx %u: %.2f %.2f %.2f %u %u %u%u%u%u", hr, n, o[0].expansionMinimum + .0001, o[0].expansionMaximum > 1e6 ? -1. : o[0].expansionMaximum + .0001, o[0].compressionMaximum + .0001, o[0].expansionPriority, o[0].compressionPriority, o[0].allowResidualExpansion, o[0].allowResidualCompression, o[0].applyToLeadingEdge, o[0].applyToTrailingEdge); }
            if (strcmp(now, last)) { if (*last) printf("%04x-%04x %s\n", from, u - 1, last); from = u; strcpy(last, now); }
        }
    }
    if (!strcmp(k, "least")) for (float least : {0.f, 3.f}) for (float d : {1.f, 2.9f, 3.1f, 5.f, 6.1f, 9.f, 30.f})   // 至少要撑这么多：不够怎么分
    {
        DWRITE_JUSTIFICATION_OPPORTUNITY o[4]; memset(o, 0, sizeof o); for (int i = 0; i < 3; i++) { o[i].expansionMinimum = least; o[i].expansionMaximum = 4 + i; o[i].expansionPriority = 1; o[i].applyToTrailingEdge = 1; } o[3].expansionMaximum = 2; o[3].expansionPriority = 2; o[3].applyToLeadingEdge = o[3].applyToTrailingEdge = 1;
        float adv[4] = {10, 10, 10, 10}, ja[4] = {}; DWRITE_GLYPH_OFFSET off[4] = {}, jo[4] = {}; HRESULT hr = an->JustifyGlyphAdvances(40 + d, 4, o, adv, off, ja, jo); printf("least %.0f %+.1f: %08lx", least, d, hr); for (int i = 0; i < 4; i++) printf(" %.2f(%.2f)", ja[i] + .0001, jo[i].advanceOffset + .0001); printf("\n");
    }
    printf("done\n"); TerminateProcess(GetCurrentProcess(), 0);
}
