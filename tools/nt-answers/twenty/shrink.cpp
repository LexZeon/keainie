// SPDX-License-Identifier: MIT
// 把细条纹、棋盘缩小七倍半：先平均的应该是一片灰，直接取点的会剩麻点。GDI+ 的八种插值、WIC 的缩放器、StretchBlt 的 HALFTONE 各一遍。
// 看图软件、WinForms 的缩略图都靠它。x86_64-w64-mingw32-g++ -O1 -static shrink.cpp -lgdiplus -lgdi32 -lole32 -lwindowscodecs -luuid -luser32
#define INITGUID
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <wincodec.h>
#include <stdio.h>
#include <math.h>
#pragma comment(lib, "gdiplus.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "windowscodecs.lib")
using namespace Gdiplus;
static const int W = 750, D = 100; static DWORD src[W * W], dst[D * D];
static void fill(int k) { for (int y = 0; y < W; y++) for (int x = 0; x < W; x++) src[y * W + x] = (k == 0 ? x & 1 : k == 1 ? (x ^ y) & 1 : (x * 7919 + y * 104729 + x * y) % 5 == 0) ? 0xffffffff : 0xff000000; }
static void say(const char *n) { double s = 0, q = 0; int c = 0; for (int y = 4; y < D - 4; y++) for (int x = 4; x < D - 4; x++) { double v = dst[y * D + x] & 255; s += v; q += v * v; c++; } s /= c; q = sqrt(q / c - s * s); printf("  %-28s mean %3.0f spread %3.0f\n", n, s, q); }
int main() {
    CoInitialize(0); ULONG_PTR t; GdiplusStartupInput in; GdiplusStartup(&t, &in, 0); IWICImagingFactory *f; CoCreateInstance(CLSID_WICImagingFactory, 0, CLSCTX_INPROC_SERVER, __uuidof(IWICImagingFactory), (void **)&f);
    const char *pat[] = { "stripes", "checkerboard", "one in five" }, *im[] = { "Default", "LowQuality", "HighQuality", "Bilinear", "Bicubic", "NearestNeighbor", "HighQualityBilinear", "HighQualityBicubic" }; const char *wm[] = { "nearest", "linear", "cubic", "fant", "high quality cubic" };
    for (int p = 0; p < 3; p++) { fill(p); printf("%s\n", pat[p]);
        for (int m = 0; m < 8; m++) { Bitmap a(W, W, W * 4, PixelFormat32bppARGB, (BYTE *)src), b(D, D, D * 4, PixelFormat32bppARGB, (BYTE *)dst); Graphics g(&b); g.SetInterpolationMode((InterpolationMode)m); g.DrawImage(&a, Rect(0, 0, D, D), 0, 0, W, W, UnitPixel); g.Flush(FlushIntentionSync); char n[60]; snprintf(n, 60, "GDI+ %s", im[m]); say(n); }
        { Bitmap a(W, W, W * 4, PixelFormat32bppARGB, (BYTE *)src); Image *h = a.GetThumbnailImage(D, D, 0, 0); Bitmap b(D, D, D * 4, PixelFormat32bppARGB, (BYTE *)dst); Graphics g(&b); g.DrawImage(h, 0, 0, D, D); g.Flush(FlushIntentionSync); say("GDI+ GetThumbnailImage"); }
        for (int m = 0; m < 5; m++) { IWICBitmap *b; f->CreateBitmapFromMemory(W, W, GUID_WICPixelFormat32bppBGRA, W * 4, sizeof src, (BYTE *)src, &b); IWICBitmapScaler *s; f->CreateBitmapScaler(&s); HRESULT h = s->Initialize(b, D, D, (WICBitmapInterpolationMode)m); memset(dst, 0, sizeof dst); if (!h) h = s->CopyPixels(0, D * 4, sizeof dst, (BYTE *)dst); char n[60]; snprintf(n, 60, "WIC %s", wm[m]); if (h) printf("  %-28s %08lx\n", n, h); else say(n); }
        HDC dc = CreateCompatibleDC(0), ec = CreateCompatibleDC(0); BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -W, 1, 32 } }, bj = { { sizeof(BITMAPINFOHEADER), D, -D, 1, 32 } }; void *x, *y; SelectObject(dc, CreateDIBSection(0, &bi, 0, &x, 0, 0)); SelectObject(ec, CreateDIBSection(0, &bj, 0, &y, 0, 0)); memcpy(x, src, sizeof src);
        int sm[] = { COLORONCOLOR, HALFTONE }; for (int m = 0; m < 2; m++) { SetStretchBltMode(ec, sm[m]); SetBrushOrgEx(ec, 0, 0, 0); StretchBlt(ec, 0, 0, D, D, dc, 0, 0, W, W, SRCCOPY); GdiFlush(); memcpy(dst, y, sizeof dst); say(m ? "StretchBlt HALFTONE" : "StretchBlt COLORONCOLOR"); } }
    return 0;
}
