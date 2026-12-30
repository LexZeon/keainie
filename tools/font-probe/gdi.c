// SPDX-License-Identifier: MIT
// 不开窗单跑 window.c 的列字体题，链接 -lgdi32。标准输出和 window/windows-2025.tsv 比。
// 文档 EnumFontFamiliesA/W、EnumFontsA/W：回调里再列一次，内层返回 7，外层答 0 只来一回。
#include <windows.h>
#include <stdio.h>
#include <stddef.h>
#include "../nt-answers/w_fontlist.h"

static HDC memory;
static int outer, inner;

static int CALLBACK again(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM data)
{
    (void)lf; (void)tm; (void)type; (void)data;
    ++inner;
    return 7;
}

static int CALLBACK first(const LOGFONTA *lf, const TEXTMETRICA *tm, DWORD type, LPARAM data)
{
    (void)lf; (void)tm; (void)type;
    ++outer;
    int ret = data ? EnumFontsW(memory, L"Arial", again, 0) : EnumFontFamiliesW(memory, L"Arial", again, 0);
    return ret == 7 ? 0 : 1;
}

static int CALLBACK number(const LOGFONTA *lf, const TEXTMETRICA *tm, DWORD type, LPARAM data)
{
    (void)lf; (void)tm; (void)type;
    ++*(int *)data;
    return 1;
}

int main(void)
{
    probe_fontlist();
    memory = CreateCompatibleDC(NULL);
    if (!memory) return 1;
    for (int i = 0; i < 2; i++) {
        int a = 0;
        outer = inner = 0;
        int ret = i ? EnumFontsA(memory, NULL, first, i) : EnumFontFamiliesA(memory, NULL, first, i);
        if (i) EnumFontsA(memory, "Arial", number, (LPARAM)&a);
        else EnumFontFamiliesA(memory, "Arial", number, (LPARAM)&a);
        fprintf(stderr, "nested%d ret=%d outer=%d inner=%d ansi=%d\n", i, ret, outer, inner, a);
        if (ret || outer != 1 || !inner || a != inner) return 2;
    }
    DeleteDC(memory);
    return 0;
}
