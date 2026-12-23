// SPDX-License-Identifier: MIT
// 数字体：注册表里登记了几个，DirectWrite（浏览器内核画字用的）和 GDI 各看得到几种，Arial 量不量得出宽度。
// 编：x86_64-w64-mingw32-g++ -std=c++17 -O1 -static -o fonts.exe probe.cpp -ldwrite -lgdi32 -luuid
#include <cstdio>
#include <windows.h>
#include <dwrite.h>
#include <set>
#include <string>

static int CALLBACK one_family(const LOGFONTW *font, const TEXTMETRICW *, DWORD, LPARAM into)
{
    if (font->lfFaceName[0] != '@') ((std::set<std::wstring> *)into)->insert(font->lfFaceName);
    return 1;
}

int main()
{
    HKEY key;
    DWORD values = 0;
    if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", 0, KEY_READ, &key)) {
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL);
        WCHAR data[MAX_PATH] = L"";
        DWORD size = sizeof data;
        RegQueryValueExW(key, L"Arial (TrueType)", NULL, NULL, (BYTE *)data, &size);
        printf("arial %ls\n", data);
        RegCloseKey(key);
    }
    printf("registered %lu\n", values);

    IDWriteFactory *factory;
    IDWriteFontCollection *all;
    UINT32 at = 0;
    BOOL found = FALSE;
    if (SUCCEEDED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown **)&factory)) && SUCCEEDED(factory->GetSystemFontCollection(&all, FALSE))) {
        printf("dwrite %u\n", all->GetFontFamilyCount());
        all->FindFamilyName(L"Arial", &at, &found);
        printf("dwrite-arial %d\n", found);
    }

    HDC dc = CreateCompatibleDC(NULL);
    std::set<std::wstring> families;
    LOGFONTW any = {};
    any.lfCharSet = DEFAULT_CHARSET;
    EnumFontFamiliesExW(dc, &any, one_family, (LPARAM)&families, 0);
    printf("gdi %zu\n", families.size());
    HFONT arial = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Arial");
    SelectObject(dc, arial);
    SIZE size = {};
    const BOOL measured = GetTextExtentPoint32W(dc, L"Keainie", 7, &size);
    printf("width %d %ld\n", measured, size.cx);
    return 0;
}
