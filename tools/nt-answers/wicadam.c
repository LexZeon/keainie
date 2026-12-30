/* SPDX-License-Identifier: MIT
 * 据 PNG 的扫描顺序和 Up 滤波、Learn 的 IWICBitmapSource::CopyPixels 和 WIC 原生像素格式表。
 * wicadam.py 写隔行和顺序图，这里只按整图坐标算期望值。编法见 wicleft.sh。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <shlwapi.h>
#include <stdio.h>

#define CHECK(call) do { HRESULT hr_ = (call); if (FAILED(hr_)) { \
    printf("line=%d hr=%08lx\n", __LINE__, hr_); goto end; } } while (0)
#define EXPECT(test) do { if (!(test)) { printf("line=%d mismatch\n", __LINE__); goto end; } } while (0)
#define DROP(x) do { if (x) IUnknown_Release((IUnknown *)(x)); } while (0)

/* 按整图坐标独立拼一段期望值。只比矩形内的有效位，行尾不足一个字节的空位不作判据。 */
static int packed_line(const BYTE *line, UINT left, UINT y, UINT width, UINT bits)
{
    BYTE period[32] = {0};
    UINT x, i, size = width * bits / 8, tail = width * bits % 8;
    for (i = 0; i < 64; ++i)
    {
        UINT value;
        x = (left + i) % 64;
        value = (5 * x ^ x / 2 ^ x / 16 ^ 11 * y ^ y / 256) % (1u << bits);
        period[i * bits / 8] |= value << (8 - bits - i * bits % 8);
    }
    for (i = 0; i < size; ++i)
        if (line[i] != period[i % (8 * bits)]) return 0;
    return !tail || !((line[size] ^ period[size % (8 * bits)]) >> (8 - tail));
}

static int rectangle(IWICBitmapFrameDecode *frame, WICRect r, UINT bits, BOOL whole)
{
    UINT pixel = bits / 8, row = (r.Width * bits + 7) / 8, stride = row + 7, bytes = stride * r.Height;
    BYTE *mem = malloc(bytes + 1);
    UINT x, y, c;
    int ok = 0;

    EXPECT(mem);
    memset(mem, 0xa5, bytes + 1);
    EXPECT(FAILED(IWICBitmapFrameDecode_CopyPixels(frame, whole ? NULL : &r, stride, bytes - 8, mem + 1)));
    for (x = 0; x <= bytes; ++x) EXPECT(mem[x] == 0xa5);
    CHECK(IWICBitmapFrameDecode_CopyPixels(frame, whole ? NULL : &r, stride, bytes - 7, mem + 1));
    EXPECT(mem[0] == 0xa5);
    for (y = 0; y < (UINT)r.Height; ++y)
    {
        BYTE *line = mem + 1 + y * stride;
        UINT yy = r.Y + y;
        if (!pixel) EXPECT(packed_line(line, r.X, yy, r.Width, bits));
        if (pixel)
        {
            for (x = 0; x < (UINT)r.Width; ++x)
                for (c = 0; c < pixel; ++c)
                {
                    UINT ch = pixel == 3 ? 2 - c : (c ^ 1);
                    BYTE value = ((r.X + x) % 32) * 5 + yy * 11 + yy / 256 + ch * 29;
                    if (line[x * pixel + c] != value)
                    {
                        printf("x=%u y=%u byte=%u got=%u expected=%u\n", r.X + x, yy, c, line[x * pixel + c], value);
                        goto end;
                    }
                }
        }
        for (x = row; x < stride; ++x) EXPECT(line[x] == 0xa5);
    }
    ok = 1;
end:
    free(mem);
    return ok;
}

static int replace_stream(IStream *stream, UINT id)
{
    HRSRC resource = FindResourceA(NULL, MAKEINTRESOURCEA(id), RT_RCDATA);
    LARGE_INTEGER start = {0};
    ULARGE_INTEGER size;
    ULONG written;
    EXPECT(resource);
    size.QuadPart = SizeofResource(NULL, resource);
    EXPECT(size.QuadPart);
    CHECK(IStream_Seek(stream, start, STREAM_SEEK_SET, NULL));
    CHECK(IStream_SetSize(stream, size));
    CHECK(IStream_Write(stream, LockResource(LoadResource(NULL, resource)), size.LowPart, &written));
    EXPECT(written == size.LowPart);
    CHECK(IStream_Seek(stream, start, STREAM_SEEK_SET, NULL));
    return 1;
end:
    return 0;
}

/* 本地回读保护。换成行距相同但宽度不同的合法图，退出缓存时不能沿用旧布局。 */
static int replace_image(IStream *stream, IWICBitmapFrameDecode *frame)
{
    HRESULT hr;
    WICRect r = {0, 0, 1, 1};
    BYTE guard[3] = {0xa5, 0xa5, 0xa5};
    EXPECT(replace_stream(stream, 10));
    hr = IWICBitmapFrameDecode_CopyPixels(frame, &r, 1, 1, guard + 1);
    printf("resize=%08lx ", hr);
    EXPECT(FAILED(hr) && guard[0] == 0xa5 && guard[1] == 0xa5 && guard[2] == 0xa5);
    return 1;
end:
    return 0;
}

/* PNG PLTE、tRNS 和 WIC CopyPalette：索引要配同一帧的颜色表才是像素。
 * 先单独解替换图，再用原帧回读它。换流时的错误码只记录，失败保护是本地自检。 */
static int palette_change(IWICImagingFactory *factory, UINT original, UINT replacement)
{
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICPalette *palette = NULL;
    IStream *stream = SHCreateMemStream(NULL, 0);
    WICColor colors[4];
    WICRect first = {0, 0, 1, 1}, last = {0, 16383, 1, 1};
    UINT count, i;
    BYTE sample, guard[3];
    HRESULT hr;
    int ok = 0;

    printf("palette%u ", replacement);
    EXPECT(stream);
    CHECK(IWICImagingFactory_CreatePalette(factory, &palette));
    EXPECT(replace_stream(stream, replacement));
    CHECK(IWICImagingFactory_CreateDecoderFromStream(factory, stream, NULL, WICDecodeMetadataCacheOnDemand, &decoder));
    CHECK(IWICBitmapDecoder_GetFrame(decoder, 0, &frame));
    CHECK(IWICBitmapFrameDecode_CopyPalette(frame, palette));
    CHECK(IWICPalette_GetColors(palette, 4, colors, &count));
    EXPECT(count == (replacement == 19 ? 3 : 4));
    CHECK(IWICBitmapFrameDecode_CopyPixels(frame, &first, 1, 1, &sample));
    printf("fresh=%u/%08lx ", sample >> 6, (ULONG)colors[sample >> 6]);
    EXPECT((sample >> 6) == (replacement <= 16 ? 3 : 0));
    EXPECT(colors[sample >> 6] == (replacement == 17 ? 0x0000ff00 : 0xff00ff00));
    DROP(frame); frame = NULL;
    DROP(decoder); decoder = NULL;

    EXPECT(replace_stream(stream, original));
    CHECK(IWICImagingFactory_CreateDecoderFromStream(factory, stream, NULL, WICDecodeMetadataCacheOnDemand, &decoder));
    CHECK(IWICBitmapDecoder_GetFrame(decoder, 0, &frame));
    /* 隔行图跳出缓存。顺序图只读第一行，让第二次请求正好落在旧读头上。 */
    CHECK(IWICBitmapFrameDecode_CopyPixels(frame, original == 8 ? &last : &first, 1, 1, &sample));
    EXPECT(replace_stream(stream, replacement));
    for (i = 0; i < 2; ++i)
    {
        WICRect point = first;
        if (original == 12 && replacement != 18) point.Y = i;
        memset(guard, 0xa5, sizeof(guard));
        hr = IWICBitmapFrameDecode_CopyPixels(frame, &point, 1, 1, guard + 1);
        CHECK(IWICBitmapFrameDecode_CopyPalette(frame, palette));
        CHECK(IWICPalette_GetColors(palette, 4, colors, &count));
        EXPECT(count == 4);
        printf("read=%08lx ", hr);
        if (SUCCEEDED(hr)) printf("pixel=%u/%08lx ", guard[1] >> 6, (ULONG)colors[guard[1] >> 6]);
        EXPECT(guard[0] == 0xa5 && guard[2] == 0xa5);
        if (replacement == 18) EXPECT(SUCCEEDED(hr) && !(guard[1] >> 6));
        else EXPECT(FAILED(hr) && guard[1] == 0xa5);
        EXPECT(colors[0] == 0xff00ff00 && colors[3] == 0xff03fc27);
    }
    EXPECT(replace_stream(stream, original));
    CHECK(IWICBitmapFrameDecode_CopyPixels(frame, &first, 1, 1, &sample));
    EXPECT(!(sample >> 6));
    puts("restore=ok");
    ok = 1;
end:
    DROP(frame); DROP(decoder); DROP(palette); DROP(stream);
    return ok;
}

static int probe(IWICImagingFactory *factory, UINT id, UINT width, UINT height, UINT bits, const GUID *expected, BOOL cut)
{
    HRSRC resource = FindResourceA(NULL, MAKEINTRESOURCEA(id), RT_RCDATA);
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IStream *stream = NULL;
    GUID format;
    UINT w, h, i, length;
    DWORD start = GetTickCount();
    int ok = 0;
    UINT pixel = (bits + 7) / 8;
    UINT edge = height == 23 ? 7 : (16u * 1024 * 1024) / ((width * bits + 7) / 8) - 1;
    WICRect boxes[] = {
        {0, 0, 17, 9}, {3, 9, 19, 7}, {1, edge, 9, 2},
        {width - 13, height - 11, 13, 11},
        {width - 1, height - 1, 1, 1}, {5, 1, 7, height - 1},
        {0, 2, width, 13}, {1, 1, width - 2, height > 1024 ? 1024 : 20},
        {0, 0, width, height}
    };
    BOOL sequential = id >= 11;
    printf("%s%u%s ", sequential ? "rows" : "adam", id, cut ? "-cut" : "");
    EXPECT(resource);
    length = SizeofResource(NULL, resource);
    EXPECT(length);
    stream = SHCreateMemStream(LockResource(LoadResource(NULL, resource)), cut ? length / 2 : length);
    EXPECT(stream);
    CHECK(IWICImagingFactory_CreateDecoderFromStream(factory, stream, NULL, WICDecodeMetadataCacheOnDemand, &decoder));
    CHECK(IWICBitmapDecoder_GetFrame(decoder, 0, &frame));
    CHECK(IWICBitmapFrameDecode_GetSize(frame, &w, &h));
    EXPECT(w == width && h == height);
    CHECK(IWICBitmapFrameDecode_GetPixelFormat(frame, &format));
    EXPECT(IsEqualGUID(&format, expected));
    if (cut)
    {
        BYTE guard[10];
        memset(guard, 0xa5, sizeof(guard));
        for (i = 0; i < 2; ++i)
        {
            EXPECT(FAILED(IWICBitmapFrameDecode_CopyPixels(frame, &boxes[4], pixel, pixel, guard + 1)));
            EXPECT(guard[0] == 0xa5 && guard[pixel + 1] == 0xa5);
        }
        puts("failed=2 guards=ok");
    }
    else
    {
        UINT count = 0;
        for (i = 0; i < ARRAYSIZE(boxes); ++i)
        {
            EXPECT(rectangle(frame, boxes[i], bits, i + 1 == ARRAYSIZE(boxes)));
            ++count;
            /* 穷举末 37 列的起点和终点。隔行图用缓存里的倒数两行，
             * 顺序图从第 16 行开始每次往下读两行，不为每个区间重新解整张图。 */
            if (bits < 8 && i == (sequential ? 1 : 4))
            {
                UINT left, right, top = sequential ? 16 : height - 2;
                for (left = width - 37; left < width; ++left)
                    for (right = left + 1; right <= width; ++right)
                    {
                        WICRect r = {left, top, right - left, 2};
                        EXPECT(rectangle(frame, r, bits, FALSE));
                        if (sequential) top += 2;
                        ++count;
                    }
            }
        }
        if (id == 7) EXPECT(replace_image(stream, frame));
        printf("%ux%u rects=%u ms=%lu\n", w, h, count, GetTickCount() - start);
    }
    ok = 1;
end:
    DROP(frame); DROP(decoder); DROP(stream);
    return ok;
}

/* PNG Adam7 和 WIC CopyPixels：改变取图方向和矩形尺寸，逐点核同一帧。
 * 本地另测 SHCreateMemStream 的读头。每次取图前归零，返回后若读头到了
 * 压缩数据后半段，记一次远读。Windows 不保证解码器的缓存策略。 */
static int sweep(IWICBitmapFrameDecode *frame, IStream *stream, UINT length, UINT bits,
                 const char *name, WICRect r, int dx, int dy, UINT n, UINT limit, BOOL check)
{
    LARGE_INTEGER zero = {0}, start, stop, freq;
    ULARGE_INTEGER pos;
    UINT i, reads = 0;

    EXPECT(QueryPerformanceFrequency(&freq) && QueryPerformanceCounter(&start));
    for (i = 0; i < n; ++i)
    {
        CHECK(IStream_Seek(stream, zero, STREAM_SEEK_SET, NULL));
        EXPECT(rectangle(frame, r, bits, FALSE));
        CHECK(IStream_Seek(stream, zero, STREAM_SEEK_CUR, &pos));
        if (pos.QuadPart > length / 2) ++reads;
        r.X += dx;
        r.Y += dy;
    }
    EXPECT(QueryPerformanceCounter(&stop));
    printf("%u %s reads=%u/%u ms=%.2f\n", bits, name, reads, n,
           1000.0 * (stop.QuadPart - start.QuadPart) / freq.QuadPart);
    EXPECT(!check || (reads && reads <= limit));
    return 1;
end:
    return 0;
}

static int pan(IWICImagingFactory *factory, UINT id, UINT bits, BOOL check)
{
    HRSRC resource = FindResourceA(NULL, MAKEINTRESOURCEA(id), RT_RCDATA);
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IStream *stream = NULL;
    UINT w, h, length, lines;
    int ok = 0;

    EXPECT(resource);
    length = SizeofResource(NULL, resource);
    EXPECT(length);
    stream = SHCreateMemStream(LockResource(LoadResource(NULL, resource)), length);
    EXPECT(stream);
    CHECK(IWICImagingFactory_CreateDecoderFromStream(factory, stream, NULL, WICDecodeMetadataCacheOnDemand, &decoder));
    CHECK(IWICBitmapDecoder_GetFrame(decoder, 0, &frame));
    CHECK(IWICBitmapFrameDecode_GetSize(frame, &w, &h));
    lines = (16u * 1024 * 1024) / ((w * bits + 7) / 8);
    /* 先倒读一段，再从图顶正读，越过一条整行缓存，再往回走。
     * 两端保留空列，查位偏移和行距。整高窄条分别从左、右和中间开始。 */
    EXPECT(sweep(frame, stream, length, bits, "up", (WICRect){3, h / 2, w - 5, 3}, 0, -3, 8, 2, check));
    EXPECT(sweep(frame, stream, length, bits, "down", (WICRect){1, 0, 79, 11}, 0, 11, 8, 1, check));
    EXPECT(sweep(frame, stream, length, bits, "cross", (WICRect){0, lines - 3, 17, 7}, 0, -5, 6, 2, check));
    EXPECT(sweep(frame, stream, length, bits, "right", (WICRect){5, 0, 7, h}, 1, 0, 8, 1, check));
    EXPECT(sweep(frame, stream, length, bits, "left", (WICRect){w - 7, 0, 7, h}, -1, 0, 8, 1, check));
    EXPECT(sweep(frame, stream, length, bits, "middle", (WICRect){w / 2, 1, 7, h - 2}, -1, 0, 8, 2, check));
    /* 同一列的请求向下或向右越界，不能只比较起点。 */
    EXPECT(sweep(frame, stream, length, bits, "bottom", (WICRect){w / 2 - 2, 2, 3, h - 2}, 0, 0, 2, 1, check));
    EXPECT(sweep(frame, stream, length, bits, "wide", (WICRect){w / 2 - 2, 2, w / 4, h - 2}, 0, 0, 1, 1, check));
    if (check && bits == 2)
    {
        /* 16384 行，每行 1024 字节。起点不对齐，4096 列恰好放下，
         * 多一列只能直接拼。再取一次小块，不能命中上一块已撤下的像素。 */
        WICRect exact = {3, 0, 4096, h}, over = {3, 0, 4097, h}, small = {6, 1, 19, 3};
        ULARGE_INTEGER half;
        BYTE guard[17];
        UINT i;

        EXPECT(sweep(frame, stream, length, bits, "exact", exact, 0, 0, 2, 1, check));
        EXPECT(rectangle(frame, over, bits, FALSE));
        EXPECT(sweep(frame, stream, length, bits, "again", small, 0, 0, 2, 1, check));
        /* 先有一块完整缓存，再让另一块读到一半失败。不能交出半张图。 */
        half.QuadPart = length / 2;
        CHECK(IStream_SetSize(stream, half));
        small.Y = h - small.Height;
        memset(guard, 0xa5, sizeof(guard));
        for (i = 0; i < 2; ++i)
            EXPECT(FAILED(IWICBitmapFrameDecode_CopyPixels(frame, &small, 5, 15, guard + 1)));
        for (i = 0; i < sizeof(guard); ++i) EXPECT(guard[i] == 0xa5);
        puts("band cut=2 guards=ok");
    }
    ok = 1;
end:
    DROP(frame); DROP(decoder); DROP(stream);
    return ok;
}

int main(int argc, char **argv)
{
    IWICImagingFactory *factory = NULL;
    int passed = 0;
    if (FAILED(CoInitialize(NULL))) return 2;
    CHECK(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
            &IID_IWICImagingFactory, (void **)&factory));
    if (argc == 2 && (!strcmp(argv[1], "--pan") || !strcmp(argv[1], "--check-pan")))
    {
        BOOL check = !strcmp(argv[1], "--check-pan");
        passed += pan(factory, 2, 24, check);
        passed += pan(factory, 3, 64, check);
        passed += pan(factory, 7, 1, check);
        passed += pan(factory, 8, 2, check);
        passed += pan(factory, 9, 4, check);
        DROP(factory);
        CoUninitialize();
        printf("pan=%d/5\n", passed);
        return passed != 5;
    }
    passed += probe(factory, 1, 37, 23, 24, &GUID_WICPixelFormat24bppBGR, FALSE);
    passed += probe(factory, 2, 8193, 5505, 24, &GUID_WICPixelFormat24bppBGR, FALSE);
    passed += probe(factory, 3, 4097, 4097, 64, &GUID_WICPixelFormat64bppRGBA, FALSE);
    passed += probe(factory, 2, 8193, 5505, 24, &GUID_WICPixelFormat24bppBGR, TRUE);
    passed += probe(factory, 4, 37, 23, 1, &GUID_WICPixelFormat1bppIndexed, FALSE);
    passed += probe(factory, 5, 37, 23, 2, &GUID_WICPixelFormat2bppGray, FALSE);
    passed += probe(factory, 6, 37, 23, 4, &GUID_WICPixelFormat4bppIndexed, FALSE);
    passed += probe(factory, 7, 65537, 16384, 1, &GUID_WICPixelFormatBlackWhite, FALSE);
    passed += probe(factory, 8, 32769, 16384, 2, &GUID_WICPixelFormat2bppIndexed, FALSE);
    passed += probe(factory, 9, 16385, 16384, 4, &GUID_WICPixelFormat4bppGray, FALSE);
    passed += probe(factory, 8, 32769, 16384, 2, &GUID_WICPixelFormat2bppIndexed, TRUE);
    passed += probe(factory, 11, 65537, 16384, 1, &GUID_WICPixelFormatBlackWhite, FALSE);
    passed += probe(factory, 12, 32769, 16384, 2, &GUID_WICPixelFormat2bppIndexed, FALSE);
    passed += probe(factory, 13, 16385, 16384, 4, &GUID_WICPixelFormat4bppGray, FALSE);
    passed += probe(factory, 14, 32768, 16384, 2, &GUID_WICPixelFormat2bppGray, FALSE);
    passed += probe(factory, 12, 32769, 16384, 2, &GUID_WICPixelFormat2bppIndexed, TRUE);
    passed += palette_change(factory, 8, 15);
    passed += palette_change(factory, 12, 16);
    passed += palette_change(factory, 12, 17);
    passed += palette_change(factory, 12, 18);
    passed += palette_change(factory, 12, 19);
end:
    DROP(factory);
    CoUninitialize();
    printf("passed=%d/21\n", passed);
    return passed != 21;
}
