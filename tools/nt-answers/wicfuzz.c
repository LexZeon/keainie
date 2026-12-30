/* SPDX-License-Identifier: MIT
 * 按 wic.c 的编法。只在本地测试底座上跑，参数是每种份数、格式名、起始序号（从 1 算）。
 * 依据 PNG、GIF89a、TIFF 6.0、T.81、BITMAPINFOHEADER 和 wic2 的元数据块，自造单像素图。
 * 保留原图作阳性对照，防止全部拒绝也过关。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <stdio.h>
#include <wincodec.h>
#include <wincodecsdk.h>
#include <shlwapi.h>

#define Z4 "\0\0\0\0"
#define ONE "\1\0\0\0"
#define ENTRY(tag,type,value) tag type ONE value
#define TIFF "II*\0\10\0\0\0\13\0" \
    ENTRY("\0\1","\4\0",ONE) ENTRY("\1\1","\4\0",ONE) ENTRY("\2\1","\3\0","\10\0\0\0") \
    ENTRY("\3\1","\3\0",ONE) ENTRY("\6\1","\3\0",ONE) ENTRY("\21\1","\4\0","\266\0\0\0") \
    ENTRY("\25\1","\3\0",ONE) ENTRY("\26\1","\4\0",ONE) ENTRY("\27\1","\4\0",ONE) \
    ENTRY("\151\207","\4\0","\222\0\0\0") ENTRY("\45\210","\4\0","\244\0\0\0") Z4 \
    "\1\0" ENTRY("\47\210","\3\0","\144\0\0\0") Z4 \
    "\1\0\1\0\2\0\2\0\0\0N\0\0\0" Z4 "\200"
static const BYTE tiff[] = TIFF;
static const BYTE png[] = "\211PNG\r\n\32\n\0\0\0\15IHDR\0\0\0\1\0\0\0\1\10" Z4 Z4
    "\0\0\0\7tEXtNote\0ok" Z4 "\0\0\0\15IDAT\170\1\1\2\0\375\377\0\0\0\2\0\1" Z4 Z4 "IEND" Z4;
/* ICONDIR、ICONDIRENTRY，接上前面的 PNG，长度和偏移是小端。 */
static BYTE ico[22 + sizeof png - 1] = {0,0,1,0,1,0,1,1,0,0,1,0,32,0,sizeof png-1,0,0,0,22};
#define FRAME "\41\371\4\1\7\0\1\0,\0\0\0\0\1\0\1\0\0\2\2\104\1\0"
static const BYTE gif[] = "GIF89a\1\0\1\0\200\0\0\0\0\0\377\377\377"
    "\41\377\13NETSCAPE2.0\3\1\0\0\0\41\376\2ok\0" FRAME FRAME ";";
static const BYTE bmp[] = "BM\72\0\0\0" Z4 "\66\0\0\0\50\0\0\0" ONE ONE "\1\0\30\0"
    Z4 "\4\0\0\0" Z4 Z4 Z4 Z4 "\20\100\200\0";
#define XMP "http://ns.adobe.com/xap/1.0/\0<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>" \
    "<rdf:Description xmlns:xmp='http://ns.adobe.com/xap/1.0/' xmp:CreatorTool='Brush'>" \
    "<xmp:Label>Blue &amp; Red</xmp:Label></rdf:Description></rdf:RDF>"
#define Q "\1\1\1\1\1\1\1\1\1\1\1\1\1\1\1\1"
#define H ONE Z4 Z4 Z4 "\0"
static BYTE jpeg[] = "\377\330\377\341\0\0Exif\0\0" TIFF "\377\341\0\0" XMP
    "\377\333\0\103\0" Q Q Q Q "\377\300\0\13\10\0\1\0\1\1\1\21\0"
    "\377\304\0\46\0" H "\20" H "\377\332\0\10\1\1\0\0\77\0\77\377\331";
static const struct sample {
    const char *name;
    const BYTE *data;
    UINT size, offsets[16], width;
    const CLSID *decoder;
} samples[] = {
    {"png", png, sizeof png-1, {8,33,52,77}, 4, &CLSID_WICPngDecoder},
    {"ico", ico, sizeof ico, {14,18,30,38,42,55,74,99}, 4, &CLSID_WICIcoDecoder},
    {"gif", gif, sizeof gif-1, {21,33,40,46,63,69,86}, 1, &CLSID_WICGifDecoder},
    {"tiff", tiff, sizeof tiff-1, {14,26,38,50,62,74,86,98,110,122,134,152,170}, 4, &CLSID_WICTiffDecoder},
    {"jpeg", jpeg, sizeof jpeg-1, {4,197,sizeof(XMP)+200,sizeof(XMP)+269,sizeof(XMP)+282,sizeof(XMP)+322}, 2, &CLSID_WICJpegDecoder},
    {"bmp", bmp, sizeof bmp-1, {2,10,14,34,46}, 4, &CLSID_WICBmpDecoder}
};

static unsigned rng;
static unsigned draw(void)
{
    rng ^= rng << 13;
    rng ^= rng >> 17;
    return rng ^= rng << 5;
}

static void crc(BYTE *p, UINT n)
{
    UINT i, j, size, c;
    for (i = 8; i + 12 <= n; i += 12 + size) {
        size = (UINT)p[i]<<24 | p[i+1]<<16 | p[i+2]<<8 | p[i+3];
        if (size > n-i-12) break;
        c = ~0u;
        for (j = i+4; j < i+8+size; j++) {
            int b;
            c ^= p[j];
            for (b = 0; b < 8; b++) c = (c >> 1) ^ ((c & 1) ? 0xedb88320u : 0);
        }
        for (int b = 3; b >= 0; b--) p[j++] = ~c >> (8*b);
    }
}

static UINT mutate(const struct sample *s, BYTE *p, UINT index)
{
    UINT n = s->size, i, pos, count;
    memcpy(p, s->data, n);
    rng = 0xb1542025u ^ (index * 2654435761u);
    if (index) switch (index % 4) {
    case 0: n = draw() % n; break;
    case 1:
        for (count = 0; s->offsets[count]; count++) {}
        pos = s->offsets[draw() % count];
        for (i = 0; i < s->width; i++) p[pos+i] = draw();
        break;
    default:
        count = 1 + draw() % 6;
        for (i = 0; i < count; i++) {
            pos = draw() % n;
            p[pos] ^= 1 + draw() % 255;
        }
    }
    if (s->data == png) crc(p, n);
    if (s->data == ico && n >= 22) crc(p + 22, n - 22);
    return n;
}

static UINT items, frames, text, xmp, exif, gps, app, comment, enumerated;
static void metadata(IWICMetadataReader *r, UINT depth)
{
    IWICEnumMetadataItem *e = NULL;
    GUID g = {0};
    UINT n = 0, i;
    IWICMetadataReader_GetMetadataFormat(r, &g);
    IWICMetadataReader_GetCount(r, &n);
    IWICMetadataReader_GetEnumerator(r, &e);
    for (i = 0; i < n; i++) {
        PROPVARIANT schema = {0}, key = {0}, v = {0};
        if (SUCCEEDED(IWICMetadataReader_GetValueByIndex(r, i, &schema, &key, &v))) {
            items++;
            if (IsEqualGUID(&g, &GUID_MetadataFormatExif)) exif++;
            if (IsEqualGUID(&g, &GUID_MetadataFormatGps)) gps++;
            if (IsEqualGUID(&g, &GUID_MetadataFormatAPE)) app++;
            if (IsEqualGUID(&g, &GUID_MetadataFormatGifComment)) comment++;
            if (IsEqualGUID(&g, &GUID_MetadataFormatChunktEXt)) text++;
            if (IsEqualGUID(&g, &GUID_MetadataFormatXMP)) xmp++;
            if (v.vt == VT_UNKNOWN && v.punkVal && depth < 4) {
                IWICMetadataReader *child = NULL;
                if (SUCCEEDED(IUnknown_QueryInterface(v.punkVal, &IID_IWICMetadataReader, (void **)&child))) {
                    metadata(child, depth+1);
                    IWICMetadataReader_Release(child);
                }
            }
        }
        PropVariantClear(&schema);
        PropVariantClear(&key);
        PropVariantClear(&v);
        if (e) {
            ULONG got = 0;
            if (IWICEnumMetadataItem_Next(e, 1, &schema, &key, &v, &got) == S_OK && got == 1)
                enumerated++;
            PropVariantClear(&schema);
            PropVariantClear(&key);
            PropVariantClear(&v);
        }
    }
    if (e) IWICEnumMetadataItem_Release(e);
}

static void blocks(IUnknown *obj)
{
    IWICMetadataBlockReader *b = NULL;
    UINT n = 0, i;
    if (FAILED(IUnknown_QueryInterface(obj, &IID_IWICMetadataBlockReader, (void **)&b))) return;
    if (SUCCEEDED(IWICMetadataBlockReader_GetCount(b, &n))) for (i = 0; i < n; i++) {
        IWICMetadataReader *r = NULL;
        if (SUCCEEDED(IWICMetadataBlockReader_GetReaderByIndex(b, i, &r))) {
            metadata(r, 0);
            IWICMetadataReader_Release(r);
        }
    }
    IWICMetadataBlockReader_Release(b);
}

static void exercise(const struct sample *s, BYTE *p, UINT len)
{
    IWICBitmapDecoder *d = NULL;
    IStream *in = SHCreateMemStream(p, len);
    UINT n = 0, i;
    if (!in) exit(2);
    if (FAILED(CoCreateInstance(s->decoder, NULL, CLSCTX_INPROC_SERVER, &IID_IWICBitmapDecoder, (void **)&d))) exit(2);
    if (SUCCEEDED(IWICBitmapDecoder_Initialize(d, in, WICDecodeMetadataCacheOnDemand))) {
        blocks((IUnknown *)d);
        IWICBitmapDecoder_GetFrameCount(d, &n);
        for (i = 0; i < n; i++) {
            IWICBitmapFrameDecode *f = NULL;
            IWICBitmapSource *out = NULL;
            BYTE buf[65];
            WICRect rect = {0,0,1,1};
            if (FAILED(IWICBitmapDecoder_GetFrame(d, i, &f))) continue;
            blocks((IUnknown *)f);
            memset(buf, 0xa5, sizeof buf);
            IWICBitmapFrameDecode_CopyPixels(f, &rect, 64, 64, buf);
            if (buf[64] != 0xa5) exit(3);
            if (SUCCEEDED(WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, (IWICBitmapSource *)f, &out))) {
                buf[4] = 0xa5;
                if (SUCCEEDED(IWICBitmapSource_CopyPixels(out, &rect, 4, 4, buf))) frames++;
                if (buf[4] != 0xa5) exit(3);
                IWICBitmapSource_Release(out);
            }
            IWICBitmapFrameDecode_Release(f);
        }
    }
    IWICBitmapDecoder_Release(d);
    IStream_Release(in);
}

/* Sleep 和原子读写只用来监测进度。卡住时由本测试自行退出。 */
static LONG current;
static DWORD WINAPI watchdog(void *unused)
{
    LONG last = -1;
    for (;;) {
        LONG now = InterlockedCompareExchange(&current, 0, 0);
        if (last == now) {
            printf("timeout index=%ld\n", now);
            ExitProcess(4);
        }
        last = now;
        Sleep(5000);
    }
}

int main(int argc, char **argv)
{
    UINT count = argc > 1 ? atoi(argv[1]) : 50000, start = argc > 3 ? atoi(argv[3]) : 1;
    BYTE data[sizeof jpeg];
    setvbuf(stdout, NULL, _IONBF, 0);
    HANDLE thread = CreateThread(NULL, 0, watchdog, NULL, 0, NULL);
    if (!thread) return 2;
    CloseHandle(thread);
    memcpy(ico + 22, png, sizeof png - 1);
    jpeg[5] = sizeof tiff + 7;
    jpeg[197] = (sizeof(XMP) + 1) >> 8;
    jpeg[198] = (sizeof(XMP) + 1) & 255;
    if (argc > 2 && strcmp(argv[2],"png") && strcmp(argv[2],"gif") && strcmp(argv[2],"jpeg") &&
        strcmp(argv[2],"ico") && strcmp(argv[2],"bmp") && strcmp(argv[2],"tiff")) return 2;
    if (FAILED(CoInitialize(NULL))) return 2;
    for (UINT k = 0; k < ARRAYSIZE(samples); k++) {
        const struct sample *s = samples+k;
        if (argc > 2 && strcmp(argv[2], s->name)) continue;
        frames = items = text = xmp = exif = gps = app = comment = enumerated = 0;
        exercise(s, data, mutate(s, data, 0));
        printf("%s seed frames=%u items=%u text=%u xmp=%u\n", s->name, frames, items, text, xmp);
        if (frames != (s->data == gif ? 2 : 1) || enumerated != items ||
            (s->data == gif && (!app || !comment)) || (s->data == png && !text) ||
            (s->data == jpeg && !xmp) || ((s->data == jpeg || s->data == tiff) && (!exif || !gps))) {
            printf("enum=%u app=%u comment=%u exif=%u gps=%u\n", enumerated, app, comment, exif, gps);
            return 1;
        }
        frames = items = 0;
        for (UINT i = 0; i < count; i++) {
            InterlockedExchange(&current, start+i);
            if (!(i % 1000)) printf("%s next=%u\n", s->name, start+i);
            exercise(s, data, mutate(s, data, start+i));
        }
        printf("%s done=%u frames=%u items=%u\n", s->name, count, frames, items);
    }
    CoUninitialize();
    return 0;
}
