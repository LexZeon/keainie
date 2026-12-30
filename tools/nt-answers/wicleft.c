/* SPDX-License-Identifier: MIT
 * 按 wic.c 的编法。依据 Learn 的 Native Image Format Metadata Queries、
 * IWICBitmapFrameEncode、IWICBitmapSource::CopyPixels 和 GIF89a。图都在内存中自造。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <wincodecsdk.h>
#include <shlwapi.h>
#include <stdio.h>
#include <stdlib.h>

static IWICImagingFactory *factory;
static int errors, fuzz;
#define CHECK(expr) do { HRESULT status_ = (expr); if (FAILED(status_)) { \
    printf("line=%d hr=%08lx\n", __LINE__, status_); ++errors; goto end; } } while (0)
#define EXPECT(expr) do { if (!(expr)) { printf("line=%d mismatch\n", __LINE__); ++errors; goto end; } } while (0)
#define DROP(x) do { if (x) IUnknown_Release((IUnknown *)(x)); } while (0)

static HRESULT decode(IStream *stream, IWICBitmapDecoder **decoder)
{
    LARGE_INTEGER zero = {0};
    HRESULT hr = IStream_Seek(stream, zero, STREAM_SEEK_SET, NULL);
    if (FAILED(hr)) return hr;
    return IWICImagingFactory_CreateDecoderFromStream(factory, stream, NULL, WICDecodeMetadataCacheOnLoad, decoder);
}

/* 在刚写出的真实容器上改字节，拒绝坏图也算正常。首份保留为阳性对照。
 * JPEG XR 只动容器签名和首目录偏移，不把未设内存上限的第三方库当模糊测试目标。 */
static void mutate(const char *name, IStream *stream, UINT count, UINT range)
{
    STATSTG stat;
    HGLOBAL mem;
    UINT i, len, accepted = 0, state = 0x05722025;
    BYTE *bytes = NULL, *data;
    if (!fuzz) return;
    CHECK(IStream_Stat(stream, &stat, STATFLAG_NONAME));
    EXPECT(stat.cbSize.QuadPart > 8 && stat.cbSize.QuadPart <= 4 * 1024 * 1024);
    len = stat.cbSize.LowPart;
    CHECK(GetHGlobalFromStream(stream, &mem));
    bytes = malloc(len);
    EXPECT(bytes);
    data = GlobalLock(mem);
    EXPECT(data);
    memcpy(bytes, data, len);
    GlobalUnlock(mem);
    for (i = 0; i <= count; ++i)
    {
        IWICBitmapDecoder *d = NULL;
        IWICBitmapFrameDecode *f = NULL;
        WICRect rect = {0, count == 12 ? 5503 : 0, 1, 1};
        BYTE out[33], mask;
        IStream *input;
        UINT at;
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        at = state % (range ? range : len);
        mask = i ? 1 + (state >> 16) % 255 : 0;
        bytes[at] ^= mask;
        input = SHCreateMemStream(bytes, len);
        bytes[at] ^= mask;
        EXPECT(input);
        memset(out, 0xa5, sizeof(out));
        if (SUCCEEDED(decode(input, &d)) && SUCCEEDED(IWICBitmapDecoder_GetFrame(d, 0, &f)) &&
            SUCCEEDED(IWICBitmapFrameDecode_CopyPixels(f, &rect, 32, 32, out))) ++accepted;
        DROP(f); DROP(d); DROP(input);
        EXPECT(out[32] == 0xa5 && accepted);
    }
    printf("%s mutations=%u copied=%u\n", name, count, accepted - 1);
end:
    free(bytes);
}

static void icon(void)
{
    IWICBitmapEncoder *e = NULL;
    IWICBitmapFrameEncode *f = NULL;
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *im = NULL;
    IStream *s = NULL, *ico = NULL;
    GUID fmt = GUID_WICPixelFormat32bppBGRA;
    STATSTG stat;
    LARGE_INTEGER zero = {0};
    WICRect rect = {254, 255, 2, 1};
    BYTE header[22] = {0,0,1,0,1,0,0,0,0,0,1,0,32,0,0,0,0,0,22};
    BYTE row[1024], out[9] = {0};
    UINT i, w, h;
    for (i = 0; i < sizeof(row); ++i) row[i] = (BYTE)(i * 17);
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &s));
    CHECK(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatPng, NULL, &e));
    CHECK(IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache));
    CHECK(IWICBitmapEncoder_CreateNewFrame(e, &f, NULL));
    CHECK(IWICBitmapFrameEncode_Initialize(f, NULL));
    CHECK(IWICBitmapFrameEncode_SetSize(f, 256, 256));
    CHECK(IWICBitmapFrameEncode_SetPixelFormat(f, &fmt));
    for (i = 0; i < 256; ++i)
        CHECK(IWICBitmapFrameEncode_WritePixels(f, 1, sizeof(row), sizeof(row), row));
    CHECK(IWICBitmapFrameEncode_Commit(f));
    CHECK(IWICBitmapEncoder_Commit(e));
    CHECK(IStream_Stat(s, &stat, STATFLAG_NONAME));
    memcpy(header + 14, &stat.cbSize.LowPart, 4);
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &ico));
    CHECK(IStream_Write(ico, header, sizeof(header), NULL));
    CHECK(IStream_Seek(s, zero, STREAM_SEEK_SET, NULL));
    CHECK(IStream_CopyTo(s, ico, stat.cbSize, NULL, NULL));
    CHECK(decode(ico, &d));
    CHECK(IWICBitmapDecoder_GetFrame(d, 0, &im));
    CHECK(IWICBitmapFrameDecode_GetSize(im, &w, &h));
    EXPECT(w == 256 && h == 256);
    CHECK(IWICBitmapFrameDecode_CopyPixels(im, &rect, 8, 8, out));
    EXPECT(!memcmp(row + 1016, out, 8) && !out[8]);
    printf("ico 256x256 BGRA=ok\n");
end:
    DROP(im); DROP(d); DROP(ico); DROP(f); DROP(e); DROP(s);
}

static void roundtrip(const char *name, const GUID *container, const GUID *format, UINT channels)
{
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *image = NULL;
    IWICBitmapEncoderInfo *info = NULL;
    IPropertyBag2 *bag = NULL;
    IStream *stream = NULL;
    GUID fmt = *format;
    BYTE src[4 * 17 * 19], dst[sizeof(src) + 19 * 3];
    UINT i, j, w, h, stride = 17 * channels, bad = 0;
    printf("%s ", name);
    for (i = 0; i < sizeof(src); ++i) src[i] = channels == 4 ? (BYTE)(20 + (i % 4) * 37) : (BYTE)(i * 11);
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &stream));
    CHECK(IWICImagingFactory_CreateEncoder(factory, container, NULL, &encoder));
    CHECK(IWICBitmapEncoder_GetEncoderInfo(encoder, &info));
    CHECK(IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache));
    CHECK(IWICBitmapEncoder_CreateNewFrame(encoder, &frame, &bag));
    CHECK(IWICBitmapFrameEncode_Initialize(frame, bag));
    CHECK(IWICBitmapFrameEncode_SetSize(frame, 17, 19));
    CHECK(IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt));
    EXPECT(IsEqualGUID(&fmt, format));
    if (channels != 4 && fuzz)
        EXPECT(FAILED(IWICBitmapFrameEncode_WritePixels(frame, 8, stride, stride * 8 - 1, src)));
    if (IsEqualGUID(format, &GUID_WICPixelFormat24bppRGB))
    {
        IWICBitmap *bitmap = NULL;
        HRESULT hr;
        CHECK(IWICImagingFactory_CreateBitmapFromMemory(factory, 17, 19, format, stride, stride * 19, src, &bitmap));
        hr = IWICBitmapFrameEncode_WriteSource(frame, (IWICBitmapSource *)bitmap, NULL);
        DROP(bitmap);
        CHECK(hr);
    }
    else
    {
        CHECK(IWICBitmapFrameEncode_WritePixels(frame, 8, stride, stride * 8, src));
        CHECK(IWICBitmapFrameEncode_WritePixels(frame, 11, stride, stride * 11, src + stride * 8));
    }
    CHECK(IWICBitmapFrameEncode_Commit(frame));
    CHECK(IWICBitmapEncoder_Commit(encoder));
    CHECK(decode(stream, &decoder));
    CHECK(IWICBitmapDecoder_GetFrame(decoder, 0, &image));
    CHECK(IWICBitmapFrameDecode_GetSize(image, &w, &h));
    CHECK(IWICBitmapFrameDecode_GetPixelFormat(image, &fmt));
    EXPECT(w == 17 && h == 19 && IsEqualGUID(&fmt, format));
    memset(dst, 0xa5, sizeof(dst));
    CHECK(IWICBitmapFrameDecode_CopyPixels(image, NULL, stride + 3, sizeof(dst), dst));
    for (i = 0; i < h; i++)
    {
        for (j = 0; j < stride; j++) bad += src[i * stride + j] != dst[i * (stride + 3) + j];
        for (; j < stride + 3; j++) EXPECT(dst[i * (stride + 3) + j] == 0xa5);
    }
    printf("bad=%u first=%u,%u,%u,%u\n", bad, dst[0], dst[1], dst[2], dst[3]);
    errors += bad != 0;
    mutate(name, stream, 64, channels == 4 ? 0 : 8);
end:
    DROP(info); DROP(image); DROP(decoder); DROP(bag); DROP(frame); DROP(encoder); DROP(stream);
}

static HRESULT put(IWICMetadataQueryWriter *q, LPCWSTR name, VARTYPE type, UINT number, char *text)
{
    PROPVARIANT v = {0};
    v.vt = type;
    if (type == VT_LPSTR) v.pszVal = text;
    else if (type == VT_UI1) v.bVal = number;
    else if (type == VT_UI4) v.ulVal = number;
    else v.uiVal = number;
    return IWICMetadataQueryWriter_SetMetadataByName(q, name, &v);
}

static int get(IWICMetadataQueryReader *q, LPCWSTR name, VARTYPE type, UINT number, const char *text)
{
    PROPVARIANT v = {0};
    HRESULT hr = IWICMetadataQueryReader_GetMetadataByName(q, name, &v);
    int ok = SUCCEEDED(hr) && v.vt == type && (type == VT_LPSTR ? !strcmp(v.pszVal, text) :
             type == VT_UI1 ? v.bVal == number : type == VT_UI4 ? v.ulVal == number : v.uiVal == number);
    if (!ok) printf("query=%ls hr=%08lx type=%u value=%u\n", name, hr, v.vt, v.uiVal);
    PropVariantClear(&v);
    return ok;
}

static void properties(const char *name, const GUID *container, LPCWSTR key, LPCWSTR orientation)
{
    IWICBitmapEncoder *e = NULL;
    IWICBitmapFrameEncode *f = NULL;
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *im = NULL;
    IWICMetadataQueryWriter *writer = NULL;
    IWICMetadataQueryReader *reader = NULL;
    IWICPalette *palette = NULL;
    IStream *s = NULL;
    UINT i, n, count = key ? 1 : 4;
    LPCWSTR taken = IsEqualGUID(container, &GUID_ContainerFormatJpeg) ?
        L"/app1/ifd/exif/{ushort=36867}" : L"/ifd/exif/{ushort=36867}";
    BYTE pixels[12] = {1,0,0,1}, raw[12];
    WICColor colors[] = {0xff123456, 0xffabcdef};
    printf("%s ", name);
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &s));
    CHECK(IWICImagingFactory_CreateEncoder(factory, container, NULL, &e));
    CHECK(IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache));
    if (!key)
    {
        CHECK(IWICImagingFactory_CreatePalette(factory, &palette));
        CHECK(IWICPalette_InitializeCustom(palette, colors, 2));
        CHECK(IWICBitmapEncoder_SetPalette(e, palette));
    }
    for (i = 0; i < count; i++)
    {
        GUID fmt = key ? GUID_WICPixelFormat24bppBGR : GUID_WICPixelFormat8bppIndexed;
        CHECK(IWICBitmapEncoder_CreateNewFrame(e, &f, NULL));
        CHECK(IWICBitmapFrameEncode_Initialize(f, NULL));
        CHECK(IWICBitmapFrameEncode_SetSize(f, i ? 1 : 2, i ? 1 : 2));
        CHECK(IWICBitmapFrameEncode_SetPixelFormat(f, &fmt));
        CHECK(IWICBitmapFrameEncode_GetMetadataQueryWriter(f, &writer));
        if (key)
        {
            CHECK(put(writer, key, VT_LPSTR, 0, "old"));
            CHECK(IWICMetadataQueryWriter_RemoveMetadataByName(writer, key));
            CHECK(put(writer, key, VT_LPSTR, 0, "Open image"));
            if (orientation)
            {
                CHECK(put(writer, taken, VT_LPSTR, 0, "2026:12:27 16:00:01"));
                CHECK(put(writer, orientation, VT_UI2, 6, NULL));
            }
            else CHECK(put(writer, L"/gAMA/ImageGamma", VT_UI4, 45455, NULL));
            EXPECT(get((IWICMetadataQueryReader *)writer, key, VT_LPSTR, 0, "Open image"));
        }
        else
        {
            CHECK(put(writer, L"/grctlext/Delay", VT_UI2, 300 + i, NULL));
            CHECK(put(writer, L"/grctlext/Disposal", VT_UI1, i, NULL));
            CHECK(put(writer, L"/imgdesc/Left", VT_UI2, i & 1, NULL));
            CHECK(put(writer, L"/imgdesc/Top", VT_UI2, i >> 1, NULL));
        }
        CHECK(IWICBitmapFrameEncode_WritePixels(f, i ? 1 : 2, key ? 6 : 2, sizeof(pixels), pixels));
        CHECK(IWICBitmapFrameEncode_Commit(f));
        DROP(writer); writer = NULL;
        DROP(f); f = NULL;
    }
    CHECK(IWICBitmapEncoder_Commit(e));
    CHECK(decode(s, &d));
    CHECK(IWICBitmapDecoder_GetFrameCount(d, &n));
    EXPECT(n == count);
    for (i = count; i-- > 0;)
    {
        UINT w, h;
        CHECK(IWICBitmapDecoder_GetFrame(d, i, &im));
        CHECK(IWICBitmapFrameDecode_GetMetadataQueryReader(im, &reader));
        if (key)
        {
            EXPECT(get(reader, key, VT_LPSTR, 0, "Open image"));
            if (orientation)
            {
                EXPECT(get(reader, orientation, VT_UI2, 6, NULL));
                EXPECT(get(reader, taken, VT_LPSTR, 0, "2026:12:27 16:00:01"));
            }
            else EXPECT(get(reader, L"/gAMA/ImageGamma", VT_UI4, 45455, NULL));
        }
        else
        {
            CHECK(IWICBitmapFrameDecode_GetSize(im, &w, &h));
            EXPECT(w == (i ? 1 : 2) && h == w);
            CHECK(IWICBitmapFrameDecode_CopyPixels(im, NULL, 2, sizeof(raw), raw));
            EXPECT(raw[0] == 1 && (i || !memcmp(raw, pixels, 4)));
            EXPECT(get(reader, L"/grctlext/Delay", VT_UI2, 300 + i, NULL));
            EXPECT(get(reader, L"/grctlext/Disposal", VT_UI1, i, NULL));
            EXPECT(get(reader, L"/imgdesc/Left", VT_UI2, i & 1, NULL));
            EXPECT(get(reader, L"/imgdesc/Top", VT_UI2, i >> 1, NULL));
        }
        DROP(reader); reader = NULL;
        DROP(im); im = NULL;
    }
    printf("frames=%u metadata=ok\n", n);
    mutate(name, s, 64, 0);
end:
    DROP(palette); DROP(reader); DROP(im); DROP(d); DROP(writer); DROP(f); DROP(e); DROP(s);
}

/* GIF89a 第 18、20 节：每个图像矩形都应在逻辑屏幕内。
 * 直接看文件头，再逐帧核位置与色号。只读帧元数据看不出合成时被切掉的部分。 */
/* 前三组只移一帧。末组从非零位置写文件，依次扩宽、扩高。 */
static void gif_screen(UINT moved)
{
    IWICBitmapEncoder *e = NULL;
    IWICBitmapFrameEncode *f = NULL;
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *im = NULL;
    IWICMetadataQueryWriter *writer = NULL;
    IWICMetadataQueryReader *reader = NULL;
    IWICPalette *palette = NULL;
    IStream *s = NULL, *image = NULL;
    UINT left[3] = {0}, top[3] = {0};
    BYTE prefix[] = {1, 2, 3, 4, 5, 6, 7}, bytes[sizeof(prefix)];
    ULARGE_INTEGER length;
    UINT start = moved == 3 ? sizeof(prefix) : 0;
    WICColor colors[] = {0xff123456, 0xffabcdef};
    BYTE pixels[] = {1,0,0,1}, raw[4], header[10];
    UINT i, w, h;
    ULONG got;
    LARGE_INTEGER zero = {0};
    printf("screen%u ", moved);
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &s));
    left[moved == 3 ? 1 : moved] = 3;
    top[moved == 3 ? 2 : moved] = 1;
    if (start) CHECK(IStream_Write(s, prefix, start, NULL));
    CHECK(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatGif, NULL, &e));
    CHECK(IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache));
    CHECK(IWICImagingFactory_CreatePalette(factory, &palette));
    CHECK(IWICPalette_InitializeCustom(palette, colors, 2));
    CHECK(IWICBitmapEncoder_SetPalette(e, palette));
    for (i = 0; i < 3; i++)
    {
        GUID fmt = GUID_WICPixelFormat8bppIndexed;
        CHECK(IWICBitmapEncoder_CreateNewFrame(e, &f, NULL));
        CHECK(IWICBitmapFrameEncode_Initialize(f, NULL));
        CHECK(IWICBitmapFrameEncode_SetSize(f, 2, 2));
        CHECK(IWICBitmapFrameEncode_SetPixelFormat(f, &fmt));
        CHECK(IWICBitmapFrameEncode_GetMetadataQueryWriter(f, &writer));
        CHECK(put(writer, L"/imgdesc/Left", VT_UI2, left[i], NULL));
        CHECK(put(writer, L"/imgdesc/Top", VT_UI2, top[i], NULL));
        CHECK(IWICBitmapFrameEncode_WritePixels(f, 2, 2, sizeof(pixels), pixels));
        CHECK(IWICBitmapFrameEncode_Commit(f));
        DROP(writer); writer = NULL;
        DROP(f); f = NULL;
    }
    CHECK(IWICBitmapEncoder_Commit(e));
    CHECK(IStream_Seek(s, zero, STREAM_SEEK_CUR, &length));
    CHECK(IStream_Seek(s, zero, STREAM_SEEK_SET, NULL));
    if (start)
    {
        CHECK(IStream_Read(s, bytes, start, &got));
        EXPECT(got == start && !memcmp(bytes, prefix, start));
    }
    CHECK(IStream_Read(s, header, sizeof(header), &got));
    EXPECT(got == sizeof(header) && !memcmp(header, "GIF", 3));
    w = header[6] + 256 * header[7];
    h = header[8] + 256 * header[9];
    printf("%ux%u ", w, h);
    zero.QuadPart = start;
    CHECK(IStream_Seek(s, zero, STREAM_SEEK_SET, NULL));
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &image));
    EXPECT(length.QuadPart >= start + sizeof(header));
    length.QuadPart -= start;
    CHECK(IStream_CopyTo(s, image, length, NULL, NULL));
    CHECK(decode(image, &d));
    for (i = 0; i < 3; i++)
    {
        CHECK(IWICBitmapDecoder_GetFrame(d, i, &im));
        CHECK(IWICBitmapFrameDecode_GetMetadataQueryReader(im, &reader));
        EXPECT(get(reader, L"/imgdesc/Left", VT_UI2, left[i], NULL));
        EXPECT(get(reader, L"/imgdesc/Top", VT_UI2, top[i], NULL));
        CHECK(IWICBitmapFrameDecode_CopyPixels(im, NULL, 2, sizeof(raw), raw));
        EXPECT(!memcmp(raw, pixels, sizeof(raw)));
        DROP(reader); reader = NULL;
        DROP(im); im = NULL;
    }
    printf("pixels=ok ");
    EXPECT(w >= 5 && h >= 3);
    puts("fits=ok");
end:
    DROP(reader); DROP(im); DROP(d); DROP(writer); DROP(f); DROP(palette); DROP(e); DROP(image); DROP(s);
}

/* WIC CopyPixels 的矩形可以按任意次序取。输入每次只写 8 行，
 * 8192×5504×3 = 129 MiB。用有行尾的窄矩形读首尾并回到中间。 */
static void large(const char *name, const GUID *container)
{
    IWICBitmapEncoder *e = NULL;
    IWICBitmapFrameEncode *f = NULL;
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *im = NULL;
    IStream *s = NULL;
    GUID fmt = GUID_WICPixelFormat24bppBGR;
    static BYTE rows[8192 * 3 * 8];
    static const UINT y[] = {0, 8, 5496, 120, 128};
    UINT i, j;
    BYTE dst[8 * 19];
    DWORD start;
    printf("%s ", name);
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &s));
    CHECK(IWICImagingFactory_CreateEncoder(factory, container, NULL, &e));
    CHECK(IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache));
    CHECK(IWICBitmapEncoder_CreateNewFrame(e, &f, NULL));
    CHECK(IWICBitmapFrameEncode_Initialize(f, NULL));
    CHECK(IWICBitmapFrameEncode_SetSize(f, 8192, 5504));
    CHECK(IWICBitmapFrameEncode_SetPixelFormat(f, &fmt));
    EXPECT(IsEqualGUID(&fmt, &GUID_WICPixelFormat24bppBGR));
    for (i = 0; i < 5504; i += 8)
    {
        memset(rows, i & 255, sizeof(rows));
        CHECK(IWICBitmapFrameEncode_WritePixels(f, 8, 8192 * 3, sizeof(rows), rows));
    }
    CHECK(IWICBitmapFrameEncode_Commit(f));
    CHECK(IWICBitmapEncoder_Commit(e));
    start = GetTickCount();
    CHECK(decode(s, &d));
    CHECK(IWICBitmapDecoder_GetFrame(d, 0, &im));
    for (i = 0; i < ARRAYSIZE(y); ++i)
    {
        WICRect r = {8187, y[i], 5, 8};
        memset(dst, 0xa5, sizeof(dst));
        EXPECT(FAILED(IWICBitmapFrameDecode_CopyPixels(im, &r, 19, sizeof(dst) - 5, dst)));
        CHECK(IWICBitmapFrameDecode_CopyPixels(im, &r, 19, sizeof(dst) - 4, dst));
        for (j = 0; j < sizeof(dst); ++j)
            EXPECT(dst[j] == (j % 19 >= 15 ? 0xa5 : (y[i] & 255)));
    }
    printf("129MiB rects=5 ms=%lu\n", GetTickCount() - start);
    mutate(name, s, 12, 0);
end:
    DROP(im); DROP(d); DROP(f); DROP(e); DROP(s);
}

int main(int argc, char **argv)
{
    fuzz = argc > 1 && !strcmp(argv[argc - 1], "fuzz");
    setvbuf(stdout, NULL, _IONBF, 0);
    if (FAILED(CoInitialize(NULL))) return 2;
    CHECK(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&factory));
    if (argc > 1 && !strcmp(argv[1], "large"))
    {
        large("png", &GUID_ContainerFormatPng);
        large("jpeg", &GUID_ContainerFormatJpeg);
        goto end;
    }
    if (argc > 1 && !strcmp(argv[1], "screen"))
    {
        gif_screen(0);
        gif_screen(1);
        gif_screen(2);
        gif_screen(3);
        goto end;
    }
    icon();
    properties("png", &GUID_ContainerFormatPng, L"/tEXt/{str=Title}", NULL);
    properties("jpeg", &GUID_ContainerFormatJpeg, L"/app1/ifd/{ushort=315}", L"/app1/ifd/{ushort=274}");
    properties("tiff", &GUID_ContainerFormatTiff, L"/ifd/{ushort=315}", L"/ifd/{ushort=274}");
    properties("gif", &GUID_ContainerFormatGif, NULL, NULL);
    roundtrip("gray", &GUID_ContainerFormatWmp, &GUID_WICPixelFormat8bppGray, 1);
    roundtrip("bgr", &GUID_ContainerFormatWmp, &GUID_WICPixelFormat24bppBGR, 3);
    roundtrip("rgb", &GUID_ContainerFormatWmp, &GUID_WICPixelFormat24bppRGB, 3);
    roundtrip("cmyk", &GUID_ContainerFormatJpeg, &GUID_WICPixelFormat32bppCMYK, 4);
end:
    DROP(factory);
    CoUninitialize();
    printf("errors=%d\n", errors);
    return !!errors;
}
