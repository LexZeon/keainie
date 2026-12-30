// SPDX-License-Identifier: MIT
// 据微软 IWICBitmapScaler::Initialize、WICBitmapInterpolationMode 的公开文档。
// WIC 缩放器的五种方式，每个目标点从哪几个来源点各取几分（weights：每回只亮一列），随机颜色缩放后是什么（noise），
// 各种像素格式缩放后交出什么格式、什么数（format）。编：ASK_CL=1，或 mingw 链接 ole32、windowscodecs、uuid。
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "windowscodecs.lib")

static IWICImagingFactory *factory;
static DWORD src[40 * 30 * 4], dst[1024];
static const char *const modes[] = { "nearest", "linear", "cubic", "fant", "high" };

#define F(n) { GUID_WICPixelFormat##n, #n }
static const struct { GUID id; const char *name; } formats[] = {
    F(1bppIndexed), F(2bppIndexed), F(4bppIndexed), F(8bppIndexed), F(BlackWhite), F(2bppGray), F(4bppGray), F(8bppGray), F(8bppAlpha),
    F(16bppBGR555), F(16bppBGR565), F(16bppBGRA5551), F(16bppGray), F(24bppBGR), F(24bppRGB), F(32bppBGR), F(32bppBGRA), F(32bppPBGRA),
    F(32bppRGB), F(32bppRGBA), F(32bppPRGBA), F(32bppGrayFloat), F(32bppBGR101010), F(48bppRGB), F(48bppBGR), F(64bppRGB), F(64bppRGBA),
    F(64bppBGRA), F(64bppPRGBA), F(64bppPBGRA), F(16bppGrayFixedPoint), F(16bppGrayHalf), F(48bppRGBFixedPoint), F(64bppRGBAHalf),
    F(64bppRGBHalf), F(96bppRGBFloat), F(128bppRGBAFloat), F(128bppPRGBAFloat), F(128bppRGBFloat), F(32bppCMYK), F(64bppCMYK),
    F(40bppCMYKAlpha), F(8bppY), F(16bppCbCr)
};
static const int format_count = sizeof formats / sizeof *formats;

static UINT bits(const GUID &id)
{
    IWICComponentInfo *info;
    IWICPixelFormatInfo *format;
    UINT n = 0;
    if (FAILED(factory->CreateComponentInfo(id, &info))) return 0;
    if (SUCCEEDED(info->QueryInterface(IID_IWICPixelFormatInfo, (void **)&format))) {
        format->GetBitsPerPixel(&n);
        format->Release();
    }
    info->Release();
    return n;
}

// 缩好放进 dst，交出来的格式写进 id
static HRESULT scale(const GUID &from, UINT w, UINT h, UINT stride, UINT d, UINT e, int mode, GUID *id, UINT *line)
{
    IWICBitmap *bitmap;
    IWICBitmapScaler *scaler;
    HRESULT hr = factory->CreateBitmapFromMemory(w, h, from, stride, stride * h, (BYTE *)src, &bitmap);
    if (FAILED(hr)) return hr;
    if (from == GUID_WICPixelFormat1bppIndexed || from == GUID_WICPixelFormat2bppIndexed || from == GUID_WICPixelFormat4bppIndexed ||
        from == GUID_WICPixelFormat8bppIndexed) {
        IWICPalette *palette;
        WICColor colors[256];
        for (int i = 0; i < 256; i++) colors[i] = 0xff000000 | i * 0x0b1305;
        factory->CreatePalette(&palette);
        palette->InitializeCustom(colors, 1 << bits(from));
        bitmap->SetPalette(palette);
        palette->Release();
    }
    factory->CreateBitmapScaler(&scaler);
    memset(dst, 0, sizeof dst);
    hr = scaler->Initialize(bitmap, d, e, (WICBitmapInterpolationMode)mode);
    if (SUCCEEDED(hr)) hr = scaler->GetPixelFormat(id);
    if (SUCCEEDED(hr)) {
        *line = (d * bits(*id) + 7) / 8;
        hr = scaler->CopyPixels(NULL, *line, *line * e, (BYTE *)dst);
    }
    scaler->Release();
    bitmap->Release();
    return hr;
}

static void weights(int w, int d, int mode, bool wide)
{
    static float part[32][100];
    GUID from = wide ? GUID_WICPixelFormat32bppGrayFloat : GUID_WICPixelFormat32bppBGRA, id;
    const int h = 4;
    UINT line;
    for (int s = 0; s < w; s++) {
        for (int i = 0; i < w * h; i++) {
            float lit = i % w == s ? 1.f : 0.f;
            if (wide) memcpy(src + i, &lit, 4);
            else src[i] = lit ? 0xffffffff : 0xff000000;
        }
        HRESULT hr = scale(from, w, h, w * 4, d, h, mode, &id, &line);
        if (hr || id != from) return;
        for (int i = 0; i < d; i++) part[i][s] = wide ? ((float *)dst)[d * 2 + i] : (float)(dst[d * 2 + i] & 255);
    }
    for (int i = 0; i < d; i++) {
        int first = 0, last = w - 1;
        while (first < w && !part[i][first]) first++;
        while (last >= first && !part[i][last]) last--;
        printf("weights %s %s %d>%d x%d from %d", modes[mode], wide ? "float" : "bytes", w, d, i, first < w ? first : -1);
        for (int s = first; s <= last; s++) printf(wide ? " %.4f" : " %g", part[i][s]);
        printf("\n");
    }
}

static unsigned seed;
static unsigned next() { return (seed = seed * 1103515245u + 12345u) >> 16; }

static void noise(const int *size, int kind, int mode)
{
    static const GUID *const kinds[] = { &GUID_WICPixelFormat32bppBGR, &GUID_WICPixelFormat32bppBGRA, &GUID_WICPixelFormat32bppPBGRA };
    int w = size[0], h = size[1], d = size[2], e = size[3];
    GUID id;
    UINT line;
    seed = 1;
    for (int i = 0; i < w * h; i++) {
        unsigned r = next() & 255, g = next() & 255, b = next() & 255, a = next() & 255;
        if (!kind) a = 255;
        if (kind == 2) r = r * a / 255, g = g * a / 255, b = b * a / 255;
        src[i] = a << 24 | r << 16 | g << 8 | b;
    }
    HRESULT hr = scale(*kinds[kind], w, h, w * 4, d, e, mode, &id, &line);
    for (int y = 0; y < e; y++) {
        printf("noise %s kind %d %dx%d>%dx%d y%d %08lx", modes[mode], kind, w, h, d, e, y, hr);
        for (int x = 0; x < d; x++) printf(" %08lx", dst[y * d + x]);
        printf("\n");
    }
}

static void format(int which, int mode)
{
    const char *name = formats[which].name, *out = "?";
    UINT n = bits(formats[which].id), line = 0, stride = ((8 * n + 7) / 8 + 3) & ~3u;
    GUID id = GUID();
    seed = 1;
    for (UINT i = 0; i < stride * 6; i++) ((BYTE *)src)[i] = next() & 255;
    if (strstr(name, "Half")) for (UINT i = 0; i < stride * 3; i++) ((WORD *)src)[i] = 0x3000 + (((WORD *)src)[i] & 0xbff);
    if (strstr(name, "Float")) for (UINT i = 0; i < stride * 6 / 4; i++) ((float *)src)[i] = (src[i] & 0xffff) / 65536.f;
    HRESULT hr = scale(formats[which].id, 8, 6, stride, 3, 2, mode, &id, &line);
    for (int i = 0; i < format_count; i++) if (formats[i].id == id) out = formats[i].name;
    printf("format %s %s gives %s %08lx\n", name, modes[mode], out, hr);
    printf("pixels %s %s", name, modes[mode]);
    for (UINT i = 0; i < line * 2; i++) printf("%s%02x", i == 0 || i == line ? " " : "", ((BYTE *)dst)[i]);
    printf("\n");
}

int main()
{
    static const int lengths[][2] = { { 30, 4 }, { 20, 5 }, { 20, 7 }, { 20, 10 }, { 20, 13 }, { 20, 19 }, { 6, 6 }, { 5, 13 }, { 4, 8 }, { 100, 3 } };
    static const int sizes[][4] = { { 16, 12, 5, 4 }, { 40, 30, 6, 4 }, { 5, 4, 8, 7 }, { 12, 10, 9, 7 } };
    CoInitialize(NULL);
    CoCreateInstance(CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory, (void **)&factory);
    for (int mode = 0; mode < 5; mode++) {
        for (auto &l : lengths) weights(l[0], l[1], mode, false), weights(l[0], l[1], mode, true);
        for (auto &s : sizes) for (int kind = 0; kind < 3; kind++) noise(s, kind, mode);
        for (int i = 0; i < format_count; i++) format(i, mode);
    }
    return 0;
}
