/* 按 LOGFONT 里的名字挑字体：细体、半粗这些另有名字的，认不认、挑到哪一份 */
#define COBJMACROS
#include <initguid.h>
#include <stdio.h>
#include <windows.h>
#include <dwrite.h>
static IDWriteFactory *fac; static IDWriteGdiInterop *gdi; static IDWriteFontCollection *all;
static void first(IDWriteLocalizedStrings *n) { WCHAR w[100] = L"-"; UINT32 at = 0; BOOL there = 0; if (!n) { printf(" [-]"); return; } IDWriteLocalizedStrings_FindLocaleName(n, L"en-us", &at, &there); IDWriteLocalizedStrings_GetString(n, there ? at : 0, w, 100); printf(" [%ls]", w); IDWriteLocalizedStrings_Release(n); }
static void file(IDWriteFont *f)
{
    IDWriteFontFace *face = NULL; IDWriteFontFile *one = NULL; UINT32 n = 1, size; const void *key; IDWriteFontFileLoader *l = NULL; IDWriteLocalFontFileLoader *local = NULL; WCHAR path[300] = L""; if (IDWriteFont_CreateFontFace(f, &face)) return;
    IDWriteFontFace_GetFiles(face, &n, &one); IDWriteFontFile_GetReferenceKey(one, &key, &size); IDWriteFontFile_GetLoader(one, &l); IDWriteFontFileLoader_QueryInterface(l, &IID_IDWriteLocalFontFileLoader, (void **)&local); if (local) IDWriteLocalFontFileLoader_GetFilePathFromKey(local, key, size, path, 300);
    printf(" %ls %d sim %d", wcsrchr(path, '\\') ? wcsrchr(path, '\\') + 1 : path, IDWriteFontFace_GetIndex(face), IDWriteFontFace_GetSimulations(face));
}
int main(int argc, char **argv)
{
    static const WCHAR *const faces[] = { L"Segoe UI", L"Segoe UI Light", L"Segoe UI Semilight", L"Segoe UI Semibold", L"Segoe UI Black", L"segoe ui", L"Segoe UI Bold", L"Segoe UI Regular", L"Arial", L"Arial Black", L"Arial Narrow", L"Arial Bold", L"ARIAL", L" Arial", L"Arial ", L"Bahnschrift", L"Bahnschrift Light", L"Bahnschrift SemiBold", L"Bahnschrift Condensed", L"Bahnschrift SemiBold Condensed", L"Tahoma", L"MS Shell Dlg", L"MS Shell Dlg 2", L"Helvetica", L"Helv", L"Tms Rmn", L"Times", L"Courier", L"System", L"MS Sans Serif", L"NoSuchFont", L"", L"Symbol", L"Wingdings", L"Calibri", L"Calibri Light", L"Georgia", L"Verdana", L"Microsoft Sans Serif", L"SimSun", L"@SimSun", L"\x5b8b\x4f53", L"Microsoft YaHei UI", L"Microsoft YaHei UI Light", L"\x5fae\x8f6f\x96c5\x9ed1", L"\x5fae\x8f6f\x96c5\x9ed1 Light", L"MS Gothic", L"Yu Gothic UI", L"Yu Gothic UI Semibold", L"Segoe UI Emoji", L"Segoe UI Symbol", L"Segoe MDL2 Assets" };
    static const int weights[] = { 0, 400, 500, 600, 700, 900 }; int i, k, s, files = !strcmp(argv[1], "files"); setvbuf(stdout, NULL, _IONBF, 0);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&fac); IDWriteFactory_GetGdiInterop(fac, &gdi); IDWriteFactory_GetSystemFontCollection(fac, &all, FALSE);
    for (i = 0; i < (int)(sizeof faces / sizeof *faces); i++)
        for (k = 0; k < 6; k++) for (s = 0; s < 2; s++)
        {
            LOGFONTW l = {0}; IDWriteFont *f = NULL; HRESULT hr; const WCHAR *c; if (!files && (k == 2 || (s && k != 1 && k != 3))) continue; if (files && (i > 9 || k == 1)) continue;
            l.lfHeight = -12; l.lfWeight = weights[k]; l.lfItalic = s; l.lfCharSet = DEFAULT_CHARSET; wcscpy(l.lfFaceName, faces[i]); for (c = faces[i]; *c; c++) printf(*c < 127 ? "%c" : "<%x>", *c); printf(" %d%s:", weights[k], s ? " italic" : "");
            hr = IDWriteGdiInterop_CreateFontFromLOGFONT(gdi, &l, &f); printf(" %08lx", hr);
            if (f) { IDWriteFontFamily *fam = NULL; IDWriteLocalizedStrings *n = NULL; BOOL there; LOGFONTW back = {0}; BOOL sys = 9; printf(" %d/%d/%d/%d", IDWriteFont_GetWeight(f), IDWriteFont_GetStretch(f), IDWriteFont_GetStyle(f), IDWriteFont_GetSimulations(f)); IDWriteFont_GetFontFamily(f, &fam); IDWriteFontFamily_GetFamilyNames(fam, &n); first(n); n = NULL; IDWriteFont_GetFaceNames(f, &n); first(n); n = NULL; IDWriteFont_GetInformationalStrings(f, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES, &n, &there); first(n);
                hr = IDWriteGdiInterop_ConvertFontToLOGFONT(gdi, f, &back, &sys); printf(" back %lx %d %d %d {", hr, sys, back.lfWeight, back.lfItalic); for (c = back.lfFaceName; *c; c++) printf(*c < 127 ? "%c" : "<%x>", *c); printf("}"); if (files) file(f); }
            printf("\n");
        }
    return 0;
}
