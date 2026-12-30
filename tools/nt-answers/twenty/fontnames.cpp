// SPDX-License-Identifier: MIT
// Windows 自带的字体名，DirectWrite 和 GDI 各认不认、给的是哪张脸。
// x86_64-w64-mingw32-g++ -O1 -static fontnames.cpp -ldwrite -lgdi32 -luser32 -lole32 -luuid
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#include <stdio.h>
static int CALLBACK cnt(const LOGFONTW *, const TEXTMETRICW *, DWORD, LPARAM l) { ++*(int *)l; return 1; }
int main() {
    const wchar_t *names[] = { L"Segoe UI", L"Segoe UI Light", L"Segoe UI Semibold", L"Segoe UI Variable", L"Segoe UI Symbol", L"Segoe UI Emoji", L"Segoe MDL2 Assets", L"Segoe Fluent Icons", L"Consolas", L"Cascadia Mono", L"Courier New", L"Lucida Console", L"Arial", L"Times New Roman",
        L"Tahoma", L"Verdana", L"Georgia", L"Trebuchet MS", L"Calibri", L"Cambria", L"Microsoft Sans Serif", L"MS Shell Dlg", L"Marlett", L"Symbol", L"Webdings", L"Wingdings", L"Microsoft YaHei", L"Microsoft YaHei UI", L"SimSun", L"NSimSun", L"SimHei", L"KaiTi", L"FangSong", L"DengXian", L"Microsoft JhengHei", L"PMingLiU", L"Yu Gothic", L"Meiryo", L"MS Gothic", L"MS PGothic", L"Malgun Gothic", L"Gulim" };
    IDWriteFactory *f; DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown **)&f);
    IDWriteFontCollection *c; f->GetSystemFontCollection(&c, FALSE); HDC dc = CreateCompatibleDC(0);
    for (auto n : names) {
        UINT32 i = 0; BOOL ex = 0; c->FindFamilyName(n, &i, &ex); HRESULT h = 0; UINT32 k = 0;
        if (ex) { IDWriteFontFamily *m; c->GetFontFamily(i, &m); k = m->GetFontCount(); IDWriteFont *o; h = m->GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, &o); IDWriteFontFace *a = 0; if (!h) h = o->CreateFontFace(&a); }
        LOGFONTW l = {}; l.lfCharSet = DEFAULT_CHARSET; wcscpy(l.lfFaceName, n); int g = 0; EnumFontFamiliesExW(dc, &l, cnt, (LPARAM)&g, 0);
        HFONT q = CreateFontIndirectW(&l); HGDIOBJ old = SelectObject(dc, q); wchar_t face[64] = L""; GetTextFaceW(dc, 64, face); SelectObject(dc, old); DeleteObject(q);
        printf("%ls: dwrite %d fonts %u %08lx, gdi enum %s, face %ls\n", n, ex, k, h, g ? "yes" : "no", face);
    }
}
