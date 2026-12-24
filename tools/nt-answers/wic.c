/* SPDX-License-Identifier: MIT
 * 图像组件（WIC）：系统里登记了哪些解码器、编码器、转换器、像素格式、元数据读写器，各自登记了什么（文档「WIC Registry Entries」）；
 * 每种像素格式的位图建不建得成、怎么描述自己，格式之间转不转得过去，几种图片存了再读回来对不对；GDI+ 读写图片。
 *   x86_64-w64-mingw32-gcc -O1 -o wic.exe wic.c -lole32 -loleaut32 -lwindowscodecs -lgdiplus -lshlwapi -ladvapi32 -lgdi32 -luuid
 * 参数给 reg 只答登记，给 info 只答每个组件怎么介绍自己，不给只答怎么用 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wincodec.h>
#include <wincodecsdk.h>
#include <shlwapi.h>

static const struct { const char *name; const GUID *id; } formats[] = {
#define P(n) { #n, &GUID_WICPixelFormat##n }
    P(112bpp6ChannelsAlpha),
    P(112bpp7Channels),
    P(128bpp7ChannelsAlpha),
    P(128bpp8Channels),
    P(128bppPRGBAFloat),
    P(128bppRGBAFixedPoint),
    P(128bppRGBAFloat),
    P(128bppRGBFixedPoint),
    P(128bppRGBFloat),
    P(144bpp8ChannelsAlpha),
    P(16bppBGR555),
    P(16bppBGR565),
    P(16bppBGRA5551),
    P(16bppCbCr),
    P(16bppCbQuantizedDctCoefficients),
    P(16bppCrQuantizedDctCoefficients),
    P(16bppGray),
    P(16bppGrayFixedPoint),
    P(16bppGrayHalf),
    P(16bppYQuantizedDctCoefficients),
    P(1bppIndexed),
    P(24bpp3Channels),
    P(24bppBGR),
    P(24bppRGB),
    P(2bppGray),
    P(2bppIndexed),
    P(32bpp3ChannelsAlpha),
    P(32bpp4Channels),
    P(32bppBGR),
    P(32bppBGR101010),
    P(32bppBGRA),
    P(32bppCMYK),
    P(32bppGrayFixedPoint),
    P(32bppGrayFloat),
    P(32bppPBGRA),
    P(32bppPRGBA),
    P(32bppR10G10B10A2),
    P(32bppR10G10B10A2HDR10),
    P(32bppRGB),
    P(32bppRGBA),
    P(32bppRGBA1010102),
    P(32bppRGBA1010102XR),
    P(32bppRGBE),
    P(40bpp4ChannelsAlpha),
    P(40bpp5Channels),
    P(40bppCMYKAlpha),
    P(48bpp3Channels),
    P(48bpp5ChannelsAlpha),
    P(48bpp6Channels),
    P(48bppBGR),
    P(48bppBGRFixedPoint),
    P(48bppRGB),
    P(48bppRGBFixedPoint),
    P(48bppRGBHalf),
    P(4bppGray),
    P(4bppIndexed),
    P(56bpp6ChannelsAlpha),
    P(56bpp7Channels),
    P(64bpp3ChannelsAlpha),
    P(64bpp4Channels),
    P(64bpp7ChannelsAlpha),
    P(64bpp8Channels),
    P(64bppBGRA),
    P(64bppBGRAFixedPoint),
    P(64bppCMYK),
    P(64bppPBGRA),
    P(64bppPRGBA),
    P(64bppPRGBAHalf),
    P(64bppRGB),
    P(64bppRGBA),
    P(64bppRGBAFixedPoint),
    P(64bppRGBAHalf),
    P(64bppRGBFixedPoint),
    P(64bppRGBHalf),
    P(72bpp8ChannelsAlpha),
    P(80bpp4ChannelsAlpha),
    P(80bpp5Channels),
    P(80bppCMYKAlpha),
    P(8bppAlpha),
    P(8bppCb),
    P(8bppCr),
    P(8bppGray),
    P(8bppIndexed),
    P(8bppY),
    P(96bpp5ChannelsAlpha),
    P(96bpp6Channels),
    P(96bppRGBFixedPoint),
    P(96bppRGBFloat),
    P(BlackWhite),
    P(DontCare)
};
#define FORMATS (sizeof formats / sizeof *formats)
static const struct { const char *name; const GUID *id; } groups[] = {
    { "decoder", &CATID_WICBitmapDecoders }, { "encoder", &CATID_WICBitmapEncoders }, { "converter", &CATID_WICFormatConverters },
    { "reader", &CATID_WICMetadataReader }, { "writer", &CATID_WICMetadataWriter }, { "pixel", &CATID_WICPixelFormats } };

static const char *text(const GUID *g)
{
    static char ring[8][48]; static int at; char *s = ring[at++ & 7];
    snprintf(s, 48, "{%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x}", g->Data1, g->Data2, g->Data3, g->Data4[0], g->Data4[1],
             g->Data4[2], g->Data4[3], g->Data4[4], g->Data4[5], g->Data4[6], g->Data4[7]);
    return s;
}
static const char *format(const GUID *g)
{
    size_t i; for (i = 0; i < FORMATS; i++) if (IsEqualGUID(g, formats[i].id)) return formats[i].name;
    return text(g);
}

/* 一把键：它的值，再一把把子键 */
static void key(const char *label, HKEY root, const char *path)
{
    HKEY k; char name[260], sub[600], to[600]; BYTE data[4096]; DWORD i, n, size, type, j;
    if (RegOpenKeyExA(root, path, 0, KEY_READ, &k)) { printf("Reg/%s\tnone\n", label); return; }
    printf("Reg/%s\t", label);
    for (i = 0; n = sizeof name, size = sizeof data, RegEnumValueA(k, i, name, &n, NULL, &type, data, &size) == 0; i++) {
        printf("%s%s=", i ? "|" : "", name);
        if (type == REG_SZ || type == REG_EXPAND_SZ || type == REG_MULTI_SZ) {
            printf("%s", type == REG_SZ ? "" : type == REG_EXPAND_SZ ? "expand:" : "multi:");
            for (j = 0; j < size; j++) if (data[j]) putchar(data[j] == '\t' ? ' ' : data[j]); else if (j + 1 < size && data[j + 1]) putchar(';');
        } else if (type == REG_DWORD) printf("dword:%lx", *(DWORD *)data);
        else { printf("hex%lu:", type); for (j = 0; j < size; j++) printf("%02x", data[j]); }
    }
    printf("\n");
    for (i = 0; n = sizeof name, RegEnumKeyExA(k, i, name, &n, NULL, NULL, NULL, NULL) == 0; i++) {
        snprintf(sub, sizeof sub, "%s\\%s", path, name); snprintf(to, sizeof to, "%s/%s", label, name); key(to, root, sub);
    }
    RegCloseKey(k);
}
static void registered(void)
{
    char path[200], name[80], sub[200], label[120]; size_t g; DWORD i, n; HKEY k;
    for (g = 0; g < 6; g++) {
        snprintf(path, sizeof path, "CLSID\\%s\\Instance", text(groups[g].id));
        if (RegOpenKeyExA(HKEY_CLASSES_ROOT, path, 0, KEY_READ, &k)) { printf("Reg/%s\tnone\n", groups[g].name); continue; }
        for (i = 0; n = sizeof name, RegEnumKeyExA(k, i, name, &n, NULL, NULL, NULL, NULL) == 0; i++) {
            snprintf(label, sizeof label, "%s/instance/%s", groups[g].name, name); key(label, k, name);
            snprintf(sub, sizeof sub, "CLSID\\%s", name); snprintf(label, sizeof label, "%s/%s", groups[g].name, name); key(label, HKEY_CLASSES_ROOT, sub);
        }
        RegCloseKey(k);
    }
}

static IWICImagingFactory *make;
static void describe(size_t i)
{
    IWICComponentInfo *c = NULL; IWICPixelFormatInfo2 *p = NULL; UINT bits = 0, channels = 0, m, got; WICPixelFormatNumericRepresentation r = 0; BOOL clear = 9; WCHAR name[80] = L""; UINT n = 0; WICComponentType t = 0;
    HRESULT hr = IWICImagingFactory_CreateComponentInfo(make, formats[i].id, &c), hr2 = 0;
    printf("Wic/format_%s\t%lx", formats[i].name, hr);
    if (c) hr2 = IWICComponentInfo_QueryInterface(c, &IID_IWICPixelFormatInfo2, (void **)&p);
    if (p) {
        BYTE mask[32];
        IWICPixelFormatInfo2_GetComponentType(p, &t); IWICPixelFormatInfo2_GetBitsPerPixel(p, &bits); IWICPixelFormatInfo2_GetChannelCount(p, &channels);
        IWICPixelFormatInfo2_GetNumericRepresentation(p, &r); IWICPixelFormatInfo2_SupportsTransparency(p, &clear); IWICPixelFormatInfo2_GetFriendlyName(p, 80, name, &n);
        printf(" type=%x bits=%u channels=%u numeric=%d clear=%d name=%ls masks=", t, bits, channels, r, clear, name);
        for (m = 0; m < channels && m < 10; m++) { UINT b; got = 0; hr = IWICPixelFormatInfo2_GetChannelMask(p, m, 32, mask, &got); if (hr) { printf("[%lx]", hr); break; } printf("%s", m ? "," : ""); for (b = 0; b < got; b++) printf("%02x", mask[b]); }
        IWICPixelFormatInfo2_Release(p);
    } else if (c) printf(" noinfo=%lx", hr2);
    if (c) IWICComponentInfo_Release(c);
    printf("\n");
}
static void bitmap(size_t i)
{
    IWICBitmap *b = NULL; IWICBitmapLock *l = NULL; WICRect all = {0, 0, 5, 3}; UINT stride = 0, size = 0, w = 0, h = 0; BYTE *at = NULL; GUID back = {0};
    HRESULT hr = IWICImagingFactory_CreateBitmap(make, 5, 3, formats[i].id, WICBitmapCacheOnLoad, &b), h2 = 0;
    printf("Wic/bitmap_%s\t%lx", formats[i].name, hr);
    if (b) {
        IWICBitmap_GetSize(b, &w, &h); IWICBitmap_GetPixelFormat(b, &back); h2 = IWICBitmap_Lock(b, &all, WICBitmapLockRead | WICBitmapLockWrite, &l);
        printf(" %ux%u same=%d lock=%lx", w, h, IsEqualGUID(&back, formats[i].id), h2);
        if (l) { IWICBitmapLock_GetStride(l, &stride); IWICBitmapLock_GetDataPointer(l, &size, &at); printf(" stride=%u size=%u first=%d", stride, size, size ? at[0] : -1); IWICBitmapLock_Release(l); }
        IWICBitmap_Release(b);
    }
    printf("\n");
}
/* 转得过去的格式：从一种出发，能到哪几种 */
static void converts(size_t i)
{
    size_t j; int n = 0; IWICFormatConverter *c = NULL; BOOL can;
    printf("Wic/converts_%s\t", formats[i].name);
    if (IWICImagingFactory_CreateFormatConverter(make, &c)) { printf("none\n"); return; }
    for (j = 0; j < FORMATS; j++) { can = 0; if (IWICFormatConverter_CanConvert(c, formats[i].id, formats[j].id, &can) == 0 && can) printf("%s%s", n++ ? " " : "", formats[j].name); }
    IWICFormatConverter_Release(c); printf("\n");
}

#define SAY(what, call) do { WCHAR w_[600] = L""; UINT n_ = 0; if ((call) == 0) printf(" %s=%ls", what, w_); } while (0)
static void pattern(ULONG length, const BYTE *p, const BYTE *m)
{
    ULONG i; for (i = 0; i < length; i++) printf("%02x", p[i]); printf("/"); for (i = 0; i < length; i++) printf("%02x", m[i]);
}
static void guids(const char *what, UINT n, const GUID *g)
{
    UINT i; printf(" %s=", what); for (i = 0; i < n && i < 100; i++) printf("%s%s", i ? "," : "", format(&g[i]));
}
/* 系统自带的组件，每一个怎么介绍自己（文档 IWICBitmapCodecInfo、IWICBitmapDecoderInfo、IWICFormatConverterInfo、IWICMetadataHandlerInfo） */
static void components(const char *kind, DWORD type)
{
    IEnumUnknown *all = NULL; IUnknown *one; HRESULT hr = IWICImagingFactory_CreateComponentEnumerator(make, type, WICComponentEnumerateDefault, &all); GUID g, room[100]; UINT n; ULONG got;
    int count = 0; if (!all) { printf("Wic/list_%s\t%lx\n", kind, hr); return; }
    while (IEnumUnknown_Next(all, 1, &one, &got) == 0 && got == 1) {
        IWICComponentInfo *c = NULL; IWICBitmapCodecInfo *b = NULL; IWICBitmapDecoderInfo *d = NULL; IWICFormatConverterInfo *f = NULL; IWICMetadataHandlerInfo *m = NULL; IWICMetadataReaderInfo *r = NULL; IWICMetadataWriterInfo *w = NULL; IUnknown *u = NULL; DWORD s = 0;
        count++; IUnknown_QueryInterface(one, &IID_IWICComponentInfo, (void **)&c); if (!c) { IUnknown_Release(one); continue; }
        memset(&g, 0, sizeof g); IWICComponentInfo_GetCLSID(c, &g); hr = CoCreateInstance(&g, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u); if (u) IUnknown_Release(u);
        printf("Wic/%s_%s\tclass=%lx", kind, text(&g), hr); IWICComponentInfo_GetSigningStatus(c, &s); printf(" signed=%lx", s);
        memset(&g, 0, sizeof g); IWICComponentInfo_GetVendorGUID(c, &g); printf(" vendor=%s", text(&g));
        SAY("name", IWICComponentInfo_GetFriendlyName(c, 600, w_, &n_)); SAY("author", IWICComponentInfo_GetAuthor(c, 600, w_, &n_)); SAY("version", IWICComponentInfo_GetVersion(c, 600, w_, &n_)); SAY("spec", IWICComponentInfo_GetSpecVersion(c, 600, w_, &n_));
        if (IUnknown_QueryInterface(one, &IID_IWICBitmapCodecInfo, (void **)&b) == 0) {
            BOOL v[4] = {9, 9, 9, 9}; memset(&g, 0, sizeof g); IWICBitmapCodecInfo_GetContainerFormat(b, &g); printf(" container=%s", text(&g));
            SAY("ext", IWICBitmapCodecInfo_GetFileExtensions(b, 600, w_, &n_)); SAY("mime", IWICBitmapCodecInfo_GetMimeTypes(b, 600, w_, &n_)); SAY("color", IWICBitmapCodecInfo_GetColorManagementVersion(b, 600, w_, &n_)); SAY("maker", IWICBitmapCodecInfo_GetDeviceManufacturer(b, 600, w_, &n_)); SAY("models", IWICBitmapCodecInfo_GetDeviceModels(b, 600, w_, &n_));
            IWICBitmapCodecInfo_DoesSupportAnimation(b, &v[0]); IWICBitmapCodecInfo_DoesSupportChromaKey(b, &v[1]); IWICBitmapCodecInfo_DoesSupportLossless(b, &v[2]); IWICBitmapCodecInfo_DoesSupportMultiframe(b, &v[3]); printf(" does=%d%d%d%d", v[0], v[1], v[2], v[3]);
            n = 0; IWICBitmapCodecInfo_GetPixelFormats(b, 100, room, &n); guids("formats", n, room); IWICBitmapCodecInfo_Release(b);
        }
        if (IUnknown_QueryInterface(one, &IID_IWICBitmapDecoderInfo, (void **)&d) == 0) {
            UINT k = 0, size = 0; WICBitmapPattern *p; IWICBitmapDecoderInfo_GetPatterns(d, 0, NULL, &k, &size); p = calloc(1, size + 1); k = 0; hr = IWICBitmapDecoderInfo_GetPatterns(d, size, p, &k, &size); printf(" patterns=");
            for (n = 0; hr == 0 && n < k; n++) { printf("%s%lld%s:", n ? "," : "", (long long)p[n].Position.QuadPart, p[n].EndOfStream ? "e" : ""); pattern(p[n].Length, p[n].Pattern, p[n].Mask); } free(p); IWICBitmapDecoderInfo_Release(d);
        }
        if (IUnknown_QueryInterface(one, &IID_IWICFormatConverterInfo, (void **)&f) == 0) { n = 0; IWICFormatConverterInfo_GetPixelFormats(f, 100, room, &n); guids("formats", n, room); IWICFormatConverterInfo_Release(f); }
        if (IUnknown_QueryInterface(one, &IID_IWICMetadataHandlerInfo, (void **)&m) == 0) {
            BOOL v[3] = {9, 9, 9}; UINT i; GUID boxes_[100]; memset(&g, 0, sizeof g); IWICMetadataHandlerInfo_GetMetadataFormat(m, &g); printf(" metadata=%s", text(&g)); IWICMetadataHandlerInfo_DoesRequireFullStream(m, &v[0]); IWICMetadataHandlerInfo_DoesSupportPadding(m, &v[1]); IWICMetadataHandlerInfo_DoesRequireFixedSize(m, &v[2]); printf(" does=%d%d%d", v[0], v[1], v[2]);
            n = 0; IWICMetadataHandlerInfo_GetContainerFormats(m, 100, boxes_, &n); guids("containers", n, boxes_);
            IUnknown_QueryInterface(one, &IID_IWICMetadataReaderInfo, (void **)&r); IUnknown_QueryInterface(one, &IID_IWICMetadataWriterInfo, (void **)&w);
            for (i = 0; i < n; i++) {
                if (r) { UINT k = 0, size = 0, j; WICMetadataPattern *p; IWICMetadataReaderInfo_GetPatterns(r, &boxes_[i], 0, NULL, &k, &size); p = calloc(1, size + 1); k = 0; hr = IWICMetadataReaderInfo_GetPatterns(r, &boxes_[i], size, p, &k, &size);
                    for (j = 0; hr == 0 && j < k; j++) { printf(" in%u=%lld:", i, (long long)p[j].Position.QuadPart); pattern(p[j].Length, p[j].Pattern, p[j].Mask); printf(":%lld", (long long)p[j].DataOffset.QuadPart); } free(p); }
                if (w) { BYTE h[600]; WICMetadataHeader *p = (void *)h; UINT size = 0, j; hr = IWICMetadataWriterInfo_GetHeader(w, &boxes_[i], sizeof h, p, &size); if (hr == 0) { printf(" out%u=%lld:", i, (long long)p->Position.QuadPart); for (j = 0; j < p->Length; j++) printf("%02x", p->Header[j]); printf(":%lld", (long long)p->DataOffset.QuadPart); } }
            }
            if (r) IWICMetadataReaderInfo_Release(r); if (w) IWICMetadataWriterInfo_Release(w); IWICMetadataHandlerInfo_Release(m);
        }
        printf("\n"); IWICComponentInfo_Release(c); IUnknown_Release(one);
    }
    printf("Wic/list_%s\t%d\n", kind, count); IEnumUnknown_Release(all);
}

static const struct { const char *name; const GUID *id; const GUID *decoder, *encoder; } boxes[] = {
    { "png", &GUID_ContainerFormatPng, &CLSID_WICPngDecoder, &CLSID_WICPngEncoder }, { "bmp", &GUID_ContainerFormatBmp, &CLSID_WICBmpDecoder, &CLSID_WICBmpEncoder },
    { "jpeg", &GUID_ContainerFormatJpeg, &CLSID_WICJpegDecoder, &CLSID_WICJpegEncoder }, { "gif", &GUID_ContainerFormatGif, &CLSID_WICGifDecoder, &CLSID_WICGifEncoder },
    { "tiff", &GUID_ContainerFormatTiff, &CLSID_WICTiffDecoder, &CLSID_WICTiffEncoder }, { "wmp", &GUID_ContainerFormatWmp, &CLSID_WICWmpDecoder, &CLSID_WICWmpEncoder },
    { "ico", &GUID_ContainerFormatIco, &CLSID_WICIcoDecoder, NULL }, { "dds", &GUID_ContainerFormatDds, &CLSID_WICDdsDecoder, NULL }, { "webp", &GUID_ContainerFormatWebp, &CLSID_WICWebpDecoder, NULL } };
static const char *box(const GUID *g) { size_t i; for (i = 0; i < sizeof boxes / sizeof *boxes; i++) if (IsEqualGUID(g, boxes[i].id)) return boxes[i].name; return text(g); }

static void codec(size_t i)
{
    IWICBitmapDecoder *d = NULL; IWICBitmapEncoder *e = NULL; IUnknown *u = NULL; GUID g = {0}; HRESULT hr;
    hr = IWICImagingFactory_CreateDecoder(make, boxes[i].id, NULL, &d); printf("Wic/decoder_%s\t%lx", boxes[i].name, hr);
    if (d) { IWICBitmapDecoder_GetContainerFormat(d, &g); printf(" container=%s", box(&g)); IWICBitmapDecoder_Release(d); }
    hr = CoCreateInstance(boxes[i].decoder, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u); printf(" class=%lx\n", hr); if (u) IUnknown_Release(u);
    if (!boxes[i].encoder) return;
    u = NULL; memset(&g, 0, sizeof g);
    hr = IWICImagingFactory_CreateEncoder(make, boxes[i].id, NULL, &e); printf("Wic/encoder_%s\t%lx", boxes[i].name, hr);
    if (e) { IWICBitmapEncoder_GetContainerFormat(e, &g); printf(" container=%s", box(&g)); IWICBitmapEncoder_Release(e); }
    hr = CoCreateInstance(boxes[i].encoder, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u); printf(" class=%lx\n", hr); if (u) IUnknown_Release(u);
}

static const DWORD colors[] = {0xFF000000, 0xFFFFFFFF, 0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFF804020, 0x80804020, 0x00000000};
/* 存成一种图片再读回来：先认得出是什么、几帧、多大、什么格式，再换成 32bppBGRA 看颜色 */
static void round_trip(size_t i, const char *want, const GUID *f)
{
    IStream *s = NULL; IWICBitmapEncoder *e = NULL; IWICBitmapFrameEncode *fe = NULL; IWICBitmapDecoder *d = NULL; IWICBitmapFrameDecode *fd = NULL; IWICBitmapSource *b = NULL; IWICBitmap *src = NULL; IWICFormatConverter *cv = NULL; IWICPalette *pal = NULL;
    GUID g = *f; DWORD in[64], out[64]; UINT x, frames = 0, w = 0, h = 0; HRESULT hr, h1, h2, h3, h4; LARGE_INTEGER zero = {{0, 0}}; double dx = 0, dy = 0; BYTE head[8] = {0}; ULONG got = 0;
    for (x = 0; x < 64; x++) in[x] = colors[x / 8]; memset(out, 0xAA, sizeof out);
    CreateStreamOnHGlobal(NULL, TRUE, &s); IWICImagingFactory_CreateBitmapFromMemory(make, 8, 8, &GUID_WICPixelFormat32bppBGRA, 32, 256, (BYTE *)in, &src);
    hr = IWICImagingFactory_CreateEncoder(make, boxes[i].id, NULL, &e); printf("Wic/save_%s_%s\t%lx", boxes[i].name, want, hr); if (!e) { printf("\n"); return; }
    h1 = IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache); h2 = IWICBitmapEncoder_CreateNewFrame(e, &fe, NULL); printf(" init=%lx frame=%lx", h1, h2);
    if (fe) {
        h1 = IWICBitmapFrameEncode_Initialize(fe, NULL); h2 = IWICBitmapFrameEncode_SetSize(fe, 8, 8); IWICBitmapFrameEncode_SetResolution(fe, 96, 96); h3 = IWICBitmapFrameEncode_SetPixelFormat(fe, &g);
        printf(" %lx,%lx,%lx format=%s", h1, h2, h3, format(&g));
        if (IsEqualGUID(&g, &GUID_WICPixelFormat8bppIndexed)) { IWICImagingFactory_CreatePalette(make, &pal); IWICPalette_InitializePredefined(pal, WICBitmapPaletteTypeFixedHalftone256, TRUE); IWICBitmapFrameEncode_SetPalette(fe, pal); }
        IWICImagingFactory_CreateFormatConverter(make, &cv); h1 = IWICFormatConverter_Initialize(cv, (IWICBitmapSource *)src, &g, WICBitmapDitherTypeNone, pal, 50, WICBitmapPaletteTypeCustom);
        h2 = IWICBitmapFrameEncode_WriteSource(fe, (IWICBitmapSource *)cv, NULL); h3 = IWICBitmapFrameEncode_Commit(fe); h4 = IWICBitmapEncoder_Commit(e); printf(" %lx,%lx,%lx,%lx", h1, h2, h3, h4);
        IWICFormatConverter_Release(cv); if (pal) IWICPalette_Release(pal); IWICBitmapFrameEncode_Release(fe);
    }
    IWICBitmapEncoder_Release(e); IStream_Seek(s, zero, STREAM_SEEK_SET, NULL); IStream_Read(s, head, 8, &got); IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    printf(" head=%02x%02x%02x%02x\n", head[0], head[1], head[2], head[3]);
    hr = IWICImagingFactory_CreateDecoderFromStream(make, s, NULL, WICDecodeMetadataCacheOnDemand, &d); printf("Wic/load_%s_%s\t%lx", boxes[i].name, want, hr);
    if (d) {
        memset(&g, 0, sizeof g); IWICBitmapDecoder_GetContainerFormat(d, &g); IWICBitmapDecoder_GetFrameCount(d, &frames); h1 = IWICBitmapDecoder_GetFrame(d, 0, &fd); printf(" %s frames=%u get=%lx", box(&g), frames, h1);
        if (fd) {
            IWICBitmapFrameDecode_GetSize(fd, &w, &h); IWICBitmapFrameDecode_GetPixelFormat(fd, &g); IWICBitmapFrameDecode_GetResolution(fd, &dx, &dy); h1 = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, (IWICBitmapSource *)fd, &b);
            printf(" %ux%u %s dpi=%d,%d convert=%lx", w, h, format(&g), (int)(dx + .5), (int)(dy + .5), h1);
            if (b) { h2 = IWICBitmapSource_CopyPixels(b, NULL, 32, 256, (BYTE *)out); printf(" copy=%lx", h2); IWICBitmapSource_Release(b); if (i != 2) for (x = 0; x < 64; x += 8) printf(" %08lX", out[x + 3]); }
            IWICBitmapFrameDecode_Release(fd);
        }
        IWICBitmapDecoder_Release(d);
    }
    printf("\n"); IWICBitmap_Release(src); IStream_Release(s);
}

/* 登记的特征认不认得出：只给开头几个字节 */
static void sniff(const char *name, const char *bytes, int n)
{
    IStream *s = SHCreateMemStream((const BYTE *)bytes, n); IWICBitmapDecoder *d = NULL; HRESULT hr = IWICImagingFactory_CreateDecoderFromStream(make, s, NULL, WICDecodeMetadataCacheOnDemand, &d);
    printf("Wic/sniff_%s\t%lx\n", name, hr); if (d) IWICBitmapDecoder_Release(d); if (s) IStream_Release(s);
}

#define FLAT(r, n, a) typedef r(WINAPI *t_##n) a; t_##n n = (t_##n)(void *)GetProcAddress(plus, #n)
static void plus_images(void)
{
    HMODULE plus = LoadLibraryA("gdiplus.dll"); ULONG_PTR token = 0; struct { UINT32 v; void *cb; BOOL a, b; } in = {1, NULL, 0, 0}; UINT n = 0, size = 0, i; BYTE *room; int st; size_t k;
    FLAT(int, GdiplusStartup, (ULONG_PTR *, void *, void *)); FLAT(int, GdipCreateBitmapFromScan0, (int, int, int, int, BYTE *, void **)); FLAT(int, GdipSaveImageToStream, (void *, IStream *, const CLSID *, void *));
    FLAT(int, GdipCreateBitmapFromStream, (IStream *, void **)); FLAT(int, GdipGetImagePixelFormat, (void *, int *)); FLAT(int, GdipBitmapGetPixel, (void *, int, int, DWORD *)); FLAT(int, GdipGetImageWidth, (void *, UINT *)); FLAT(int, GdipDisposeImage, (void *));
    FLAT(int, GdipGetImageEncodersSize, (UINT *, UINT *)); FLAT(int, GdipGetImageEncoders, (UINT, UINT, void *)); FLAT(int, GdipGetImageDecodersSize, (UINT *, UINT *)); FLAT(int, GdipGetImageRawFormat, (void *, GUID *));
    struct Codec { CLSID id; GUID format; WCHAR *name, *dll, *text, *ext, *mime; DWORD flags, version, sigs, sig; BYTE *pat, *mask; } *c;
    DWORD px[16];
    st = GdiplusStartup(&token, &in, NULL); printf("Wic/plus_start\t%d\n", st); if (st) return;
    st = GdipGetImageDecodersSize(&n, &size); printf("Wic/plus_decoders\t%d n=%u\n", st, n); n = size = 0; st = GdipGetImageEncodersSize(&n, &size); printf("Wic/plus_encoders\t%d n=%u\n", st, n);
    room = calloc(1, size + 1); st = GdipGetImageEncoders(n, size, room); c = (struct Codec *)room;
    for (i = 0; i < 16; i++) px[i] = colors[i / 4 + 2];
    for (i = 0; i < n; i++) {
        void *b = NULL, *r = NULL; IStream *s = NULL; LARGE_INTEGER zero = {{0, 0}}; int f = 0; UINT w = 0; DWORD got[4] = {0}; GUID raw = {0};
        printf("Wic/plus_encoder_%ls\t%s ext=%ls mime=%ls flags=%lx", c[i].text, text(&c[i].id), c[i].ext, c[i].mime, c[i].flags);
        GdipCreateBitmapFromScan0(4, 4, 16, 0x26200A, (BYTE *)px, &b); CreateStreamOnHGlobal(NULL, TRUE, &s); st = GdipSaveImageToStream(b, s, &c[i].id, NULL); IStream_Seek(s, zero, STREAM_SEEK_SET, NULL); printf(" save=%d", st);
        st = GdipCreateBitmapFromStream(s, &r); printf(" load=%d", st);
        if (r) { GdipGetImagePixelFormat(r, &f); GdipGetImageWidth(r, &w); GdipGetImageRawFormat(r, &raw); printf(" format=%x w=%u raw=%s", f, w, text(&raw)); if (wcscmp(c[i].text, L"JPEG")) for (k = 0; k < 4; k++) { GdipBitmapGetPixel(r, 1, (int)k, &got[k]); printf(" %08lX", got[k]); } GdipDisposeImage(r); }
        printf("\n"); GdipDisposeImage(b); IStream_Release(s);
    }
}

int main(int argc, char **argv)
{
    size_t i; HRESULT hr; setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && argv[1][0] == 'r') { registered(); printf("END\n"); return 0; }
    CoInitialize(NULL);
    hr = CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&make); printf("Wic/factory\t%lx\n", hr); if (!make) return 1;
    if (argc > 1) { components("decoder", WICDecoder); components("encoder", WICEncoder); components("converter", WICPixelFormatConverter); components("reader", WICMetadataReader); components("writer", WICMetadataWriter); components("pixel", WICPixelFormat); printf("END\n"); return 0; }
    for (i = 0; i < FORMATS; i++) { describe(i); bitmap(i); }
    for (i = 0; i < FORMATS; i++) converts(i);
    for (i = 0; i < sizeof boxes / sizeof *boxes; i++) codec(i);
    for (i = 0; i < 5; i++) { round_trip(i, "24bppBGR", &GUID_WICPixelFormat24bppBGR); round_trip(i, "32bppBGRA", &GUID_WICPixelFormat32bppBGRA); round_trip(i, "8bppIndexed", &GUID_WICPixelFormat8bppIndexed); round_trip(i, "8bppGray", &GUID_WICPixelFormat8bppGray); }
    sniff("png", "\x89PNG\r\n\x1a\n", 8); sniff("png_short", "\x89PNG", 4); sniff("jpeg", "\xff\xd8\xff\xe0", 4); sniff("jpeg_2", "\xff\xd8", 2); sniff("bmp", "BM", 2); sniff("gif87", "GIF87a", 6); sniff("gif88", "GIF88a", 6);
    sniff("tiff_ii", "II*\0", 4); sniff("tiff_mm", "MM\0*", 4); sniff("ico", "\0\0\1\0", 4); sniff("cur", "\0\0\2\0", 4); sniff("dds", "DDS ", 4); sniff("webp", "RIFF\0\0\0\0WEBP", 12); sniff("none", "hello", 5); sniff("empty", "", 0);
    plus_images();
    printf("END\n");
    return 0;
}
