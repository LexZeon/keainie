// 系统的替补字体照语言怎么挑：汉字、标点、粗细、基本字体。
// SPDX-License-Identifier: LGPL-2.1-or-later
#include <windows.h>
#include <dwrite_2.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
// 照语言问系统的替补：哪个字给哪一家字体。参数：han、marks、scripts、weights
struct T : IDWriteTextAnalysisSource { const WCHAR *t, *l; STDMETHODIMP QueryInterface(REFIID i, void **p) { *p = 0; if (i == __uuidof(IUnknown) || i == __uuidof(IDWriteTextAnalysisSource)) *p = this; return *p ? S_OK : E_NOINTERFACE; } STDMETHODIMP_(ULONG) AddRef() { return 1; } STDMETHODIMP_(ULONG) Release() { return 1; }
  STDMETHODIMP GetTextAtPosition(UINT32 p, WCHAR const **s, UINT32 *n) { UINT32 k = lstrlenW(t); if (p >= k) { *s = 0; *n = 0; } else { *s = t + p; *n = k - p; } return S_OK; } STDMETHODIMP GetTextBeforePosition(UINT32 p, WCHAR const **s, UINT32 *n) { *s = p ? t : 0; *n = p; return S_OK; } STDMETHODIMP_(DWRITE_READING_DIRECTION) GetParagraphReadingDirection() { return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; } STDMETHODIMP GetLocaleName(UINT32 p, UINT32 *n, WCHAR const **s) { *s = l; *n = lstrlenW(t) - p; return S_OK; } STDMETHODIMP GetNumberSubstitution(UINT32 p, UINT32 *n, IDWriteNumberSubstitution **s) { *s = 0; *n = lstrlenW(t) - p; return S_OK; } };
static IDWriteFontFallback *b; static IDWriteFontCollection *c;
static void one(const WCHAR *l, UINT32 ch, int weight, int style, const WCHAR *base) { WCHAR t[3] = {0}; if (ch > 0xffff) { t[0] = 0xd800 + ((ch - 0x10000) >> 10); t[1] = 0xdc00 + (ch & 0x3ff); } else t[0] = ch;
  T s; s.t = t; s.l = l; UINT32 n = 0; IDWriteFont *f = 0; FLOAT e = 0; HRESULT h = b->MapCharacters(&s, 0, lstrlenW(t), c, base, (DWRITE_FONT_WEIGHT)weight, (DWRITE_FONT_STYLE)style, DWRITE_FONT_STRETCH_NORMAL, &n, &f, &e); WCHAR name[100] = L"-"; BOOL has = 0;
  if (f) { IDWriteFontFamily *m; f->GetFontFamily(&m); IDWriteLocalizedStrings *z; m->GetFamilyNames(&z); UINT32 i = 0; BOOL ok; z->FindLocaleName(L"en-us", &i, &ok); if (!ok) i = 0; z->GetString(i, name, 100); f->HasCharacter(ch, &has); }
  printf("%ls %x w%d s%d %ls: %08lx %u %ls", l, ch, weight, style, base ? base : L"-", h, n, name); if (f) printf(" w%d s%d has %d", f->GetWeight(), f->GetStyle(), has); printf(" %.2f\n", e); }
int main(int argc, char **argv) { setvbuf(stdout, 0, _IONBF, 0); const char *what = argc > 1 ? argv[1] : "han"; IDWriteFactory2 *w; DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory2), (IUnknown**)&w); w->GetSystemFontCollection(&c); w->GetSystemFontFallback(&b);
 static const WCHAR *all[] = {L"", L"en-us", L"en", L"de-de", L"fr-FR", L"ru-ru", L"vi-vn", L"zh", L"zh-cn", L"zh-CN", L"zh-hans", L"zh-Hans", L"zh-hans-cn", L"zh-Hans-SG", L"zh-sg", L"zh-chs", L"zh-tw", L"zh-hk", L"zh-mo", L"zh-hant", L"zh-Hant-TW", L"zh-hant-hk", L"zh-cht", L"ja", L"ja-jp", L"ja-JP", L"ko", L"ko-kr", L"ko-KR", L"yue", L"ii-cn", L"bo-cn", L"ug-cn", L"mn-mong-cn", L"th-th", L"xx", L"root"};
 static const WCHAR *few[] = {L"en-us", L"zh-cn", L"zh-tw", L"zh-hk", L"ja-jp", L"ko-kr", L"zh-hans", L"zh-hant", L"ja", L"ko"};
 static const UINT32 han[] = {0x53ef, 0x7231, 0x56fe, 0x9019, 0x56f3, 0x3042, 0xac00, 0x3001};
 static const UINT32 marks[] = {0x2014, 0x2018, 0x201c, 0x2026, 0xb7, 0x2022, 0x2500, 0x25a0, 0x25cf, 0x2605, 0x2460, 0x2160, 0x2103, 0x2192, 0x2236, 0x3000, 0x3002, 0x300c, 0x3012, 0x3105, 0x3131, 0x3220, 0x3231, 0x3260, 0x32a3, 0x3300, 0x338f, 0x3400, 0x4dbf, 0x9fa5, 0x9fff, 0x2e80, 0x2f00, 0x2ff0, 0x31c0, 0x31f0, 0xf900, 0xfa0e, 0xfe10, 0xfe30, 0xfe50, 0xff01, 0xff21, 0xff61, 0xff71, 0xffa1, 0xffe5, 0x20000, 0x2a700, 0x30000, 0x1f200};
 if (!strcmp(what, "han")) for (auto l : all) for (auto x : han) one(l, x, 400, 0, 0);
 if (!strcmp(what, "marks")) for (auto l : few) for (auto x : marks) one(l, x, 400, 0, 0);
 if (!strcmp(what, "weights")) for (auto l : few) for (int k : {100, 300, 350, 500, 600, 700, 900}) for (int st : {0, 2}) for (UINT32 x : {0x53efu, 0x7231u, 0xac00u}) one(l, x, k, st, 0);
 if (!strcmp(what, "bases")) for (auto l : few) for (auto f : {L"Segoe UI", L"Tahoma", L"Consolas", L"Microsoft YaHei UI", L"SimSun", L"Yu Gothic UI", L"MS Gothic", L"Times New Roman"}) for (UINT32 x : {0x53efu, 0x7231u, 0x3002u, 0xac00u, 0x41u}) one(l, x, 400, 0, f);
 return 0; }
