// SPDX-License-Identifier: MIT
// GDI+ DrawString：字体里没有的汉字换一款有的来画（字体链接文档）。同一个字单独画、和别的字一起画，是不是同一款：
// 一起画的那张左边一截和单独画的那张逐点比。字挑的是分属不同老字符集的（日文里没有的简体字、中文里没有的日本字）。
#include <windows.h>
#include <gdiplus.h>
#include <stdio.h>
using namespace Gdiplus;
static int ink(const WCHAR *face, const WCHAR *s, unsigned char *out, int w, int style)
{
    Bitmap b(w, 60, PixelFormat32bppARGB); Graphics g(&b); g.Clear(Color(255, 255, 255)); g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
    Font f(face, 24, style, UnitPixel); SolidBrush k(Color(0, 0, 0)); g.DrawString(s, -1, &f, PointF(4, 4), &k); int n = 0, x, y;
    for (y = 0; y < 60; y++) for (x = 0; x < w; x++) { Color c; b.GetPixel(x, y, &c); out[y * w + x] = c.GetG(); n += c.GetG() < 200; }
    return n;
}
int main()
{
    GdiplusStartupInput in; ULONG_PTR tok; GdiplusStartup(&tok, &in, 0);
    static const WCHAR *const face[] = { L"Segoe UI", L"Arial", L"Tahoma", L"Microsoft Sans Serif", L"Times New Roman", L"Courier New" };
    static const WCHAR *const pair[][2] = { { L"\x6587", L"\x6587\x5939" }, { L"\x56de", L"\x56de\x7ad9\x53d1" }, { L"\x56fd", L"\x56fd\x5e93" }, { L"\x4ef6", L"\x4ef6\x56fe" }, { L"\x76ee", L"\x76ee\x5f55" }, { L"\x5939", L"\x5939\x5de5" }, { L"\x6587", L"\x6587 \x5939" }, { L"\x6587", L"\x6587" L"A\x5939" }, { L"\x56de", L"\x56de\x7ad9\x3002" }, { L"\xac00", L"\xac00\xb098" } };
    static unsigned char a[60 * 160], b[60 * 160]; unsigned i, j; int s, x, y;
    for (s = 0; s < 2; s++) for (i = 0; i < 6; i++) for (j = 0; j < 10; j++) {
        int n = ink(face[i], pair[j][0], a, 160, s), m = ink(face[i], pair[j][1], b, 160, s), d = 0;
        for (y = 0; y < 60; y++) for (x = 0; x < 26; x++) d += a[y * 160 + x] != b[y * 160 + x];
        printf("%d %u %u: %d %d %d\n", s, i, j, n > 0, m > n, d == 0); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
