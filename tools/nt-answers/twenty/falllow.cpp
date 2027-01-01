// Which family the system fallback gives for every character outside of what fbmap asks.
// SPDX-License-Identifier: LGPL-2.1-or-later
#include <windows.h>
#include <dwrite_2.h>
#include <stdio.h>
#include <string.h>
struct T : IDWriteTextAnalysisSource { const WCHAR *t, *l; STDMETHODIMP QueryInterface(REFIID i, void **p) { *p = 0; if (i != __uuidof(IUnknown) && i != __uuidof(IDWriteTextAnalysisSource)) return E_NOINTERFACE; *p = this; return S_OK; }
  STDMETHODIMP_(ULONG) AddRef() { return 2; } STDMETHODIMP_(ULONG) Release() { return 1; }
  STDMETHODIMP GetTextAtPosition(UINT32 p, WCHAR const **s, UINT32 *n) { UINT32 k = lstrlenW(t); if (p >= k) { *s = 0; *n = 0; } else { *s = t + p; *n = k - p; } return S_OK; }
  STDMETHODIMP GetTextBeforePosition(UINT32 p, WCHAR const **s, UINT32 *n) { *s = p ? t : 0; *n = p; return S_OK; }
  STDMETHODIMP_(DWRITE_READING_DIRECTION) GetParagraphReadingDirection() { return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
  STDMETHODIMP GetLocaleName(UINT32 p, UINT32 *n, WCHAR const **o) { *o = l; *n = lstrlenW(t) - p; return S_OK; }
  STDMETHODIMP GetNumberSubstitution(UINT32 p, UINT32 *n, IDWriteNumberSubstitution **o) { *o = 0; *n = lstrlenW(t) - p; return S_OK; } };
int main(int argc, char **argv)
{
    static const UINT32 ranges[][2] = {{0x20, 0x1fff}, {0x2c00, 0x2e7f}, {0xa000, 0xabff}, {0xd7a4, 0xd7ff}, {0xfb00, 0xfdff}, {0xfe00, 0xfe2f}, {0xfe70, 0xfeff}, {0x10000, 0x10fff}, {0x11000, 0x11fff}, {0x12000, 0x12fff}, {0x13000, 0x134ff}, {0x16800, 0x16fff}, {0x1d000, 0x1d7ff}, {0x1e000, 0x1efff}, {0x1f000, 0x1fbff}};
    WCHAR l[20] = L"en-us", last[100] = L"?"; IDWriteFactory2 *w; IDWriteFontFallback *b; IDWriteFontCollection *c; UINT32 start = 0, prev = 0;
    setvbuf(stdout, 0, _IOFBF, 1 << 16);
    if (argc > 1 && *argv[1]) MultiByteToWideChar(CP_ACP, 0, argv[1], -1, l, 20);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory2), (IUnknown **)&w); w->GetSystemFontFallback(&b); w->GetSystemFontCollection(&c);
    for (auto &r : ranges) for (UINT32 ch = r[0]; ch <= r[1]; ch++)
    {
        WCHAR t[3] = {0}, name[100] = L"-"; T s; UINT32 n = 0; IDWriteFont *f = 0; FLOAT e = 0;
        if (ch > 0xffff) { t[0] = 0xd800 + ((ch - 0x10000) >> 10); t[1] = 0xdc00 + (ch & 0x3ff); } else t[0] = ch;
        s.t = t; s.l = l; b->MapCharacters(&s, 0, lstrlenW(t), c, 0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, &n, &f, &e);
        if (f) { IDWriteFontFamily *m; IDWriteLocalizedStrings *z; UINT32 i = 0; BOOL ok; BOOL has = 0; f->HasCharacter(ch, &has); f->GetFontFamily(&m); m->GetFamilyNames(&z); z->FindLocaleName(L"en-us", &i, &ok); if (!ok) i = 0; z->GetString(i, name, 100); if (!has) lstrcatW(name, L" (empty)"); z->Release(); m->Release(); f->Release(); }
        if (wcscmp(name, last) || ch != prev + 1) { if (start) printf("%x-%x %ls\n", start, prev, last); start = ch; lstrcpyW(last, name); }
        prev = ch;
    }
    printf("%x-%x %ls\n", start, prev, last); fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
}
