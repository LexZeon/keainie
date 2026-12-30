/* SPDX-License-Identifier: MIT
 * 据微软 JPEG Format Overview、Encoder.Quality 和 T.81 附录 B。
 * 在内存中编码同一张图，分开核量化表、抽样、应用段和读回误差。--check 只用于底座。
 * gcc -std=c11 -O1 -static wicjpeg.c -lgdiplus -lwindowscodecs -lole32 -loleaut32 -luuid -o wicjpeg.exe */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

enum { W = 97, H = 65, STRIDE = (3 * W + 3) & ~3 };
static BYTE pixels[H][STRIDE], gray[H][W];
static IWICImagingFactory *factory;
static int errors;
#define CHECK(call) do { HRESULT res_ = (call); if (FAILED(res_)) { \
    printf("line=%d hr=%08lx\n", __LINE__, res_); ++errors; goto done; } } while (0)
#define EXPECT(x) do { if (!(x)) { printf("line=%d failed\n", __LINE__); ++errors; goto done; } } while (0)
#define DROP(p) do { if (p) IUnknown_Release((IUnknown *)(p)); } while (0)

/* wic/windows-2025.tsv 的 JPEG 编码器，和 Encoder.Quality 的参数号。 */
static const CLSID jpeg = {0x557cf401,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
static const GUID quality = {0x1d5be4b5,0xfa4a,0x452d,{0x9c,0xdd,0x5d,0xb3,0x51,0x05,0xe7,0xeb}};
struct parameter { GUID id; ULONG count, type; void *data; };
struct params { UINT count; struct parameter p[1]; };
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int, int, int, int, BYTE *, void **);
int WINAPI GdipSaveImageToStream(void *, IStream *, const CLSID *, const struct params *);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipGetEncoderParameterListSize(void *, const CLSID *, UINT *);
int WINAPI GdipGetEncoderParameterList(void *, const CLSID *, UINT, struct params *);

struct result { UINT bytes, quant[2], sampling, components, app0, exif, error; };

/* 按段长跳到 SOS，不把 Exif 里的缩略图当成外层图。 */
static int headers(const BYTE *p, UINT size, struct result *r)
{
    UINT at = 2;
    if (size < 4 || p[0] != 255 || p[1] != 216 || p[size-2] != 255 || p[size-1] != 217) return 0;
    while (size - at >= 4)
    {
        UINT marker, len;
        const BYTE *v;
        if (p[at++] != 255) return 0;
        while (at < size && p[at] == 255) ++at;
        if (size - at < 3) return 0;
        marker = p[at++];
        len = 256 * p[at] + p[at+1];
        if (len < 2 || len > size - at) return 0;
        v = p + at + 2;
        at += len;
        len -= 2;
        if (marker == 0xda) return r->quant[0] && r->components;
        if (marker == 0xe0) ++r->app0;
        if (marker == 0xe1 && len >= 6 && !memcmp(v, "Exif\0\0", 6)) ++r->exif;
        if (marker == 0xc0 || marker == 0xc1 || marker == 0xc2)
        {
            if (len < 9 || len != 6u + 3u*v[5] || v[1] || v[2] != H || v[3] || v[4] != W) return 0;
            r->components = v[5];
            r->sampling = v[7];
            for (UINT i = 1; i < v[5]; ++i) if (v[7+3*i] != 0x11) return 0;
        }
        if (marker == 0xdb) while (len)
        {
            if (len < 65 || v[0] > 1) return 0;
            for (UINT i = 1; i <= 64; ++i) r->quant[v[0]] += v[i];
            len -= 65;
            v += 65;
        }
    }
    return 0;
}

static void readback(IStream *s, int mono, struct result *r)
{
    STATSTG stat;
    LARGE_INTEGER zero = {0};
    HGLOBAL mem;
    BYTE *data, out[H][STRIDE];
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *f = NULL;
    IWICBitmapSource *src = NULL;
    int valid;
    CHECK(IStream_Stat(s, &stat, STATFLAG_NONAME));
    EXPECT(stat.cbSize.QuadPart && stat.cbSize.QuadPart <= 1024*1024);
    r->bytes = stat.cbSize.LowPart;
    CHECK(GetHGlobalFromStream(s, &mem));
    data = GlobalLock(mem);
    EXPECT(data);
    valid = headers(data, r->bytes, r);
    GlobalUnlock(mem);
    EXPECT(valid && r->components == (mono ? 1u : 3u));
    CHECK(IStream_Seek(s, zero, STREAM_SEEK_SET, NULL));
    CHECK(IWICImagingFactory_CreateDecoderFromStream(factory, s, NULL, WICDecodeMetadataCacheOnLoad, &d));
    CHECK(IWICBitmapDecoder_GetFrame(d, 0, &f));
    CHECK(WICConvertBitmapSource(&GUID_WICPixelFormat24bppBGR, (IWICBitmapSource *)f, &src));
    CHECK(IWICBitmapSource_CopyPixels(src, NULL, STRIDE, sizeof(out), out[0]));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W*3; ++x)
            r->error += abs(out[y][x] - (mono ? gray[y][x/3] : pixels[y][x]));
done:
    DROP(src); DROP(f); DROP(d);
}

static HRESULT option(IPropertyBag2 *bag, WCHAR *name, VARTYPE type, int n)
{
    PROPBAG2 prop = {.pstrName = name};
    VARIANT v;
    VariantInit(&v);
    V_VT(&v) = type;
    if (type == VT_UI1) V_UI1(&v) = n;
    else if (type == VT_BOOL) V_BOOL(&v) = n ? VARIANT_TRUE : VARIANT_FALSE;
    else V_R4(&v) = n / 100.0f;
    return IPropertyBag2_Write(bag, 1, &prop, &v);
}

static void encode(IStream *s, int q, int sub, int suppress, int mono, int meta)
{
    GUID fmt = mono ? GUID_WICPixelFormat8bppGray : GUID_WICPixelFormat24bppBGR;
    GUID actual = fmt;
    IWICBitmapEncoder *e = NULL;
    IWICBitmapFrameEncode *f = NULL;
    IWICMetadataQueryWriter *writer = NULL;
    IPropertyBag2 *bag = NULL;
    CHECK(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatJpeg, NULL, &e));
    CHECK(IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache));
    CHECK(IWICBitmapEncoder_CreateNewFrame(e, &f, &bag));
    if (q >= 0) CHECK(option(bag, L"ImageQuality", VT_R4, q));
    if (sub) CHECK(option(bag, L"JpegYCrCbSubsampling", VT_UI1, sub));
    if (suppress >= 0) CHECK(option(bag, L"SuppressApp0", VT_BOOL, suppress));
    CHECK(IWICBitmapFrameEncode_Initialize(f, bag));
    /* 帧已初始化。再改属性包，以后读到的仍应是交给 Initialize 的配置。 */
    if (q >= 0) CHECK(option(bag, L"ImageQuality", VT_R4, 55));
    DROP(bag); bag = NULL;
    CHECK(IWICBitmapFrameEncode_SetSize(f, W, H));
    CHECK(IWICBitmapFrameEncode_SetResolution(f, 144, 96));
    CHECK(IWICBitmapFrameEncode_SetPixelFormat(f, &actual));
    EXPECT(IsEqualGUID(&fmt, &actual));
    if (meta)
    {
        PROPVARIANT v = {0};
        v.vt = VT_UI2;
        v.uiVal = 6;
        CHECK(IWICBitmapFrameEncode_GetMetadataQueryWriter(f, &writer));
        CHECK(IWICMetadataQueryWriter_SetMetadataByName(writer, L"/app1/ifd/{ushort=274}", &v));
    }
    CHECK(IWICBitmapFrameEncode_WritePixels(f, 1, mono ? W : STRIDE, mono ? W : STRIDE, mono ? gray[0] : pixels[0]));
    CHECK(IWICBitmapFrameEncode_WritePixels(f, H-1, mono ? W : STRIDE, (H-1)*(mono ? W : STRIDE),
        mono ? gray[1] : pixels[1]));
    CHECK(IWICBitmapFrameEncode_Commit(f));
    CHECK(IWICBitmapEncoder_Commit(e));
done:
    DROP(writer); DROP(bag); DROP(f); DROP(e);
}

static struct result sample(void *bitmap, int q, int sub, int suppress, int mono, int meta)
{
    struct result r = {0};
    IStream *s = NULL;
    int prior = errors;
    CHECK(CreateStreamOnHGlobal(NULL, TRUE, &s));
    if (bitmap)
    {
        ULONG value = q;
        struct params params = {1, {{quality, 1, 4, &value}}};
        int status = GdipSaveImageToStream(bitmap, s, &jpeg, q < 0 ? NULL : &params);
        if (status) printf("save=%d\n", status);
        EXPECT(!status);
    }
    else encode(s, q, sub, suppress, mono, meta);
    if (prior == errors) readback(s, mono, &r);
done:
    DROP(s);
    printf("%s q=%d sub=%d suppress=%d bytes=%u dqt=%u,%u Y=%02x app0=%u exif=%u error=%u\n",
           bitmap ? "gdip" : mono ? "gray" : "wic", q, sub, suppress, r.bytes, r.quant[0], r.quant[1],
           r.sampling, r.app0, r.exif, r.error);
    return r;
}

/* 只在真机问参数表，按公开 EncoderParameters 结构检查表和数据边界。 */
static void directory(void *bitmap, DWORD code)
{
    CLSID id = jpeg;
    UINT size = 0;
    int status;
    struct params *list;
    id.Data1 = code;
    status = GdipGetEncoderParameterListSize(bitmap, &id, &size);
    printf("encoder=%08lx size status=%d bytes=%u\n", code, status, size);
    if (status || size < sizeof(UINT) || size > 65536 || !(list = calloc(1, size + sizeof(*list)))) return;
    status = GdipGetEncoderParameterList(bitmap, &id, size, list);
    printf("list status=%d count=%u\n", status, list->count);
    if (!status && size >= offsetof(struct params, p) &&
        list->count <= (size - offsetof(struct params, p)) / sizeof(struct parameter))
    {
        struct parameter *p = (struct parameter *)((BYTE *)list + offsetof(struct params, p));
        for (UINT i = 0; i < list->count; ++i)
        {
            ULONG_PTR offset = (ULONG_PTR)p[i].data - (ULONG_PTR)list;
            WCHAR guid[40] = {0};
            StringFromGUID2(&p[i].id, guid, 40);
            printf("%ls type=%lu count=%lu", guid, p[i].type, p[i].count);
            if (offset <= size && (p[i].type == 4 || p[i].type == 6))
            {
                UINT step = p[i].type == 4 ? 1 : 2;
                if (p[i].count <= (size-offset)/(4*step))
                    for (UINT j = 0; j < p[i].count*step && j < 32; ++j)
                    {
                        ULONG n;
                        memcpy(&n, (BYTE *)p[i].data + j*4, 4);
                        printf(" %lu", n);
                    }
            }
            puts("");
        }
    }
    free(list);
}

int main(int argc, char **argv)
{
    struct { UINT32 v; void *cb; BOOL a, b; } in = {1, NULL, 0, 0};
    ULONG_PTR token = 0;
    void *bitmap = NULL;
    static const int levels[] = {-1, 0, 10, 50, 75, 90, 100};
    static const UINT factors[] = {0, 0x22, 0x21, 0x11, 0x12};
    const int check = argc == 2 && !strcmp(argv[1], "--check");
    int failures = 0, tests = 0;
#define VERIFY(x) do { if (check) { ++tests; if (!(x)) { printf("failed %s\n", #x); ++failures; } } } while (0)
    setvbuf(stdout, NULL, _IONBF, 0);
    if (FAILED(CoInitialize(NULL))) return 2;
    CHECK(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
                           &IID_IWICImagingFactory, (void **)&factory));
    EXPECT(!GdiplusStartup(&token, &in, NULL));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W; ++x)
        {
            gray[y][x] = (x*13 + y*17 + x*y) & 255;
            for (int c = 0; c < 3; ++c)
                pixels[y][3*x+c] = (gray[y][x] + c*(x*7 + y*11)) & 255;
        }
    EXPECT(!GdipCreateBitmapFromScan0(W, H, STRIDE, 0x21808, pixels[0], &bitmap));
    if (!check)
    {
        /* wic/windows-2025.tsv 的 BMP、JPEG、GIF、TIFF 和 PNG。 */
        static const DWORD codes[] = {0x557cf400, 0x557cf401, 0x557cf402, 0x557cf405, 0x557cf406};
        for (UINT i = 0; i < sizeof(codes)/sizeof(codes[0]); ++i) directory(bitmap, codes[i]);
    }
    for (int kind = 0; kind < 3; ++kind)
    {
        struct result prev = {0}, low = {0}, first = {0};
        for (UINT i = 0; i < sizeof(levels)/sizeof(levels[0]); ++i)
        {
            struct result r = sample(kind == 1 ? bitmap : NULL, levels[i], 0, -1, kind == 2, 0);
            if (!i) first = r;
            if (i == 1) low = r;
            if (i > 1)
            {
                VERIFY(prev.quant[0] > r.quant[0]);
                if (kind != 2) VERIFY(prev.quant[1] > r.quant[1]);
            }
            prev = r;
        }
        VERIFY(low.error > prev.error && low.bytes < prev.bytes);
        struct result last = sample(kind == 1 ? bitmap : NULL, -1, 0, -1, kind == 2, 0);
        VERIFY(first.bytes == last.bytes && first.error == last.error && first.quant[0] == last.quant[0]);
    }
    for (int sub = 1; sub <= 4; ++sub)
    {
        struct result a = sample(NULL, 90, sub, 0, 0, 0);
        struct result b = sample(NULL, 90, sub, 1, 0, 1);
        VERIFY(a.sampling == factors[sub] && b.sampling == factors[sub]);
        VERIFY(a.app0 == 1 && !b.app0 && !a.exif && b.exif == 1);
        VERIFY(a.error == b.error && a.quant[0] == b.quant[0]);
    }
done:
    if (bitmap) GdipDisposeImage(bitmap);
    if (token) GdiplusShutdown(token);
    DROP(factory);
    CoUninitialize();
    printf("errors=%d checks=%d failed=%d\n", errors, tests, failures);
    return !!(errors || failures);
}
