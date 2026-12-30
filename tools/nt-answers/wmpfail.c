/* SPDX-License-Identifier: MIT
 * 据 Learn ISequentialStream::Write、IStream::Seek、IWICBitmapFrameEncode::Commit
 * 和 IWICBitmapEncoder::Commit。先存一张，再依次让每个非空写入或定位只失败一次。
 * 编法同 wicleft.c。加 --trace 留下各次返回值，供真 Windows 对照。
 * --jpeg 改问普通 JPEG，质量置顶，大小跨过多个输出块。--gif 问三帧动画、有限子流和不可定位流。
 * --tiff 问三页和 Exif，--single 问单页 TIFF，另查放弃提交时流的生存期。
 * --plus 用 GDI+ 保存单页 TIFF。
 * 另加 --retry 重试失败的那一步，--reenter 在 TIFF 或 GIF 顺序写回调里试着提交。
 * --bmp 问 BMP 写流，配 --reenter 时在正常写回调中再提交同一帧。
 * --png 问顺序 PNG，加 --adam7 改为隔行，加 --indexed 用带透明色的 4 位图。
 * --retry 还在正常组先少报一个字节再改正。--reenter 同上。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>

enum mode { NORMAL, FULL, SHORT_WRITE, SEEK_ERROR, READ_ERROR, SHORT_READ };

struct sink
{
    IStream iface;
    IStream *mem;
    LONG refs;
    enum mode mode;
    UINT at, writes, seeks, later;
    BOOL hit, split, sequential;
    IWICBitmapEncoder *active;
    IWICBitmapFrameEncode *active_frame;
    UINT nested, reads, stale;
};

static HRESULT WINAPI query(IStream *s, REFIID iid, void **out)
{
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_ISequentialStream)
        && !IsEqualIID(iid, &IID_IStream)) return E_NOINTERFACE;
    *out = s;
    IStream_AddRef(s);
    return S_OK;
}

static ULONG WINAPI addref(IStream *s) { return InterlockedIncrement(&((struct sink *)s)->refs); }
static ULONG WINAPI release(IStream *s) { return InterlockedDecrement(&((struct sink *)s)->refs); }
static HRESULT WINAPI read_data(IStream *s, void *p, ULONG n, ULONG *got)
{
    struct sink *o = (struct sink *)s;
    if (!o->refs) ++o->stale;
    if (n && ++o->reads == o->at && (o->mode == READ_ERROR || o->mode == SHORT_READ))
    {
        o->hit = TRUE;
        if (o->mode == SHORT_READ) return IStream_Read(o->mem, p, n - 1, got);
        if (got) *got = 0;
        return STG_E_READFAULT;
    }
    return IStream_Read(o->mem, p, n, got);
}

static HRESULT WINAPI write_data(IStream *s, const void *p, ULONG n, ULONG *done)
{
    struct sink *o = (struct sink *)s;
    if (!o->refs) ++o->stale;
    /* 只在显式要求时重入。外层还没写完，不能提前封尾。 */
    if (n && o->active)
    {
        IWICBitmapEncoder *outer = o->active;
        o->active = NULL;
        ++o->nested;
        if (o->active_frame) o->split |= SUCCEEDED(IWICBitmapFrameEncode_Commit(o->active_frame));
        o->split |= SUCCEEDED(IWICBitmapEncoder_Commit(outer));
        o->active = outer;
    }
    if (n && o->hit) ++o->later;
    if (n && ++o->writes == o->at && (o->mode == FULL || o->mode == SHORT_WRITE))
    {
        o->hit = TRUE;
        if (o->mode == SHORT_WRITE) return IStream_Write(o->mem, p, n - 1, done);
        if (done) *done = 0;
        return STG_E_MEDIUMFULL;
    }
    return IStream_Write(o->mem, p, n, done);
}

static HRESULT WINAPI seek_data(IStream *s, LARGE_INTEGER off, DWORD origin, ULARGE_INTEGER *pos)
{
    struct sink *o = (struct sink *)s;
    if (!o->refs) ++o->stale;
    if (o->sequential) return STG_E_INVALIDFUNCTION;
    if (++o->seeks == o->at && o->mode == SEEK_ERROR)
    {
        o->hit = TRUE;
        return STG_E_SEEKERROR;
    }
    return IStream_Seek(o->mem, off, origin, pos);
}

static HRESULT WINAPI resize(IStream *s, ULARGE_INTEGER size)
{
    return IStream_SetSize(((struct sink *)s)->mem, size);
}

static HRESULT WINAPI copy_to(IStream *s, IStream *to, ULARGE_INTEGER n, ULARGE_INTEGER *r, ULARGE_INTEGER *w)
{
    return IStream_CopyTo(((struct sink *)s)->mem, to, n, r, w);
}

static HRESULT WINAPI commit(IStream *s, DWORD flags) { return IStream_Commit(((struct sink *)s)->mem, flags); }
static HRESULT WINAPI revert(IStream *s) { return E_NOTIMPL; }
static HRESULT WINAPI region(IStream *s, ULARGE_INTEGER start, ULARGE_INTEGER len, DWORD flags) { return E_NOTIMPL; }
static HRESULT WINAPI stat_data(IStream *s, STATSTG *info, DWORD flags)
{
    return IStream_Stat(((struct sink *)s)->mem, info, flags);
}
static HRESULT WINAPI clone(IStream *s, IStream **out) { return E_NOTIMPL; }

static IStreamVtbl vtbl = {
    query, addref, release, read_data, write_data, seek_data, resize, copy_to,
    commit, revert, region, region, stat_data, clone
};

static IWICImagingFactory *factory;
static UINT pages;
static BOOL trace, jpeg, gif, bmp, png, adam7, indexed, retry, reenter, plus;

#define TRY(call) do { hr = (call); if (FAILED(hr)) goto end; } while (0)
static HRESULT save(struct sink *o)
{
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    GUID fmt = GUID_WICPixelFormat24bppBGR;
    IPropertyBag2 *bag = NULL;
    BYTE data[97 * 65 * 3];
    UINT i, width = jpeg ? 97 : 17, height = jpeg ? 65 : 19, size = width * height * 3;
    HRESULT hr, finish = E_PENDING;
    for (i = 0; i < size; ++i) data[i] = (BYTE)(i * 11);
    TRY(IWICImagingFactory_CreateEncoder(factory, bmp ? &GUID_ContainerFormatBmp :
                                         jpeg ? &GUID_ContainerFormatJpeg : &GUID_ContainerFormatWmp,
                                         NULL, &encoder));
    TRY(IWICBitmapEncoder_Initialize(encoder, &o->iface, WICBitmapEncoderNoCache));
    TRY(IWICBitmapEncoder_CreateNewFrame(encoder, &frame, jpeg ? &bag : NULL));
    if (jpeg)
    {
        PROPBAG2 prop = {.pstrName = L"ImageQuality"};
        VARIANT v;
        VariantInit(&v);
        V_VT(&v) = VT_R4;
        V_R4(&v) = 1.0f;
        TRY(IPropertyBag2_Write(bag, 1, &prop, &v));
    }
    TRY(IWICBitmapFrameEncode_Initialize(frame, bag));
    TRY(IWICBitmapFrameEncode_SetSize(frame, width, height));
    TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt));
    hr = IWICBitmapFrameEncode_WritePixels(frame, height, width * 3, size, data);
    if (FAILED(hr))
    {
        if (retry && o->hit)
            o->split = SUCCEEDED(IWICBitmapFrameEncode_WritePixels(frame, height, width * 3, size, data));
        goto end;
    }
    if (bmp && reenter && o->mode == NORMAL)
    {
        o->active = encoder;
        o->active_frame = frame;
    }
    hr = IWICBitmapFrameEncode_Commit(frame);
    o->active = NULL;
    o->active_frame = NULL;
    if (FAILED(hr) && retry && o->hit)
        o->split = SUCCEEDED(IWICBitmapFrameEncode_Commit(frame));
    finish = IWICBitmapEncoder_Commit(encoder);
    /* 底座的 JPEG XR 在帧提交时才写。另一层仍答成功也要记。 */
    o->split |= SUCCEEDED(hr) != SUCCEEDED(finish);
end:
    if (bag) IPropertyBag2_Release(bag);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (trace) printf("mode=%u at=%u hit=%d frame=%08lx encoder=%08lx later=%u refs=%ld\n",
                      o->mode, o->at, o->hit, hr, finish, o->later, o->refs);
    return FAILED(hr) ? hr : finish;
}

/* 据 GIF89a 第 18～23 节，交替用全局、局部色表，写含透明色的控制块，
 * 让第二帧扩宽，第三帧扩高。固定画布那组完全禁用定位，验证顺序写。 */
static void gif_pixels(BYTE *data, UINT count, UINT *random)
{
    for (UINT i = 0; i < count; ++i)
    {
        *random = *random * 1664525u + 1013904223u;
        data[i] = *random >> 24;
    }
}

static HRESULT save_gif(struct sink *o, IStream *stream)
{
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IWICPalette *palette = NULL;
    WICColor colors[256];
    BYTE data[37 * 23];
    UINT i, k, random = 1;
    HRESULT hr, finish = E_PENDING;

    colors[0] = 0;
    for (i = 1; i < 256; ++i) colors[i] = 0xff000000 | (i * 0x010101);
    TRY(IWICImagingFactory_CreatePalette(factory, &palette));
    TRY(IWICPalette_InitializeCustom(palette, colors, 256));
    TRY(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatGif, NULL, &encoder));
    TRY(IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache));
    TRY(IWICBitmapEncoder_SetPalette(encoder, palette));
    if (o->sequential && reenter) o->active = encoder;
    for (k = 0; k < 3; ++k)
    {
        GUID fmt = GUID_WICPixelFormat8bppIndexed;
        UINT w = k == 0 && !o->sequential ? 31 : 37;
        UINT h = k != 2 && !o->sequential ? 19 : 23;
        gif_pixels(data, w * h, &random);
        TRY(IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL));
        TRY(IWICBitmapFrameEncode_Initialize(frame, NULL));
        TRY(IWICBitmapFrameEncode_SetSize(frame, w, h));
        TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt));
        if (k == 1) TRY(IWICBitmapFrameEncode_SetPalette(frame, palette));
        TRY(IWICBitmapFrameEncode_WritePixels(frame, h, w, w * h, data));
        hr = IWICBitmapFrameEncode_Commit(frame);
        if (FAILED(hr))
        {
            if (retry) o->split = SUCCEEDED(IWICBitmapFrameEncode_Commit(frame));
            break;
        }
        /* 0645 允许先顺序输出。探测起点失败到扩展画布时才生效，
         * 第一帧正常输出不计作出错后续写。 */
        if (!k && o->mode == SEEK_ERROR && o->hit && o->at == 1) o->later = 0;
        IWICBitmapFrameEncode_Release(frame);
        frame = NULL;
    }
    finish = IWICBitmapEncoder_Commit(encoder);
    if (FAILED(hr)) o->split |= SUCCEEDED(finish);
    if (FAILED(finish) && retry)
    {
        IWICBitmapFrameEncode *extra = NULL;
        o->split |= SUCCEEDED(IWICBitmapEncoder_Commit(encoder));
        o->split |= SUCCEEDED(IWICBitmapEncoder_CreateNewFrame(encoder, &extra, NULL));
        if (extra) IWICBitmapFrameEncode_Release(extra);
    }
    if (trace) printf("gif mode=%u at=%u frames=%u hr=%08lx encoder=%08lx later=%u\n",
                      o->mode, o->at, k, hr, finish, o->later);
end:
    o->active = NULL;
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (palette) IWICPalette_Release(palette);
    return FAILED(hr) ? hr : finish;
}

/* 只解正常输出，逐帧核全部色号，不能只看两次提交。 */
static int check_gif(struct sink *o)
{
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    BYTE want[37 * 23], got[sizeof(want)];
    UINT count, k, random = 1, pixels = 0;
    LARGE_INTEGER zero = {0};
    HRESULT hr;
    int bad = 1;

    TRY(IStream_Seek(o->mem, zero, STREAM_SEEK_SET, NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory, o->mem, NULL, WICDecodeMetadataCacheOnLoad, &decoder));
    TRY(IWICBitmapDecoder_GetFrameCount(decoder, &count));
    if (count != 3) goto end;
    for (k = 0; k < count; ++k)
    {
        UINT w, h;
        TRY(IWICBitmapDecoder_GetFrame(decoder, k, &frame));
        TRY(IWICBitmapFrameDecode_GetSize(frame, &w, &h));
        if (w != (!k && !o->sequential ? 31u : 37u) || h != (k != 2 && !o->sequential ? 19u : 23u)) goto end;
        TRY(IWICBitmapFrameDecode_CopyPixels(frame, NULL, w, sizeof(got), got));
        gif_pixels(want, w * h, &random);
        if (memcmp(want, got, w * h)) goto end;
        pixels += w * h;
        IWICBitmapFrameDecode_Release(frame);
        frame = NULL;
    }
    bad = 0;
end:
    printf("decode sequential=%d pixels=%u hr=%08lx bad=%d\n", o->sequential, pixels, hr, bad);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (decoder) IWICBitmapDecoder_Release(decoder);
    return bad;
}

static HRESULT save_png(struct sink *o, IStream *stream);

/* 据 IWICStream::InitializeFromIStreamRegion，给足空间、少尾标、少半幅图。
 * 这里直接交 WIC 子流，不用上面的模拟短写。 */
static int stream_limits(const BYTE *reference, ULONG size)
{
    ULONG limits[] = {size, size - 1, size - 2, size / 2};
    int errors = 0;
    for (UINT i = 0; i < ARRAYSIZE(limits); ++i)
    {
        struct sink o = {0};
        IWICStream *stream = NULL;
        ULARGE_INTEGER offset = {.QuadPart = 7}, length = {.QuadPart = limits[i]};
        LARGE_INTEGER zero = {0};
        BYTE bytes[65536 + 8];
        ULONG got;
        HRESULT hr;
        BOOL guards, same;
        memset(bytes, 0x5a, size + 8);
        TRY(CreateStreamOnHGlobal(NULL, TRUE, &o.mem));
        TRY(IStream_Write(o.mem, bytes, size + 8, NULL));
        TRY(IWICImagingFactory_CreateStream(factory, &stream));
        TRY(IWICStream_InitializeFromIStreamRegion(stream, o.mem, offset, length));
        hr = png ? save_png(&o, (IStream *)stream) : save_gif(&o, (IStream *)stream);
        printf("region=%lu hr=%08lx split=%d ", limits[i], hr, o.split);
        if (SUCCEEDED(hr) != (i == 0) || o.split) ++errors;
        IWICStream_Release(stream);
        stream = NULL;
        TRY(IStream_Seek(o.mem, zero, STREAM_SEEK_SET, NULL));
        TRY(IStream_Read(o.mem, bytes, size + 8, &got));
        guards = got == size + 8;
        for (ULONG j = 0; j < got; ++j)
            if ((j < 7 || j >= limits[i] + 7) && bytes[j] != 0x5a) guards = FALSE;
        same = !memcmp(bytes + 7, reference, size);
        printf("guards=%d identical=%d\n", guards, same);
        if (!guards || (!i && !same)) ++errors;
end:
        if (stream) IWICStream_Release(stream);
        if (o.mem) IStream_Release(o.mem);
        if (FAILED(hr)) return 2;
    }
    if (gif)
    {
        struct sink o = {.iface = {&vtbl}, .refs = 1, .sequential = TRUE};
        HRESULT hr;
        if (FAILED(CreateStreamOnHGlobal(NULL, TRUE, &o.mem))) return 2;
        hr = save_gif(&o, &o.iface);
        printf("sequential hr=%08lx writes=%u refs=%ld nested=%u split=%d\n",
               hr, o.writes, o.refs, o.nested, o.split);
        if (o.split || (reenter && o.nested != o.writes)) ++errors;
        if (FAILED(hr) || !o.writes || o.refs != 1 || check_gif(&o)) ++errors;
        IStream_Release(o.mem);
    }
    return errors;
}

/* 据 TIFF 6.0，页目录由前一页的末项串起来。让页宽、像素、作者各不相同，
 * 加 Exif 子目录，分两次交扫描线。单页另测无元数据的普通保存。 */
static const WCHAR author[] = L"/ifd/{ushort=315}";
static const WCHAR taken[] = L"/ifd/exif/{ushort=36867}";
static char artists[][16] = {"First page", "Second page", "Third page"};
static char date[] = "2026:12:28 12:34:56";
enum { HEIGHT = 63, MAX_ROW = 97 * 3 };

static void tiff_pixels(BYTE *data, UINT page, UINT size)
{
    for (UINT i = 0; i < size; ++i) data[i] = (BYTE)(page * 37 + i * 11 + i / 251);
}

/* wic/windows-2025.tsv 的 plus_encoder_TIFF，按 Image::Save 的返回值判断。
 * 24 位像素的内存行距对齐到四字节，行末填充不进图。 */
static int (WINAPI *create_bitmap)(int, int, int, int, BYTE *, void **);
static int (WINAPI *save_image)(void *, IStream *, const CLSID *, const void *);
static int (WINAPI *dispose_image)(void *);

static HRESULT save_plus(struct sink *o)
{
    static const CLSID tiff = {0x557cf405,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    enum { STRIDE = (MAX_ROW + 3) & ~3 };
    BYTE data[STRIDE * HEIGHT] = {0};
    void *bitmap = NULL;
    int status;

    tiff_pixels(data, 0, MAX_ROW * HEIGHT);
    for (UINT y = HEIGHT - 1; y; --y) memmove(data + STRIDE * y, data + MAX_ROW * y, MAX_ROW);
    if (create_bitmap(97, HEIGHT, STRIDE, 0x21808, data, &bitmap)) return E_FAIL;
    status = save_image(bitmap, &o->iface, &tiff, NULL);
    dispose_image(bitmap);
    if (trace) printf("plus mode=%u at=%u status=%d later=%u\n", o->mode, o->at, status, o->later);
    return status ? E_FAIL : S_OK;
}

static HRESULT save_tiff(struct sink *o, BOOL abandon)
{
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IWICMetadataQueryWriter *writer = NULL;
    BYTE data[MAX_ROW * HEIGHT];
    HRESULT hr, finish = E_PENDING;
    UINT k = 0;
    TRY(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatTiff, NULL, &encoder));
    if (reenter) o->active = encoder;
    TRY(IWICBitmapEncoder_Initialize(encoder, &o->iface, WICBitmapEncoderNoCache));
    for (; k < pages; ++k)
    {
        GUID fmt = GUID_WICPixelFormat24bppBGR;
        UINT w = 97 - k, stride = w * 3;
        TRY(IWICBitmapEncoder_CreateNewFrame(encoder, &frame, NULL));
        TRY(IWICBitmapFrameEncode_Initialize(frame, NULL));
        TRY(IWICBitmapFrameEncode_SetSize(frame, w, HEIGHT));
        TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt));
        if (!IsEqualGUID(&fmt, &GUID_WICPixelFormat24bppBGR)) { hr = E_FAIL; goto end; }
        if (pages > 1)
        {
            PROPVARIANT value = {.vt = VT_LPSTR};
            TRY(IWICBitmapFrameEncode_GetMetadataQueryWriter(frame, &writer));
            value.pszVal = artists[k];
            TRY(IWICMetadataQueryWriter_SetMetadataByName(writer, author, &value));
            value.pszVal = date;
            TRY(IWICMetadataQueryWriter_SetMetadataByName(writer, taken, &value));
            IWICMetadataQueryWriter_Release(writer);
            writer = NULL;
        }
        tiff_pixels(data, k, stride * HEIGHT);
        for (UINT start = 0; start < HEIGHT;)
        {
            UINT n = start ? HEIGHT - start : 9;
            BYTE *row = data + stride * start;
            hr = IWICBitmapFrameEncode_WritePixels(frame, n, stride, n * stride, row);
            if (FAILED(hr))
            {
                if (retry && o->hit)
                    o->split |= SUCCEEDED(IWICBitmapFrameEncode_WritePixels(frame, n, stride, n * stride, row));
                goto end;
            }
            start += n;
        }
        TRY(IWICBitmapFrameEncode_Commit(frame));
        IWICBitmapFrameEncode_Release(frame);
        frame = NULL;
    }
    if (!abandon)
    {
        finish = IWICBitmapEncoder_Commit(encoder);
        if (FAILED(finish) && retry)
            o->split |= SUCCEEDED(IWICBitmapEncoder_Commit(encoder));
    }
end:
    o->active = NULL;
    if (writer) IWICMetadataQueryWriter_Release(writer);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    /* 模拟调用者已释放自己那份引用，最后一次 Release 后再访问就记错。 */
    if (abandon) IStream_Release(&o->iface);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (trace) printf("tiff mode=%u at=%u frames=%u hr=%08lx encoder=%08lx later=%u\n",
                      o->mode, o->at, k, hr, finish, o->later);
    return FAILED(hr) || abandon ? hr : finish;
}

static int check_tiff(struct sink *o)
{
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICMetadataQueryReader *reader = NULL;
    BYTE want[MAX_ROW * HEIGHT], got[sizeof(want)];
    PROPVARIANT v = {0};
    UINT count = 0, pixels = 0;
    LARGE_INTEGER zero = {0};
    HRESULT hr;
    int bad = 1;

    TRY(IStream_Seek(o->mem, zero, STREAM_SEEK_SET, NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory, o->mem, NULL, WICDecodeMetadataCacheOnLoad, &decoder));
    TRY(IWICBitmapDecoder_GetFrameCount(decoder, &count));
    if (count != pages) goto end;
    for (UINT k = count; k-- > 0;)
    {
        UINT w, h;
        TRY(IWICBitmapDecoder_GetFrame(decoder, k, &frame));
        TRY(IWICBitmapFrameDecode_GetSize(frame, &w, &h));
        if (w != 97 - k || h != HEIGHT) goto end;
        TRY(IWICBitmapFrameDecode_CopyPixels(frame, NULL, w * 3, sizeof(got), got));
        tiff_pixels(want, k, w * h * 3);
        if (memcmp(want, got, w * h * 3)) goto end;
        pixels += w * h;
        if (pages > 1)
        {
            TRY(IWICBitmapFrameDecode_GetMetadataQueryReader(frame, &reader));
            TRY(IWICMetadataQueryReader_GetMetadataByName(reader, author, &v));
            if (v.vt != VT_LPSTR || strcmp(v.pszVal, artists[k])) goto end;
            PropVariantClear(&v);
            TRY(IWICMetadataQueryReader_GetMetadataByName(reader, taken, &v));
            if (v.vt != VT_LPSTR || strcmp(v.pszVal, date)) goto end;
            PropVariantClear(&v);
            IWICMetadataQueryReader_Release(reader);
            reader = NULL;
        }
        IWICBitmapFrameDecode_Release(frame);
        frame = NULL;
    }
    bad = 0;
end:
    printf("decode pages=%u pixels=%u nested=%u hr=%08lx bad=%d\n", count, pixels, o->nested, hr, bad);
    PropVariantClear(&v);
    if (reader) IWICMetadataQueryReader_Release(reader);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (decoder) IWICBitmapDecoder_Release(decoder);
    return bad;
}

/* 微软 PNG Format Overview、WritePixels 和两层 Commit。两次交图，首批跨过多个
 * IDAT 块，第二批行尾不填。只重试报错的那一步，再问能不能交出整份文件。 */
#define PNG_W 151
#define PNG_H 117
#define PNG_ROW (PNG_W * 3)
#define PNG_STEP (PNG_ROW + 5)

static void png_pixels(BYTE *data)
{
    UINT seed = 1;
    for (UINT i = 0; i < PNG_STEP * PNG_H; ++i)
    {
        seed = seed * 1664525u + 1013904223u;
        data[i] = seed >> 24;
    }
}

/* 两种格式每行都是 453 字节。索引图的最后半字节不属于图，颜色表含半透明项。 */
static UINT png_width(void) { return indexed ? PNG_ROW * 2 - 1 : PNG_W; }
static const GUID *png_format(void)
{
    return indexed ? &GUID_WICPixelFormat4bppIndexed : &GUID_WICPixelFormat24bppBGR;
}

static WICColor png_color(UINT i) { return (i * 17u << 24) | (i * 0x050301u); }

static HRESULT save_png(struct sink *o, IStream *stream)
{
    IWICBitmapEncoder *encoder = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IPropertyBag2 *bag = NULL;
    PROPBAG2 prop = {.pstrName = L"InterlaceOption"};
    VARIANT v;
    GUID format = *png_format();
    IWICPalette *palette = NULL;
    BYTE pixels[PNG_STEP * PNG_H];
    HRESULT hr, first = S_OK, again = E_PENDING, finish = E_PENDING;
    UINT part = 0, start = 0, failed_at = 0;

    png_pixels(pixels);
    TRY(IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatPng, NULL, &encoder));
    TRY(IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache));
    TRY(IWICBitmapEncoder_CreateNewFrame(encoder, &frame, &bag));
    VariantInit(&v);
    V_VT(&v) = VT_BOOL;
    V_BOOL(&v) = adam7 ? VARIANT_TRUE : VARIANT_FALSE;
    TRY(IPropertyBag2_Write(bag, 1, &prop, &v));
    TRY(IWICBitmapFrameEncode_Initialize(frame, bag));
    TRY(IWICBitmapFrameEncode_SetSize(frame, png_width(), PNG_H));
    TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &format));
    if (!IsEqualGUID(&format, png_format())) { hr = E_FAIL; goto end; }

    if (indexed)
    {
        WICColor colors[16];
        for (UINT i = 0; i < 16; ++i) colors[i] = png_color(i);
        TRY(IWICImagingFactory_CreatePalette(factory, &palette));
        TRY(IWICPalette_InitializeCustom(palette, colors, 16));
        TRY(IWICBitmapFrameEncode_SetPalette(frame, palette));
    }
    if (reenter && stream == &o->iface && o->mode == NORMAL)
    {
        o->active = encoder;
        o->active_frame = frame;
    }
    for (part = 1; part <= 2; ++part)
    {
        UINT rows = part == 1 ? 77 : PNG_H - start, bytes = rows * PNG_STEP - 5;
        BYTE *p = pixels + start * PNG_STEP;
        if (retry && o->mode == NORMAL && stream == &o->iface)
        {
            UINT before = o->writes;
            hr = IWICBitmapFrameEncode_WritePixels(frame, rows, PNG_STEP, bytes - 1, p);
            printf("input part=%u hr=%08lx writes=%u\n", part, hr, o->writes - before);
            if (SUCCEEDED(hr) || o->writes != before) { hr = E_FAIL; goto end; }
        }
        hr = IWICBitmapFrameEncode_WritePixels(frame, rows, PNG_STEP, bytes, p);
        if (FAILED(hr))
        {
            first = hr;
            failed_at = part;
            if (retry && o->hit) again = IWICBitmapFrameEncode_WritePixels(frame, rows, PNG_STEP, bytes, p);
            if (FAILED(again)) break;
            o->split = TRUE;
        }
        start += rows;
    }
    hr = IWICBitmapFrameEncode_Commit(frame);
    if (FAILED(hr) && SUCCEEDED(first))
    {
        first = hr;
        failed_at = 3;
        if (retry && o->hit) hr = again = IWICBitmapFrameEncode_Commit(frame);
    }
    finish = IWICBitmapEncoder_Commit(encoder);
    if (FAILED(first) && (SUCCEEDED(hr) || SUCCEEDED(finish))) o->split = TRUE;
end:
    o->active = NULL;
    o->active_frame = NULL;
    if (palette) IWICPalette_Release(palette);
    if (bag) IPropertyBag2_Release(bag);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (encoder) IWICBitmapEncoder_Release(encoder);
    if (trace) printf("png mode=%u at=%u part=%u first=%08lx again=%08lx frame=%08lx file=%08lx later=%u\n",
                      o->mode, o->at, failed_at, first, again, hr, finish, o->later);
    return FAILED(hr) ? hr : finish;
}

/* PNG 规范第 5 章。只核容器，不解压故障文件。逐块检查长度、类型和数据的 CRC，
 * 要有文件头、图像数据和结束块。重试可能使同一块的一部分重复出现。 */
static UINT png_u32(const BYTE *p)
{
    return (UINT)p[0] << 24 | (UINT)p[1] << 16 | (UINT)p[2] << 8 | p[3];
}

static BOOL png_chunks(IStream *stream, ULONG size)
{
    static const BYTE sig[] = {137, 80, 78, 71, 13, 10, 26, 10};
    HGLOBAL mem;
    const BYTE *p;
    BOOL data = FALSE, valid = FALSE;

    if (size < 45 || FAILED(GetHGlobalFromStream(stream, &mem)) || size > GlobalSize(mem)) return FALSE;
    if (!(p = GlobalLock(mem))) return FALSE;
    if (memcmp(p, sig, 8) || png_u32(p + 8) != 13 || memcmp(p + 12, "IHDR", 4)) goto done;
    for (ULONG pos = 8; size - pos >= 12;)
    {
        UINT n = png_u32(p + pos), crc = ~0u;
        const BYTE *type = p + pos + 4;
        if (n > size - pos - 12) break;
        for (UINT i = 0; i < n + 4; ++i)
        {
            crc ^= type[i];
            for (UINT j = 0; j < 8; ++j) crc = (crc >> 1) ^ ((crc & 1) ? 0xedb88320u : 0);
        }
        if (~crc != png_u32(type + 4 + n)) break;
        pos += n + 12;
        if (!memcmp(type, "IDAT", 4)) data = TRUE;
        if (!memcmp(type, "IEND", 4))
        {
            valid = data && !n && pos == size;
            break;
        }
    }
done:
    GlobalUnlock(mem);
    return valid;
}

static int check_png(struct sink *o, const BYTE *bytes, ULONG size)
{
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICPalette *palette = NULL;
    BYTE pixels[PNG_STEP * PNG_H], got[PNG_ROW * PNG_H];
    GUID format;
    UINT w, h;
    LARGE_INTEGER zero = {0};
    HRESULT hr;
    int bad = 1;

    if (size < 45 || bytes[28] != adam7 || memcmp(bytes + size - 8, "IEND", 4)) goto end;
    TRY(IStream_Seek(o->mem, zero, STREAM_SEEK_SET, NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory, o->mem, NULL, WICDecodeMetadataCacheOnLoad, &decoder));
    TRY(IWICBitmapDecoder_GetFrame(decoder, 0, &frame));
    TRY(IWICBitmapFrameDecode_GetSize(frame, &w, &h));
    TRY(IWICBitmapFrameDecode_GetPixelFormat(frame, &format));
    if (w != png_width() || h != PNG_H || !IsEqualGUID(&format, png_format())) goto end;
    TRY(IWICBitmapFrameDecode_CopyPixels(frame, NULL, PNG_ROW, sizeof(got), got));
    png_pixels(pixels);
    if (indexed)
    {
        WICColor colors[16];
        UINT count;
        TRY(IWICImagingFactory_CreatePalette(factory, &palette));
        TRY(IWICBitmapFrameDecode_CopyPalette(frame, palette));
        TRY(IWICPalette_GetColors(palette, 16, colors, &count));
        if (count != 16) goto end;
        for (UINT i = 0; i < count; ++i) if (colors[i] != png_color(i)) goto end;
        for (UINT y = 0; y < h; ++y)
        {
            got[y * PNG_ROW + PNG_ROW - 1] &= 0xf0;
            pixels[y * PNG_STEP + PNG_ROW - 1] &= 0xf0;
        }
    }
    for (UINT y = 0; y < h; ++y)
        if (memcmp(got + y * PNG_ROW, pixels + y * PNG_STEP, PNG_ROW)) goto end;
    bad = 0;
end:
    if (palette) IWICPalette_Release(palette);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (decoder) IWICBitmapDecoder_Release(decoder);
    printf("png adam7=%d indexed=%d bytes=%lu nested=%u bad=%d\n", adam7, indexed, size, o->nested, bad);
    return bad;
}

static int run(void)
{
    static const char *names[] = {"normal", "full", "short", "seek", "read", "shortread"};
    BYTE reference[65536];
    ULONG size = 0;
    UINT writes = 0, seeks = 0, reads = 0;
    int errors = 0;
    for (enum mode mode = NORMAL; mode <= (pages ? SHORT_READ : SEEK_ERROR); ++mode)
    {
        UINT n = mode == NORMAL ? 1 : mode == SEEK_ERROR ? seeks : mode > SEEK_ERROR ? reads : writes;
        UINT hits = 0, success = 0, later = 0, leaked = 0, split = 0;
        UINT malformed = 0;
        if (pages && mode > SEEK_ERROR && !n) continue;
        if ((jpeg || gif || png) && mode == SEEK_ERROR && !n) continue;
        if (!n || n > 1024) return 2;
        for (UINT i = 1; i <= n; ++i)
        {
            struct sink o = {.iface = {&vtbl}, .refs = 1, .mode = mode, .at = i};
            STATSTG stat;
            HRESULT hr;
            if (FAILED(CreateStreamOnHGlobal(NULL, TRUE, &o.mem))) return 2;
            if (plus) hr = save_plus(&o);
            else if (pages) hr = save_tiff(&o, FALSE);
            else if (png) hr = save_png(&o, &o.iface);
            else if (gif) hr = save_gif(&o, &o.iface);
            else hr = save(&o);
            /* 只比较报告成功的文件，不把残缺输出交给解码库。 */
            if (SUCCEEDED(hr))
            {
                LARGE_INTEGER zero = {0};
                BYTE bytes[sizeof(reference)];
                ULONG got, read_size;
                if (FAILED(IStream_Stat(o.mem, &stat, STATFLAG_NONAME)) || !stat.cbSize.QuadPart ||
                    stat.cbSize.HighPart || ((mode == NORMAL || !png) && stat.cbSize.LowPart > sizeof(bytes)))
                {
                    IStream_Release(o.mem);
                    return 2;
                }
                if (png && !png_chunks(o.mem, stat.cbSize.LowPart)) ++malformed;
                read_size = min(stat.cbSize.LowPart, sizeof(bytes));
                if (FAILED(IStream_Seek(o.mem, zero, STREAM_SEEK_SET, NULL)) ||
                    FAILED(IStream_Read(o.mem, bytes, read_size, &got)) || got != read_size)
                {
                    IStream_Release(o.mem);
                    return 2;
                }
                if (mode == NORMAL)
                {
                    size = got;
                    memcpy(reference, bytes, got);
                    if (bmp)
                    {
                        /* BITMAPFILEHEADER 和 BITMAPINFOHEADER，17 个 BGR 点向上补齐到四字节。 */
                        printf("bmp bytes=%lu nested=%u\n", got, o.nested);
                        if (got != 54 + 52 * 19 || (reenter && !o.nested)) ++errors;
                        for (UINT y = 0; got == 54 + 52 * 19 && y < 19; ++y)
                            for (UINT x = 0; x < 51; ++x)
                                if (bytes[54 + 52 * (18 - y) + x] != (BYTE)((51 * y + x) * 11)) ++errors;
                    }
                    if (png && (check_png(&o, bytes, got) || (reenter && o.nested != o.writes))) ++errors;
                    if (gif && check_gif(&o)) ++errors;
                    if (pages && (check_tiff(&o) || (reenter && o.nested != o.writes))) ++errors;
                }
                else printf("%s at=%u bytes=%lu expected=%lu identical=%d\n", names[mode], i, stat.cbSize.LowPart, size,
                            size == stat.cbSize.LowPart && !memcmp(reference, bytes, got));
            }
            if (mode == NORMAL)
            {
                writes = o.writes;
                seeks = o.seeks;
                reads = o.reads;
                if (pages) printf("reads=%u size=%lu ", reads, size);
                printf("writes=%u seeks=%u hr=%08lx\n", writes, seeks, hr);
            }
            hits += o.hit;
            split += o.split;
            success += SUCCEEDED(hr);
            later += o.later;
            leaked += o.refs != 1 || o.stale;
            IStream_Release(o.mem);
        }
        printf("%s cases=%u hit=%u success=%u later=%u refs_bad=%u split=%u\n",
               names[mode], n, hits, success, later, leaked, split);
        if (png) printf("%s malformed=%u\n", names[mode], malformed);
        if (leaked || split || malformed || (mode == NORMAL ? !success : hits != n || success || later)) ++errors;
        /* 重入可能改变写入次数，另跑 --bmp 量不重入时的故障点。 */
        if (bmp && reenter) break;
    }
    if (pages && !plus)
    {
        struct sink o = {.iface = {&vtbl}, .refs = 1};
        HRESULT hr;
        if (FAILED(CreateStreamOnHGlobal(NULL, TRUE, &o.mem))) return 2;
        hr = save_tiff(&o, TRUE);
        printf("abandon hr=%08lx refs=%ld stale=%u\n", hr, o.refs, o.stale);
        if (FAILED(hr) || o.refs || o.stale || o.split) ++errors;
        IStream_Release(o.mem);
    }
    if ((gif || png) && size >= 3) errors += stream_limits(reference, size);
    return errors != 0;
}

/* 和 wic.c 一样只在用到 GDI+ 时加载，其他题的编法和依赖不变。 */
static int run_plus(void)
{
    struct { UINT32 version; void *callback; BOOL thread, codecs; } input = {1, NULL, FALSE, FALSE};
    int (WINAPI *startup)(ULONG_PTR *, const void *, void *);
    void (WINAPI *shutdown_plus)(ULONG_PTR);
    ULONG_PTR token = 0;
    HMODULE library = LoadLibraryExW(L"gdiplus.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    int result = 2;
    if (!library) return 2;
    startup = (void *)GetProcAddress(library, "GdiplusStartup");
    shutdown_plus = (void *)GetProcAddress(library, "GdiplusShutdown");
    create_bitmap = (void *)GetProcAddress(library, "GdipCreateBitmapFromScan0");
    save_image = (void *)GetProcAddress(library, "GdipSaveImageToStream");
    dispose_image = (void *)GetProcAddress(library, "GdipDisposeImage");
    if (startup && shutdown_plus && create_bitmap && save_image && dispose_image && !startup(&token, &input, NULL))
    {
        result = run();
        shutdown_plus(token);
    }
    FreeLibrary(library);
    return result;
}

int main(int argc, char **argv)
{
    int result = 2;
    for (int i = 1; i < argc; ++i)
    {
        if (!strcmp(argv[i], "--trace")) trace = TRUE;
        if (!strcmp(argv[i], "--reenter")) reenter = TRUE;
        if (!strcmp(argv[i], "--plus")) plus = TRUE;
        if (!strcmp(argv[i], "--tiff")) pages = 3;
        if (!strcmp(argv[i], "--single")) pages = 1;
        if (!strcmp(argv[i], "--gif")) gif = TRUE;
        if (!strcmp(argv[i], "--png")) png = TRUE;
        if (!strcmp(argv[i], "--indexed")) indexed = TRUE;
        if (!strcmp(argv[i], "--adam7")) adam7 = TRUE;
        if (!strcmp(argv[i], "--bmp")) bmp = TRUE;
        if (!strcmp(argv[i], "--jpeg")) jpeg = TRUE;
        if (!strcmp(argv[i], "--retry")) retry = TRUE;
    }
    if (plus)
    {
        if (pages || reenter || retry) return 2;
        pages = 1;
    }
    if (jpeg + gif + bmp + png + !!pages > 1 || ((adam7 || indexed) && !png) ||
        (reenter && !gif && !pages && !bmp && !png) || (bmp && retry)) return 2;
    if (FAILED(CoInitialize(NULL))) return 2;
    if (SUCCEEDED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
                                   &IID_IWICImagingFactory, (void **)&factory)))
    {
        result = plus ? run_plus() : run();
        IWICImagingFactory_Release(factory);
    }
    CoUninitialize();
    return result;
}
