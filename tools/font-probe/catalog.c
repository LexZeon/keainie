// SPDX-License-Identifier: MIT
// ADR 0348，补丁 0415 的内部约定。只在独立测试环境跑，会反复改写那里的 dwrite.catalog。
// 用底座自己的写入口重新盖章，确保乱改的数据真到了解码器。最后恢复原件。
// 文档 IDWriteFactory::GetSystemFontCollection、IDWriteFontFamily::GetFont。
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#include <stdio.h>
#include <string.h>

typedef BOOL (WINAPI *exchange_fn)(HDC, ULONG, ULONG, ULONG, const WCHAR *, ULONG, ULONG *, void *);
#define ROOM (4u << 20)
static BYTE original[ROOM], changed[ROOM];

static UINT check(void)
{
    IDWriteFactory *factory;
    IDWriteFontCollection *all;
    UINT count = 0;
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&factory))) return 0;
    if (SUCCEEDED(IDWriteFactory_GetSystemFontCollection(factory, &all, TRUE))) {
        count = IDWriteFontCollection_GetFontFamilyCount(all);
        for (UINT i = 0; i < count; ++i) {
            IDWriteFontFamily *family;
            if (FAILED(IDWriteFontCollection_GetFontFamily(all, i, &family))) { count = 0; break; }
            for (UINT j = 0; j < IDWriteFontFamily_GetFontCount(family); ++j) {
                IDWriteFont *font;
                if (FAILED(IDWriteFontFamily_GetFont(family, j, &font))) { count = 0; break; }
                IDWriteFont_Release(font);
            }
            IDWriteFontFamily_Release(family);
        }
        IDWriteFontCollection_Release(all);
    }
    IDWriteFactory_Release(factory);
    return count;
}

int main(int argc, char **argv)
{
    exchange_fn exchange = (exchange_fn)GetProcAddress(GetModuleHandleW(L"win32u.dll"), "NtGdiEnumFonts");
    ULONG n = ROOM, seed = 17, repaired = 0, rounds = 128;
    UINT families;
    int result = 0;
    if (argc != 2 || strcmp(argv[1], "--scratch")) return 1;
    if (!exchange || !(families = check()) || !exchange(NULL, 0x4b445701, 0, 0, NULL, 0, &n, original) || n < 64) return 2;
    for (ULONG i = 0; i < rounds; ++i) {
        ULONG size = n, read = ROOM;
        memcpy(changed, original, n);
        seed = 1664525 * seed + 1013904223;
        if (i % 4 == 0) size = 9 + seed % (n - 9);
        else if (i % 4 == 1) memset(changed + 8 + seed % 8, 0xff, 4);
        else changed[8 + seed % (n - 8)] ^= 1u << (i % 8);
        if (!exchange(NULL, 0x4b445701, 1, 0, NULL, 0, &size, changed) || !check()
                || !exchange(NULL, 0x4b445701, 0, 0, NULL, 0, &read, changed)) { result = 3; break; }
        if (read == n && !memcmp(changed, original, n)) ++repaired;
        else if (i % 4 < 2) { result = 4; break; }
    }
    if (!exchange(NULL, 0x4b445701, 1, 0, NULL, 0, &n, original) || check() != families) return 5;
    printf("result=%d bytes=%lu rounds=%lu rebuilt=%lu families=%u\n", result, n, rounds, repaired, families);
    return result;
}
