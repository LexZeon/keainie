// SPDX-License-Identifier: MIT
// 微软 SHGetStockIconInfo、SHSTOCKICONINFO。只取内存图标，不开窗口。-lshell32 -luser32 -lgdi32
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>

static BOOL size_is(HICON icon, int x, int y)
{
    ICONINFO info;
    BITMAP bitmap;
    BOOL ok;
    if (!GetIconInfo(icon, &info)) return FALSE;
    ok = info.hbmColor && GetObjectW(info.hbmColor, sizeof(bitmap), &bitmap)
         && bitmap.bmWidth == GetSystemMetrics(x) && bitmap.bmHeight == GetSystemMetrics(y);
    if (info.hbmColor) DeleteObject(info.hbmColor);
    if (info.hbmMask) DeleteObject(info.hbmMask);
    return ok;
}

int main(void)
{
    SHSTOCKICONINFO file = {sizeof(file)}, folder = {sizeof(folder)}, small = {sizeof(small)};
    UINT flags = SHGSI_ICON | SHGSI_SYSICONINDEX;
    HICON extracted = NULL;
    if (FAILED(SHGetStockIconInfo(SIID_DOCNOASSOC, SHGSI_ICONLOCATION, &file)) ||
        FAILED(SHGetStockIconInfo(SIID_FOLDER, flags, &folder)) ||
        FAILED(SHGetStockIconInfo(SIID_FOLDER, flags | SHGSI_SMALLICON, &small))) return 1;
    printf("stock/location %d\n", file.iIcon != folder.iIcon || wcsicmp(file.szPath, folder.szPath));
    printf("stock/extract %d\n", ExtractIconExW(folder.szPath, folder.iIcon, &extracted, NULL, 1) == 1 && extracted);
    printf("stock/index %d\n", folder.iSysImageIndex >= 0 && small.iSysImageIndex == folder.iSysImageIndex);
    printf("stock/large %d\n", size_is(folder.hIcon, SM_CXICON, SM_CYICON));
    printf("stock/small %d\n", size_is(small.hIcon, SM_CXSMICON, SM_CYSMICON));
    if (extracted) DestroyIcon(extracted);
    if (folder.hIcon) DestroyIcon(folder.hIcon);
    if (small.hIcon) DestroyIcon(small.hIcon);
    return 0;
}
