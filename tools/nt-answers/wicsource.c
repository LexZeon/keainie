/* SPDX-License-Identifier: MIT
 * 据微软 IWICBitmapFrameEncode::WriteSource、WritePixels 和 IWICBitmapSource::CopyPixels。
 * 图源按矩形现场算像素。对照组不用 WriteSource，直接分行交同一编码器。
 * 默认记 Windows 的做法。--check 另查底座的取图上限和失败保护。 */
#define COBJMACROS
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

#define MIB (1024u * 1024u)
static IWICImagingFactory *factory;

struct source {
    IWICBitmapSource iface;
    ULONG refs;
    UINT width, height, bits, calls, peak, limit, fail_at, errors, later;
    BOOL rgb;
};

static ULONG WINAPI retain(IWICBitmapSource *p) { return ++((struct source *)p)->refs; }
static ULONG WINAPI drop(IWICBitmapSource *p) { return --((struct source *)p)->refs; }
static HRESULT WINAPI query(IWICBitmapSource *p, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualGUID(id, &IID_IUnknown) && !IsEqualGUID(id, &IID_IWICBitmapSource)) return E_NOINTERFACE;
    retain(p);
    *out = p;
    return S_OK;
}

static HRESULT WINAPI dimensions(IWICBitmapSource *p, UINT *w, UINT *h)
{
    struct source *s = (struct source *)p;
    *w = s->width;
    *h = s->height;
    return S_OK;
}

static HRESULT WINAPI format(IWICBitmapSource *p, GUID *id)
{
    struct source *s = (struct source *)p;
    switch (s->bits) {
    case 1: *id = GUID_WICPixelFormat1bppIndexed; break;
    case 4: *id = GUID_WICPixelFormat4bppIndexed; break;
    case 8: *id = GUID_WICPixelFormat8bppIndexed; break;
    default: *id = s->rgb ? GUID_WICPixelFormat24bppRGB : GUID_WICPixelFormat24bppBGR; break;
    }
    return S_OK;
}

static HRESULT WINAPI resolution(IWICBitmapSource *p, double *x, double *y)
{
    (void)p;
    *x = 96;
    *y = 144;
    return S_OK;
}

static HRESULT WINAPI palette(IWICBitmapSource *p, IWICPalette *pal)
{
    UINT i, bits = ((struct source *)p)->bits;
    WICColor colors[256];
    if (bits > 8) return WINCODEC_ERR_PALETTEUNAVAILABLE;
    for (i = 0; i < (1u << bits); i++) colors[i] = 0xff000000 | (i << 16) | (255-i) << 8 | (i ^ 93);
    return IWICPalette_InitializeCustom(pal, colors, 1u << bits);
}

static void generate(BYTE *out, UINT stride, UINT bits, BOOL rgb, WICRect r)
{
    int x, y;
    for (y = 0; y < r.Height; y++) {
        BYTE *row = out + y * stride;
        UINT j = r.Y + y;
        if (bits < 8) memset(row, 0, (r.Width * bits + 7) / 8);
        for (x = 0; x < r.Width; x++) {
            UINT i = r.X + x;
            if (bits == 24) {
                row[3*x + (rgb ? 2 : 0)] = i + j / 7;
                row[3*x + 1] = i / 9 + j;
                row[3*x + (rgb ? 0 : 2)] = i / 17 + j / 43;
            } else {
                UINT bit = x * bits;
                UINT index = (i + 3*j + j/23) & ((1u << bits)-1);
                if (bits == 8) row[x] = (i / 101 + j / 31) % 7;
                else row[bit / 8] |= index << (8 - bits - bit % 8);
            }
        }
    }
}

static HRESULT WINAPI copy(IWICBitmapSource *p, const WICRect *rect, UINT stride, UINT size, BYTE *out)
{
    struct source *s = (struct source *)p;
    WICRect r = rect ? *rect : (WICRect){0, 0, s->width, s->height};
    UINT used = (r.Width * s->bits + 7) / 8;
    if (s->errors) s->later++;
    s->calls++;
    if (size > s->peak) s->peak = size;
    if (r.X < 0 || r.Y < 0 || r.Width <= 0 || r.Height <= 0 ||
        (UINT)r.X + r.Width > s->width || (UINT)r.Y + r.Height > s->height ||
        stride < used || (ULONGLONG)(r.Height-1)*stride + used > size) {
        s->errors++;
        return E_INVALIDARG;
    }
    if ((s->limit && size > s->limit) || s->calls == s->fail_at) {
        s->errors++;
        return s->limit ? E_OUTOFMEMORY : STG_E_READFAULT;
    }
    generate(out, stride, s->bits, s->rgb, r);
    return S_OK;
}

static IWICBitmapSourceVtbl methods = {query, retain, drop, dimensions, format, resolution, palette, copy};
enum mode { FULL, CROP, SPLIT, LIMIT, FAIL, RETRY };
struct test {
    const char *name;
    const GUID *container;
    UINT bits, w, h;
    BOOL rgb;
};

static HRESULT direct(IWICBitmapFrameEncode *frame, struct source *s, WICRect r)
{
    UINT stride = (r.Width * s->bits + 7) / 8;
    UINT rows = max(1u, 65536u / stride);
    BYTE *buf = malloc(rows * stride);
    HRESULT hr = S_OK;
    if (!buf) return E_OUTOFMEMORY;
    while (r.Height > 0 && SUCCEEDED(hr)) {
        WICRect part = r;
        part.Height = min((int)rows, r.Height);
        generate(buf, stride, s->bits, FALSE, part);
        hr = IWICBitmapFrameEncode_WritePixels(frame, part.Height, stride, stride * part.Height, buf);
        r.Y += part.Height;
        r.Height -= part.Height;
    }
    free(buf);
    return hr;
}

struct result { HRESULT invalid, write, frame, file; };
static HRESULT encode(const struct test *t, struct source *s, enum mode mode,
                      BOOL reference, IStream **stream, struct result *result)
{
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IWICPalette *pal = NULL;
    WICRect r = {0, 0, t->w, t->h};
    GUID fmt;
    HRESULT hr;
    if (mode != FULL) { r.X = 3; r.Y = 5; }
    hr = CreateStreamOnHGlobal(NULL, TRUE, stream);
    if (SUCCEEDED(hr)) hr = IWICImagingFactory_CreateEncoder(factory, t->container, NULL, &encoder);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Initialize(encoder, *stream, WICBitmapEncoderNoCache);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Initialize(frame, NULL);
    if (SUCCEEDED(hr) && (reference || mode != FULL)) {
        hr = IWICBitmapFrameEncode_SetSize(frame, t->w, t->h);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_SetResolution(frame, 96, 144);
        format(&s->iface, &fmt);
        if (s->rgb) fmt = GUID_WICPixelFormat24bppBGR;
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt);
    }
    if (SUCCEEDED(hr) && reference && t->bits <= 8) {
        hr = IWICImagingFactory_CreatePalette(factory, &pal);
        if (SUCCEEDED(hr)) hr = palette(&s->iface, pal);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_SetPalette(frame, pal);
    }
    if (SUCCEEDED(hr) && reference) hr = direct(frame, s, r);
    else if (SUCCEEDED(hr)) {
        if (mode == SPLIT || mode == RETRY) {
            WICRect first = r;
            first.Height = 7;
            hr = IWICBitmapFrameEncode_WriteSource(frame, &s->iface, &first);
            r.Y += first.Height;
            r.Height -= first.Height;
            if (SUCCEEDED(hr) && mode == RETRY) {
                WICRect too_many = r;
                too_many.Height++;
                result->invalid = IWICBitmapFrameEncode_WriteSource(frame, &s->iface, &too_many);
            }
        }
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_WriteSource(frame, &s->iface, mode == FULL ? NULL : &r);
    }
    result->write = hr;
    result->frame = frame ? IWICBitmapFrameEncode_Commit(frame) : E_FAIL;
    result->file = encoder ? IWICBitmapEncoder_Commit(encoder) : E_FAIL;
    if (SUCCEEDED(hr)) hr = result->frame;
    if (SUCCEEDED(hr)) hr = result->file;
    if (pal) IWICPalette_Release(pal);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    return hr;
}

static int same(IStream *a, IStream *b)
{
    STATSTG x, y;
    LARGE_INTEGER zero = {0};
    BYTE p[8192], q[8192];
    ULONGLONG left;
    if (FAILED(IStream_Stat(a, &x, STATFLAG_NONAME)) || FAILED(IStream_Stat(b, &y, STATFLAG_NONAME)) ||
        !x.cbSize.QuadPart || x.cbSize.QuadPart != y.cbSize.QuadPart ||
        FAILED(IStream_Seek(a, zero, STREAM_SEEK_SET, NULL)) || FAILED(IStream_Seek(b, zero, STREAM_SEEK_SET, NULL))) return 0;
    for (left = x.cbSize.QuadPart; left;) {
        ULONG n = min(left, sizeof(p)), got;
        if (IStream_Read(a, p, n, &got) != S_OK || got != n ||
            IStream_Read(b, q, n, &got) != S_OK || got != n || memcmp(p, q, n)) return 0;
        left -= n;
    }
    return 1;
}

/* 据 IWICBitmapEncoder::Commit，所有帧都要先提交。第二帧只交一部分，再补齐。 */
static int gif_pages(void)
{
    IStream *stream = NULL;
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    struct source s = {.iface = { &methods }, .refs = 1, .bits = 8, .width = 19, .height = 21};
    WICRect first = {0, 0, 19, 7}, rest = {0, 7, 19, 14};
    HRESULT incomplete = S_OK, before = S_OK, failure = S_OK;
    HRESULT hr = CreateStreamOnHGlobal(NULL, TRUE, &stream);
    if (SUCCEEDED(hr)) hr = IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatGif, NULL, &encoder);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Initialize(frame, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_WriteSource(frame, &s.iface, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Commit(frame);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    frame = NULL;
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Initialize(frame, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_SetSize(frame, 19, 21);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_WriteSource(frame, &s.iface, &first);
    if (SUCCEEDED(hr)) {
        s.fail_at = s.calls + 1;
        failure = IWICBitmapFrameEncode_WriteSource(frame, &s.iface, &rest);
        incomplete = IWICBitmapFrameEncode_Commit(frame);
        before = IWICBitmapEncoder_Commit(encoder);
        hr = IWICBitmapFrameEncode_WriteSource(frame, &s.iface, &rest);
    }
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Commit(frame);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Commit(encoder);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (stream) IStream_Release(stream);
    printf("gif pages read=%08lx frame=%08lx early=%08lx retry=%08lx refs=%lu\n",
           failure, incomplete, before, hr, s.refs);
    return failure != STG_E_READFAULT || SUCCEEDED(incomplete) || SUCCEEDED(before) || FAILED(hr) || s.refs != 1;
}

/* 只在底座验。来源超过 UINT 的整图只生成一批，下一批立即报错。
 * 另给末行落在来源外的选区，核对没有写入前几批，可以整块重送。 */
static int edges(void)
{
    struct test t = {"tall", &GUID_ContainerFormatPng, 24, 4096, 349526, FALSE};
    struct source s = {.iface = { &methods }, .refs = 1, .bits = 24, .width = t.w, .height = t.h, .fail_at = 2};
    struct result r = {0};
    IStream *stream = NULL;
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    WICRect crop = {0, 1, 4096, 175};
    HRESULT hr, outside = S_OK;
    int bad;
    encode(&t, &s, FULL, FALSE, &stream, &r);
    if (stream) IStream_Release(stream);
    stream = NULL;
    printf("tall calls=%u peak=%u write=%08lx frame=%08lx file=%08lx refs=%lu\n",
           s.calls, s.peak, r.write, r.frame, r.file, s.refs);
    bad = s.calls != 2 || s.peak > MIB || r.write != STG_E_READFAULT || SUCCEEDED(r.frame) ||
          SUCCEEDED(r.file) || s.refs != 1;
    s.height = crop.Height;
    s.calls = s.fail_at = s.errors = s.later = 0;
    hr = CreateStreamOnHGlobal(NULL, TRUE, &stream);
    if (SUCCEEDED(hr)) hr = IWICImagingFactory_CreateEncoder(factory, t.container, NULL, &encoder);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL);
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Initialize(frame, NULL);
    if (SUCCEEDED(hr)) {
        outside = IWICBitmapFrameEncode_WriteSource(frame, &s.iface, &crop);
        bad += s.calls != 0 || SUCCEEDED(outside);
        crop.Y = 0;
        hr = IWICBitmapFrameEncode_WriteSource(frame, &s.iface, &crop);
    }
    if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Commit(frame);
    if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Commit(encoder);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (stream) IStream_Release(stream);
    printf("outside hr=%08lx retry=%08lx calls=%u refs=%lu\n", outside, hr, s.calls, s.refs);
    return bad + (FAILED(hr) || s.refs != 1);
}

int main(int argc, char **argv)
{
    static const struct test tests[] = {
        {"png", &GUID_ContainerFormatPng, 24, 1027, 721, FALSE},
        {"rgb", &GUID_ContainerFormatPng, 24, 1031, 715, TRUE},
        {"mono", &GUID_ContainerFormatPng, 1, 16387, 1041, FALSE},
        {"bmp", &GUID_ContainerFormatBmp, 24, 1025, 713, FALSE},
        {"bmp4", &GUID_ContainerFormatBmp, 4, 4099, 1051, FALSE},
        {"gif", &GUID_ContainerFormatGif, 8, 2049, 529, FALSE},
        {"tiff", &GUID_ContainerFormatTiff, 24, 1033, 719, FALSE},
        {"jpeg", &GUID_ContainerFormatJpeg, 24, 1029, 725, FALSE},
        {"large", &GUID_ContainerFormatPng, 24, 4096, 3072, FALSE},
        {"wide", &GUID_ContainerFormatBmp, 24, 349527, 3, FALSE},
    };
    UINT i, cases = 0, bad = 0, equal = 0, limited = 0, stopped = 0, recovered = 0;
    BOOL check = argc > 1 && !strcmp(argv[1], "--check");
    if (FAILED(CoInitialize(NULL))) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
            &IID_IWICImagingFactory, (void **)&factory))) { CoUninitialize(); return 2; }
    for (i = 0; i < ARRAYSIZE(tests); i++) {
        const struct test *t = &tests[i];
        enum mode mode;
        for (mode = FULL; mode <= RETRY; mode++) {
            struct source s = { .iface = { &methods }, .refs = 1, .bits = t->bits, .rgb = t->rgb };
            struct result ref = {0}, got = {0};
            IStream *expected = NULL, *actual = NULL;
            HRESULT hr, base = S_OK;
            UINT bound = max(MIB, (t->w*t->bits + 7)/8);
            int ok, match = 0;
            if ((t->h < 7 || t->w == 4096) && mode != FULL && mode != LIMIT) continue;
            if (t->rgb && mode == FULL) continue;
            s.width = t->w + (mode == FULL ? 0 : 9);
            s.height = t->h + (mode == FULL ? 0 : 12);
            if (mode == LIMIT) s.limit = bound;
            if (mode == FAIL) s.fail_at = 2;
            if (mode != FAIL) base = encode(t, &s, mode, TRUE, &expected, &ref);
            hr = encode(t, &s, mode, FALSE, &actual, &got);
            if (mode == FAIL) {
                ok = got.write == STG_E_READFAULT && FAILED(got.frame) && FAILED(got.file) && s.errors == 1 && !s.later;
                stopped += ok;
            } else {
                if (SUCCEEDED(base) && SUCCEEDED(hr)) match = same(expected, actual);
                equal += match;
                ok = match && !s.errors;
                if (mode == LIMIT) limited += ok;
                if (mode == RETRY) {
                    ok = ok && FAILED(got.invalid);
                    recovered += ok;
                }
            }
            if (expected) IStream_Release(expected);
            if (actual) IStream_Release(actual);
            ok = ok && s.peak <= bound && s.refs == 1;
            printf("%s mode=%u calls=%u peak=%u errors=%u later=%u refs=%lu ref=%08lx invalid=%08lx write=%08lx frame=%08lx file=%08lx equal=%d ok=%d\n",
                   t->name, mode, s.calls, s.peak, s.errors, s.later, s.refs, base, got.invalid, got.write, got.frame, got.file, match, ok);
            cases++;
            bad += !ok;
        }
    }
    bad += gif_pages();
    if (check) bad += edges();
    printf("cases=%u equal=%u limited=%u stopped=%u recovered=%u bad=%u\n", cases, equal, limited, stopped, recovered, bad);
    IWICImagingFactory_Release(factory);
    CoUninitialize();
    return check && bad;
}
