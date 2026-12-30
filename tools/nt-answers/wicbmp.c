/* SPDX-License-Identifier: MIT
 * 据微软 IWICBitmapFrameEncode::WritePixels、BMP Format Overview、
 * BITMAPFILEHEADER、BITMAPINFOHEADER 和 BITMAPV5HEADER。只写内存流。
 * 默认印真机观察值。--check 核底座的边界与恢复，不要求真机错误码相同。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>

static IWICImagingFactory *factory;
static unsigned cases, errors, invalid, accepted, saved, corrupt, recovered, dirty, v5s;
static BOOL check;
#define TRY(call) do { HRESULT h_ = (call); if (FAILED(h_)) { \
    printf("line=%d hr=%08lx\n", __LINE__, h_); ++errors; goto end; } } while (0)
#define EXPECT(expr) do { if (!(expr)) { printf("line=%d mismatch\n", __LINE__); ++errors; goto end; } } while (0)
#define DROP(x) do { if (x) IUnknown_Release((IUnknown *)(x)); } while (0)

struct format { const GUID *id; unsigned bits; BOOL v5; };
static const struct format formats[] = {
    {&GUID_WICPixelFormat1bppIndexed, 1, FALSE},
    {&GUID_WICPixelFormat4bppIndexed, 4, FALSE},
    {&GUID_WICPixelFormat8bppIndexed, 8, FALSE},
    {&GUID_WICPixelFormat16bppBGR555, 16, FALSE},
    {&GUID_WICPixelFormat16bppBGR565, 16, FALSE},
    {&GUID_WICPixelFormat24bppBGR, 24, FALSE},
    {&GUID_WICPixelFormat32bppBGR, 32, FALSE},
    {&GUID_WICPixelFormat32bppBGRA, 32, FALSE},
    {&GUID_WICPixelFormat32bppBGRA, 32, TRUE}
};

enum test { EXACT, PADDED, SOURCE, TOO_SHORT, OVERLAP, EXTRA, EMPTY };
static const char *names[] = {"exact","padded","source","short","overlap","extra","empty"};

/* 第一次送两行，第二次送三行。尾行不给多余的填充字节。
 * 即使声称的大小不够，背后仍留够实存，便于在旧版上观察结果。 */
static void rows(UINT k, UINT width, enum test t)
{
    const struct format *fmt = &formats[k];
    GUID id = *fmt->id;
    IWICBitmapEncoder *enc = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IWICPalette *pal = NULL;
    IWICBitmap *bitmap = NULL;
    IStream *stream = NULL;
    IPropertyBag2 *bag = NULL;
    UINT bits = fmt->bits, bytes = (width * bits + 7) / 8, pitch = (bytes + 3) & ~3u;
    UINT stride = bytes + (t == EXACT ? 0 : 5), count = bits <= 8 ? 1u << bits : 0;
    WICColor colors[256];
    BYTE src[6 * (33 * 4 + 5)], file[2048];
    BITMAPFILEHEADER fh;
    BITMAPV5HEADER info = {0};
    LARGE_INTEGER zero = {0};
    ULONG got;
    HRESULT hr = S_OK;
    BOOL bad = FALSE;
    ++cases;
    for (UINT i = 0; i < sizeof(src); ++i) src[i] = (BYTE)(i * 37 + i / 3 + 17);
    for (UINT i = 0; i < count; ++i) colors[i] = 0xff000000 | i * 0x010101;
    TRY(CreateStreamOnHGlobal(NULL, TRUE, &stream));
    TRY(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatBmp, NULL, &enc));
    TRY(IWICBitmapEncoder_Initialize(enc, stream, WICBitmapEncoderNoCache));
    TRY(IWICBitmapEncoder_CreateNewFrame(enc, &frame, &bag));
    if (fmt->v5)
    {
        PROPBAG2 key = {.pstrName = L"EnableV5Header32bppBGRA"};
        VARIANT value;
        VariantInit(&value);
        V_VT(&value) = VT_BOOL;
        V_BOOL(&value) = VARIANT_TRUE;
        TRY(IPropertyBag2_Write(bag, 1, &key, &value));
    }
    TRY(IWICBitmapFrameEncode_Initialize(frame, bag));
    TRY(IWICBitmapFrameEncode_SetSize(frame, width, 5));
    TRY(IWICBitmapFrameEncode_SetResolution(frame, 96, 144));
    TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &id));
    EXPECT(IsEqualGUID(&id, fmt->id));
    if (count)
    {
        TRY(IWICImagingFactory_CreatePalette(factory, &pal));
        TRY(IWICPalette_InitializeCustom(pal, colors, count));
        TRY(IWICBitmapFrameEncode_SetPalette(frame, pal));
    }
    if (t == SOURCE)
    {
        WICRect rc = {0, 1, (INT)width, 5};
        TRY(IWICImagingFactory_CreateBitmapFromMemory(factory, width, 6, &id, stride, stride * 6, src, &bitmap));
        if (pal) TRY(IWICBitmap_SetPalette(bitmap, pal));
        TRY(IWICBitmapFrameEncode_WriteSource(frame, (IWICBitmapSource *)bitmap, &rc));
    }
    else
    {
        BYTE *p = src + 2 * stride;
        TRY(IWICBitmapFrameEncode_WritePixels(frame, 2, stride, stride + bytes, src));
        if (t >= TOO_SHORT)
        {
            UINT step = t == OVERLAP ? bytes - 1 : stride;
            UINT lines = t == EMPTY ? 0 : t == EXTRA ? 4 : 3;
            UINT n = t == TOO_SHORT ? 2 * stride + bytes - 1 : 4 * stride;
            ++invalid;
            hr = IWICBitmapFrameEncode_WritePixels(frame, lines, step, n, p);
            if (!check) printf("fmt=%u width=%u test=%s write=%08lx\n", k, width, names[t], hr);
            if (SUCCEEDED(hr)) ++accepted;
        }
        if (t < TOO_SHORT || FAILED(hr) || t == EMPTY)
            TRY(IWICBitmapFrameEncode_WritePixels(frame, 3, stride, 2 * stride + bytes, p));
    }
    TRY(IWICBitmapFrameEncode_Commit(frame));
    TRY(IWICBitmapEncoder_Commit(enc));
    if (t >= TOO_SHORT && SUCCEEDED(hr)) ++saved;
    TRY(IStream_Seek(stream, zero, STREAM_SEEK_SET, NULL));
    TRY(IStream_Read(stream, file, sizeof(file), &got));
    EXPECT(got >= 54 && got < sizeof(file));
    memcpy(&fh, file, sizeof(fh));
    memcpy(&info, file + sizeof(fh), sizeof(BITMAPINFOHEADER));
    EXPECT(fh.bfType == 0x4d42 && fh.bfSize == got && fh.bfOffBits + 5 * pitch == got);
    EXPECT(info.bV5Width == (LONG)width && info.bV5Height == 5 && info.bV5BitCount == bits);
    EXPECT(info.bV5XPelsPerMeter == 3780 && info.bV5YPelsPerMeter == 5669);
    EXPECT(info.bV5Size == (fmt->v5 ? 124 : 40));
    EXPECT(fh.bfOffBits == 14 + info.bV5Size + (k == 4 ? 12 : 0) + count * 4);
    for (UINT i = 0; i < count; ++i)
        EXPECT(!memcmp(file + 54 + 4 * i, colors + i, 3));
    if (k == 4)
    {
        DWORD masks[] = {0xf800, 0x7e0, 0x1f};
        EXPECT(info.bV5Compression == BI_BITFIELDS && !memcmp(file + 54, masks, sizeof(masks)));
    }
    if (fmt->v5)
    {
        ++v5s;
        memcpy(&info, file + sizeof(fh), sizeof(info));
        EXPECT(info.bV5Compression == BI_BITFIELDS && info.bV5AlphaMask == 0xff000000 &&
               info.bV5RedMask == 0xff0000 && info.bV5GreenMask == 0xff00 && info.bV5BlueMask == 0xff);
        if (info.bV5ProfileData || info.bV5ProfileSize || info.bV5Reserved) ++dirty;
        if (!check) printf("v5 width=%u test=%s profile=%d size=%d reserved=%d\n", width, names[t],
                           !!info.bV5ProfileData, !!info.bV5ProfileSize, !!info.bV5Reserved);
    }
    for (UINT y = 0; y < 5; ++y)
    {
        const BYTE *out = file + fh.bfOffBits + (4 - y) * pitch;
        const BYTE *in = src + (y + (t == SOURCE)) * stride;
        unsigned tail = bytes * 8 - width * bits;
        if (memcmp(out, in, bytes - 1) || ((out[bytes - 1] ^ in[bytes - 1]) >> tail)) bad = TRUE;
        for (UINT x = bytes; check && x < pitch; ++x) EXPECT(!out[x]);
    }
    if (bad) ++corrupt;
    else if (t >= TOO_SHORT && FAILED(hr)) ++recovered;
end:
    DROP(bitmap); DROP(pal); DROP(bag); DROP(frame); DROP(enc); DROP(stream);
}

/* 只在底座上问。32 位像素的位数乘积若在 UINT 中绕回，前两例会被误算为四字节。
 * 后两例用很小的宽高核对首批失败后能否更正。 */
static void first_batch(void)
{
    static const UINT widths[] = {0x08000001, 0x80000001, 2, 1};
    unsigned rejected = 0, retried = 0;
    for (UINT i = 0; i < ARRAYSIZE(widths); ++i)
    {
        IWICBitmapEncoder *enc = NULL;
        IWICBitmapFrameEncode *frame = NULL;
        IStream *stream = NULL;
        GUID fmt = GUID_WICPixelFormat32bppBGR;
        BYTE data[8] = {1,2,3,4,5,6,7,8};
        HRESULT hr;
        TRY(CreateStreamOnHGlobal(NULL, TRUE, &stream));
        TRY(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatBmp, NULL, &enc));
        TRY(IWICBitmapEncoder_Initialize(enc, stream, WICBitmapEncoderNoCache));
        TRY(IWICBitmapEncoder_CreateNewFrame(enc, &frame, NULL));
        TRY(IWICBitmapFrameEncode_Initialize(frame, NULL));
        TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt));
        TRY(IWICBitmapFrameEncode_SetSize(frame, widths[i], 1));
        hr = IWICBitmapFrameEncode_WritePixels(frame, 1, 4, i == 3 ? 3 : 4, data);
        EXPECT(FAILED(hr));
        ++rejected;
        EXPECT(FAILED(IWICBitmapFrameEncode_Commit(frame)));
        EXPECT(FAILED(IWICBitmapEncoder_Commit(enc)));
        TRY(IWICBitmapFrameEncode_SetSize(frame, 2, 1));
        TRY(IWICBitmapFrameEncode_WritePixels(frame, 1, 8, 8, data));
        TRY(IWICBitmapFrameEncode_Commit(frame));
        TRY(IWICBitmapEncoder_Commit(enc));
        ++retried;
end:
        DROP(frame); DROP(enc); DROP(stream);
    }
    printf("first rejected=%u retried=%u\n", rejected, retried);
}

int main(int argc, char **argv)
{
    const UINT widths[] = {1, 2, 3, 7, 8, 9, 15, 16, 17, 31, 32, 33};
    check = argc == 2 && !strcmp(argv[1], "--check");
    if (FAILED(CoInitialize(NULL))) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory, (void **)&factory))) return 2;
    for (UINT k = 0; k < ARRAYSIZE(formats); ++k)
        for (UINT i = 0; i < ARRAYSIZE(widths); ++i)
            for (enum test t = EXACT; t <= EMPTY; ++t) rows(k, widths[i], t);
    if (check) first_batch();
    printf("cases=%u errors=%u invalid=%u accepted=%u saved=%u corrupt=%u recovered=%u v5=%u dirty=%u\n",
           cases, errors, invalid, accepted, saved, corrupt, recovered, v5s, dirty);
    IWICImagingFactory_Release(factory);
    CoUninitialize();
    return check && (errors || accepted || corrupt || dirty || recovered != invalid);
}
