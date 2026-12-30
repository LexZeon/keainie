// SPDX-License-Identifier: MIT
// 依据见 filesedges.c。按打开、匹配、枚举、分配拆卷。每份都要独立的空目录，
// 特别是 masks 不能把同目录里其他测试文件算进去。重名直接退出。
#define main all_edges
#include "../filesedges.c"
#undef main

static int isolated(int (*body)(void))
{
    const WCHAR dir[] = L"ask-edges";
    if (!CreateDirectoryW(dir, NULL)) return 1;
    if (!SetCurrentDirectoryW(dir)) {
        RemoveDirectoryW(dir);
        return 2;
    }
    int result = body();
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(dir)) return 3;
    return result;
}
