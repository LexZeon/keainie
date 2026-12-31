/* SPDX-License-Identifier: MIT */
/* 自己拼字体替补规则：IDWriteFontFallbackBuilder::AddMapping、AddMappings、CreateFontFallback（微软文档）。
 * XAML 排每一段字都先抄一份系统的规则、前面加上自己的。选中的字体各台机器不一样，只打印是哪一条规则的、还是和系统的一样。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>

typedef struct { IDWriteTextAnalysisSource iface; const WCHAR *text; UINT32 length; const WCHAR *locale; } Source;
static HRESULT STDMETHODCALLTYPE source_query(IDWriteTextAnalysisSource *s, REFIID id, void **o) { if (IsEqualIID(id, &IID_IUnknown) || IsEqualIID(id, &IID_IDWriteTextAnalysisSource)) return *o = s, S_OK; return *o = 0, E_NOINTERFACE; }
static ULONG STDMETHODCALLTYPE source_count(IDWriteTextAnalysisSource *s) { (void)s; return 2; }
static HRESULT STDMETHODCALLTYPE source_at(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n) { Source *o = (Source *)s; *text = at < o->length ? o->text + at : 0, *n = at < o->length ? o->length - at : 0; return S_OK; }
static HRESULT STDMETHODCALLTYPE source_before(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n) { Source *o = (Source *)s; *text = at && at <= o->length ? o->text : 0, *n = at && at <= o->length ? at : 0; return S_OK; }
static DWRITE_READING_DIRECTION STDMETHODCALLTYPE source_way(IDWriteTextAnalysisSource *s) { (void)s; return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
static HRESULT STDMETHODCALLTYPE source_locale(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, const WCHAR **locale) { Source *o = (Source *)s; *n = o->length - at, *locale = o->locale; return S_OK; }
static HRESULT STDMETHODCALLTYPE source_numbers(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, IDWriteNumberSubstitution **sub) { *n = ((Source *)s)->length - at, *sub = 0; return S_OK; }
static IDWriteTextAnalysisSourceVtbl source_table = {source_query, source_count, source_count, source_at, source_before, source_way, source_locale, source_numbers};

static IDWriteFactory2 *factory;
static IDWriteFontFallback *sys;
static IDWriteFontCollection *all;

static HRESULT pick(IDWriteFontFallback *f, const WCHAR *locale, const WCHAR *base, const WCHAR *text, WCHAR *name, UINT32 *count, float *scale)
{
    Source s = {{&source_table}, text, (UINT32)lstrlenW(text), locale};
    IDWriteFont *font = NULL; IDWriteFontFamily *family = NULL; IDWriteLocalizedStrings *names = NULL;
    HRESULT hr = IDWriteFontFallback_MapCharacters(f, &s.iface, 0, s.length, all, base, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, count, &font, scale);
    lstrcpyW(name, L"none"); if (FAILED(hr) || !font) return hr;
    IDWriteFont_GetFontFamily(font, &family); IDWriteFontFamily_GetFamilyNames(family, &names); IDWriteLocalizedStrings_GetString(names, 0, name, 128);
    IDWriteLocalizedStrings_Release(names); IDWriteFontFamily_Release(family); IDWriteFont_Release(font); return hr;
}
static void show(const char *what, IDWriteFontFallback *f)
{
    static const WCHAR *const texts[] = {L"A", L"a", L"Aa", L"\x4e2d", L"A\x4e2d", L"\xd83d\xde00"}, *const locales[] = {L"en-US", L"ja-JP", L"ja", L"zh-CN", L""}, *const bases[] = {NULL, L"Arial"};
    unsigned t, l, b; printf("%s\n", what); if (!f) { printf("  nothing\n"); return; }
    for (b = 0; b < 2; b++) for (l = 0; l < 5; l++) for (t = 0; t < 6; t++)
    {
        WCHAR mine[128], theirs[128]; UINT32 n = 77, m = 77; float x = -1, y = -1;
        HRESULT hr = pick(f, locales[l], bases[b], texts[t], mine, &n, &x); BOOL known = !wcscmp(mine, L"Courier New") || !wcscmp(mine, L"Times New Roman") || !wcscmp(mine, L"Arial") || !wcscmp(mine, L"none");
        if (!known) { pick(sys, locales[l], bases[b], texts[t], theirs, &m, &y); wcscpy(mine, wcscmp(mine, theirs) ? L"other" : L"system's"); }
        printf("  %d %ls %u: %08lx %ls %u %g\n", b, locales[l], t, (unsigned long)hr, mine, n, x);
    }
}
static IDWriteFontFallbackBuilder *fresh(void) { IDWriteFontFallbackBuilder *b = NULL; HRESULT hr = IDWriteFactory2_CreateFontFallbackBuilder(factory, &b); if (FAILED(hr)) printf("builder %08lx\n", (unsigned long)hr); return b; }
static void map(IDWriteFontFallbackBuilder *b, UINT32 first, UINT32 last, const WCHAR *family, IDWriteFontCollection *c, const WCHAR *locale, const WCHAR *base, float scale)
{
    DWRITE_UNICODE_RANGE r = {first, last}; HRESULT hr = IDWriteFontFallbackBuilder_AddMapping(b, &r, 1, &family, 1, c, locale, base, scale); if (FAILED(hr)) printf("map %08lx\n", (unsigned long)hr);
}
static void take(IDWriteFontFallbackBuilder *b, IDWriteFontFallback *f) { HRESULT hr = IDWriteFontFallbackBuilder_AddMappings(b, f); if (hr) printf("take %08lx\n", (unsigned long)hr); }
static IDWriteFontFallback *done(IDWriteFontFallbackBuilder *b) { IDWriteFontFallback *f = NULL; HRESULT hr = IDWriteFontFallbackBuilder_CreateFontFallback(b, &f); if (hr) printf("create %08lx\n", (unsigned long)hr); return f; }

int main(void)
{
    static const WCHAR C[] = L"Courier New", T[] = L"Times New Roman"; IDWriteFontFallbackBuilder *b, *b2; IDWriteFontFallback *f, *g; HRESULT hr;
    setvbuf(stdout, NULL, _IONBF, 0);
    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory2, (IUnknown **)&factory); if (FAILED(hr)) { printf("factory %08lx\n", (unsigned long)hr); return 1; }
    IDWriteFactory2_GetSystemFontFallback(factory, &sys); IDWriteFactory2_GetSystemFontCollection(factory, &all, FALSE);
    b = fresh(); show("empty", done(b));
    b = fresh(); map(b, 'A', 'Z', C, NULL, NULL, NULL, 1.5f); take(b, sys); show("mine, then the system's", done(b));
    b = fresh(); take(b, sys); map(b, 'A', 'Z', C, NULL, NULL, NULL, 1.5f); show("the system's, then mine", done(b));
    b = fresh(); take(b, sys); show("the system's alone", done(b));
    b = fresh(); map(b, 'A', 'Z', T, NULL, L"ja-JP", NULL, 1); map(b, 'A', 'z', C, NULL, NULL, NULL, 2); show("a locale, then any", done(b));
    b = fresh(); map(b, 'A', 'z', C, NULL, NULL, NULL, 2); map(b, 'A', 'Z', T, NULL, L"ja-JP", NULL, 1); show("any, then a locale", done(b));
    b = fresh(); map(b, 'A', 'Z', T, NULL, L"ja-JP", NULL, 1); show("one locale alone", done(b));
    b = fresh(); map(b, 'A', 'Z', T, NULL, L"ja", NULL, 1); map(b, 'A', 'Z', C, NULL, L"zh-Hans", NULL, 1); show("only the language", done(b));
    b = fresh(); map(b, 'A', 'z', C, NULL, NULL, NULL, 2); map(b, 'A', 'Z', T, all, NULL, NULL, 1); show("a collection of its own later", done(b));
    b = fresh(); map(b, 'A', 'z', C, NULL, NULL, L"Arial", 2); map(b, 'A', 'z', T, NULL, NULL, NULL, 1); show("for one base", done(b));
    b = fresh(); map(b, 'A', 'Z', C, NULL, NULL, NULL, 1.5f); map(b, 'A', 'Z', T, NULL, L"ja-JP", NULL, 1); f = done(b); map(b, 'a', 'z', T, NULL, NULL, NULL, 1); show("made before more came", f);
    b2 = fresh(); map(b2, 'a', 'z', T, NULL, NULL, NULL, 3); if (f) { take(b2, f); IDWriteFontFallback_Release(f); } IDWriteFontFallbackBuilder_Release(b); take(b2, sys); g = done(b2); IDWriteFontFallbackBuilder_Release(b2); show("a made one taken", g);
    if (g) { b = fresh(); take(b, g); IDWriteFontFallback_Release(g); show("taken again", done(b)); }
    b = fresh(); hr = IDWriteFontFallbackBuilder_AddMappings(b, NULL); printf("take nothing %08lx\n", (unsigned long)hr); printf("done\n"); return 0;
}
