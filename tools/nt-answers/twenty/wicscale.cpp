// SPDX-License-Identifier: LGPL-2.1-or-later
// 系统图像库（WIC）把图缩放时每个点怎么来的：一行点里只亮一个，看它散到哪去、各占多少。
// 段：weights-0 … weights-4（方式）、formats（哪种格式出来还是什么）、small（8 位的数）、part（只取一块）、wrong（传错）
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <initializer_list>
#include <wincodec.h>

static IWICImagingFactory *f;
static IWICBitmap *bitmap(REFGUID g, int w, int h, int bytes, void *data) { IWICBitmap *b = 0; HRESULT hr = f->CreateBitmapFromMemory(w, h, g, w * bytes, w * h * bytes, (BYTE *)data, &b); if (hr) printf("bitmap %08lx\n", hr); return b; }
static IWICBitmapScaler *scaled(IWICBitmapSource *s, int w, int h, int mode, HRESULT *hr) { IWICBitmapScaler *z = 0; f->CreateBitmapScaler(&z); *hr = z->Initialize(s, w, h, (WICBitmapInterpolationMode)mode); return z; }
static void weights(int mode)
{
    for (int n : {1, 2, 3, 5, 8}) for (int m : {1, 2, 3, 4, 5, 7, 8, 9, 12, 16, 24})
    {
        static float out[8][64]; HRESULT hr = 0;
        for (int i = 0; i < n; i++)
        {
            float px[8] = {}; px[i] = 1; IWICBitmap *b = bitmap(GUID_WICPixelFormat32bppGrayFloat, n, 1, 4, px); IWICBitmapScaler *z = scaled(b, m, 1, mode, &hr); WICPixelFormatGUID g = {}; z->GetPixelFormat(&g);
            if (!hr && g != GUID_WICPixelFormat32bppGrayFloat) { printf("turned into %08lx\n", g.Data1); return; } if (!hr) hr = z->CopyPixels(0, m * 4, m * 4, (BYTE *)out[i]); z->Release(); b->Release(); if (hr) break;
        }
        printf("%d to %d %08lx", n, m, hr); if (!hr) for (int j = 0; j < m; j++) { printf(" [%d", j); for (int i = 0; i < n; i++) if (out[i][j] > 1e-6 || out[i][j] < -1e-6) printf(" %d:%.4f", i, out[i][j]); printf("]"); } printf("\n");
    }
}
static const struct { const char *word; const GUID *g; int bits; } kinds[] = {{"1bw", &GUID_WICPixelFormatBlackWhite, 1}, {"2gray", &GUID_WICPixelFormat2bppGray, 2}, {"4gray", &GUID_WICPixelFormat4bppGray, 4}, {"8gray", &GUID_WICPixelFormat8bppGray, 8}, {"8alpha", &GUID_WICPixelFormat8bppAlpha, 8}, {"16gray", &GUID_WICPixelFormat16bppGray, 16}, {"555", &GUID_WICPixelFormat16bppBGR555, 16}, {"565", &GUID_WICPixelFormat16bppBGR565, 16}, {"24bgr", &GUID_WICPixelFormat24bppBGR, 24}, {"24rgb", &GUID_WICPixelFormat24bppRGB, 24}, {"32bgr", &GUID_WICPixelFormat32bppBGR, 32}, {"32bgra", &GUID_WICPixelFormat32bppBGRA, 32}, {"32pbgra", &GUID_WICPixelFormat32bppPBGRA, 32}, {"32rgba", &GUID_WICPixelFormat32bppRGBA, 32}, {"32prgba", &GUID_WICPixelFormat32bppPRGBA, 32}, {"48rgb", &GUID_WICPixelFormat48bppRGB, 48}, {"64rgba", &GUID_WICPixelFormat64bppRGBA, 64}, {"64prgba", &GUID_WICPixelFormat64bppPRGBA, 64}, {"32grayfloat", &GUID_WICPixelFormat32bppGrayFloat, 32}, {"128rgbafloat", &GUID_WICPixelFormat128bppRGBAFloat, 128}, {"128prgbafloat", &GUID_WICPixelFormat128bppPRGBAFloat, 128}, {"64half", &GUID_WICPixelFormat64bppRGBAHalf, 64}, {"101010", &GUID_WICPixelFormat32bppBGR101010, 32}, {"32cmyk", &GUID_WICPixelFormat32bppCMYK, 32}};
static void formats()
{
    for (auto &k : kinds)
    {
        static BYTE data[4096]; int stride = (8 * k.bits + 7) / 8; for (int i = 0; i < stride * 4; i++) data[i] = (BYTE)(i * 37 + 11 * (i >> 3) + 20); if (strstr(k.word, "float")) for (int i = 0; i < stride * 4; i += 4) { float v = (float)((i / 4 * 7) % 16) / 16; memcpy(data + i, &v, 4); } if (strstr(k.word, "half")) for (int i = 0; i < stride * 4; i += 2) { WORD v = (WORD)(0x3000 + i * 9); memcpy(data + i, &v, 2); }
        IWICBitmap *b = 0; HRESULT hr = f->CreateBitmapFromMemory(8, 4, *k.g, stride, stride * 4, data, &b); printf("%s %08lx\n", k.word, hr); if (hr) continue;
        for (int m = 0; m < 5; m++) { IWICBitmapScaler *z = scaled(b, 5, 3, m, &hr); printf("  mode %d %08lx", m, hr); WICPixelFormatGUID g = {}; HRESULT h2 = z->GetPixelFormat(&g); printf(" format %08lx %08lx%s", h2, g.Data1 , g == *k.g ? " same" : ""); if (g != *k.g) printf("-%02x%02x", g.Data4[6], g.Data4[7]); if (!hr) { BYTE out[1024] = {}; UINT row = (5 * k.bits + 7) / 8; if (g == GUID_WICPixelFormat24bppBGR || g == GUID_WICPixelFormat24bppRGB) row = 15; else if (g != *k.g) row = 80; hr = z->CopyPixels(0, row, row * 3, out); printf(" copy %08lx", hr); if (!hr) for (UINT i = 0; i < row * 3; i++) printf("%s%02x", i % 4 ? "" : " ", out[i]); } printf("\n"); z->Release(); } b->Release();
    }
}
static void few()
{
    BYTE ramp[16]; for (int i = 0; i < 16; i++) ramp[i] = (BYTE)(i * 90 + (i % 3) * 31); HRESULT hr;
    for (int mode = 0; mode < 5; mode++) for (int n : {2, 3, 5, 8, 16}) for (int m : {1, 2, 3, 5, 7, 8, 11, 16, 24, 33}) { IWICBitmap *b = bitmap(GUID_WICPixelFormat8bppGray, n, 1, 1, ramp); IWICBitmapScaler *z = scaled(b, m, 1, mode, &hr); BYTE out[64] = {}; if (!hr) hr = z->CopyPixels(0, 64, 64, out); printf("mode %d %d to %d %08lx", mode, n, m, hr); for (int i = 0; i < m; i++) printf(" %d", out[i]); printf("\n"); z->Release(); b->Release(); }
}
static void part()
{
    BYTE px[16 * 12]; for (int i = 0; i < 16 * 12; i++) px[i] = (BYTE)(i * 73 + (i >> 4) * 29); IWICBitmap *b = bitmap(GUID_WICPixelFormat8bppGray, 16, 12, 1, px); HRESULT hr;
    for (int mode = 0; mode < 5; mode++) for (auto &z : {SIZE{7, 5}, {24, 18}}) { IWICBitmapScaler *s = scaled(b, z.cx, z.cy, mode, &hr); BYTE all[24 * 18] = {}, some[24 * 18] = {}; hr = s->CopyPixels(0, z.cx, z.cx * z.cy, all); WICRect r = {2, 1, 4, 3}; HRESULT h2 = s->CopyPixels(&r, 4, 12, some); printf("mode %d %ldx%ld %08lx %08lx part same %d:", mode, z.cx, z.cy, hr, h2, !memcmp(some, all + z.cx + 2, 4) && !memcmp(some + 8, all + 3 * z.cx + 2, 4)); for (int i = 0; i < z.cx * z.cy; i++) printf(" %d", all[i]); printf("\n"); s->Release(); }
}
static void wrong()
{
    BYTE px[16] = {}; IWICBitmap *b = bitmap(GUID_WICPixelFormat8bppGray, 4, 4, 1, px); IWICBitmapScaler *z = 0; f->CreateBitmapScaler(&z); UINT w = 9, h = 9; double x = 9, y = 9; WICPixelFormatGUID g; printf("before size %08lx %u %u dpi %08lx format %08lx pixels %08lx palette %08lx\n", z->GetSize(&w, &h), w, h, z->GetResolution(&x, &y), z->GetPixelFormat(&g), z->CopyPixels(0, 4, 16, px), z->CopyPalette(0));
    printf("nothing %08lx", z->Initialize(0, 2, 2, WICBitmapInterpolationModeLinear)); printf(" no width %08lx", z->Initialize(b, 0, 2, WICBitmapInterpolationModeLinear)); printf(" no height %08lx", z->Initialize(b, 2, 0, WICBitmapInterpolationModeLinear)); printf(" mode 5 %08lx", z->Initialize(b, 2, 2, (WICBitmapInterpolationMode)5)); printf(" mode -1 %08lx", z->Initialize(b, 2, 2, (WICBitmapInterpolationMode)-1)); printf(" right %08lx again %08lx\n", z->Initialize(b, 2, 2, WICBitmapInterpolationModeLinear), z->Initialize(b, 3, 3, WICBitmapInterpolationModeLinear));
    b->SetResolution(120, 60); printf("dpi %08lx", z->GetResolution(&x, &y)); printf(" %g %g", x, y); printf(" size %08lx", z->GetSize(&w, &h)); printf(" %u %u\n", w, h); WICRect r = {1, 1, 2, 1}; printf("outside %08lx short row %08lx short buffer %08lx null %08lx\n", z->CopyPixels(&r, 4, 16, px), z->CopyPixels(0, 1, 16, px), z->CopyPixels(0, 4, 5, px), z->CopyPixels(0, 4, 16, 0));
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, COINIT_MULTITHREADED); CoCreateInstance(CLSID_WICImagingFactory2, 0, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory, (void **)&f); if (!f) { printf("no factory\n"); return 1; } const char *k = argc > 1 ? argv[1] : "formats";
    if (!strncmp(k, "weights-", 8)) weights(atoi(k + 8)); else if (!strcmp(k, "formats")) formats(); else if (!strcmp(k, "small")) few(); else if (!strcmp(k, "part")) part(); else wrong(); printf("end\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
