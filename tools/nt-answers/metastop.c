/* SPDX-License-Identifier: MIT
 * 图元文件里一条 EMF+ 记录的长度写坏了：前面画过的还在不在，后面的画不画，答什么；枚举走到哪一条，回调叫停答什么。
 * 文档：[MS-EMFPLUS] 2.3 的 Size、DataSize，GdipEnumerateMetafileDestRectI。只用内存里的位图，不开窗口。
 * x86_64-w64-mingw32-gcc -O2 -Wall -static metastop.c -o metastop.exe -lgdiplus -lgdi32
 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef BOOL (CALLBACK *each)(int, UINT, UINT, const BYTE *, void *);
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
int WINAPI GdipCreateBitmapFromScan0(INT, INT, INT, INT, BYTE *, void **);
int WINAPI GdipGetImageGraphicsContext(void *, void **);
int WINAPI GdipGraphicsClear(void *, DWORD);
int WINAPI GdipCreateMetafileFromEmf(HENHMETAFILE, BOOL, void **);
int WINAPI GdipDrawImageRectI(void *, void *, INT, INT, INT, INT);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipDeleteGraphics(void *);
int WINAPI GdipBitmapGetPixel(void *, INT, INT, DWORD *);
int WINAPI GdipEnumerateMetafileDestRectI(void *, const void *, const RECT *, each, void *, const void *);
int WINAPI GdipRecordMetafile(HDC, int, const void *, int, const WCHAR *, void **);
int WINAPI GdipGetHemfFromMetafile(void *, HENHMETAFILE *);
int WINAPI GdipPlayMetafileRecord(const void *, int, UINT, UINT, const BYTE *);

static void *canvas;
static BYTE data[512], *at;
static void word(WORD v) { memcpy(at, &v, 2); at += 2; }
static void dword(DWORD v) { memcpy(at, &v, 4); at += 4; }
static void begin(void) { at = data; memcpy(at, "EMF+", 4); at += 4; }
static void end(HDC dc) { GdiComment(dc, at - data, data); }

/* FillRects，颜色直接写在记录里，坐标是 16 位整数 */
static void fill(DWORD color, int x)
{
    word(0x400a); word(0xc000); dword(28); dword(16);
    dword(color); dword(1); word(x); word(0); word(16); word(64);
}

struct seen { int count, stop; void *mf; char *to; };
static BOOL CALLBACK record(int type, UINT flags, UINT size, const BYTE *bytes, void *arg)
{
    struct seen *s = arg;
    s->to += sprintf(s->to, "%s%x", s->count ? "," : "", type);
    if (type == 0x4008) s->to += sprintf(s->to, "/%x", flags);
    s->to += sprintf(s->to, ":%u", size);
    if (s->mf) GdipPlayMetafileRecord(s->mf, type, flags, size, bytes);
    return ++s->count != s->stop;
}

static void pixels(void)
{
    for (int x = 8; x < 64; x += 16) {
        DWORD color = 0;
        GdipBitmapGetPixel(canvas, x, 32, &color);
        printf("%s%06lx", x == 8 ? "" : ",", color & 0xffffff);
    }
}

/* 四条：红的 EMF+、坏的（在 where 指的地方）、绿的 EMF+、蓝的普通 EMF */
static void one(const char *name, int where, DWORD size, DWORD bytes, int stop)
{
    RECT box = {0, 0, 1693, 1693};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &box, NULL);
    HENHMETAFILE emf;
    void *g, *mf = NULL;
    int rc;

    begin();
    word(0x4001); word(1); dword(28); dword(16); dword(0xdbc01002); dword(0); dword(96); dword(96);
    fill(0xffff0000, 0);
    if (where == 2) { end(dc); begin(); }
    if (where) {
        word(0x401e); word(0); dword(size); dword(bytes);
        if (where == 3) dword(0);
    }
    fill(0xff00ff00, 16);
    end(dc);
    begin(); word(0x4004); word(0); dword(12); dword(0); end(dc);
    HBRUSH blue = CreateSolidBrush(0xff0000);
    HGDIOBJ old = SelectObject(dc, blue);
    PatBlt(dc, 32, 0, 16, 64, PATCOPY);
    SelectObject(dc, old);
    begin(); word(0x4002); word(0); dword(12); dword(0); end(dc);
    emf = CloseEnhMetaFile(dc);
    DeleteObject(blue);

    GdipGetImageGraphicsContext(canvas, &g);
    GdipGraphicsClear(g, 0xffffffff);
    rc = GdipCreateMetafileFromEmf(emf, FALSE, &mf);
    printf("MetaStop/%s\topen=%d", name, rc);
    if (!rc) {
        RECT to = {0, 0, 64, 64}; /* GpRect 是 x、y、宽、高 */
        char text[2048];
        struct seen s = {0, stop, NULL, text};
        if (!stop) { rc = GdipDrawImageRectI(g, mf, 0, 0, 64, 64); printf(" draw=%d ", rc); pixels(); }
        GdipGraphicsClear(g, 0xffffffff);
        text[0] = 0;
        rc = GdipEnumerateMetafileDestRectI(g, mf, &to, record, &s, NULL);
        printf(" list=%d %s", rc, text);
        s = (struct seen){0, stop, mf, text};
        text[0] = 0;
        rc = GdipEnumerateMetafileDestRectI(g, mf, &to, record, &s, NULL);
        printf(" play=%d ", rc); pixels();
        GdipDisposeImage(mf);
    }
    printf("\n");
    fflush(stdout);
    GdipDeleteGraphics(g);
    DeleteEnhMetaFile(emf);
}

/* 一条注释里红的 EMF+ 后面多出几个零字节，再起一条注释画绿的 */
static void tail(int extra)
{
    RECT box = {0, 0, 1693, 1693};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &box, NULL);
    HENHMETAFILE emf;
    void *g, *mf = NULL;
    int rc;

    begin();
    word(0x4001); word(0); dword(28); dword(16); dword(0xdbc01002); dword(0); dword(96); dword(96);
    fill(0xffff0000, 0);
    for (int i = 0; i < extra; i++) *at++ = 0;
    end(dc);
    begin(); fill(0xff00ff00, 16); word(0x4002); word(0); dword(12); dword(0); end(dc);
    emf = CloseEnhMetaFile(dc);
    GdipGetImageGraphicsContext(canvas, &g);
    GdipGraphicsClear(g, 0xffffffff);
    rc = GdipCreateMetafileFromEmf(emf, TRUE, &mf);
    printf("MetaStop/tail_%d\topen=%d", extra, rc);
    if (!rc) { rc = GdipDrawImageRectI(g, mf, 0, 0, 64, 64); printf(" draw=%d ", rc); pixels(); GdipDisposeImage(mf); }
    printf("\n");
    fflush(stdout);
    GdipDeleteGraphics(g);
}

/* 一张 4×4 的红图，对象记录照 cut 切成几块，头四个字节是说好的总长。
 * apart：1 每块一条注释，0 都在一条里。wrong：1 总长多说 4，2 少说 4，3 中间插一条别的记录，4 第二块换了编号，5 少给一块 */
static void split(const char *name, int pieces, int apart, int wrong)
{
    RECT box = {0, 0, 1693, 1693};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &box, NULL);
    HENHMETAFILE emf;
    BYTE image[28 + 64];
    DWORD head[] = {0xdbc01002, 1, 4, 4, 16, 0x26200a, 0}, total = sizeof(image);
    void *g, *mf = NULL;
    int rc;

    memcpy(image, head, 28);
    for (int i = 0; i < 16; i++) memcpy(image + 28 + 4 * i, &(DWORD){0xffff0000}, 4);
    begin();
    word(0x4001); word(0); dword(28); dword(16); dword(0xdbc01002); dword(0); dword(96); dword(96);
    if (wrong == 1) total += 4;
    if (wrong == 2) total -= 4;
    for (int i = 0, from = 0; i < pieces; i++) {
        int to = i + 1 == pieces ? (int)sizeof(image) : (int)sizeof(image) / pieces * (i + 1) & ~3;
        if (apart) { end(dc); begin(); }
        if (wrong == 3 && i == 1) { word(0x401e); word(0); dword(12); dword(0); }
        if (wrong == 5 && i + 1 == pieces) break;
        word(0x4008); word((pieces > 1 ? 0x8500 : 0x500) + (wrong == 4 && i == 1));
        dword(12 + (pieces > 1 ? 4 : 0) + to - from); dword((pieces > 1 ? 4 : 0) + to - from);
        if (pieces > 1) dword(total);
        memcpy(at, image + from, to - from); at += to - from;
        from = to;
    }
    /* DrawImage：来源 0,0,4,4，画到 0,0,16,64，坐标是 16 位整数 */
    static const float src[4] = {0, 0, 4, 4};
    word(0x401a); word(0x4000); dword(44); dword(32); dword(0xffffffff); dword(2);
    memcpy(at, src, 16); at += 16; word(0); word(0); word(16); word(64);
    fill(0xff00ff00, 16);
    word(0x4002); word(0); dword(12); dword(0);
    end(dc);
    emf = CloseEnhMetaFile(dc);
    GdipGetImageGraphicsContext(canvas, &g);
    GdipGraphicsClear(g, 0xffffffff);
    rc = GdipCreateMetafileFromEmf(emf, TRUE, &mf);
    printf("MetaStop/%s\topen=%d", name, rc);
    if (!rc) {
        RECT to = {0, 0, 64, 64};
        char text[2048] = "";
        struct seen s = {0, 0, NULL, text};
        rc = GdipDrawImageRectI(g, mf, 0, 0, 64, 64);
        printf(" draw=%d ", rc); pixels();
        rc = GdipEnumerateMetafileDestRectI(g, mf, &to, record, &s, NULL);
        printf(" list=%d %s", rc, text);
        s = (struct seen){0, 0, mf, text};
        GdipGraphicsClear(g, 0xffffffff);
        rc = GdipEnumerateMetafileDestRectI(g, mf, &to, record, &s, NULL);
        printf(" play=%d ", rc); pixels();
        GdipDisposeImage(mf);
    }
    printf("\n");
    fflush(stdout);
    GdipDeleteGraphics(g);
}

/* 大对象拆成几条的：每条 EMF+ 记录的类型、旗、Size、后面三个字。注释隔开的用 | 分 */
static int CALLBACK dump(HDC dc, HANDLETABLE *table, const ENHMETARECORD *r, int n, LPARAM arg)
{
    const EMRGDICOMMENT *c = (const void *)r;
    (void)dc; (void)table; (void)n; (void)arg;
    if (r->iType != EMR_GDICOMMENT || c->cbData < 16 || memcmp(c->Data, "EMF+", 4)) return 1;
    printf(" |%lu", c->cbData);
    for (DWORD i = 4; i + 12 <= c->cbData;) {
        WORD type, flags; DWORD size, bytes, first = 0;
        memcpy(&type, c->Data + i, 2); memcpy(&flags, c->Data + i + 2, 2);
        memcpy(&size, c->Data + i + 4, 4); memcpy(&bytes, c->Data + i + 8, 4);
        if (i + 16 <= c->cbData) memcpy(&first, c->Data + i + 12, 4);
        if (type == 0x4008) printf(" %x/%x:%lu,%lu,%lx", type, flags, size, bytes, first);
        if (size < 12) break;
        i += size;
    }
    return 1;
}

static void big(int side)
{
    HDC screen = CreateCompatibleDC(NULL);
    struct { float x, y, w, h; } frame = {0, 0, 64, 64};
    void *mf = NULL, *g = NULL, *image = NULL;
    HENHMETAFILE emf = NULL;
    DWORD *bits = malloc(side * side * 4), noise = 1;
    int rc;

    for (int i = 0; i < side * side; i++) bits[i] = 0xff000000 | (noise = noise * 1103515245 + 12345) >> 8;
    GdipCreateBitmapFromScan0(side, side, side * 4, 0x26200a, (BYTE *)bits, &image);
    rc = GdipRecordMetafile(screen, 4, &frame, 2, NULL, &mf);
    printf("MetaStop/big_%d\trecord=%d", side, rc);
    if (!rc) {
        GdipGetImageGraphicsContext(mf, &g);
        rc = GdipDrawImageRectI(g, image, 0, 0, 64, 64);
        GdipDeleteGraphics(g);
        printf(" draw=%d", rc);
        rc = GdipGetHemfFromMetafile(mf, &emf);
        printf(" emf=%d", rc);
        if (!rc) EnumEnhMetaFile(NULL, emf, dump, NULL, NULL);
        GdipDisposeImage(mf);
    }
    printf("\n");
    if (emf) {
        RECT to = {0, 0, 64, 64};
        char text[4096];
        struct seen s = {0, 0, NULL, text};
        GdipGetImageGraphicsContext(canvas, &g);
        GdipGraphicsClear(g, 0xffffffff);
        GdipCreateMetafileFromEmf(emf, TRUE, &mf);
        text[0] = 0;
        rc = GdipEnumerateMetafileDestRectI(g, mf, &to, record, &s, NULL);
        printf("MetaStop/big_%d_list\tlist=%d %s\n", side, rc, text);
        rc = GdipDrawImageRectI(g, mf, 0, 0, 64, 64);
        DWORD color = 0;
        GdipBitmapGetPixel(canvas, 8, 32, &color);
        printf("MetaStop/big_%d_draw\tdraw=%d painted=%d\n", side, rc, color != 0xffffffff);
        GdipDisposeImage(mf);
        GdipDeleteGraphics(g);
    }
    fflush(stdout);
    DeleteDC(screen);
    free(bits);
}

int main(void)
{
    ULONG_PTR token;
    struct { UINT version; void *callback; BOOL a, b; } start = {1, NULL, FALSE, FALSE};
    static const struct { const char *name; DWORD size, bytes; } bad[] = {
        {"good", 12, 0}, {"data_long", 12, 0x7fffff00}, {"data_4", 12, 4}, {"size_long", 0xfffffff0, 0},
        {"size_past", 4096, 0}, {"size_0", 0, 0}, {"size_4", 4, 0}, {"size_8", 8, 0}, {"size_13", 13, 0},
        {"size_14", 14, 0}, {"both_past", 4096, 4084}, {"both_1", 13, 1},
    };
    char name[64];
    GdiplusStartup(&token, &start, NULL);
    GdipCreateBitmapFromScan0(64, 64, 0, 0x26200a, NULL, &canvas);
    one("plain", 0, 0, 0, 0);
    for (int where = 1; where <= 2; where++)
        for (unsigned i = 0; i < sizeof(bad) / sizeof(*bad); i++) {
            sprintf(name, "%s_%s", where == 1 ? "same" : "next", bad[i].name);
            one(name, where, bad[i].size, bad[i].bytes, 0);
        }
    one("pad_16_0", 3, 16, 0, 0);
    one("pad_12_4", 3, 12, 4, 0);
    for (int stop = 1; stop <= 8; stop++) { sprintf(name, "stop_%d", stop); one(name, 0, 0, 0, stop); }
    static const int extras[] = {0, 4, 8, 12, 16, 20};
    for (int i = 0; i < 6; i++) tail(extras[i]);
    split("whole", 1, 0, 0);
    split("split_2_same", 2, 0, 0);
    split("split_2_apart", 2, 1, 0);
    split("split_3_same", 3, 0, 0);
    split("split_3_apart", 3, 1, 0);
    split("split_more", 2, 1, 1);
    split("split_less", 2, 1, 2);
    split("split_between", 2, 1, 3);
    split("split_other", 2, 1, 4);
    split("split_missing", 2, 1, 5);
    split("split_missing_3", 3, 1, 5);
    big(16);
    big(200);
    puts("END");
    return 0;
}
