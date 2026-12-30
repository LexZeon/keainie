/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::EnumerateMetafile、Metafile::PlayRecord 和 Unit。
 * 在内存里录红底、绿框、蓝块，分别用三点、单点和矩形回放。--control 只问原有入口，--check 在底座上自验。
 * --dpi 另问目标分辨率不同时的单点大小。普通 EMF 只枚举，不回放。
 * 两种位数分别编，-lgdiplus -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { float x, y; } PointF;
typedef struct { float x, y, w, h; } RectF;
typedef struct { int x, y, w, h; } RectI;
typedef BOOL (CALLBACK *Visit)(int, UINT, UINT, const BYTE *, void *);
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(RecordMetafile, HDC, int, const RectF *, int, const WCHAR *, void **);
API(GetImageGraphicsContext, void *, void **);
API(CreateMetafileFromEmf, HENHMETAFILE, BOOL, void **);
API(BitmapSetResolution, void *, float, float);
API(GetImageHorizontalResolution, void *, float *);
API(GetImageVerticalResolution, void *, float *);
API(GetImageBounds, void *, RectF *, int *);
API(DeleteGraphics, void *);
API(DisposeImage, void *);
API(CreateSolidFill, DWORD, void **);
API(DeleteBrush, void *);
API(FillRectangleI, void *, void *, int, int, int, int);
API(CreateBitmapFromScan0, int, int, int, int, BYTE *, void **);
API(BitmapGetPixel, void *, int, int, DWORD *);
API(SetPageUnit, void *, int);
API(GetPageUnit, void *, int *);
API(GetClipBounds, void *, RectF *);
API(TransformPoints, void *, int, int, PointF *, int);
API(TranslateWorldTransform, void *, float, float, int);
API(SetClipRectI, void *, int, int, int, int, int);
API(PlayMetafileRecord, void *, int, UINT, UINT, const BYTE *);
API(DrawImagePointsRect, void *, void *, const PointF *, int, float, float, float, float, int, void *, void *, void *);
#define ENUM(name, ...) API(EnumerateMetafile##name, void *, void *, __VA_ARGS__, Visit, void *, void *)
ENUM(DestPoints, const PointF *, int);
ENUM(DestPointsI, const POINT *, int);
ENUM(DestRect, const RectF *);
ENUM(DestRectI, const RectI *);
ENUM(DestPoint, const PointF *);
ENUM(DestPointI, const POINT *);
ENUM(SrcRectDestRect, const RectF *, const RectF *, int);
ENUM(SrcRectDestRectI, const RectI *, const RectI *, int);
ENUM(SrcRectDestPoint, const PointF *, const RectF *, int);
ENUM(SrcRectDestPointI, const POINT *, const RectI *, int);
ENUM(SrcRectDestPoints, const PointF *, int, const RectF *, int);
ENUM(SrcRectDestPointsI, const POINT *, int, const RectI *, int);

enum { W = 64, H = 48, Pixel = 2 };
static const DWORD colors[] = {0, 0xffff0000, 0xff00ff00, 0xff0000ff};
struct trace {
    void *mf;
    int play, stop, count, plus, error;
    DWORD hash;
};

static BOOL CALLBACK visit(int type, UINT flags, UINT size, const BYTE *data, void *context)
{
    struct trace *t = context;
    if (!t) return FALSE;
    if (size && !data) { t->error = -1; return FALSE; }
    t->count++;
    t->plus += type >= 0x4000;
    t->hash = t->hash * 31 + type;
    t->hash = t->hash * 31 + flags;
    t->hash = t->hash * 31 + size;
    if (t->play && !t->error)
        t->error = GdipPlayMetafileRecord(t->mf, type, flags, size, data);
    return t->count != t->stop;
}

static int record(void **mf)
{
    HDC dc = CreateCompatibleDC(NULL);
    RectF frame = {0, 0, 32, 24};
    void *g, *brush;
    int i, s;
    if (!dc) return 1;
    s = GdipRecordMetafile(dc, 4, &frame, Pixel, NULL, mf);
    DeleteDC(dc);
    if (s || GdipGetImageGraphicsContext(*mf, &g)) return 1;
    s = GdipSetPageUnit(g, Pixel);
    for (i = 1; i <= 3 && !s; i++) {
        int d = (i - 1) * 5;
        s = GdipCreateSolidFill(colors[i], &brush);
        if (!s) {
            s = GdipFillRectangleI(g, brush, d, d, 32 - 2*d, 24 - 2*d);
            GdipDeleteBrush(brush);
        }
    }
    return GdipDeleteGraphics(g) || s;
}

enum method {
    BOX, BOX_I, ORIGIN, ORIGIN_I, FULL, FULL_I,
    SOURCE, CROP, CROP_I, DRAW, SOURCE_I, POINT_F, POINT_I
};
struct trial {
    const char *name;
    enum method method;
    int unit, skew, clip, stop, skip, count;
};

/* 由录制时三个矩形独立算颜色。目标平行四边形往下两行向右挪一格。
 * 像素中心反投到来源，平移和裁剪都先在目标上处理。 */
static DWORD expected(const struct trial *test, int x, int y)
{
    /* 整图入口放在枚举的前六项。 */
    int point = test->method == POINT_F || test->method == POINT_I;
    int full = test->method <= FULL_I;
    float u, v;
    if (test->skip || test->count != 3) return 0;
    if (test->clip) {
        x -= 2;
        y -= 1;
        if (x < 10 || x >= 30 || y < 10 || y >= 26) return 0;
    }
    v = y + 0.5f - 6;
    u = x + 0.5f - 8 - (test->skew ? v / 2 : 0);
    if (u < 0 || v < 0 || u >= (point ? 16 : 32) || v >= (point ? 12 : 24)) return 0;
    if (!full) {
        u = 4 + u / (point ? 1 : 2);
        v = 3 + v / (point ? 1 : 2);
    }
    if (u >= 10 && u < 22 && v >= 10 && v < 14) return colors[3];
    if (u >= 5 && u < 27 && v >= 5 && v < 19) return colors[2];
    return colors[1];
}

/* 用 Graphics::TransformPoints 和 GetClipBounds 再问调用前的平移和裁剪。 */
static int restored(void *g, int clip)
{
    PointF origin = {0, 0};
    RectF r;
    int unit;
    if (GdipGetPageUnit(g, &unit) || unit != Pixel ||
        GdipTransformPoints(g, 2, 0, &origin, 1)) return 0;
    if (!clip) return origin.x == 0 && origin.y == 0;
    return origin.x == 2 && origin.y == 1 && !GdipGetClipBounds(g, &r) &&
           r.x == 10 && r.y == 10 && r.w == 20 && r.h == 16;
}

static int run(void *mf, float dx, float dy, const struct trial *test,
               int check, int dpi, struct trace *ref)
{
    struct trace t = {mf, !test->skip, test->stop, 0, 0, 0, 0};
    PointF p[3] = {{8, 6}, {40, 6}, {8, 30}};
    POINT pi[3];
    RectF dest = {8, 6, 32, 24}, r = {4, 3, 16, 12};
    RectI di = {8, 6, 32, 24}, ri = {4, 3, 16, 12};
    const float per_inch[] = {0, 0, 0, 72, 1, 300, 25.4f};
    void *bmp, *g;
    DWORD pixel, hash = 0;
    int x, y, s, unit = test->unit, after, diff = 0, n[5] = {0};
    if (GdipCreateBitmapFromScan0(W, H, 0, 0x26200a, NULL, &bmp)) return 1;
    if ((dpi && GdipBitmapSetResolution(bmp, 192, 144)) ||
        GdipGetImageGraphicsContext(bmp, &g)) {
        GdipDisposeImage(bmp);
        return 1;
    }
    if (GdipSetPageUnit(g, Pixel) || (test->clip &&
        (GdipTranslateWorldTransform(g, 2, 1, 0) || GdipSetClipRectI(g, 10, 10, 20, 16, 0)))) {
        GdipDeleteGraphics(g);
        GdipDisposeImage(bmp);
        return 1;
    }
    if (test->skew) p[2].x += 12;
    for (x = 0; x < 3; x++) {
        pi[x].x = (LONG)p[x].x;
        pi[x].y = (LONG)p[x].y;
    }
    if (unit > Pixel) {
        r.x *= per_inch[unit] / dx;
        r.w *= per_inch[unit] / dx;
        r.y *= per_inch[unit] / dy;
        r.h *= per_inch[unit] / dy;
    }
    switch (test->method) {
    case BOX: s = GdipEnumerateMetafileDestRect(g, mf, &dest, visit, &t, NULL); break;
    case BOX_I: s = GdipEnumerateMetafileDestRectI(g, mf, &di, visit, &t, NULL); break;
    case ORIGIN: s = GdipEnumerateMetafileDestPoint(g, mf, p, visit, &t, NULL); break;
    case ORIGIN_I: s = GdipEnumerateMetafileDestPointI(g, mf, pi, visit, &t, NULL); break;
    case CROP: s = GdipEnumerateMetafileSrcRectDestRect(g, mf, &dest, &r, unit, visit, &t, NULL); break;
    case CROP_I: s = GdipEnumerateMetafileSrcRectDestRectI(g, mf, &di, &ri, unit, visit, &t, NULL); break;
    case SOURCE: s = GdipEnumerateMetafileSrcRectDestPoints(g, mf, p, 3, &r, unit, visit, &t, NULL); break;
    case DRAW: s = GdipDrawImagePointsRect(g, mf, p, 3, r.x, r.y, r.w, r.h, unit, NULL, NULL, NULL); break;
    case FULL: s = GdipEnumerateMetafileDestPoints(g, mf, p, test->count, visit, &t, NULL); break;
    case FULL_I: s = GdipEnumerateMetafileDestPointsI(g, mf, pi, test->count, visit, &t, NULL); break;
    case SOURCE_I: s = GdipEnumerateMetafileSrcRectDestPointsI(g, mf, pi, test->count, &ri, unit, visit, &t, NULL); break;
    case POINT_F: s = GdipEnumerateMetafileSrcRectDestPoint(g, mf, p, &r, unit, visit, &t, NULL); break;
    case POINT_I: s = GdipEnumerateMetafileSrcRectDestPointI(g, mf, pi, &ri, unit, visit, &t, NULL); break;
    default: s = -1;
    }
    after = restored(g, test->clip);
    GdipDeleteGraphics(g);
    for (y = 0; y < H; y++) for (x = 0; x < W; x++) {
        int i;
        if (GdipBitmapGetPixel(bmp, x, y, &pixel)) {
            GdipDisposeImage(bmp);
            return 1;
        }
        for (i = 0; i < 4 && pixel != colors[i]; i++) {}
        n[i]++;
        diff += pixel != expected(test, x, y);
        hash = hash * 31 + pixel;
    }
    GdipDisposeImage(bmp);
    printf("%s s=%d play=%d calls=%d/%d/%08lx restored=%d colors=%d,%d,%d,%d,%d pixels=%08lx diff=%d\n",
           test->name, s, t.error, t.count, t.plus, t.hash, after, n[0], n[1], n[2], n[3], n[4], hash, diff);
    fflush(stdout);
    if (!check) return 0;
    if (!after || diff || t.error) return 1;
    if (test->count != 3) return !s || t.count;
    if (s != (test->stop ? 9 : 0)) return 1; /* 回调叫停答 Aborted：真 Windows 的 MetaStop/stop_* */
    if (test->method == DRAW) return 0;
    if (test->stop) return t.count != test->stop;
    if (test->method == BOX) *ref = t;
    return !t.count || (!test->skip && !t.plus) || t.count != ref->count ||
           t.plus != ref->plus || t.hash != ref->hash;
}

/* 据 CreateEnhMetaFile 和 GdipCreateMetafileFromEmf，录普通 GDI 记录。
 * 只读时对照原有矩形入口的记录类型、标志、长度和次序，画布应当仍为空白。 */
static int classic(int check)
{
    static const struct trial tests[] = {
        {"emf_box", BOX, 2,0,0,0,1,3}, {"emf_full", FULL, 2,0,0,0,1,3},
        {"emf_full_i", FULL_I, 2,0,0,0,1,3}, {"emf_src_i", SOURCE_I, 2,1,0,0,1,3},
        {"emf_point", POINT_F, 2,0,0,0,1,3}, {"emf_point_i", POINT_I, 2,0,0,0,1,3}
    };
    struct trace ref = {0};
    RECT frame = {0, 0, 850, 635};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
    HENHMETAFILE h;
    void *mf;
    unsigned i;
    int failed;
    if (!dc) return 1;
    failed = !Rectangle(dc, 2, 3, 20, 18);
    h = CloseEnhMetaFile(dc);
    if (!h) return 1;
    if (GdipCreateMetafileFromEmf(h, TRUE, &mf)) {
        DeleteEnhMetaFile(h);
        return 1;
    }
    for (i = 0; i < sizeof(tests)/sizeof(*tests); i++)
        failed |= run(mf, 0, 0, &tests[i], check, 0, &ref);
    GdipDisposeImage(mf);
    return failed || (check && (ref.plus || ref.count < 3));
}

int main(int argc, char **argv)
{
    static const struct trial tests[] = {
        {"box", BOX, 2,0,0,0,0,3}, {"src", SOURCE, 2,0,0,0,0,3},
        {"pt", SOURCE, 3,0,0,0,0,3}, {"inch", SOURCE, 4,0,0,0,0,3},
        {"doc", SOURCE, 5,0,0,0,0,3}, {"mm", SOURCE, 6,0,0,0,0,3},
        {"draw", DRAW, 4,0,0,0,0,3}, {"skew", SOURCE, 2,1,0,0,0,3},
        {"clip", SOURCE, 2,0,1,0,0,3}, {"box_i", BOX_I, 2,0,0,0,0,3},
        {"origin", ORIGIN, 2,0,0,0,0,3}, {"origin_i", ORIGIN_I, 2,0,0,0,0,3},
        {"crop", CROP, 4,0,0,0,0,3}, {"crop_i", CROP_I, 2,0,0,0,0,3},
        {"full", FULL, 2,0,0,0,0,3}, {"full_i", FULL_I, 2,0,0,0,0,3},
        {"slant", FULL, 2,1,0,0,0,3}, {"slant_i", FULL_I, 2,1,0,0,0,3},
        {"point", POINT_F, 2,0,0,0,0,3}, {"point_i", POINT_I, 2,0,0,0,0,3},
        {"point_mm", POINT_F, 6,0,0,0,0,3}, {"src_i", SOURCE_I, 2,0,0,0,0,3},
        {"skew_i", SOURCE_I, 2,1,0,0,0,3}, {"clip_i", SOURCE_I, 2,0,1,0,0,3},
        {"read", FULL_I, 2,0,0,0,1,3}, {"stop", FULL, 2,0,1,2,1,3},
        {"again", FULL_I, 2,0,0,0,0,3}, {"two", FULL_I, 2,0,0,0,0,2},
        {"zero", SOURCE_I, 2,0,0,0,0,0}
    };
    struct { UINT32 v; void *cb; BOOL a, b; } in = {1, NULL, FALSE, FALSE};
    ULONG_PTR token;
    void *mf = NULL;
    RectF bounds;
    float dx, dy;
    int unit, failed = 1;
    unsigned i;
    struct trace ref = {0};
    int check = argc == 2 && !strcmp(argv[1], "--check");
    int control = argc == 2 && !strcmp(argv[1], "--control");
    int dpi = argc == 2 && !strcmp(argv[1], "--dpi");
    if (argc != 1 && !check && !control && !dpi) return 2;
    if (GdiplusStartup(&token, &in, NULL)) return 1;
    if (!record(&mf) && !GdipGetImageHorizontalResolution(mf, &dx) &&
        !GdipGetImageVerticalResolution(mf, &dy) && dx > 0 && dy > 0 &&
        !GdipGetImageBounds(mf, &bounds, &unit)) {
        printf("frame %.2f %.2f %.2f %.2f unit=%d dpi=%.3f,%.3f\n",
               bounds.x, bounds.y, bounds.w, bounds.h, unit, dx, dy);
        failed = 0;
        for (i = 0; i < sizeof(tests)/sizeof(*tests); i++) {
            if (control && (tests[i].method == FULL || tests[i].method == FULL_I ||
                            tests[i].method > DRAW)) continue;
            if (dpi && tests[i].method != ORIGIN && tests[i].method != ORIGIN_I &&
                tests[i].method != POINT_F && tests[i].method != POINT_I) continue;
            failed |= run(mf, dx, dy, &tests[i], check, dpi, &ref);
        }
    }
    if (mf) GdipDisposeImage(mf);
    if (!control && !dpi) failed |= classic(check);
    GdiplusShutdown(token);
    if (check) printf("failed=%d\n", failed);
    return failed;
}
