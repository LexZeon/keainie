// SPDX-License-Identifier: MIT
// B146 文档 EnumFontFamiliesW、EnumFontFamiliesExW、GetTextFaceW、AddFontResourceExW、
// GetFontData、CreateFontFaceFromHdc。只在本进程装自己的字体，退出前撤掉。两种位数都链接 -lgdi32 -ldwrite。
// 31 字前缀相同、只有更长的名字时，按列出来的名字能否找回？别名、硬粗斜、点阵的其他情形呢？
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include "kqone.h"
#include "glyphs/analysis-source.h"

static void put32(BYTE *p, DWORD n)
{
    for (int i = 3; i >= 0; --i, n >>= 8) p[i] = (BYTE)n;
}

static DWORD checksum(const BYTE *p, unsigned size)
{
    DWORD sum = 0;
    for (unsigned i = 0; i < size; i++) sum += (DWORD)p[i] << (24 - 8 * (i % 4));
    return sum;
}

// OpenType 的 name、head 和 Offset Table。沿用 KQone 的六条记录，重排 UTF-16BE 字符串和校验和。
static int install(const WCHAR *family, WCHAR *path, int id)
{
    BYTE bytes[2048] = {0};
    memcpy(bytes, KQONE, sizeof(KQONE));
    BYTE *table = bytes + sizeof(KQONE);
    memcpy(table, bytes + 0x230, 78);
    unsigned end = 78;
    for (int i = 0; i < 6; i++) {
        BYTE *record = table + 6 + 12 * i;
        const WCHAR *s = i == 1 ? L"Regular" : i == 4 ? L"Version 1.0" : family;
        unsigned len = 2 * wcslen(s);
        put32(record + 8, (len << 16) | (end - 78));
        while (*s) {
            table[end++] = (BYTE)(*s >> 8);
            table[end++] = (BYTE)*s++;
        }
    }
    BYTE *dir = bytes + 12 + 8 * 16;
    put32(dir + 4, checksum(table, end));
    put32(dir + 8, sizeof(KQONE));
    put32(dir + 12, end);
    DWORD size = sizeof(KQONE) + ((end + 3) & ~3u), written = 0;
    put32(bytes + 0xac + 8, 0);
    put32(bytes + 0xac + 8, 0xb1b0afba - checksum(bytes, size));
    WCHAR dirpath[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, dirpath);
    if (!n || n >= MAX_PATH - 40) return 0;
    swprintf(path, MAX_PATH, L"%lskqfont-%lu-%d.ttf", dirpath, GetCurrentProcessId(), id);
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = WriteFile(f, bytes, size, &written, NULL);
    CloseHandle(f);
    if (ok && written == size && AddFontResourceExW(path, FR_PRIVATE, NULL)) return 1;
    DeleteFileW(path);
    return 0;
}

static WCHAR seen[12][LF_FACESIZE];
static int rows;

static int CALLBACK each(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM own)
{
    const ENUMLOGFONTW *e = (const ENUMLOGFONTW *)lf;
    (void)tm;
    if (own && wcsncmp(lf->lfFaceName, L"KQ", 2)) return 1;
    if (rows < 12) {
        lstrcpynW(seen[rows], lf->lfFaceName, LF_FACESIZE);
        printf(" | %ls/%ls/%d/%lu", seen[rows], e->elfFullName, lf->lfCharSet, type);
    }
    ++rows;
    return 1;
}

static void list(HDC dc, const WCHAR *name, int ex)
{
    static int query;
    LOGFONTW lf = {.lfCharSet = DEFAULT_CHARSET};
    if (name) lstrcpynW(lf.lfFaceName, name, LF_FACESIZE);
    rows = 0;
    printf("edge/list%02d/%s/%ls\t", ++query, ex ? "ex" : "old", name ? name : L"all");
    int ret = ex ? EnumFontFamiliesExW(dc, &lf, each, name == NULL, 0) : EnumFontFamiliesW(dc, name, each, name == NULL);
    printf(" n=%d ret=%d\n", rows, ret);
}

static void face(HDC dc, IDWriteGdiInterop *interop, const WCHAR *name, LONG weight, BYTE italic)
{
    LOGFONTW lf = {.lfHeight = -20, .lfWeight = weight, .lfItalic = italic, .lfCharSet = DEFAULT_CHARSET};
    lstrcpynW(lf.lfFaceName, name, LF_FACESIZE);
    HFONT font = CreateFontIndirectW(&lf);
    HGDIOBJ old = SelectObject(dc, font);
    WCHAR got[128] = {0};
    int n = GetTextFaceW(dc, 128, got);
    IDWriteFontFace *f = NULL;
    HRESULT hr = IDWriteGdiInterop_CreateFontFaceFromHdc(interop, dc, &f);
    printf("edge/face/%ls/%ld/%d\t%d %ls %08lx", name, weight, italic, n, got, hr);
    if (f) {
        IDWriteFontFace3 *three = NULL;
        if (SUCCEEDED(IDWriteFontFace_QueryInterface(f, &IID_IDWriteFontFace3, (void **)&three))) {
            printf(" weight=%d style=%d simulations=%d", IDWriteFontFace3_GetWeight(three),
                   IDWriteFontFace3_GetStyle(three), IDWriteFontFace_GetSimulations(f));
            IDWriteFontFace3_Release(three);
        }
        IDWriteFontFace_Release(f);
    }
    puts("");
    SelectObject(dc, old);
    DeleteObject(font);
}

// 文档 GetFontData 和 OpenType 的 ScriptList。按字形和脚本表分别问，不凭家族名猜印地文能不能排。
static int devanagari(HDC dc, DWORD tag)
{
    BYTE header[10], list[2048];
    if (GetFontData(dc, tag, 0, header, sizeof(header)) != sizeof(header)) return 0;
    DWORD at = header[4] * 256 + header[5];
    if (GetFontData(dc, tag, at, list, 2) != 2) return 0;
    DWORD size = 6 * (list[0] * 256 + list[1]);
    if (size > sizeof(list) || GetFontData(dc, tag, at + 2, list, size) != size) return 0;
    int found = 0;
    for (DWORD i = 0; i < size; i += 6) {
        if (!memcmp(list + i, "deva", 4)) found |= 1;
        if (!memcmp(list + i, "dev2", 4)) found |= 2;
    }
    return found;
}

static int CALLBACK one(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM data)
{
    (void)lf; (void)tm; (void)type;
    ++*(int *)data;
    return 1;
}

// 文档 IDWriteFontFallback::MapCharacters。看系统实际给哪一段选了哪个字体，和下面逐个查表分开。
static void fallback(IDWriteFactory *factory, IDWriteFontCollection *all)
{
    IDWriteFactory2 *two;
    IDWriteFontFallback *map;
    if (FAILED(IDWriteFactory_QueryInterface(factory, &IID_IDWriteFactory2, (void **)&two))) return;
    HRESULT hr = IDWriteFactory2_GetSystemFontFallback(two, &map);
    IDWriteFactory2_Release(two);
    if (FAILED(hr)) return;
    const WCHAR *locales[] = {L"hi-IN", L"en-US"};
    for (int i = 0; i < 2; i++) {
        Source src = {{&source_table}, L"\x0915\x094d\x0937", 3, locales[i]};
        for (UINT32 at = 0, n; at < src.length; at += n) {
            IDWriteFont *font = NULL;
            IDWriteFontFamily *family;
            IDWriteLocalizedStrings *names;
            WCHAR got[256] = {0};
            FLOAT scale = 0;
            n = 0;
            hr = IDWriteFontFallback_MapCharacters(map, &src.iface, at, src.length - at, all, L"Segoe UI",
                                                   400, 0, 5, &n, &font, &scale);
            if (font && SUCCEEDED(IDWriteFont_GetFontFamily(font, &family))) {
                if (SUCCEEDED(IDWriteFontFamily_GetFamilyNames(family, &names))) {
                    IDWriteLocalizedStrings_GetString(names, 0, got, 256);
                    IDWriteLocalizedStrings_Release(names);
                }
                IDWriteFontFamily_Release(family);
            }
            if (font) IDWriteFont_Release(font);
            printf("edge/map/%ls/%u\t%08lx n=%u %ls\n", locales[i], at, hr, n, got);
            if (FAILED(hr) || !n || n > src.length - at) break;
        }
    }
    IDWriteFontFallback_Release(map);
}

// 从 DirectWrite 取完整家族名，再按 LOGFONT 能放下的前缀问 GDI。装了哪些字体只在本机前后比。
static void coverage(HDC dc, IDWriteFactory *factory)
{
    IDWriteFontCollection *all;
    if (FAILED(IDWriteFactory_GetSystemFontCollection(factory, &all, FALSE))) return;
    fallback(factory, all);
    unsigned wide = 0, missing = 0, hindi = 0, tables = 0;
    ULONGLONG start = GetTickCount64();
    UINT32 i, count = IDWriteFontCollection_GetFontFamilyCount(all);
    for (i = 0; i < count && GetTickCount64() - start < 20000; i++) {
        IDWriteFontFamily *family;
        IDWriteLocalizedStrings *names;
        WCHAR name[256] = {0};
        if (FAILED(IDWriteFontCollection_GetFontFamily(all, i, &family))) continue;
        if (SUCCEEDED(IDWriteFontFamily_GetFamilyNames(family, &names))) {
            IDWriteLocalizedStrings_GetString(names, 0, name, 256);
            IDWriteLocalizedStrings_Release(names);
        }
        IDWriteFontFamily_Release(family);
        if (!*name) continue;
        LOGFONTW lf = {.lfHeight = -20, .lfCharSet = DEFAULT_CHARSET};
        lstrcpynW(lf.lfFaceName, name, LF_FACESIZE);
        if (wcslen(name) >= LF_FACESIZE) {
            int n = 0;
            EnumFontFamiliesExW(dc, &lf, one, (LPARAM)&n, 0);
            printf("edge/long%u\t%ls n=%d\n", i, name, n);
            ++wide;
            missing += n == 0;
        }
        HFONT font = CreateFontIndirectW(&lf);
        if (!font) continue;
        HGDIOBJ old = SelectObject(dc, font);
        WORD glyphs[3];
        if (old && GetGlyphIndicesW(dc, L"\x0915\x094d\x0937", 3, glyphs, GGI_MARK_NONEXISTING_GLYPHS) == 3 &&
            glyphs[0] != 0xffff && glyphs[1] != 0xffff && glyphs[2] != 0xffff) {
            WCHAR got[128] = {0};
            GetTextFaceW(dc, 128, got);
            int sub = devanagari(dc, 0x42555347), pos = devanagari(dc, 0x534f5047);
            printf("edge/hindi%u\t%ls -> %ls GSUB=%d GPOS=%d\n", i, name, got, sub, pos);
            ++hindi;
            tables += sub && pos;
        }
        if (old) SelectObject(dc, old);
        DeleteObject(font);
    }
    printf("edge/coverage\t%u/%u long=%u missing=%u hindi=%u both=%u\n", i, count, wide, missing, hindi, tables);
    IDWriteFontCollection_Release(all);
}

// 真 Windows --raster 的第 3、8 档和第 5、10 档同高同宽，度量不同。
// 依照 CreateFontIndirectW、GetTextMetricsW、GetCharWidth32W、TextOutW 和 GdiFlush，
// 原样选回每一档，记下余下的 LOGFONT 字段、字宽和位图上实际落笔的范围。
static void selected(const LOGFONTW *lf, int index)
{
    enum { W = 320, H = 80, X = 8, Y = 12 };
    const WCHAR sample[] = L"Wi@xgj";
    BITMAPINFO info = {0};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = W;
    info.bmiHeader.biHeight = -H;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    DWORD *pixels = NULL;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&pixels, NULL, 0);
    HFONT font = CreateFontIndirectW(lf);
    HGDIOBJ old = dc && font ? SelectObject(dc, font) : NULL;
    HGDIOBJ image = dc && bitmap ? SelectObject(dc, bitmap) : NULL;
    TEXTMETRICW tm;
    SIZE size;
    int widths[95], sum = 0, max = 0;
    int left = W, right = -1, top = H, bottom = -1;
    printf("edge/select/%ls/%d\tlf=%ld,%ld,%ld,%ld,%ld,%u,%u,%u,%u,%u,%u,%u,%u ",
           lf->lfFaceName, index, lf->lfHeight, lf->lfWidth, lf->lfEscapement, lf->lfOrientation,
           lf->lfWeight, lf->lfItalic, lf->lfUnderline, lf->lfStrikeOut, lf->lfCharSet,
           lf->lfOutPrecision, lf->lfClipPrecision, lf->lfQuality, lf->lfPitchAndFamily);
    if (!old || !image || !pixels || !GetTextMetricsW(dc, &tm) || !GetCharWidth32W(dc, 32, 126, widths) ||
        !GetTextExtentPoint32W(dc, sample, lstrlenW(sample), &size)) goto fail;
    for (int j = 0; j < 95; ++j) if (widths[j] > max) max = widths[j];
    for (int j = 0; sample[j]; ++j) sum += widths[sample[j] - 32];
    memset(pixels, 255, W * H * sizeof(*pixels));
    SetBkMode(dc, TRANSPARENT);
    if (!TextOutW(dc, X, Y, sample, lstrlenW(sample)) || !GdiFlush()) goto fail;
    for (int y = 0; y < H; ++y) for (int x = 0; x < W; ++x) {
        if ((pixels[y * W + x] & 0xffffff) == 0xffffff) continue;
        if (x < left) left = x;
        if (x > right) right = x;
        if (y < top) top = y;
        if (y > bottom) bottom = y;
    }
    printf("tm=%ld,%ld,%ld,%ld,%ld,%ld maxASCII=%d sum=%d size=%ld,%ld ink=%d,%d,%d,%d\n",
           tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmAveCharWidth, tm.tmMaxCharWidth,
           max, sum, size.cx, size.cy, left-X, top-Y, right-X, bottom-Y);
    goto done;
fail:
    puts("failed");
done:
    if (old) SelectObject(dc, old);
    if (image) SelectObject(dc, image);
    if (font) DeleteObject(font);
    if (bitmap) DeleteObject(bitmap);
    if (dc) DeleteDC(dc);
}

static int select_each;

// list27、28、30 只问到同名的条数。再照 EnumFontFamiliesW 问每一条的字号和度量。
static int CALLBACK strike(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM data)
{
    const ENUMLOGFONTW *e = (const ENUMLOGFONTW *)lf;
    int *index = (int *)data;
    printf("edge/strike/%ls/%d\t%ls type=%lu cs=%u lf=%ld,%ld,%ld tm=%ld,%ld,%ld,%ld,%ld,%ld\n",
           lf->lfFaceName, ++*index, e->elfFullName, type, lf->lfCharSet, lf->lfHeight, lf->lfWidth,
           lf->lfWeight, tm->tmHeight, tm->tmAscent, tm->tmDescent, tm->tmInternalLeading,
           tm->tmAveCharWidth, tm->tmMaxCharWidth);
    if (select_each) selected(lf, *index);
    return 1;
}

int main(int argc, char **argv)
{
    const WCHAR *families[] = {L"KQ1234567890123456789012345678", L"KQ12345678901234567890123456789",
                               L"KQ12345678901234567890123456789A", L"KQ12345678901234567890123456789Extended"};
    const WCHAR *others[] = {L"Arial", L"Arial Bold", L"Arial CE", L"Times New Roman", L"Courier New",
                             L"Symbol", L"SimSun", L"Helv", L"MS Sans Serif", L"System", L"Courier", L"Fixedsys"};
    IDWriteFactory *factory;
    IDWriteGdiInterop *interop;
    HDC dc = CreateCompatibleDC(NULL);
    if (!dc) return 1;
    select_each = argc == 2 && !strcmp(argv[1], "--raster-select");
    if (select_each || (argc == 2 && !strcmp(argv[1], "--raster"))) {
        const WCHAR *names[] = {L"Helv", L"MS Sans Serif", L"Courier"};
        for (unsigned j = 0; j < sizeof(names)/sizeof(*names); ++j) {
            int n = 0;
            int result = EnumFontFamiliesW(dc, names[j], strike, (LPARAM)&n);
            printf("edge/strikes/%ls\t%d ret=%d\n", names[j], n, result);
        }
        DeleteDC(dc);
        return 0;
    }
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&factory)) ||
        FAILED(IDWriteFactory_GetGdiInterop(factory, &interop))) return 1;
    WCHAR paths[4][MAX_PATH];
    int added[4] = {0};
    list(dc, NULL, 0);
    for (int i = 3; i >= 0; --i) {
        added[i] = install(families[i], paths[i], i);
        printf("edge/add%u\t%d\n", (unsigned)wcslen(families[i]), added[i]);
        list(dc, NULL, 0);
        list(dc, NULL, 1);
        WCHAR copy[12][LF_FACESIZE];
        memcpy(copy, seen, sizeof(copy));
        int count = rows;
        for (int j = 0; j < count && j < 12; j++) list(dc, copy[j], 1);
        list(dc, families[i], 0);
        face(dc, interop, families[i], 400, 0);
    }
    face(dc, interop, families[0], 700, 0);
    face(dc, interop, families[0], 400, 1);
    face(dc, interop, families[0], 700, 1);
    for (int i = 0; i < 4; i++) if (added[i]) {
        BOOL removed = RemoveFontResourceExW(paths[i], FR_PRIVATE, NULL);
        printf("edge/remove%d\t%d %d\n", i, removed, DeleteFileW(paths[i]));
    }
    list(dc, NULL, 0);
    for (unsigned i = 0; i < sizeof(others) / sizeof(*others); i++) {
        list(dc, others[i], 0);
        face(dc, interop, others[i], 400, 0);
    }
    coverage(dc, factory);
    IDWriteGdiInterop_Release(interop);
    IDWriteFactory_Release(factory);
    DeleteDC(dc);
    return 0;
}
