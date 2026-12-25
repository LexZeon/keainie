/* SPDX-License-Identifier: MIT
 * 字形里头是图片的字体（OpenType 的 sbix 表，表情就是）：DirectWrite 说它是不是彩色的、有哪些图片、某个字号给哪一张、原点在哪，
 * 换成一串彩色的字形是什么样（文档「IDWriteFontFace4」「IDWriteFactory4::TranslateColorGlyphRun」「DWRITE_GLYPH_IMAGE_DATA」）。
 * 字体是自己造的（sbix-font.py）：每 em 1000 单位；face 有轮廓也有图，B 只有轮廓，heart 只有图、原点挪过，twin 的图是 dupe（和 face 一样）；
 * 图有每 em 20、40 个像素的两份，twin 只有 20 的。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>

#define PIC_SIZE 1332
static const DWORD pic_bytes[] = {
    0x00000100, 0x80000b00, 0x30000300, 0x322f534f, 0xbb4601c5, 0x38010000, 0x60000000, 0x70616d63,
    0x43507100, 0xb0010000, 0x98000000, 0x66796c67, 0x0fb2f2bd, 0x58020000, 0x66000000, 0x64616568,
    0x3843ff62, 0xbc000000, 0x36000000, 0x61656868, 0x85040a07, 0xf4000000, 0x24000000, 0x78746d68,
    0xc800c012, 0x98010000, 0x18000000, 0x61636f6c, 0x65007200, 0x48020000, 0x0e000000, 0x7078616d,
    0x06000800, 0x18010000, 0x20000000, 0x656d616e, 0xaa2ef939, 0xc0020000, 0x5a000000, 0x74736f70,
    0x7d404ba9, 0x1c030000, 0x3e000000, 0x78696273, 0xd292ff89, 0x5c030000, 0xd8010000, 0x00000100,
    0x00000100, 0x29025c56, 0xf53c0f5f, 0xe8030300, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x38ff0000, 0x2003e803, 0x03000000, 0x00000200, 0x00000000, 0x00000100, 0x38ff2003, 0xe2040000,
    0x64000000, 0x0100e803, 0x00000000, 0x00000000, 0x00000000, 0x06000000, 0x00000100, 0x04000600,
    0x00000100, 0x02000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x20030300, 0x05009001,
    0x00000400, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00020100, 0x00000080, 0x00000000, 0x3f3f0000, 0x00003f3f, 0xffff2000, 0x38ff2003,
    0x20030000, 0x0000c800, 0x00000000, 0x00000000, 0x00000000, 0x00002000, 0x00009001, 0x6400e204,
    0x64005802, 0x0000e803, 0x0000e204, 0x00002c01, 0x03000000, 0x03000000, 0x1c000000, 0x01000300,
    0x1c000000, 0x0a000300, 0x4c000000, 0x30000400, 0x08000000, 0x02000800, 0x20000000, 0x64274200,
    0x0000ffff, 0x42002000, 0xffff6427, 0xc0ffe5ff, 0x01009fd8, 0x00000000, 0x00000000, 0x00000c00,
    0x4c000000, 0x00000000, 0x05000000, 0x20000000, 0x20000000, 0x05000000, 0x42000000, 0x42000000,
    0x02000000, 0x64270000, 0x64270000, 0x03000000, 0x00f60100, 0x00f60100, 0x01000000, 0x01f60100,
    0x01f60100, 0x04000000, 0x0c000000, 0x26001900, 0x33002600, 0x00003300, 0x00000100, 0x2c010000,
    0x03002c01, 0x11310000, 0x2c011121, 0xd4fe2c01, 0x64000100, 0x84039cff, 0x0300bc02, 0x11170000,
    0x03641121, 0x20036420, 0x0100e0fc, 0x00006400, 0xbc02f401, 0x00000300, 0x11211133, 0x02900164,
    0x0044fdbc, 0x00000100, 0xe80338ff, 0x03002003, 0x11150000, 0xe8031121, 0xfce803c8, 0x00000018,
    0x04000000, 0x01003600, 0x00000000, 0x05000100, 0x01000000, 0x00000000, 0x07000200, 0x03000500,
    0x09040100, 0x0a000100, 0x03000c00, 0x09040100, 0x0e000200, 0x514b1600, 0x52636970, 0x6c756765,
    0x4b007261, 0x70005100, 0x63006900, 0x65005200, 0x75006700, 0x61006c00, 0x00007200, 0x00000200,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000600,
    0x25000201, 0x04010301, 0x66040300, 0x05656361, 0x72616568, 0x77740474, 0x00006e69, 0x01000100,
    0x02000000, 0x10000000, 0xea000000, 0x48001400, 0x20000000, 0x20000000, 0x7c000000, 0x7c000000,
    0xd0000000, 0xda000000, 0xda000000, 0x00000000, 0x20676e70, 0x474e5089, 0x0a1a0a0d, 0x0d000000,
    0x52444849, 0x14000000, 0x14000000, 0x00000208, 0x8aeb0200, 0x0000005a, 0x4144491a, 0x63da7854,
    0x818275f8, 0xaa30c46c, 0xa8f35479, 0x03cd51e6, 0x570019ab, 0xea3fbfe7, 0x00fa6ab4, 0x49000000,
    0xae444e45, 0x00826042, 0x03000200, 0x20676e70, 0x474e5089, 0x0a1a0a0d, 0x0d000000, 0x52444849,
    0x0a000000, 0x0c000000, 0x00000208, 0xbb09d400, 0x000000f7, 0x41444913, 0x63da7854, 0x80c0c678,
    0x4a8c3107, 0x001a5f53, 0xd16bf6c6, 0x38441688, 0x00000000, 0x444e4549, 0x826042ae, 0x00000000,
    0x65707564, 0x28000100, 0x00004800, 0x00002000, 0x00002000, 0x00009000, 0x00009000, 0x0000ee00,
    0x0000ee00, 0x0000ee00, 0x6e700000, 0x50892067, 0x0a0d474e, 0x00000a1a, 0x48490d00, 0x00005244,
    0x00002800, 0x02082800, 0x03000000, 0x003a2f9c, 0x492f0000, 0x78544144, 0x31cdedda, 0x0800000d,
    0x57f9b003, 0x99ae2686, 0xd269e120, 0x8bc9d9bf, 0xb162c588, 0x8b162c58, 0x58b162c5, 0xc58b162c,
    0xf12d0a77, 0x3b4617fd, 0x0000a726, 0x45490000, 0x42ae444e, 0xfcff8260, 0x6e70faff, 0x50892067,
    0x0a0d474e, 0x00000a1a, 0x48490d00, 0x00005244, 0x00001400, 0x02081800, 0x75000000, 0x00214a29,
    0x491c0000, 0x78544144, 0xc67863da, 0x623640c0, 0xaa3cd518, 0xa8f35479, 0xf4cd51e6, 0x18000cd6,
    0x0650af55, 0x00f9a5ef, 0x49000000, 0xae444e45, 0x00826042,
};

static IDWriteFactory5 *factory;
static IDWriteFontFace *face;
static IDWriteFontFace4 *face4;

static void data_of(UINT16 glyph, UINT32 ppem, DWRITE_GLYPH_IMAGE_FORMATS format)
{
    DWRITE_GLYPH_IMAGE_DATA d;
    void *context = (void *)0x55;
    HRESULT hr;
    memset(&d, 0x55, sizeof d);
    hr = IDWriteFontFace4_GetGlyphImageData(face4, glyph, ppem, format, &d, &context);
    printf("sbix_data_%u_%u_%x\thr=%08lx", glyph, ppem, format, hr);
    if (SUCCEEDED(hr)) {
        const BYTE *b = d.imageData;
        printf(" data=%d", d.imageData != 0);
        if (d.imageData) printf(",%u,%02x%02x%02x%02x", d.imageDataSize, b[0], b[1], b[2], b[3]);
        printf(" ppem=%u size=%u,%u left=%ld,%ld right=%ld,%ld top=%ld,%ld bottom=%ld,%ld context=%d", d.pixelsPerEm,
               d.pixelSize.width, d.pixelSize.height, d.horizontalLeftOrigin.x, d.horizontalLeftOrigin.y, d.horizontalRightOrigin.x,
               d.horizontalRightOrigin.y, d.verticalTopOrigin.x, d.verticalTopOrigin.y, d.verticalBottomOrigin.x, d.verticalBottomOrigin.y,
               context != 0);
        IDWriteFontFace4_ReleaseGlyphImageData(face4, context);
    }
    printf("\n");
}

static void run_of(const char *name, const UINT16 *glyphs, UINT32 count, UINT32 formats, float size)
{
    DWRITE_GLYPH_RUN run;
    IDWriteColorGlyphRunEnumerator1 *each = 0;
    D2D1_POINT_2F origin = {10, 100};
    HRESULT hr;
    BOOL more = FALSE;
    int n = 0;
    memset(&run, 0, sizeof run);
    run.fontFace = face;
    run.fontEmSize = size;
    run.glyphCount = count;
    run.glyphIndices = glyphs;
    hr = IDWriteFactory4_TranslateColorGlyphRun((IDWriteFactory4 *)factory, origin, &run, 0, formats, DWRITE_MEASURING_MODE_NATURAL, 0, 0, &each);
    printf("sbix_run_%s_%x\thr=%08lx", name, formats, hr);
    while (SUCCEEDED(hr) && SUCCEEDED(IDWriteColorGlyphRunEnumerator1_MoveNext(each, &more)) && more && n++ < 9) {
        const DWRITE_COLOR_GLYPH_RUN1 *one = 0;
        UINT32 i;
        hr = IDWriteColorGlyphRunEnumerator1_GetCurrentRun(each, &one);
        if (FAILED(hr)) break;
        printf(" | format=%x palette=%x em=%g at=%g,%g glyphs=", one->glyphImageFormat, one->paletteIndex, one->glyphRun.fontEmSize,
               one->baselineOriginX, one->baselineOriginY);
        for (i = 0; i < one->glyphRun.glyphCount; i++)
            printf("%s%u:%g", i ? "," : "", one->glyphRun.glyphIndices[i], one->glyphRun.glyphAdvances ? one->glyphRun.glyphAdvances[i] : -1);
    }
    printf("\n");
}

static UINT32 be32(const BYTE *p) { return (UINT32)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }

/* 字体写坏一处：建不建得出来、还答不答得了话。最要紧的是进程得活着 */
static void damaged(IDWriteInMemoryFontFileLoader *loader, const char *name, const char *tag, UINT32 at, UINT32 value)
{
    static BYTE copy[PIC_SIZE];
    IDWriteFontFile *file = 0;
    IDWriteFontFace *made = 0;
    IDWriteFontFace4 *made4 = 0;
    IDWriteLocalizedStrings *names = 0;
    DWRITE_GLYPH_IMAGE_FORMATS f = 0x55;
    WCHAR said[64] = L"-";
    UINT16 glyph = 0;
    UINT32 letter = 'A';
    HRESULT hr, named = 1;
    int i;

    memcpy(copy, pic_bytes, PIC_SIZE);
    for (i = 0; i < (copy[4] << 8 | copy[5]); i++) {
        BYTE *one = copy + 12 + i * 16, *table = copy + be32(one + 8);
        if (memcmp(one, tag, 4)) continue;
        if (!strcmp(tag, "name")) { /* 样式名的号改掉，等于没有 */
            int k;
            for (k = 0; k < (table[2] << 8 | table[3]); k++)
                if (table[6 + k * 12 + 7] == at) table[6 + k * 12 + 7] = (BYTE)value;
        }
        else table[at] = value >> 24, table[at + 1] = value >> 16, table[at + 2] = value >> 8, table[at + 3] = (BYTE)value;
    }
    hr = IDWriteInMemoryFontFileLoader_CreateInMemoryFontFileReference(loader, (IDWriteFactory *)factory, copy, PIC_SIZE, 0, &file);
    if (SUCCEEDED(hr)) hr = IDWriteFactory5_CreateFontFace(factory, DWRITE_FONT_FACE_TYPE_TRUETYPE, 1, &file, 0, 0, &made);
    if (SUCCEEDED(hr)) {
        IDWriteFontFace_QueryInterface(made, &IID_IDWriteFontFace4, (void **)&made4);
        IDWriteFontFace_GetGlyphIndices(made, &letter, 1, &glyph);
        IDWriteFontFace4_GetGlyphImageFormats_(made4, 4, 0, 0xffffffff, &f);
        named = IDWriteFontFace4_GetFaceNames(made4, &names);
        if (names && IDWriteLocalizedStrings_GetCount(names)) IDWriteLocalizedStrings_GetString(names, 0, said, 64);
    }
    printf("sbix_damaged_%s\thr=%08lx glyph=%u names=%08lx %ls\n", name, hr, glyph, named, said);
    printf("info_sbix_damaged_%s\tformats=%x\n", name, f);
}

int main(void)
{
    IDWriteInMemoryFontFileLoader *loader = 0;
    IDWriteFontFile *file = 0;
    IDWriteFontFace2 *face2 = 0;
    BOOL supported = 0;
    DWRITE_FONT_FILE_TYPE type;
    DWRITE_FONT_FACE_TYPE kind;
    UINT32 faces = 0, i, k;
    HRESULT hr;
    static const UINT32 ranges[][2] = {{0, 0xffffffff}, {0, 0}, {20, 20}, {30, 30}, {0, 19}, {21, 39}, {40, 40}, {41, 100}, {40, 20}};
    static const UINT32 ppems[] = {0, 1, 10, 19, 20, 21, 29, 30, 31, 39, 40, 41, 100, 1000};
    static const UINT16 all[] = {1, 2, 3, 4, 5}, faced[] = {1}, plain[] = {2}, heart[] = {3};

    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory5, (IUnknown **)&factory);
    if (FAILED(hr)) return printf("sbix_factory\thr=%08lx\n", hr), 0;
    hr = IDWriteFactory5_CreateInMemoryFontFileLoader(factory, &loader);
    if (SUCCEEDED(hr)) hr = IDWriteFactory5_RegisterFontFileLoader(factory, (IDWriteFontFileLoader *)loader);
    if (SUCCEEDED(hr))
        hr = IDWriteInMemoryFontFileLoader_CreateInMemoryFontFileReference(loader, (IDWriteFactory *)factory, pic_bytes, PIC_SIZE, 0, &file);
    if (SUCCEEDED(hr)) hr = IDWriteFontFile_Analyze(file, &supported, &type, &kind, &faces);
    printf("sbix_file\thr=%08lx supported=%d type=%d kind=%d faces=%u\n", hr, supported, type, kind, faces);
    if (FAILED(hr)) return 0;
    hr = IDWriteFactory5_CreateFontFace(factory, kind, 1, &file, 0, 0, &face);
    if (FAILED(hr)) return printf("sbix_face\thr=%08lx\n", hr), 0;
    IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace2, (void **)&face2);
    hr = IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace4, (void **)&face4);
    printf("sbix_face\thr=%08lx color=%d palettes=%u entries=%u formats=%x\n", hr, IDWriteFontFace2_IsColorFont(face2),
           IDWriteFontFace2_GetColorPaletteCount(face2), IDWriteFontFace2_GetPaletteEntryCount(face2),
           IDWriteFontFace4_GetGlyphImageFormats(face4));
    for (i = 0; i < 7; i++)
        for (k = 0; k < sizeof ranges / sizeof *ranges; k++) {
            DWRITE_GLYPH_IMAGE_FORMATS f = 0x55;
            if (i != 1 && i != 4 && k > 3) continue;
            hr = IDWriteFontFace4_GetGlyphImageFormats_(face4, (UINT16)i, ranges[k][0], ranges[k][1], &f);
            printf("sbix_formats_%u_%u_%u\thr=%08lx %x\n", i, ranges[k][0], ranges[k][1], hr, f);
        }
    for (i = 0; i < 7; i++)
        for (k = 0; k < sizeof ppems / sizeof *ppems; k++)
            if (i == 1 || i == 3 || ppems[k] == 20 || ppems[k] == 100) data_of((UINT16)i, ppems[k], DWRITE_GLYPH_IMAGE_FORMATS_PNG);
    data_of(1, 20, DWRITE_GLYPH_IMAGE_FORMATS_NONE);
    data_of(1, 20, DWRITE_GLYPH_IMAGE_FORMATS_TRUETYPE);
    data_of(1, 20, DWRITE_GLYPH_IMAGE_FORMATS_JPEG);
    data_of(1, 20, DWRITE_GLYPH_IMAGE_FORMATS_SVG);
    data_of(1, 20, DWRITE_GLYPH_IMAGE_FORMATS_PREMULTIPLIED_B8G8R8A8);
    data_of(1, 20, DWRITE_GLYPH_IMAGE_FORMATS_PNG | DWRITE_GLYPH_IMAGE_FORMATS_TRUETYPE);
    {
        const void *one, *two;
        void *a, *b;
        UINT32 ids[3] = {0};
        DWRITE_GLYPH_IMAGE_DATA d;
        IDWriteFontFace4_GetGlyphImageData(face4, 1, 20, DWRITE_GLYPH_IMAGE_FORMATS_PNG, &d, &a), one = d.imageData, ids[0] = d.uniqueDataId;
        IDWriteFontFace4_GetGlyphImageData(face4, 1, 20, DWRITE_GLYPH_IMAGE_FORMATS_PNG, &d, &b), two = d.imageData, ids[1] = d.uniqueDataId;
        IDWriteFontFace4_GetGlyphImageData(face4, 1, 40, DWRITE_GLYPH_IMAGE_FORMATS_PNG, &d, &b), ids[2] = d.uniqueDataId;
        printf("sbix_twice\tsame=%d ids=%d,%d\n", one == two, ids[0] == ids[1], ids[0] == ids[2]);
        printf("info_sbix_ids\t%x %x\n", ids[0], ids[2]);
    }
    for (i = 1; i <= 4; i++) {
        DWRITE_GLYPH_METRICS m;
        UINT16 g = (UINT16)i;
        IDWriteFontFace_GetDesignGlyphMetrics(face, &g, 1, &m, 0);
        printf("sbix_metrics_%u\tleft=%d wide=%u right=%d top=%d high=%u bottom=%d origin=%d\n", i, m.leftSideBearing, m.advanceWidth,
               m.rightSideBearing, m.topSideBearing, m.advanceHeight, m.bottomSideBearing, m.verticalOriginY);
    }
    for (i = 0; i < 6; i++) {
        static const UINT32 formats[] = {0x1ff, 0x31, 0x7, 0x20, 0x21, 0x1};
        run_of("all", all, 5, formats[i], 30);
        run_of("face", faced, 1, formats[i], 20);
    }
    run_of("plain", plain, 1, 0x1ff, 30);
    run_of("heart", heart, 1, 0x1ff, 30);
    run_of("tiny", faced, 1, 0x1ff, 4);
    {
        IDWriteColorGlyphRunEnumerator *each = 0;
        IDWriteFactory2 *two = 0;
        DWRITE_GLYPH_RUN run;
        memset(&run, 0, sizeof run);
        run.fontFace = face, run.fontEmSize = 20, run.glyphCount = 1, run.glyphIndices = faced;
        IDWriteFactory5_QueryInterface(factory, &IID_IDWriteFactory2, (void **)&two);
        hr = IDWriteFactory2_TranslateColorGlyphRun(two, 0, 0, &run, 0, DWRITE_MEASURING_MODE_NATURAL, 0, 0, &each);
        printf("sbix_run_old\thr=%08lx\n", hr);
    }
    {
        /* 不管彩色、照轮廓画：有轮廓的画轮廓，只有图的什么也没有 */
        for (i = 1; i <= 4; i++) {
            IDWriteGlyphRunAnalysis *analysis = 0;
            RECT r = {0};
            DWRITE_GLYPH_RUN run;
            UINT16 g = (UINT16)i;
            memset(&run, 0, sizeof run);
            run.fontFace = face, run.fontEmSize = 40, run.glyphCount = 1, run.glyphIndices = &g;
            hr = IDWriteFactory_CreateGlyphRunAnalysis((IDWriteFactory *)factory, &run, 1.0f, 0, DWRITE_RENDERING_MODE_NATURAL, DWRITE_MEASURING_MODE_NATURAL, 0, 0, &analysis);
            if (SUCCEEDED(hr)) hr = IDWriteGlyphRunAnalysis_GetAlphaTextureBounds(analysis, DWRITE_TEXTURE_CLEARTYPE_3x1, &r);
            printf("sbix_ink_%u\thr=%08lx %ld,%ld,%ld,%ld\n", i, hr, r.left, r.top, r.right, r.bottom);
        }
    }
    damaged(loader, "nothing", "none", 0, 0);
    damaged(loader, "strikes_max", "sbix", 4, 0xffffffff);
    damaged(loader, "strikes_wrap", "sbix", 4, 0x40000000);
    damaged(loader, "strike_far", "sbix", 8, 0xffffffff);
    damaged(loader, "no_style_name", "name", 2, 99);
    return 0;
}
