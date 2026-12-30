// SPDX-License-Identifier: MIT
// 据微软 IWICBitmapSource::CopyPixels、IWICBitmapScaler 的公开文档：只要一块、一条条要，和整幅要来再裁，每个点都该一样。
// 五种方式、几种格式、随机的大小和块。编：ASK_CL=1，或 mingw 链接 ole32、windowscodecs、uuid。
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "windowscodecs.lib")
static const char *const modes[] = { "nearest", "linear", "cubic", "fant", "high" };
#define F(n, b) { &GUID_WICPixelFormat##n, #n, b }
static const struct { const GUID *id; const char *name; UINT bits; } formats[] = { F(32bppBGRA, 32), F(32bppPBGRA, 32), F(24bppBGR, 24), F(8bppGray, 8), F(32bppGrayFloat, 32) };
static BYTE src[128 * 128 * 4], whole[256 * 256 * 4], part[256 * 256 * 4];
static unsigned seed = 7;
static unsigned next() { return (seed = seed * 1103515245u + 12345u) >> 16; }
int main()
{
    IWICImagingFactory *factory;
    CoInitialize(NULL);
    CoCreateInstance(CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory, (void **)&factory);
    for (auto &f : formats) for (int mode = 0; mode < 5; mode++) {
        int failed = 0, different = 0, blocks = 0, strips = 0, torn = 0;
        for (int round = 0; round < 60; round++) {
            UINT w = 1 + next() % 100, h = 1 + next() % 100, d = 1 + next() % 200, e = 1 + next() % 200, stride = (w * f.bits + 7) / 8;
            UINT bits = mode < 3 && f.bits == 32 ? 32 : f.bits, line = (d * bits + 7) / 8;
            for (UINT i = 0; i < stride * h; i++) src[i] = (BYTE)next();
            if (f.id == &GUID_WICPixelFormat32bppGrayFloat) for (UINT i = 0; i < w * h; i++) ((float *)src)[i] = (next() & 255) / 255.f;
            IWICBitmap *bitmap; IWICBitmapScaler *scaler;
            factory->CreateBitmapFromMemory(w, h, *f.id, stride, stride * h, src, &bitmap);
            factory->CreateBitmapScaler(&scaler);
            HRESULT hr = scaler->Initialize(bitmap, d, e, (WICBitmapInterpolationMode)mode);
            if (SUCCEEDED(hr)) hr = scaler->CopyPixels(NULL, line, line * e, whole);
            if (FAILED(hr)) { failed++; printf("%s %s %ux%u>%ux%u whole %08lx\n", f.name, modes[mode], w, h, d, e, hr); }
            else for (int k = 0; k < 40; k++) {
                WICRect r; r.X = next() % d; r.Y = next() % e; r.Width = 1 + next() % (d - r.X); r.Height = 1 + next() % (e - r.Y);
                UINT size = r.Width * bits / 8; bool same = true;
                memset(part, 0xcc, sizeof part);
                hr = scaler->CopyPixels(&r, size, size * r.Height, part);
                blocks++;
                if (FAILED(hr)) { failed++; continue; }
                for (int y = 0; y < r.Height; y++) if (memcmp(part + y * size, whole + (r.Y + y) * line + r.X * bits / 8, size)) same = false;
                if (part[size * r.Height] != 0xcc) same = false;
                if (!same) different++;
            }
            /* 一条条往下要：接着要、跳几行、换一段列、从头再来 */
            for (UINT y = 0, x = 0, wide = d; SUCCEEDED(hr) && y < e; ) {
                WICRect r = { (INT)x, (INT)y, (INT)wide, (INT)(1 + next() % 3) };
                if (y + r.Height > e) r.Height = e - y;
                UINT size = r.Width * bits / 8; bool same = true;
                hr = scaler->CopyPixels(&r, size, size * r.Height, part);
                strips++;
                for (int k = 0; SUCCEEDED(hr) && k < r.Height; k++) if (memcmp(part + k * size, whole + (r.Y + k) * line + r.X * bits / 8, size)) same = false;
                if (!same || FAILED(hr)) torn++;
                y += r.Height;
                switch (next() % 40) { case 0: y += 2; break; case 1: x = next() % d; wide = 1 + next() % (d - x); break; case 2: y = 0; break; }
            }
            scaler->Release(); bitmap->Release();
        }
        printf("%s %s blocks %d failed %d\n", f.name, modes[mode], blocks, failed);
        printf("%s %s different %d\n", f.name, modes[mode], different);
        printf("%s %s strips %d different %d\n", f.name, modes[mode], strips, torn);
    }
    return 0;
}
