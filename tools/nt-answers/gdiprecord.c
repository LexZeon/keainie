/* SPDX-License-Identifier: MIT
 * 据微软 Metafile 构造函数、GetHENHMETAFILE、ENHMETAHEADER、ISequentialStream::Write。
 * 同一张图分别录到内存、文件、流。比较交回的图与写出的字节，再载入画到内存位图。
 * 默认问真机，--check 验底座，--bounds 单问普通 EMF 的矩形自动取框，--edges 问错误和空文件。
 * --reenter 只在底座自验，写流时尝试再次关闭正在结束的画布。-lgdiplus -lgdi32 -lole32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

typedef struct { float x, y, w, h; } RectF;
typedef struct { int x, y, w, h; } RectI;
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
#define RECORD(name, dst, rect) API(RecordMetafile##name, dst, HDC, int, const rect *, int, const WCHAR *, void **)
RECORD(FileName, const WCHAR *, RectF);
RECORD(FileNameI, const WCHAR *, RectI);
RECORD(Stream, IStream *, RectF);
RECORD(StreamI, IStream *, RectI);
API(RecordMetafile, HDC, int, const RectF *, int, const WCHAR *, void **);
API(RecordMetafileI, HDC, int, const RectI *, int, const WCHAR *, void **);
API(GetImageGraphicsContext, void *, void **);
API(GetHemfFromMetafile, void *, HENHMETAFILE *);
API(CreateMetafileFromEmf, HENHMETAFILE, BOOL, void **);
API(CreateBitmapFromScan0, int, int, int, int, BYTE *, void **);
API(BitmapGetPixel, void *, int, int, DWORD *);
API(DrawImageRectI, void *, void *, int, int, int, int);
API(DeleteGraphics, void *);
API(DisposeImage, void *);
API(CreateSolidFill, DWORD, void **);
API(DeleteBrush, void *);
API(FillRectangleI, void *, void *, int, int, int, int);
API(SetPageUnit, void *, int);
API(GetDC, void *, HDC *);
API(ReleaseDC, void *, HDC);

enum { MEMORY, FILE_OUT, STREAM };
enum { NORMAL, SHORT_WRITE, NO_SPACE, ZERO_WRITE, ABANDON };
enum { PIXEL = 2, EMF = 3, ONLY = 4, DUAL = 5, CAP = 32768 };
struct sink {
    IStream iface;
    IStream *mem;
    LONG refs;
    int mode, writes, counts, nested;
    void *closing;
};
static ULONG WINAPI add(IStream *s) { return InterlockedIncrement(&((struct sink *)s)->refs); }
static ULONG WINAPI release(IStream *s) { return InterlockedDecrement(&((struct sink *)s)->refs); }
static HRESULT WINAPI query(IStream *s, REFIID iid, void **out)
{
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_ISequentialStream)
        && !IsEqualIID(iid, &IID_IStream)) return E_NOINTERFACE;
    *out = s;
    add(s);
    return S_OK;
}
#define MEM(s) (((struct sink *)(s))->mem)
static HRESULT WINAPI put(IStream *s, const void *p, ULONG n, ULONG *done)
{
    struct sink *o = (struct sink *)s;
    if (n) {
        if (o->closing) {
            void *g = o->closing;
            o->closing = NULL;
            o->nested = GdipDeleteGraphics(g);
        }
        o->writes++;
        o->counts += !!done;
        if (o->mode == SHORT_WRITE) n--;
        if (o->mode == ZERO_WRITE) n = 0;
        if (o->mode == NO_SPACE) {
            if (done) *done = 0;
            return STG_E_MEDIUMFULL;
        }
    }
    return IStream_Write(o->mem, p, n, done);
}
static HRESULT WINAPI get(IStream *s, void *p, ULONG n, ULONG *r) { return IStream_Read(MEM(s), p, n, r); }
static HRESULT WINAPI seek(IStream *s, LARGE_INTEGER n, DWORD whence, ULARGE_INTEGER *pos)
{ return IStream_Seek(MEM(s), n, whence, pos); }
static HRESULT WINAPI resize(IStream *s, ULARGE_INTEGER n) { return IStream_SetSize(MEM(s), n); }
static HRESULT WINAPI copy(IStream *s, IStream *d, ULARGE_INTEGER n, ULARGE_INTEGER *r, ULARGE_INTEGER *w)
{ return IStream_CopyTo(MEM(s), d, n, r, w); }
static HRESULT WINAPI commit(IStream *s, DWORD flags) { return IStream_Commit(MEM(s), flags); }
static HRESULT WINAPI revert(IStream *s) { return IStream_Revert(MEM(s)); }
static HRESULT WINAPI lock(IStream *s, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD f)
{ return IStream_LockRegion(MEM(s), a, b, f); }
static HRESULT WINAPI unlock(IStream *s, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD f)
{ return IStream_UnlockRegion(MEM(s), a, b, f); }
static HRESULT WINAPI info(IStream *s, STATSTG *st, DWORD flags) { return IStream_Stat(MEM(s), st, flags); }
static HRESULT WINAPI clone(IStream *s, IStream **out) { return IStream_Clone(MEM(s), out); }
static IStreamVtbl vt = {query, add, release, get, put, seek, resize, copy, commit, revert, lock, unlock, info, clone};

static int bounds, reenter;
static int paint(void *g, int type)
{
    void *brush;
    int s;
    if (type == EMF) {
        HDC dc;
        if (GdipGetDC(g, &dc)) return 1;
        s = bounds ? !Rectangle(dc, 2, 3, 24, 20) : !PatBlt(dc, 2, 3, 22, 17, BLACKNESS);
        return GdipReleaseDC(g, dc) || s;
    }
    if (GdipSetPageUnit(g, PIXEL) || GdipCreateSolidFill(0xff1284e7, &brush)) return 1;
    s = GdipFillRectangleI(g, brush, 0, 0, 32, 24);
    GdipDeleteBrush(brush);
    if (s || GdipCreateSolidFill(0xffc02b09, &brush)) return 1;
    s = GdipFillRectangleI(g, brush, 8, 6, 16, 12);
    GdipDeleteBrush(brush);
    return s;
}

static int replay(const BYTE *data, UINT n)
{
    HENHMETAFILE emf = SetEnhMetaFileBits(n, data);
    void *mf = NULL, *bmp = NULL, *g = NULL;
    int x, y, bad = -1;
    if (!emf) return -1;
    if (GdipCreateMetafileFromEmf(emf, FALSE, &mf) ||
        GdipCreateBitmapFromScan0(32, 24, 0, 0x26200a, NULL, &bmp) ||
        GdipGetImageGraphicsContext(bmp, &g) || GdipSetPageUnit(g, PIXEL) ||
        GdipDrawImageRectI(g, mf, 0, 0, 32, 24)) goto end;
    GdipDeleteGraphics(g);
    g = NULL;
    bad = 0;
    for (y = 0; y < 24; ++y) for (x = 0; x < 32; ++x) {
        DWORD p, color = x >= 8 && x < 24 && y >= 6 && y < 18 ? 0xffc02b09 : 0xff1284e7;
        bad += GdipBitmapGetPixel(bmp, x, y, &p) || p != color;
    }
end:
    if (g) GdipDeleteGraphics(g);
    if (bmp) GdipDisposeImage(bmp);
    if (mf) GdipDisposeImage(mf);
    DeleteEnhMetaFile(emf);
    return bad;
}

/* GDI+ 只收一个以零结尾的说明。后面的哨兵不能进文件。 */
static const WCHAR text[] = L"\x753b\x56fe\0outside\0";
static int failures, cases, lost, leaked, mismatched, points, unsupported;
/* [MS-EMF] 的 Header、EOF 和 [MS-EMFPLUS] 的 Header、EndOfFile。
 * 空图也要能逐条走到文件尾。这里只解析本题自己写出的数据。 */
static int complete(const BYTE *data, DWORD n, int type)
{
    DWORD at = 0, last = 0, plus = 0;
    while (at < n) {
        EMR r;
        if (n - at < sizeof(r)) return 0;
        memcpy(&r, data + at, sizeof(r));
        if (r.nSize < sizeof(r) || r.nSize > n - at || (!at && r.iType != EMR_HEADER)) return 0;
        if (r.iType == EMR_GDICOMMENT && r.nSize >= 16 && !memcmp(data + at + 12, "EMF+", 4)) {
            DWORD pos = 16, len;
            memcpy(&len, data + at + 8, 4);
            if (len < 4 || len > r.nSize - 12) return 0;
            while (pos < len + 12) {
                WORD id;
                DWORD size;
                if (len + 12 - pos < 12) return 0;
                memcpy(&id, data + at + pos, 2);
                memcpy(&size, data + at + pos + 4, 4);
                if (size < 12 || size > len + 12 - pos || (!plus && id != 0x4001)) return 0;
                plus = id;
                pos += size;
            }
        }
        last = r.iType;
        at += r.nSize;
    }
    return last == EMR_EOF && (type == EMF ? !plus : plus == 0x4002);
}

/* 只用本进程新建的临时文件。先拒绝错误单位，再试独占文件，最后不取画布直接释放。 */
static void edges(HDC dc, int type, int integer)
{
    WCHAR dir[MAX_PATH], path[MAX_PATH] = {0};
    RectI ri = {-8, 5, 32, 24};
    RectF rf = {-8, 5, 32, 24};
    void *mf = NULL;
    BYTE data[CAP];
    HANDLE file = INVALID_HANDLE_VALUE;
    DWORD len = GetTempPathW(MAX_PATH, dir), n = 0;
    int invalid = -1, locked = -1, start = -1, finish = -1, valid = 0;
    cases++;
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"rec", 0, path)) goto end;
#define OPEN(unit) (integer ? GdipRecordMetafileFileNameI(path, dc, type, &ri, unit, NULL, &mf) \
                            : GdipRecordMetafileFileName(path, dc, type, &rf, unit, NULL, &mf))
    invalid = OPEN(99);
    if (!invalid) { GdipDisposeImage(mf); goto end; }
    file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) goto end;
    locked = OPEN(PIXEL);
    if (!locked) { GdipDisposeImage(mf); goto end; }
    CloseHandle(file);
    file = INVALID_HANDLE_VALUE;
    start = OPEN(PIXEL);
#undef OPEN
    if (start) goto end;
    finish = GdipDisposeImage(mf);
    if (finish) goto end;
    file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (file != INVALID_HANDLE_VALUE && ReadFile(file, data, CAP, &n, NULL)) valid = complete(data, n, type);
end:
    if (file != INVALID_HANDLE_VALUE) CloseHandle(file);
    if (path[0] && !DeleteFileW(path)) valid = 0;
    printf("edges type=%d i=%d invalid=%d locked=%d empty=%d/%d bytes=%lu complete=%d\n",
           type, integer, invalid, locked, start, finish, n, valid);
    failures += !valid;
}

static void trial(HDC dc, int dst, int integer, int type, int unit, int mode)
{
    RectI ri = {0, 0, 32, 24};
    RectF rf = {0, 0, 32, 24};
    const RectI *i = unit ? &ri : NULL;
    const RectF *f = unit ? &rf : NULL;
    const WCHAR *desc = unit == PIXEL ? text : NULL;
    int frame_unit = unit ? unit : PIXEL;
    static RECTL frames[DUAL + 1][8];
    struct sink o = {.iface = {&vt}, .refs = 1, .mode = mode};
    WCHAR dir[MAX_PATH], path[MAX_PATH] = {0};
    HENHMETAFILE emf = NULL;
    void *mf = NULL, *g = NULL;
    BYTE saved[CAP], bits[CAP];
    ENHMETAHEADER h = {0};
    ULONG n = 0;
    UINT bytes = 0;
    int start = -1, draw = -1, finish = -1, same = 0, pixels = 0, extra = 0, bad = 1;
    cases++;
    if (dst == FILE_OUT) {
        DWORD len = GetTempPathW(MAX_PATH, dir);
        if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"rec", 0, path)) goto end;
        start = integer ? GdipRecordMetafileFileNameI(path, dc, type, i, frame_unit, desc, &mf)
                        : GdipRecordMetafileFileName(path, dc, type, f, frame_unit, desc, &mf);
    } else if (dst == STREAM) {
        if (FAILED(CreateStreamOnHGlobal(NULL, TRUE, &o.mem))) goto end;
        start = integer ? GdipRecordMetafileStreamI(&o.iface, dc, type, i, frame_unit, desc, &mf)
                        : GdipRecordMetafileStream(&o.iface, dc, type, f, frame_unit, desc, &mf);
    } else {
        start = integer ? GdipRecordMetafileI(dc, type, i, frame_unit, desc, &mf)
                        : GdipRecordMetafile(dc, type, f, frame_unit, desc, &mf);
    }
    if (start) { unsupported += start == 6; goto end; }
    if (mode == ABANDON) { bad = 0; goto end; }
    if (GdipGetImageGraphicsContext(mf, &g)) goto end;
    draw = paint(g, type);
    if (reenter) o.closing = g;
    finish = GdipDeleteGraphics(g);
    o.closing = NULL;
    if (draw) goto end;
    if (!mode) {
        WCHAR description[64] = {0};
        UINT j, size;
        if (finish || GdipGetHemfFromMetafile(mf, &emf) || !GetEnhMetaFileHeader(emf, sizeof(h), &h)) goto end;
        bytes = GetEnhMetaFileBits(emf, 0, NULL);
        if (!bytes || bytes > CAP || GetEnhMetaFileBits(emf, bytes, bits) != bytes) goto end;
        size = GetEnhMetaFileDescriptionW(emf, 64, description);
        for (j = 0; j < size && j < 64; ++j) extra |= description[j] == 'o';
        if (desc && (!size || size > 64 || !wmemchr(description, text[0], size))) goto end;
    }
    if (dst == STREAM) {
        LARGE_INTEGER zero = {0};
        if (FAILED(IStream_Seek(o.mem, zero, STREAM_SEEK_SET, NULL)) ||
            FAILED(IStream_Read(o.mem, saved, CAP, &n))) goto end;
    } else if (dst == FILE_OUT) {
        HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        BOOL ok;
        if (file == INVALID_HANDLE_VALUE) goto end;
        ok = ReadFile(file, saved, CAP, &n, NULL);
        CloseHandle(file);
        if (!ok) goto end;
    } else {
        memcpy(saved, bits, bytes);
        n = bytes;
    }
    if (mode) {
        lost += !finish;
        bad = !finish || !o.writes;
    } else {
        same = bytes == n && !memcmp(bits, saved, n);
        if (dst == MEMORY && !integer) frames[type][unit] = h.rclFrame;
        else if (!reenter && memcmp(&frames[type][unit], &h.rclFrame, sizeof(h.rclFrame))) same = 0;
        mismatched += !same;
        leaked += extra;
        if (type != EMF && (unit == PIXEL || !unit) && n) {
            pixels = replay(saved, n);
            if (!pixels) points += 32 * 24;
        }
        bad = !same || extra || pixels || !complete(saved, n, type) || h.nBytes != n || h.rclFrame.right <= h.rclFrame.left ||
              h.rclFrame.bottom <= h.rclFrame.top;
    }
end:
    if (emf) DeleteEnhMetaFile(emf);
    if (!start && mf && GdipDisposeImage(mf)) bad = 1;
    if (path[0] && !DeleteFileW(path)) bad = 1;
    if (o.mem) IStream_Release(o.mem);
    if (reenter && o.nested <= 0) bad = 1;
    bad |= o.refs != 1 || (mode == ABANDON && o.writes);
    printf("dst=%d i=%d type=%d unit=%d mode=%d status=%d/%d/%d bounds=%ld,%ld,%ld,%ld frame=%ld,%ld,%ld,%ld desc=%lu extra=%d "
           "bytes=%lu/%u same=%d pixels=%d writes=%d counts=%d nested=%d refs=%ld bad=%d\n",
           dst, integer, type, unit, mode, start, draw, finish, h.rclBounds.left, h.rclBounds.top,
           h.rclBounds.right, h.rclBounds.bottom, h.rclFrame.left, h.rclFrame.top,
           h.rclFrame.right, h.rclFrame.bottom, h.nDescription, extra, n, bytes, same, pixels,
           o.writes, o.counts, o.nested, o.refs, bad);
    failures += !!bad;
}

int main(int argc, char **argv)
{
    struct { UINT v; void *cb; BOOL a, b; } input = {1, NULL, FALSE, FALSE};
    ULONG_PTR token;
    HDC dc;
    int d, i, t, m, u, edge = argc == 2 && !strcmp(argv[1], "--edges");
    bounds = argc == 2 && !strcmp(argv[1], "--bounds");
    reenter = argc == 2 && !strcmp(argv[1], "--reenter");
    if (argc > 2 || (argc == 2 && !reenter && !edge && !bounds && strcmp(argv[1], "--check"))) return 2;
    if (GdiplusStartup(&token, &input, NULL)) return 1;
    dc = CreateCompatibleDC(NULL);
    if (!dc) return 1;
    for (t = EMF; t <= DUAL; ++t) for (i = 0; i <= 1; ++i) {
        if (reenter) {
            for (m = NORMAL; m < ABANDON; ++m) trial(dc, STREAM, i, t, PIXEL, m);
            continue;
        }
        if (edge) { edges(dc, t, i); continue; }
        if (bounds) {
            if (t == EMF) for (d = MEMORY; d <= STREAM; ++d) trial(dc, d, i, t, 0, NORMAL);
            continue;
        }
        for (u = 0; u <= 7; ++u) if (u != 1)
            for (d = MEMORY; d <= STREAM; ++d) trial(dc, d, i, t, u, NORMAL);
        for (m = SHORT_WRITE; m <= ABANDON; ++m) trial(dc, STREAM, i, t, PIXEL, m);
    }
    DeleteDC(dc);
    GdiplusShutdown(token);
    printf("cases=%d unsupported=%d mismatched=%d extra=%d false_ok=%d points=%d failures=%d\n",
           cases, unsupported, mismatched, leaked, lost, points, failures);
    return argc == 2 && !bounds && failures ? 1 : 0;
}
