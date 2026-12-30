// SPDX-License-Identifier: MIT
// 文档「GetFontData」：表给 0 时，字体集（TTC）从选中的那一套开头给，单个字体从文件开头给；表给 'ttcf' 的是整个字体集。
// 导出 PDF、嵌字体的程序（Skia、cairo）靠这两样把字体拿出来。哪个字体是字体集各家不同，所以只报规矩守没守：
//   开头   从 0 问到的是一个字体（不是 'ttcf' 那个头）
//   整份   不是字体集的问 'ttcf' 答不成；是的，从 0 问到的就是字体集里登着的某一套，头尾都接得上
//   过界   起点过了末尾答不成
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static unsigned u32(const BYTE *p) { return p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }
static HDC with(const WCHAR *name)
{
    HDC dc = CreateCompatibleDC(0);
    SelectObject(dc, CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, name));
    return dc;
}
int main(void)
{
    static const WCHAR *names[] = {L"Arial", L"Segoe UI", L"MS Gothic", L"MS PGothic", L"SimSun", L"NSimSun", L"Microsoft YaHei", L"Microsoft YaHei UI", L"Segoe UI Emoji", L"Yu Gothic"};
    DWORD ttc; memcpy(&ttc, "ttcf", 4);
    for (int i = 0; i < 10; i++) {
        HDC dc = with(names[i]); WCHAR face[64]; GetTextFaceW(dc, 64, face);
        if (lstrcmpiW(face, names[i])) { printf("TtcData/%ls\t没有\n", names[i]); continue; }
        DWORD one = GetFontData(dc, 0, 0, 0, 0), all = GetFontData(dc, ttc, 0, 0, 0); BYTE a[16] = {0}, b[16] = {0};
        GetFontData(dc, 0, 0, a, 4); GetFontData(dc, ttc, 0, b, 16);
        fprintf(stderr, "%ls 给0 %lu 给ttcf %ld\n", names[i], one, (long)all);
        printf("TtcData/%ls/开头\t%d\n", names[i], u32(a) == 0x10000 || u32(a) == 0x4F54544F || u32(a) == 0x74727565);
        int whole = 1;
        if (all != GDI_ERROR) {
            unsigned from = all - one, fonts = u32(b + 8), hit = 0; BYTE *head = malloc(12 + 4 * fonts), x[64], y[64];
            GetFontData(dc, ttc, 0, head, 12 + 4 * fonts);
            for (unsigned k = 0; k < fonts; k++) hit |= u32(head + 12 + 4 * k) == from;
            whole = !memcmp(b, "ttcf", 4) && hit && GetFontData(dc, 0, 0, x, 64) == 64 && GetFontData(dc, ttc, from, y, 64) == 64 && !memcmp(x, y, 64)
                && GetFontData(dc, 0, one - 64, x, 64) == 64 && GetFontData(dc, ttc, all - 64, y, 64) == 64 && !memcmp(x, y, 64);
        }
        printf("TtcData/%ls/整份\t%d\n", names[i], whole);
        printf("TtcData/%ls/过界\t%ld\n", names[i], (long)GetFontData(dc, 0, one + 1, a, 4));
    }
    // 起点差一个到末尾、正好在末尾、过了一个；要长度和真读各问一遍。整个文件的，和一张表的
    HDC dc = with(L"Arial");
    for (int i = 0; i < 2; i++) {
        DWORD t = 0; if (i) memcpy(&t, "head", 4);
        DWORD n = GetFontData(dc, t, 0, 0, 0); BYTE a[16];
        for (int off = -1; off <= 1; off++)
            printf("TtcData/edge/%s%+d\task=%ld ask4=%ld read0=%ld read4=%ld\n", i ? "head" : "file", off, (long)GetFontData(dc, t, n + off, 0, 0), (long)GetFontData(dc, t, n + off, 0, 4), (long)GetFontData(dc, t, n + off, a, 0), (long)GetFontData(dc, t, n + off, a, 4));
    }
    return 0;
}
