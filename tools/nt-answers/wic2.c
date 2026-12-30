/* SPDX-License-Identifier: MIT
 * 依照 wic.c 的编法，把文件名换成 wic2。默认问颜色、行距和首字节；
 * bench 量四条常用路，all 对每对答能转的格式真取一遍像素。 */
#define main wic_first
#include "wic.c"
#undef main

static int bench(const char *name, const GUID *src, const GUID *dst, UINT bytes)
{
    const UINT side = 4096, size = side * side * 4;
    IWICBitmap *b = NULL;
    IWICFormatConverter *c = NULL;
    BYTE *p = malloc(size);
    LARGE_INTEGER a, z, freq;
    UINT i, j;
    double times[7], t;
    HRESULT hr;
    if (!p) return 1;
    for (i = 0; i < size; i += 4) {
        p[i] = 13; p[i+1] = 41; p[i+2] = 83; p[i+3] = 96 + (i >> 2) % 160;
    }
    hr = IWICImagingFactory_CreateBitmapFromMemory(make, side, side, src, side * bytes, size, p, &b);
    if (SUCCEEDED(hr)) hr = IWICImagingFactory_CreateFormatConverter(make, &c);
    if (SUCCEEDED(hr)) hr = IWICFormatConverter_Initialize(c, (IWICBitmapSource *)b, dst, 0, NULL, 0, 0);
    QueryPerformanceFrequency(&freq);
    for (i = 0; i < 8 && SUCCEEDED(hr); i++) {
        QueryPerformanceCounter(&a);
        hr = IWICFormatConverter_CopyPixels(c, NULL, side * 4, size, p);
        QueryPerformanceCounter(&z);
        if (!i) continue;
        t = 1000.0 * (z.QuadPart - a.QuadPart) / freq.QuadPart;
        for (j = i-1; j && times[j-1] > t; j--) times[j] = times[j-1];
        times[j] = t;
    }
    if (SUCCEEDED(hr)) printf("%s %.3f ms %02x%02x%02x%02x\n", name, times[3], p[0], p[1], p[2], p[3]);
    else printf("%s hr=%lx\n", name, hr);
    if (c) IWICFormatConverter_Release(c);
    if (b) IWICBitmap_Release(b);
    free(p);
    return FAILED(hr);
}

/* 工厂没有登记 DCT 系数和 DontCare。用程序自己提供的源问原样复制。 */
struct raw_source {
    IWICBitmapSource iface;
    const GUID *format;
    BYTE *data;
};
static HRESULT WINAPI raw_query(IWICBitmapSource *b, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualGUID(id,&IID_IUnknown) && !IsEqualGUID(id,&IID_IWICBitmapSource)) return E_NOINTERFACE;
    *out = b;
    return S_OK;
}
static ULONG WINAPI raw_ref(IWICBitmapSource *b) { return 1; }
static HRESULT WINAPI raw_size(IWICBitmapSource *b, UINT *w, UINT *h) { *w = 8; *h = 2; return S_OK; }
static HRESULT WINAPI raw_format(IWICBitmapSource *b, GUID *id)
{
    *id = *((struct raw_source *)b)->format;
    return S_OK;
}
static HRESULT WINAPI raw_dpi(IWICBitmapSource *b, double *x, double *y) { *x = *y = 96; return S_OK; }
static HRESULT WINAPI raw_palette(IWICBitmapSource *b, IWICPalette *p) { return WINCODEC_ERR_PALETTEUNAVAILABLE; }
static HRESULT WINAPI raw_copy(IWICBitmapSource *b, const WICRect *r, UINT stride, UINT size, BYTE *out)
{
    BYTE *p = ((struct raw_source *)b)->data;
    if (r && (r->X || r->Y || r->Width != 8 || r->Height != 2)) return E_INVALIDARG;
    if (stride < 16 || stride > size || size - stride < 16) return E_INVALIDARG;
    memcpy(out, p, 16);
    memcpy(out + stride, p + 160, 16);
    return S_OK;
}
static IWICBitmapSourceVtbl raw_vtbl = {raw_query,raw_ref,raw_ref,raw_size,raw_format,raw_dpi,raw_palette,raw_copy};

/* Learn「Native Image Format Metadata Queries」：直接给各读器一块数据，答每项的类型和值。 */
static int read_block(const char *name, const CLSID *id, const BYTE *data, UINT size)
{
    IWICMetadataReader *r = NULL;
    IWICPersistStream *persist = NULL;
    IStream *s = SHCreateMemStream(data, size);
    UINT i, n = 0;
    HRESULT hr = CoCreateInstance(id, NULL, CLSCTX_INPROC_SERVER, &IID_IWICMetadataReader, (void **)&r);
    if (SUCCEEDED(hr)) hr = IWICMetadataReader_QueryInterface(r, &IID_IWICPersistStream, (void **)&persist);
    if (SUCCEEDED(hr)) hr = IWICPersistStream_LoadEx(persist, s, NULL, 0);
    if (SUCCEEDED(hr)) hr = IWICMetadataReader_GetCount(r, &n);
    printf("Wic2/meta_%s\t%lx n=%u", name, hr, n);
    for (i = 0; i < n; i++) {
        PROPVARIANT key = {0}, v = {0}, schema = {0};
        hr = IWICMetadataReader_GetValueByIndex(r, i, &schema, &key, &v);
        if (SUCCEEDED(hr)) {
            if (schema.vt == VT_LPWSTR) printf(" [%ls]",schema.pwszVal);
            if (key.vt == VT_LPWSTR) printf(" %ls",key.pwszVal);
            else if (key.vt == VT_LPSTR) printf(" %s",key.pszVal);
            else printf(" %x",key.uiVal);
            printf("=%u/",v.vt);
            if (v.vt == VT_LPWSTR) printf("%ls",v.pwszVal);
            else if (v.vt == VT_LPSTR) printf("%s",v.pszVal);
            else if (v.vt == (VT_VECTOR|VT_UI1)) printf("%lu",v.caub.cElems);
            else if (v.vt == VT_UI1) printf("%u",v.bVal);
            else if (v.vt == VT_UI2 || v.vt == VT_BOOL) printf("%u",v.uiVal);
        }
        PropVariantClear(&schema);
        PropVariantClear(&key);
        PropVariantClear(&v);
        if (FAILED(hr)) break;
    }
    puts("");
    if (s) IStream_Release(s);
    if (r) IWICMetadataReader_Release(r);
    if (persist) IWICPersistStream_Release(persist);
    return FAILED(hr) || !n;
}

/* wic.c 的 info 里只有名称，没有这四种像素格式的掩码和数值类型。 */
static void more_formats(void)
{
    static const WCHAR *const ids[] = {
        L"{4c9c9f45-1d89-4e31-9bc7-69343a0dca69}", L"{a884022a-af13-4c16-b746-619bf618b878}",
        L"{a5022b24-7109-443b-9948-25b6ed8f39fd}", L"{837d6738-208a-43e0-8995-79ab74407402}"
    };
    UINT i;
    for (i = 0; i < 4; i++) {
        GUID id;
        IWICComponentInfo *c = NULL;
        IWICPixelFormatInfo2 *p = NULL;
        UINT bits = 0, channels = 0, j, k, n = 0;
        WICPixelFormatNumericRepresentation numeric = 0;
        BOOL alpha = FALSE;
        BYTE mask[16];
        HRESULT hr = CLSIDFromString((WCHAR *)ids[i], &id);
        if (SUCCEEDED(hr)) hr = IWICImagingFactory_CreateComponentInfo(make, &id, &c);
        if (SUCCEEDED(hr)) hr = IWICComponentInfo_QueryInterface(c, &IID_IWICPixelFormatInfo2, (void **)&p);
        printf("Wic2/format_%s\t%lx", text(&id), hr);
        if (p) {
            IWICPixelFormatInfo2_GetBitsPerPixel(p, &bits);
            IWICPixelFormatInfo2_GetChannelCount(p, &channels);
            IWICPixelFormatInfo2_GetNumericRepresentation(p, &numeric);
            IWICPixelFormatInfo2_SupportsTransparency(p, &alpha);
            printf(" %u %u %u %d", bits, channels, numeric, alpha);
            for (j = 0; j < channels; j++) {
                hr = IWICPixelFormatInfo2_GetChannelMask(p, j, sizeof mask, mask, &n);
                printf(" %lx/", hr);
                if (SUCCEEDED(hr)) for (k = 0; k < n && k < sizeof mask; k++) printf("%02x", mask[k]);
            }
            IWICPixelFormatInfo2_Release(p);
        }
        if (c) IWICComponentInfo_Release(c);
        puts("");
    }
}

/* wic.c reader_* 有偏移。把签名也交给工厂，检查它能否找到正文。 */
static int container_block(const char *name, const GUID *container, const GUID *format, const BYTE *data, UINT size)
{
    IWICComponentFactory *f = NULL;
    IWICMetadataReader *r = NULL;
    IStream *s = SHCreateMemStream(data, size);
    GUID got = {0};
    UINT n = 0;
    HRESULT hr = IWICImagingFactory_QueryInterface(make, &IID_IWICComponentFactory, (void **)&f);
    if (SUCCEEDED(hr)) hr = IWICComponentFactory_CreateMetadataReaderFromContainer(f, container, NULL,
                    WICMetadataCreationFailUnknown, s, &r);
    if (SUCCEEDED(hr)) hr = IWICMetadataReader_GetMetadataFormat(r, &got);
    if (SUCCEEDED(hr)) hr = IWICMetadataReader_GetCount(r, &n);
    printf("Wic2/container_%s\t%lx same=%d n=%u\n", name, hr, IsEqualGUID(&got,format), n);
    if (s) IStream_Release(s);
    if (r) IWICMetadataReader_Release(r);
    if (f) IWICComponentFactory_Release(f);
    return FAILED(hr) || !n || !IsEqualGUID(&got,format);
}

static int blocks(void)
{
    int bad = 0;
#define BLOCK(n, s) bad += read_block(#n, &CLSID_WIC##n##MetadataReader, (const BYTE *)(s), sizeof(s)-1)
    BLOCK(Ifd, "\1\0\x12\x01\3\0\1\0\0\0\6\0\0\0\0\0\0\0");
    BLOCK(Exif, "\1\0\x27\x88\3\0\1\0\0\0\144\0\0\0\0\0\0\0");
    BLOCK(Gps, "\1\0\1\0\2\0\2\0\0\0N\0\0\0\0\0\0\0");
    BLOCK(PngText, "\0\0\0\7tEXtNote\0ok\x69\x46\x1d\x50");
    BLOCK(LSD, "GIF89a\2\0\3\0\0\0\0");
    BLOCK(IMD, "\0\0\0\0\2\0\3\0\0");
    BLOCK(GCE, "\1\7\0\5");
    BLOCK(APE, "\x21\xff\x0b" "EXAMPLE0001\3\1\2\3\0");
    BLOCK(GifComment, "\x21\xfe\2ok\0");
    BLOCK(XMP, "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>"
          "<rdf:Description xmlns:xmp='http://ns.adobe.com/xap/1.0/' xmp:CreatorTool='Brush'>"
          "<xmp:Label>Blue &amp; Red</xmp:Label></rdf:Description></rdf:RDF>");
    {
        BYTE app1[] = "\xff\xe1\0\0http://ns.adobe.com/xap/1.0/\0"
                "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>"
                "<rdf:Description xmlns:xmp='http://ns.adobe.com/xap/1.0/' xmp:CreatorTool='Brush'/></rdf:RDF>";
        app1[2] = (sizeof app1 - 3) >> 8;
        app1[3] = (sizeof app1 - 3) & 255;
        bad += container_block("xmp", &GUID_ContainerFormatJpeg, &GUID_MetadataFormatXMP, app1, sizeof app1 - 1);
    }
#define CONTAINER(c, n, s) bad += container_block(#n, &GUID_ContainerFormat##c, &GUID_MetadataFormat##n, (const BYTE *)(s), sizeof(s)-1)
    CONTAINER(Png, ChunktEXt, "\0\0\0\7tEXtNote\0ok\x69\x46\x1d\x50");
    CONTAINER(Gif, GCE, "\x21\xf9\4\1\7\0\5\0");
    CONTAINER(Gif, IMD, "\x2c\0\0\0\0\2\0\3\0\0");
    return bad;
}

/* wic.c 里 80 种互转，另有十种只回到自己；四种连位图都建不了。
 * 对能建的每一种给两行不同的像素，检查最后一行边界和行尾填充。 */
static UINT depth(size_t i)
{
    if (!strcmp(formats[i].name, "DontCare")) return 16;
    return !strcmp(formats[i].name, "BlackWhite") ? 1 : atoi(formats[i].name);
}

/* full 在 all 的基础上给足最后一整行，另查有效数据后的哨兵。
 * 默认问法保留原题的短缓冲区，区分 88982f8c 和不支持转换。 */
static int matrix(int all, int full)
{
    BYTE seed[2*160], out[2*160+1];
    size_t i, j, k;
    unsigned tested = 0, bad = 0, skipped = 0;
    IWICPalette *pal = NULL;
    if (FAILED(IWICImagingFactory_CreatePalette(make, &pal))) return 1;
    if (FAILED(IWICPalette_InitializePredefined(pal, WICBitmapPaletteTypeFixedHalftone256, TRUE))) {
        IWICPalette_Release(pal);
        return 1;
    }
    for (i = 0; i < FORMATS; i++) {
        IWICBitmap *b = NULL;
        struct raw_source raw = {{&raw_vtbl}, formats[i].id, seed};
        IWICBitmapSource *source;
        HRESULT hr;
        for (k = 0; k < sizeof seed; k++) seed[k] = (BYTE)(k * 17 + 3);
        if (IsEqualGUID(formats[i].id, &GUID_WICPixelFormat32bppBGRA)) memcpy(seed, colors, sizeof colors);
        hr = IWICImagingFactory_CreateBitmapFromMemory(make, 8, 2, formats[i].id, 160, sizeof seed, seed, &b);
        if (FAILED(hr)) {
            printf("Wic2/source_%s\t%lx\n", formats[i].name, hr);
            if (!all || (!strstr(formats[i].name, "Dct") && strcmp(formats[i].name, "DontCare"))) {
                skipped++;
                continue;
            }
        }
        source = b ? (IWICBitmapSource *)b : &raw.iface;
        if (strstr(formats[i].name,"Indexed") && FAILED(IWICBitmap_SetPalette(b, pal))) bad++;
        for (j = 0; j < FORMATS; j++) {
            IWICFormatConverter *c = NULL;
            BOOL can = FALSE;
            UINT row = depth(j), end = 160 + row, bytes = full ? 320 : end;
            if (!all && !IsEqualGUID(formats[i].id, &GUID_WICPixelFormat32bppBGRA)
                     && !IsEqualGUID(formats[j].id, &GUID_WICPixelFormat32bppBGRA)) continue;
            if (FAILED(IWICImagingFactory_CreateFormatConverter(make, &c))) { bad++; break; }
            hr = IWICFormatConverter_CanConvert(c, formats[i].id, formats[j].id, &can);
            if (SUCCEEDED(hr) && can) {
                tested++;
                memset(out, 0xa5, sizeof out);
                hr = IWICFormatConverter_Initialize(c, source, formats[j].id,
                        WICBitmapDitherTypeNone, strstr(formats[j].name,"Indexed") ? pal : NULL, 50, WICBitmapPaletteTypeCustom);
                if (SUCCEEDED(hr)) hr = IWICFormatConverter_CopyPixels(c, NULL, 160, bytes, out);
                if (!b && SUCCEEDED(hr) && (memcmp(seed, out, 16) || memcmp(seed+160, out+160, 16))) hr = E_FAIL;
                if (FAILED(hr) || out[row] != 0xa5 || out[end] != 0xa5 || out[bytes] != 0xa5) bad++;
                if (!all || FAILED(hr) || out[row] != 0xa5 || out[end] != 0xa5 || out[bytes] != 0xa5) {
                    printf("Wic2/%s_%s\t%lx %02x,%02x ", formats[i].name, formats[j].name, hr, out[row], out[bytes]);
                    for (k = 0; k < row; k++) printf("%02x", out[k]);
                    puts("");
                }
            }
            IWICFormatConverter_Release(c);
        }
        if (b) IWICBitmap_Release(b);
    }
    IWICPalette_Release(pal);
    printf("Wic2/matrix\ttested=%u bad=%u skipped=%u\n", tested, bad, skipped);
    return bad != 0;
}

int main(int argc, char **argv)
{
    int bad = 0;
    CoInitialize(NULL);
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory, (void **)&make))) return 1;
    if (argc > 1 && !strcmp(argv[1], "bench")) {
#define RUN(s,d,n) bad += bench(#s "->" #d, &GUID_WICPixelFormat##s, &GUID_WICPixelFormat##d, n)
        RUN(32bppBGRA,32bppPBGRA,4);
        RUN(32bppPBGRA,32bppBGRA,4);
        RUN(24bppBGR,32bppBGRA,3);
        RUN(8bppGray,32bppBGRA,1);
    } else if (argc > 1 && !strcmp(argv[1], "meta")) bad = blocks();
    else {
        if (argc == 1) {
            size_t i;
            more_formats();
            for (i = 0; i < FORMATS; i++) { printf("Wic2/forward/"); bitmap(i); }
            for (i = FORMATS; i; i--) { printf("Wic2/reverse/"); bitmap(i-1); }
        }
        bad = matrix(argc > 1, argc > 1 && !strcmp(argv[1], "full"));
        if (argc == 1) bad += blocks();
    }
    IWICImagingFactory_Release(make);
    CoUninitialize();
    return 0; /* 差几处已经印在上面，由比答案的来判；退出码只说跑完没有 */
}
