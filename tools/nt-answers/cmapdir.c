// SPDX-License-Identifier: MIT
// 装好的字体，字表（cmap）目录里登了哪几栏：平台、编码、格式。自己解析字表的程序有的只认微软平台（3），例如 Qt 5 的
// QFontEngine::getCMap（qtbase/src/gui/text/qfontengine.cpp），认不出就当成点阵字体，字全成了方框。
//   微软栏  有没有平台 3 的一栏
//   十六位  有没有编码 0 或 1、格式 4 的；全：有没有编码 10、格式 12 的
//   文件里  整个文件里的那一张和单问的那一张是不是同一份；dwrite：DirectWrite 给的是不是同一份
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#include <stdio.h>
#include <string.h>
static unsigned u16(const BYTE *p) { return p[0] << 8 | p[1]; }
static unsigned u32(const BYTE *p) { return u16(p) << 16 | u16(p + 2); }
static DWORD get(HDC dc, const char *tag, DWORD at, void *to, DWORD n) { DWORD t = 0; if (tag) memcpy(&t, tag, 4); return GetFontData(dc, t, at, to, n); }
static IDWriteGdiInterop *interop;
static int dwrite(HDC dc, const BYTE *table, DWORD n)
{
    IDWriteFontFace *face = 0; const void *data = 0; UINT32 size = 0; void *held = 0; BOOL there = 0; DWORD tag; memcpy(&tag, "cmap", 4);
    if (!interop || IDWriteGdiInterop_CreateFontFaceFromHdc(interop, dc, &face)) return -1;
    if (IDWriteFontFace_TryGetFontTable(face, tag, &data, &size, &held, &there) || !there) return -2;
    int same = size == n && !memcmp(data, table, n);
    IDWriteFontFace_ReleaseFontTable(face, held); IDWriteFontFace_Release(face);
    return same;
}
int main(void)
{
    static const WCHAR *names[] = {L"Segoe UI Emoji", L"Segoe UI Symbol", L"Segoe UI", L"Arial", L"Times New Roman", L"Courier New", L"Tahoma", L"Verdana", L"Calibri", L"Consolas", L"Segoe MDL2 Assets", L"Symbol", L"Wingdings"};
    static BYTE table[1 << 21], again[1 << 21], file[1 << 13];
    IDWriteFactory *factory = 0;
    if (!DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&factory)) IDWriteFactory_GetGdiInterop(factory, &interop);
    for (int i = 0; i < 13; i++) {
        HDC dc = CreateCompatibleDC(0); SelectObject(dc, CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, i > 10 ? SYMBOL_CHARSET : DEFAULT_CHARSET, 0, 0, 0, 0, names[i]));
        DWORD n = get(dc, "cmap", 0, table, sizeof(table)); int ms = 0, bmp = 0, all = 0;
        if (n == GDI_ERROR) { printf("CmapDir/%ls\t没有\n", names[i]); continue; }
        for (unsigned k = 0; k < u16(table + 2); k++) {
            const BYTE *r = table + 4 + 8 * k; unsigned f = u16(table + u32(r + 4));
            fprintf(stderr, "%ls %u,%u:%u\n", names[i], u16(r), u16(r + 2), f);
            if (u16(r) == 3) { ms++; if (u16(r + 2) <= 1 && f == 4) bmp++; if (u16(r + 2) == 10 && f == 12) all++; }
        }
        // 字体集里的偏移从整个文件算起，要用 'ttcf' 读
        unsigned at = 0, len = 0; const char *whole = get(dc, "ttcf", 0, 0, 0) == GDI_ERROR ? 0 : "ttcf"; get(dc, 0, 0, file, sizeof(file));
        for (unsigned k = 0; k < u16(file + 4) && k < 200; k++) if (!memcmp(file + 12 + 16 * k, "cmap", 4)) { at = u32(file + 20 + 16 * k); len = u32(file + 24 + 16 * k); }
        printf("CmapDir/%ls/微软栏\t%d\n", names[i], ms > 0);
        printf("CmapDir/%ls/十六位\t%d\n", names[i], bmp > 0);
        printf("CmapDir/%ls/全\t%d\n", names[i], all > 0);
        printf("CmapDir/%ls/文件里\t%d\n", names[i], len == n && get(dc, whole, at, again, len) == len && !memcmp(again, table, len));
        printf("CmapDir/%ls/dwrite\t%d\n", names[i], dwrite(dc, table, n));
    }
    return 0;
}
