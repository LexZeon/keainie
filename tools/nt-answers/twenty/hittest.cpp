// SPDX-License-Identifier: LGPL-2.1-or-later
// 排好的一段字：点在哪个字上、某个字在哪里、一段选中占哪几块。参数 point / pos / range / edge。库 dwrite ole32
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <dwrite_1.h>
#ifdef __GNUC__   // 不链 C++ 运行库也编得过
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
static IDWriteFactory *f;
struct Box : IDWriteInlineObject
{
    STDMETHODIMP QueryInterface(REFIID, void **o) { *o = this; return S_OK; } STDMETHODIMP_(ULONG) AddRef() { return 2; } STDMETHODIMP_(ULONG) Release() { return 1; }
    STDMETHODIMP Draw(void *, IDWriteTextRenderer *, FLOAT, FLOAT, BOOL, BOOL, IUnknown *) { return S_OK; }
    STDMETHODIMP GetMetrics(DWRITE_INLINE_OBJECT_METRICS *m) { m->width = 30; m->height = 40; m->baseline = 32; m->supportsSideways = FALSE; return S_OK; }
    STDMETHODIMP GetOverhangMetrics(DWRITE_OVERHANG_METRICS *m) { memset(m, 0, sizeof *m); return S_OK; }
    STDMETHODIMP GetBreakConditions(DWRITE_BREAK_CONDITION *a, DWRITE_BREAK_CONDITION *b) { *a = *b = DWRITE_BREAK_CONDITION_NEUTRAL; return S_OK; }
};
static Box *box() { static void *raw[4]; static Box b; (void)raw; return &b; }
struct Text { const char *name; const WCHAR *s; float w; int align, para, read, what; };
static const Text texts[] = {
    {"plain", L"Hello", 300, 0, 0, 0, 0}, {"spaces", L" ab  c  ", 300, 0, 0, 0, 0}, {"empty", L"", 300, 0, 0, 0, 0}, {"lines", L"ab\ncd\r\n\nef\n", 300, 0, 0, 0, 0},
    {"wrapped", L"one two three four", 80, 0, 0, 0, 0}, {"centred", L"one two three", 80, 2, 2, 0, 0}, {"trailing", L"one two  ", 120, 1, 1, 0, 0},
    {"hebrew", L"\x5e9\x5dc\x5d5\x5dd", 200, 0, 0, 0, 0}, {"mixed", L"ab \x5e9\x5dc\x5d5 12 cd", 300, 0, 0, 0, 0}, {"rtl", L"ab \x5e9\x5dc\x5d5 cd", 200, 0, 0, 1, 0},
    {"marks", L"ae\x301\x302x", 300, 0, 0, 0, 0}, {"emoji", L"a\xd83d\xde00z", 300, 0, 0, 0, 0}, {"object", L"ab#cd", 300, 0, 0, 0, 1}, {"trimmed", L"one two three four", 80, 0, 0, 0, 2}, {"sizes", L"aBc de", 300, 0, 0, 0, 3}, {"nowrap", L"one two three four", 60, 2, 0, 0, 4}, {"justified", L"one two three four", 100, 3, 0, 0, 0},
};
static IDWriteTextLayout *make(const Text &t)
{
    IDWriteTextFormat *m = 0; IDWriteTextLayout *l = 0; f->CreateTextFormat(L"Arial", 0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20, L"en-us", &m);
    m->SetTextAlignment((DWRITE_TEXT_ALIGNMENT)t.align); m->SetParagraphAlignment((DWRITE_PARAGRAPH_ALIGNMENT)t.para); m->SetReadingDirection((DWRITE_READING_DIRECTION)t.read); if (t.what == 2 || t.what == 4) m->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    f->CreateTextLayout(t.s, lstrlenW(t.s), m, t.w, 200, &l); DWRITE_TEXT_RANGE two = {2, 1}, one = {1, 1};
    if (t.what == 1) l->SetInlineObject(box(), two); if (t.what == 2) { IDWriteInlineObject *e = 0; DWRITE_TRIMMING r = {DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0}; f->CreateEllipsisTrimmingSign(m, &e); l->SetTrimming(&r, e); } if (t.what == 3) l->SetFontSize(40, one);
    return l;
}
static void show(const DWRITE_HIT_TEST_METRICS &m) { printf(" %u+%u (%.2f %.2f %.2f %.2f) %u %d%d", m.textPosition, m.length, m.left + 0.0001, m.top + 0.0001, m.width + 0.0001, m.height + 0.0001, m.bidiLevel, m.isText, m.isTrimmed); }
int main(int c, char **v)
{
    const char *k = c > 1 ? v[1] : "point"; setvbuf(stdout, 0, _IONBF, 0); DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown **)&f);
    for (const Text &t : texts)
    {
        IDWriteTextLayout *l = make(t); DWRITE_TEXT_METRICS tm = {}; l->GetMetrics(&tm); UINT n = lstrlenW(t.s);
        printf("%s: %.2f %.2f %.2f %.2f %.2f, %u lines\n", t.name, tm.left + 0.0001, tm.top + 0.0001, tm.width + 0.0001, tm.widthIncludingTrailingWhitespace + 0.0001, tm.height + 0.0001, tm.lineCount);
        if (!strcmp(k, "point")) for (UINT line = 0; line < tm.lineCount + 2; line++) for (float x = tm.left - 9; x < tm.left + tm.widthIncludingTrailingWhitespace + 12; x += 5)
        {
            float y = tm.top + (line ? (line - .5f) * tm.height / tm.lineCount : -5); BOOL a = 9, b = 9; DWRITE_HIT_TEST_METRICS m; memset(&m, 0, sizeof m); HRESULT hr = l->HitTestPoint(x, y, &a, &b, &m); printf("  %.1f line %u: %08lx %d%d", x + 0.0001, line, hr, a, b); show(m); printf("\n");
        }
        if (!strcmp(k, "pos")) for (UINT p = 0; p < n + 3; p++) for (int a = 0; a < 2; a++) { float x = -1, y = -1; DWRITE_HIT_TEST_METRICS m; memset(&m, 0, sizeof m); HRESULT hr = l->HitTestTextPosition(p, a, &x, &y, &m); printf("  %u%s: %08lx %.2f %.2f", p, a ? " after" : "", hr, x + 0.0001, y + 0.0001); show(m); printf("\n"); }
        if (!strcmp(k, "range")) for (UINT p = 0; p < n + 2; p++) for (UINT e = 0; p + e < n + 3; e += e < 3 ? 1 : 3) { DWRITE_HIT_TEST_METRICS m[16]; memset(m, 0, sizeof m); UINT got = 99; HRESULT hr = l->HitTestTextRange(p, e, 100, 1000, m, 16, &got); printf("  %u+%u: %08lx %u", p, e, hr, got); for (UINT i = 0; i < got && i < 16; i++) show(m[i]); printf("\n"); }
        if (!strcmp(k, "edge"))
        {
            DWRITE_HIT_TEST_METRICS m[16]; UINT got; HRESULT hr; memset(m, 0, sizeof m);
            for (UINT room = 0; room < 3; room++) { got = 99; memset(m, 0, sizeof m); hr = l->HitTestTextRange(0, n, 0, 0, room ? m : 0, room, &got); printf("  room %u: %08lx %u", room, hr, got); show(m[0]); show(m[1]); printf("\n"); }
            for (float y : {-1000.f, 1000.f}) for (float x : {-1000.f, 1000.f}) { BOOL a = 9, b = 9; memset(m, 0, sizeof m); hr = l->HitTestPoint(x, y, &a, &b, m); printf("  far %.0f %.0f: %08lx %d%d", x, y, hr, a, b); show(m[0]); printf("\n"); }
            got = 99; hr = l->HitTestTextRange(0, 0xffffffff, 0, 0, m, 16, &got); printf("  all: %08lx %u\n", hr, got); got = 99; hr = l->HitTestTextRange(0xfffffff0, 5, 0, 0, m, 16, &got); printf("  far position: %08lx %u\n", hr, got); float x = -1, y = -1; hr = l->HitTestTextPosition(0xffffffff, 1, &x, &y, m); printf("  last position: %08lx %.2f %.2f\n", hr, x, y);
        }
    }
    printf("done\n"); TerminateProcess(GetCurrentProcess(), 0);
}
