/* SPDX-License-Identifier: MIT */
/* 微软的 FrameworkUdk 向系统的文字分析器、文字格式要两个没文档的接口。
 * 只从外面看：有没有、是不是同一个对象；文字分析器那个的头一格（源, 起点, 长度, 两个放数的地方）拿自己的文字源问，看它问源什么、答什么。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
DEFINE_GUID(IID_Odd, 0xb7e6163e, 0x7f46, 0x43b4, 0x84, 0xb3, 0xe4, 0xe6, 0x24, 0x9c, 0x36, 0x5e);
DEFINE_GUID(IID_Never, 0xb7e6163e, 0x7f46, 0x43b4, 0x84, 0xb3, 0xe4, 0xe6, 0x24, 0x9c, 0x36, 0x5f);
DEFINE_GUID(IID_Format, 0x28d5197f, 0x3940, 0x4535, 0xb3, 0x15, 0xe3, 0x27, 0xe1, 0x3d, 0x84, 0x5b);
typedef struct { IDWriteTextAnalysisSource iface; const WCHAR *text; UINT32 length; const WCHAR *locale; int way; } Source;
static HRESULT STDMETHODCALLTYPE source_query(IDWriteTextAnalysisSource *s, REFIID id, void **o) { printf(" query"); if (IsEqualIID(id, &IID_IUnknown) || IsEqualIID(id, &IID_IDWriteTextAnalysisSource)) return *o = s, S_OK; return *o = 0, E_NOINTERFACE; }
static ULONG STDMETHODCALLTYPE source_count(IDWriteTextAnalysisSource *s) { (void)s; return 2; }
static HRESULT STDMETHODCALLTYPE source_at(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n) { Source *o = (Source *)s; /* 它问几回是它自己的事，不记 */ *text = at < o->length ? o->text + at : 0, *n = at < o->length ? o->length - at : 0; return S_OK; }
static HRESULT STDMETHODCALLTYPE source_before(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n) { Source *o = (Source *)s; printf(" before %u", at); *text = at && at <= o->length ? o->text : 0, *n = at && at <= o->length ? at : 0; return S_OK; }
static DWRITE_READING_DIRECTION STDMETHODCALLTYPE source_way(IDWriteTextAnalysisSource *s) { printf(" way"); return ((Source *)s)->way; }
static HRESULT STDMETHODCALLTYPE source_locale(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, const WCHAR **locale) { Source *o = (Source *)s; printf(" locale %u", at); *n = o->length - at, *locale = o->locale; return S_OK; }
static HRESULT STDMETHODCALLTYPE source_numbers(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, IDWriteNumberSubstitution **sub) { printf(" numbers %u", at); *n = ((Source *)s)->length - at, *sub = 0; return S_OK; }
static IDWriteTextAnalysisSourceVtbl source_table = {source_query, source_count, source_count, source_at, source_before, source_way, source_locale, source_numbers};
typedef HRESULT (WINAPI *First)(void *self, IDWriteTextAnalysisSource *source, UINT32 at, UINT32 length, UINT32 *one, UINT32 *two);
int main(void)
{
    static const struct { const char *name; const WCHAR *text; } T[] = {{"A", L"A"}, {"abc", L"abc"}, {"space", L" "}, {"digits", L"123"}, {"mixed", L"ab 12, cd."}, {"zhong", L"\x4e2d"}, {"zhongwen", L"\x4e2d\x6587\x5b57"}, {"a zhong", L"a\x4e2d"}, {"zhong a", L"\x4e2d" L"a"}, {"kana", L"\x3042\x30a2"}, {"hangul", L"\xd55c\xae00"},
        {"arabic", L"\x0627\x0644"}, {"hebrew", L"\x05d0\x05d1"}, {"thai", L"\x0e01\x0e34"}, {"devanagari", L"\x0915\x093f"}, {"face", L"\xd83d\xde00"}, {"icon", L"\xe700"}, {"icon a", L"\xe700" L"a"}, {"accent", L"e\x0301"}, {"newline", L"a\nb"}, {"tab", L"\t"}, {"soft hyphen", L"\x00ad"}, {"cyrillic", L"\x0416\x0418"}, {"greek", L"\x0391"}, {"lone half", L"\xd83d"}, {"two spaces a", L"  a"}, {"a space zhong", L"a \x4e2d"}, {"dot zhong", L".\x4e2d"}, {"joiner", L"\x200d"}};
    IDWriteFactory *f = NULL; IDWriteTextAnalyzer *a = NULL; IDWriteTextFormat *tf = NULL; IUnknown *o = NULL, *n = NULL, *u = NULL, *v = NULL; HRESULT hr; unsigned i;
    setvbuf(stdout, NULL, _IONBF, 0);
    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&f); if (FAILED(hr)) return 1;
    IDWriteFactory_CreateTextFormat(f, L"Arial", NULL, 400, 0, 5, 12, L"en-US", &tf);
    hr = IDWriteTextFormat_QueryInterface(tf, &IID_Format, (void **)&o); printf("format %08lx %d\n", (unsigned long)hr, !!o);
    if (o)
    {
        /* 第 11 格：给一个地区名 */
        static const WCHAR *const names[] = {L"ja-JP", L"en-US;ja-JP", L"zh-Hans", L"", L"not a locale at all", NULL}; WCHAR now[96]; unsigned k;
        for (k = 0; k < 6; k++) { hr = ((HRESULT (WINAPI *)(void *, const WCHAR *))(*(void ***)o)[11])(o, names[k]); now[0] = 0; IDWriteTextFormat_GetLocaleName(tf, now, 96); printf("eleventh %ls: %08lx, locale now %ls\n", names[k] ? names[k] : L"(none)", (unsigned long)hr, now); }
    }
    o = NULL;
    { IDWriteTextLayout *tl = NULL; IDWriteFactory_CreateTextLayout(f, L"ab", 2, tf, 100, 100, &tl); hr = IDWriteTextLayout_QueryInterface(tl, &IID_Format, (void **)&o); printf("layout %08lx %d\n", (unsigned long)hr, !!o); o = NULL; }
    IDWriteFactory_CreateTextAnalyzer(f, &a);
    hr = IDWriteTextAnalyzer_QueryInterface(a, &IID_Odd, (void **)&o); printf("odd one %08lx %d\n", (unsigned long)hr, !!o);
    hr = IDWriteTextAnalyzer_QueryInterface(a, &IID_Never, (void **)&n); printf("next one %08lx %d\n", (unsigned long)hr, !!n);
    if (!o) { printf("done\n"); return 0; }
    printf("same pointer %d\n", (void *)o == (void *)a); IUnknown_QueryInterface(o, &IID_IUnknown, (void **)&u); IDWriteTextAnalyzer_QueryInterface(a, &IID_IUnknown, (void **)&v); printf("same object %d\n", u == v);
    for (i = 0; i < ARRAYSIZE(T); i++)
    {
        Source s = {{&source_table}, T[i].text, (UINT32)lstrlenW(T[i].text), L"en-US", 0}; UINT32 out[4] = {0x55555555, 0x66666666, 0x77777777, 0x88888888}, at;
        First first = (First)(*(void ***)o)[3];
        for (at = 0; at < s.length; at++) { printf("%s from %u:", T[i].name, at); out[0] = 0x55555555; out[1] = 0x66666666; hr = first(o, &s.iface, at, s.length - at, &out[0], &out[1]); printf(" = %08lx %x %x %x\n", (unsigned long)hr, (unsigned)out[0], (unsigned)out[1], (unsigned)out[2]); }
        out[0] = 0x55555555; out[1] = 0x66666666; s.locale = L"ja-JP"; s.way = 1; printf("%s, ja-JP, right to left:", T[i].name); hr = first(o, &s.iface, 0, s.length, &out[0], &out[1]); printf(" = %08lx %x %x\n", (unsigned long)hr, (unsigned)out[0], (unsigned)out[1]);
    }
    printf("done\n"); return 0;
}
