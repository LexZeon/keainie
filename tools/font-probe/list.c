// SPDX-License-Identifier: MIT
// B146。文档 GetSystemFontCollection、EnumFontFamiliesW、CreateFontFaceFromHdc。
// 标准输出逐行比名字（含每种语言）、粗细、宽窄、样式、模拟位，时间单独写到标准错误。
// 两种位数同编，链接 -ldwrite -lgdi32 -ladvapi32。文件开销只量系统字体文件夹里登记的文件。
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#include <stdio.h>
#include <wchar.h>
#include "../nt-answers/kqone.h"

static double ms(void)
{
    LARGE_INTEGER now, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&now);
    return 1000.0 * now.QuadPart / freq.QuadPart;
}

static void word(const WCHAR *p)
{
    for (; *p; p++) {
        if (*p >= 32 && *p <= 126 && *p != '\\') putchar(*p);
        else printf("\\%04x", *p);
    }
}

static int names(IDWriteLocalizedStrings *s)
{
    WCHAR locale[128], name[1024];
    for (UINT32 i = 0; i < IDWriteLocalizedStrings_GetCount(s); i++) {
        if (FAILED(IDWriteLocalizedStrings_GetLocaleName(s, i, locale, 128)) ||
            FAILED(IDWriteLocalizedStrings_GetString(s, i, name, 1024))) return 0;
        printf(" | ");
        word(locale);
        putchar('=');
        word(name);
    }
    IDWriteLocalizedStrings_Release(s);
    putchar('\n');
    return 1;
}

static int dump(IDWriteFontCollection *all)
{
    for (UINT32 i = 0; i < IDWriteFontCollection_GetFontFamilyCount(all); i++) {
        IDWriteFontFamily *family;
        IDWriteLocalizedStrings *s;
        if (FAILED(IDWriteFontCollection_GetFontFamily(all, i, &family))) return 0;
        UINT32 n = IDWriteFontFamily_GetFontCount(family);
        printf("%u %u", i, n);
        if (FAILED(IDWriteFontFamily_GetFamilyNames(family, &s)) || !names(s)) return 0;
        for (UINT32 j = 0; j < n; j++) {
            IDWriteFont *font;
            if (FAILED(IDWriteFontFamily_GetFont(family, j, &font))) return 0;
            printf("%u.%u %d %d %d %d", i, j, IDWriteFont_GetWeight(font), IDWriteFont_GetStretch(font),
                   IDWriteFont_GetStyle(font), IDWriteFont_GetSimulations(font));
            if (FAILED(IDWriteFont_GetFaceNames(font, &s)) || !names(s)) return 0;
            IDWriteFont_Release(font);
        }
        IDWriteFontFamily_Release(family);
    }
    return 1;
}

static int CALLBACK count(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM data)
{
    (void)lf; (void)tm; (void)type;
    ++*(int *)data;
    return 1;
}

static void gdi(HDC dc, IDWriteGdiInterop *interop)
{
    int n = 0, ex = 0;
    double t = ms();
    EnumFontFamiliesW(dc, NULL, count, (LPARAM)&n);
    double first = ms() - t;
    t = ms();
    for (int i = 0; i < 10; i++) {
        n = 0;
        EnumFontFamiliesW(dc, NULL, count, (LPARAM)&n);
    }
    double warm = (ms() - t) / 10;
    t = ms();
    for (int i = 0; i < 5; i++) {
        ex = 0;
        EnumFontFamiliesExW(dc, NULL, count, (LPARAM)&ex, 0);
    }
    fprintf(stderr, "first=%.3f old=%.3f n=%d ex=%.3f nex=%d\n", first, warm, n, (ms() - t) / 5, ex);
    DWORD added = 0;
    HANDLE memory = AddFontMemResourceEx((void *)KQONE, sizeof(KQONE), NULL, &added);
    const WCHAR *families[] = {L"Arial", L"Helv", L"KQone"};
    for (int i = 0; i < (memory && added ? 3 : 2); i++) {
        LOGFONTW lf = {.lfHeight = -20, .lfWeight = 400, .lfCharSet = DEFAULT_CHARSET};
        if (i == 2) { lf.lfWeight = 700; lf.lfItalic = 1; }
        wcscpy(lf.lfFaceName, families[i]);
        HFONT font = CreateFontIndirectW(&lf);
        HGDIOBJ old = SelectObject(dc, font);
        HRESULT hr = E_FAIL;
        t = ms();
        for (int j = 0; j < 100; j++) {
            IDWriteFontFace *face = NULL;
            hr = IDWriteGdiInterop_CreateFontFaceFromHdc(interop, dc, &face);
            if (face) IDWriteFontFace_Release(face);
        }
        fprintf(stderr, "face%d=%.5f hr=%08lx\n", i, (ms() - t) / 100, hr);
        SelectObject(dc, old);
        DeleteObject(font);
    }
    if (memory) RemoveFontMemResourceEx(memory);
}

// 同一组文件先单查属性，再只开关，再按 DirectWrite 的顺序查、开、映射、放掉。
static void files(void)
{
    static WCHAR paths[1024][MAX_PATH];
    WCHAR dir[MAX_PATH], name[1024], value[MAX_PATH];
    HKEY key;
    int n = 0;
    if (!GetWindowsDirectoryW(dir, MAX_PATH) ||
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", 0, KEY_READ, &key)) return;
    for (DWORD i = 0; n < 1024; i++) {
        DWORD len = 1024, size = sizeof(value) - sizeof(WCHAR), type;
        if (RegEnumValueW(key, i, name, &len, NULL, &type, (BYTE *)value, &size)) break;
        value[size / 2] = 0;
        if (type != REG_SZ || name[0] == '@' || wcspbrk(value, L"\\/:") || wcslen(dir) + 8 + wcslen(value) >= MAX_PATH) continue;
        swprintf(paths[n], MAX_PATH, L"%ls\\fonts\\%ls", dir, value);
        int j = 0;
        while (j < n && wcsicmp(paths[n], paths[j])) ++j;
        if (j == n) ++n;
    }
    RegCloseKey(key);
    for (int mode = 0; mode < 3; mode++) {
        int ok = 0;
        double t = ms();
        for (int i = 0; i < n; i++) {
            WIN32_FILE_ATTRIBUTE_DATA attr;
            if (mode != 1 && !GetFileAttributesExW(paths[i], GetFileExInfoStandard, &attr)) continue;
            if (!mode) { ++ok; continue; }
            HANDLE file = CreateFileW(paths[i], GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL,
                                      OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
            if (file == INVALID_HANDLE_VALUE) continue;
            if (mode == 1) { CloseHandle(file); ++ok; continue; }
            LARGE_INTEGER size;
            HANDLE map = GetFileSizeEx(file, &size) ? CreateFileMappingW(file, NULL, PAGE_READONLY, 0, 0, NULL) : NULL;
            CloseHandle(file);
            if (!map) continue;
            void *p = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
            CloseHandle(map);
            if (p && UnmapViewOfFile(p)) ++ok;
        }
        fprintf(stderr, "files%d=%.3f ok=%d/%d\n", mode, ms() - t, ok, n);
    }
}

// 文档 GetTempFileNameW、CreateFileW。普通文件也走只读打开，单量这条路。
static int plain(void)
{
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, dir);
    if (!n || n > MAX_PATH - 14 || !GetTempFileNameW(dir, L"kqf", 0, path)) return 0;
    double t = ms();
    int i;
    for (i = 0; i < 1000; ++i) {
        HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL,
                               OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
        if (f == INVALID_HANDLE_VALUE || !CloseHandle(f)) break;
    }
    fprintf(stderr, "plain=%.3f ok=%d/1000\n", ms() - t, i);
    return DeleteFileW(path) && i == 1000;
}

int main(void)
{
    for (int i = 0; i < 6; i++) {
        IDWriteFactory *f;
        IDWriteFontCollection *all;
        if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&f))) return 1;
        double t = ms();
        if (FAILED(IDWriteFactory_GetSystemFontCollection(f, &all, FALSE))) return 2;
        fprintf(stderr, "dw%d=%.3f families=%u\n", i, ms() - t, IDWriteFontCollection_GetFontFamilyCount(all));
        if (i == 5) {
            IDWriteGdiInterop *interop;
            HDC dc = CreateCompatibleDC(NULL);
            if (!dc || FAILED(IDWriteFactory_GetGdiInterop(f, &interop))) return 3;
            gdi(dc, interop);
            DeleteDC(dc);
            IDWriteGdiInterop_Release(interop);
            files();
            if (!plain()) return 5;
            if (!dump(all)) return 4;
        }
        IDWriteFontCollection_Release(all);
        IDWriteFactory_Release(f);
    }
    return 0;
}
