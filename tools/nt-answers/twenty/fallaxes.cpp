// Font fallback asked with axis values (IDWriteFontFallback1): which face, how long a run, and its axes.
// SPDX-License-Identifier: LGPL-2.1-or-later
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>

struct Text : IDWriteTextAnalysisSource
{
    const WCHAR *text, *locale;
    STDMETHODIMP QueryInterface(REFIID id, void **out)
    {
        *out = 0;
        if (id != __uuidof(IUnknown) && id != __uuidof(IDWriteTextAnalysisSource)) return E_NOINTERFACE;
        *out = this;
        return S_OK;
    }
    STDMETHODIMP_(ULONG) AddRef() { return 2; }
    STDMETHODIMP_(ULONG) Release() { return 1; }
    STDMETHODIMP GetTextAtPosition(UINT32 at, WCHAR const **out, UINT32 *count)
    {
        UINT32 all = lstrlenW(text);
        *out = at < all ? text + at : 0;
        *count = at < all ? all - at : 0;
        return S_OK;
    }
    STDMETHODIMP GetTextBeforePosition(UINT32 at, WCHAR const **out, UINT32 *count) { *out = at ? text : 0; *count = at; return S_OK; }
    STDMETHODIMP_(DWRITE_READING_DIRECTION) GetParagraphReadingDirection() { return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
    STDMETHODIMP GetLocaleName(UINT32 at, UINT32 *count, WCHAR const **out) { *out = locale; *count = lstrlenW(text) - at; return S_OK; }
    STDMETHODIMP GetNumberSubstitution(UINT32 at, UINT32 *count, IDWriteNumberSubstitution **out) { *out = 0; *count = lstrlenW(text) - at; return S_OK; }
};

static IDWriteFactory7 *factory;
static IDWriteFontFallback1 *fallback;
static IDWriteFontCollection *normal;
static IDWriteFontCollection2 *typographic;

static void name_of(IDWriteLocalizedStrings *names, WCHAR *out)
{
    UINT32 i = 0; BOOL found = FALSE;
    out[0] = 0;
    if (!names) return;
    names->FindLocaleName(L"en-us", &i, &found);
    names->GetString(found ? i : 0, out, 100);
}

static void tag(UINT32 t) { if (!t) { printf("empty"); return; } printf("%c%c%c%c", t & 255, (t >> 8) & 255, (t >> 16) & 255, t >> 24); }

// The family a face belongs to, looked up by its file: what stands in for a font keeps its own name inside.
static const WCHAR *const families[] = {L"Segoe UI", L"Yu Gothic UI", L"Microsoft JhengHei UI", L"Microsoft YaHei UI", L"Malgun Gothic", L"Segoe UI Emoji",
    L"Segoe UI Symbol", L"Arial", L"Consolas", L"Symbol", L"Leelawadee UI", L"Nirmala UI", L"Cambria Math", L"Segoe UI Variable Text", L"Bahnschrift"};

static BOOL same_file(IDWriteFontFace *a, IDWriteFontFace *b)
{
    IDWriteFontFile *x = 0, *y = 0; UINT32 n = 1; const void *k, *l; UINT32 i, j; BOOL same;
    if (a->GetIndex() != b->GetIndex()) return FALSE;
    a->GetFiles(&n, &x); n = 1; b->GetFiles(&n, &y);
    same = SUCCEEDED(x->GetReferenceKey(&k, &i)) && SUCCEEDED(y->GetReferenceKey(&l, &j)) && i == j && !memcmp(k, l, i);
    x->Release(); y->Release();
    return same;
}

static BOOL belongs(IDWriteFontFace *face, const WCHAR *name)
{
    UINT32 i, n; BOOL found = FALSE, same = FALSE; IDWriteFontFamily *family;
    if (FAILED(normal->FindFamilyName(name, &i, &found)) || !found) return FALSE;
    normal->GetFontFamily(i, &family);
    for (i = 0, n = family->GetFontCount(); i < n && !same; i++)
    {
        IDWriteFont *font; IDWriteFontFace *other = 0;
        family->GetFont(i, &font);
        if (SUCCEEDED(font->CreateFontFace(&other))) { same = same_file(face, other); other->Release(); }
        font->Release();
    }
    family->Release();
    return same;
}

static void face_out(IDWriteFontFace5 *face, BOOL all)
{
    WCHAR name[100]; IDWriteLocalizedStrings *names = 0; DWRITE_FONT_AXIS_VALUE v[20]; UINT32 n, i;
    if (!face) { printf(" none"); return; }
    face->GetFamilyNames(&names); name_of(names, name);
    for (auto known : families) if (belongs(face, known)) { lstrcpyW(name, known); break; }
    printf(" %ls w%d s%d x%d sim%d", name, face->GetWeight(), face->GetStretch(), face->GetStyle(), face->GetSimulations());
    if (!all) return;
    n = face->GetFontAxisValueCount();
    printf(" var%d", face->HasVariations());
    if (n <= 20 && SUCCEEDED(face->GetFontAxisValues(v, n))) for (i = 0; i < n; i++) { printf(" "); tag(v[i].axisTag); printf("=%.2f", v[i].value); }
}

static void code(const WCHAR *s) { for (; *s; s++) printf("%x%s", *s, s[1] ? "," : ""); }

static void ask(const WCHAR *locale, const WCHAR *text, UINT32 at, UINT32 length, IDWriteFontCollection *from, const WCHAR *base,
        const DWRITE_FONT_AXIS_VALUE *values, UINT32 count, BOOL all)
{
    Text source; UINT32 mapped = 99; FLOAT scale = 9; IDWriteFontFace5 *face = (IDWriteFontFace5 *)0;
    HRESULT hr;
    source.text = text; source.locale = locale;
    hr = fallback->MapCharacters(&source, at, length, from, base, values, count, &mapped, &scale, &face);
    printf("%08lx %u %.2f", hr, mapped, scale);
    face_out(SUCCEEDED(hr) ? face : 0, all);
    printf("\n");
}

static const WCHAR *const texts[] = {L"\x00b0", L"0\x00b0", L"X ", L"\x53ef\x7231", L"a\x53ef", L"\x53ef\x0061", L"\xd83d\xde00", L"\x2192", L"\xe70f", L"\x00e9", L"\xac00", L"\x0e01", L"\x0627", L"\x0905"};

int main(int argc, char **argv)
{
    const char *what = argc > 1 && *argv[1] ? argv[1] : "texts";
    IDWriteFontFallback *first = 0; HRESULT hr;
    static const DWRITE_FONT_AXIS_VALUE plain[] = {{DWRITE_FONT_AXIS_TAG_WEIGHT, 400}, {DWRITE_FONT_AXIS_TAG_WIDTH, 100}, {DWRITE_FONT_AXIS_TAG_ITALIC, 0}, {DWRITE_FONT_AXIS_TAG_SLANT, 0}, {DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, 14}};

    setvbuf(stdout, 0, _IONBF, 0);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory7), (IUnknown **)&factory);
    if (!factory) { printf("no factory\n"); return 0; }
    factory->GetSystemFontFallback(&first);
    hr = first->QueryInterface(__uuidof(IDWriteFontFallback1), (void **)&fallback);
    if (FAILED(hr)) { printf("no new fallback %lx\n", hr); return 0; }
    ((IDWriteFactory *)factory)->GetSystemFontCollection(&normal, FALSE);
    ((IDWriteFactory6 *)factory)->GetSystemFontCollection(FALSE, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC, &typographic);

    if (!strcmp(what, "texts"))
        for (auto base : {(const WCHAR *)0, L"Segoe UI", L"No Such Font", L"Arial"})
            for (auto t : texts)
            {
                printf("%ls ", base ? base : L"-"); code(t); printf(": ");
                ask(L"en-us", t, 0, lstrlenW(t), normal, base, plain, 5, FALSE);
            }
    if (!strcmp(what, "variable"))
        for (auto base : {L"Segoe UI Variable", L"Segoe UI Variable Text", L"Bahnschrift"})
            for (auto t : {L"\x00b0", L"X ", L"\x53ef\x7231", L"a\x53ef"})
                for (int k : {400, 600})
                {
                    DWRITE_FONT_AXIS_VALUE v[5]; memcpy(v, plain, sizeof(v)); v[0].value = k;
                    printf("%ls w%d ", base, k); code(t); printf(": "); ask(L"en-us", t, 0, lstrlenW(t), normal, base, v, 5, TRUE);
                }
    if (!strcmp(what, "locales"))
        for (auto l : {L"zh-cn", L"zh-tw", L"ja-jp", L"ko-kr", L""})
            for (auto t : {L"\x53ef", L"\x7231", L"\x56fe", L"\x3042", L"\xac00", L"\x2460"})
            {
                printf("%ls ", l); code(t); printf(": "); ask(l, t, 0, lstrlenW(t), normal, L"Segoe UI", plain, 5, FALSE);
            }
    if (!strcmp(what, "weights"))
        for (auto t : {L"a", L"\x53ef", L"\x7231"})
            for (float k : {1.0f, 100.0f, 290.0f, 350.0f, 400.5f, 500.0f, 600.0f, 700.0f, 900.0f, 1000.0f, 1500.0f, 0.0f, -5.0f})
            {
                DWRITE_FONT_AXIS_VALUE v[5]; memcpy(v, plain, sizeof(v)); v[0].value = k;
                code(t); printf(" weight %.1f: ", k); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", v, 5, FALSE);
            }
    if (!strcmp(what, "shapes"))
        for (auto t : {L"a", L"\x53ef", L"\x7231"})
        {
            static const float s[][3] = {{100, 1, 0}, {100, 0, -12}, {100, 0, -20}, {100, 1, -12}, {100, 0.5f, 0}, {100, 0, 12}, {75, 0, 0}, {87.5f, 0, 0}, {62.5f, 0, 0}, {125, 0, 0}, {200, 0, 0}, {0, 0, 0}};
            for (auto &x : s)
            {
                DWRITE_FONT_AXIS_VALUE v[5]; memcpy(v, plain, sizeof(v)); v[1].value = x[0]; v[2].value = x[1]; v[3].value = x[2];
                code(t); printf(" width %.1f italic %.1f slant %.1f: ", x[0], x[1], x[2]); ask(L"en-us", t, 0, 1, normal, L"Arial", v, 5, FALSE);
            }
        }
    if (!strcmp(what, "values"))
        for (auto t : {L"a", L"\x53ef"})
        {
            static const DWRITE_FONT_AXIS_VALUE bold[] = {{DWRITE_FONT_AXIS_TAG_WEIGHT, 700}}, twice[] = {{DWRITE_FONT_AXIS_TAG_WEIGHT, 700}, {DWRITE_FONT_AXIS_TAG_WEIGHT, 400}},
                odd[] = {{DWRITE_MAKE_FONT_AXIS_TAG('a','b','c','d'), 5}, {DWRITE_FONT_AXIS_TAG_WEIGHT, 700}}, slanted[] = {{DWRITE_FONT_AXIS_TAG_SLANT, -20}}, italic[] = {{DWRITE_FONT_AXIS_TAG_ITALIC, 1}};
            code(t); printf(" no list: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", 0, 0, TRUE);
            code(t); printf(" an empty list: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", plain, 0, TRUE);
            code(t); printf(" weight alone: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", bold, 1, TRUE);
            code(t); printf(" weight twice: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", twice, 2, TRUE);
            code(t); printf(" an unknown one: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", odd, 2, TRUE);
            code(t); printf(" slant alone: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", slanted, 1, TRUE);
            code(t); printf(" italic alone: "); ask(L"en-us", t, 0, 1, normal, L"Segoe UI", italic, 1, TRUE);
        }
    if (!strcmp(what, "names"))
        for (auto base : {L"Segoe UI Light", L"Segoe UI Semibold", L"Arial Black", L"Arial Narrow", L"segoe ui", L"", L"Segoe UI Emoji", L"Segoe UI Symbol", L"Symbol", L"Microsoft YaHei UI Light"})
            for (auto t : {L"a", L"\x53ef", L"1"})
            {
                printf("%ls ", base); code(t); printf(" normal: "); ask(L"en-us", t, 0, 1, normal, base, plain, 5, FALSE);
                printf("%ls ", base); code(t); printf(" typographic: "); ask(L"en-us", t, 0, 1, typographic, base, plain, 5, FALSE);
                printf("%ls ", base); code(t); printf(" no collection: "); ask(L"en-us", t, 0, 1, 0, base, plain, 5, FALSE);
            }
    if (!strcmp(what, "runs"))
    {
        static const WCHAR mixed[] = L"ab\x53ef\x7231 \x56fe\x3042\xac00 1\xd83d\xde00\x00b0x";
        UINT32 all = lstrlenW(mixed), at;
        for (auto base : {L"Segoe UI", L"No Such Font", L"Microsoft YaHei UI"})
            for (auto l : {L"en-us", L"zh-cn"})
                for (at = 0; at < all; at++) { printf("%ls %ls from %u: ", base, l, at); ask(l, mixed, at, all - at, normal, base, plain, 5, FALSE); }
    }
    if (!strcmp(what, "pairs"))
        for (auto l : {L"en-us", L"zh-cn", L"zh-tw", L"ja-jp", L"ko-kr"})
            for (auto t : {L"\x56fe\x3042", L"\x3042\x56fe", L"\x56f3\x3042", L"\x3042\x56f3", L"\x56f3\x56fe", L"\x56fe\x56f3", L"\x7231\x3001", L"\x3001\x7231", L"\x53ef\x3001", L"\x7231\xff0c", L"\x53ef\xff0c\x7231",
                    L"\x7231\x3105", L"\xac00\x53ef", L"\xac00\x7231", L"\x53ef\xac00", L"\x3042\x30a2", L"\x3042\xff71", L"\x7231\x2014", L"\x2014\x7231", L"\x7231\x00b7\x7231", L"\x7231 \x53ef", L"\x3000\x7231", L"\x7231\x3000", L"\x2460\x7231"})
            {
                printf("%ls ", l); code(t); printf(": "); ask(l, t, 0, lstrlenW(t), normal, 0, plain, 5, FALSE);
            }
    if (!strcmp(what, "wrong"))
    {
        UINT32 mapped = 99; FLOAT scale = 9; IDWriteFontFace5 *face = 0; Text source; source.text = L"a\x53ef"; source.locale = L"en-us";
        printf("no length: "); ask(L"en-us", L"a", 0, 0, normal, L"Segoe UI", plain, 5, FALSE);
printf("no length, no such font: "); ask(L"en-us", L"a", 0, 0, normal, L"No Such Font", plain, 5, FALSE);
        printf("no length, no font: "); ask(L"en-us", L"a", 0, 0, normal, 0, plain, 5, FALSE);
        printf("no length, other script: "); ask(L"en-us", L"\x53ef", 0, 0, normal, L"Segoe UI", plain, 5, FALSE);
        source.text = L"a"; source.locale = L"en-us";
        for (auto base : {L"Segoe UI", L"Arial", L"Segoe UI Light", L"Arial Black", L"Consolas", L"Cambria Math", L"Segoe UI Emoji"})
            for (int k = 0; k < 4; k++)
            {
                DWRITE_FONT_AXIS_VALUE v[5], got[12]; UINT32 n, i; memcpy(v, plain, sizeof(v));
                if (k & 1) v[0].value = 700;
                if (k & 2) { v[2].value = 1; v[3].value = -12; }
                face = 0; fallback->MapCharacters(&source, 0, 1, normal, base, v, 5, &mapped, &scale, &face);
                printf("%ls %d:", base, k); face_out(face, TRUE);
                if (!face) { printf("\n"); continue; }
                n = face->GetFontAxisValueCount();
                { IDWriteFontResource *own = 0; face->GetFontResource(&own); printf(" | its file has %d:", own ? own->GetFontAxisCount() : -1);
                  if (own && own->GetFontAxisCount() <= 12) { own->GetDefaultFontAxisValues(got, own->GetFontAxisCount()); for (i = 0; i < own->GetFontAxisCount(); i++) { printf(" "); tag(got[i].axisTag); printf(" %d", own->GetFontAxisAttributes(i)); } } }
                for (i = 0; i < 12; i++) { got[i].axisTag = (DWRITE_FONT_AXIS_TAG)0x2e2e2e2e; got[i].value = 7; }
                hr = face->GetFontAxisValues(got, n - 1); printf(" | one less %08lx ", hr); tag(got[0].axisTag);
                hr = face->GetFontAxisValues(got, n + 1); printf(" | one more %08lx ", hr); tag(got[0].axisTag); printf(" "); tag(got[n].axisTag); printf(" %.1f\n", got[n].value);
            }
    }
    TerminateProcess(GetCurrentProcess(), 0);
}
