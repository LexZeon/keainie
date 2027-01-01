/* 文档「IShellItemImageFactory::GetImage」「SIIGBF」：给一个文件、要多大、带什么标志，回来的图多大、什么格式、画了什么。
 * 图片文件全是自己画的；别的文件只记大小和透明的样子，不记像素。正中间那一点不记：真机把大的缩略图存成 JPEG 再拿出来，会晃。 */
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <thumbcache.h>
#include <stdio.h>
DEFINE_GUID(ThumbnailHandler, 0x7b2e650a, 0x8e20, 0x4f4a, 0xb0, 0x9e, 0x65, 0x97, 0xaf, 0xc7, 0x2f, 0xb0); /* BHID_ThumbnailHandler */
#include <string.h>

typedef struct { UINT32 v; void *cb; BOOL a, b; } Startup;
int WINAPI GdiplusStartup(ULONG_PTR *, const Startup *, void *);
int WINAPI GdipCreateBitmapFromScan0(INT, INT, INT, INT, BYTE *, void **);
int WINAPI GdipSaveImageToFile(void *, const WCHAR *, const CLSID *, const void *);
int WINAPI GdipDisposeImage(void *);

static WCHAR dir[MAX_PATH];

static const WCHAR *in_dir(const WCHAR *name) {
    static WCHAR path[MAX_PATH];
    wsprintfW(path, L"%s\\%s", dir, name);
    return path;
}

static void picture(const WCHAR *name, int w, int h, int kind) {
    /* 左上红、右上绿、左下蓝、右下：png 是半透明白，别的是白 */
    DWORD *px = malloc(w * h * 4);
    void *b;
    CLSID id = {0x557cf400, 0x1a04, 0x11d3, {0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e}};
    id.Data1 += kind; /* 0 bmp 1 jpeg 2 gif 5 tiff 6 png */
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++)
            px[y * w + x] = y < h / 2 ? (x < w / 2 ? 0xffff0000 : 0xff00ff00) : (x < w / 2 ? 0xff0000ff : kind == 6 ? 0x80ffffff : 0xffffffff);
    GdipCreateBitmapFromScan0(w, h, w * 4, 0x26200a, (BYTE *)px, &b);
    int s = GdipSaveImageToFile(b, in_dir(name), &id, NULL);
    if (s) printf("存不了 %ls %d\n", name, s);
    GdipDisposeImage(b); free(px);
}

static void file(const WCHAR *name, const void *bytes, DWORD size) {
    DWORD n;
    HANDLE f = CreateFileW(in_dir(name), GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, bytes, size, &n, NULL); CloseHandle(f);
}

/* 几种大小各一种颜色的图标 */
static void icon(const WCHAR *name) {
    static const int sizes[] = {16, 32, 48};
    static const DWORD colours[] = {0xffff0000, 0xff00ff00, 0xff0000ff};
    BYTE *all = calloc(1, 40000), *p = all + 6 + 3 * 16;
    ((WORD *)all)[1] = 1; ((WORD *)all)[2] = 3;
    for (int i = 0; i < 3; i++) {
        int s = sizes[i], mask = (s + 31) / 32 * 4 * s;
        BYTE *e = all + 6 + i * 16;
        BITMAPINFOHEADER h = {40, s, s * 2, 1, 32, 0, s * s * 4 + mask};
        e[0] = e[1] = s; *(WORD *)(e + 4) = 1; *(WORD *)(e + 6) = 32;
        *(DWORD *)(e + 8) = 40 + s * s * 4 + mask; *(DWORD *)(e + 12) = p - all;
        memcpy(p, &h, 40); p += 40;
        for (int k = 0; k < s * s; k++, p += 4) *(DWORD *)p = colours[i];
        p += mask;
    }
    file(name, all, p - all); free(all);
}

static void describe(HBITMAP b, int mine) {
    DIBSECTION d = {0};
    BITMAP m = {0};
    int got = GetObjectW(b, sizeof d, &d);
    GetObjectW(b, sizeof m, &m);
    printf("%ldx%ld %d位 行%ld %s%s", m.bmWidth, m.bmHeight, m.bmBitsPixel, m.bmWidthBytes, got == sizeof d ? "DIB" : "设备图", got == sizeof d && d.dsBmih.biHeight < 0 ? "从上到下" : "");
    int w = m.bmWidth, h = abs(m.bmHeight);
    if (w <= 0 || h <= 0 || w > 2000 || h > 2000) return;
    DWORD *px = malloc(w * h * 4);
    BITMAPINFO i = {{40, w, -h, 1, 32, 0}};
    HDC dc = GetDC(NULL);
    GetDIBits(dc, b, 0, h, px, &i, DIB_RGB_COLORS);
    ReleaseDC(NULL, dc);
    int none = 0, full = 0, l = w, t = h, r = -1, bo = -1, over = 0;
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
        DWORD c = px[y * w + x], a = c >> 24;
        none += !a; full += a == 255;
        if (a) { if (x < l) l = x; if (x > r) r = x; if (y < t) t = y; if (y > bo) bo = y; }
        if ((c & 255) > a || (c >> 8 & 255) > a || (c >> 16 & 255) > a) over = 1;
    }
    if (mine) {
        printf(" 空%d 实%d 占 %d,%d-%d,%d%s", none, full, l, t, r, bo, over ? " 没乘透明度" : "");
        if (r >= l) {
            int cw = r - l + 1, ch = bo - t + 1;
            printf(" 角 %08lx %08lx %08lx %08lx", px[(t + ch / 5) * w + l + cw / 5], px[(t + ch / 5) * w + r - cw / 5],
                   px[(bo - ch / 5) * w + l + cw / 5], px[(bo - ch / 5) * w + r - cw / 5]);
        }
    } else printf(" %s", none == w * h ? "全空" : none ? "有透明" : "没透明");
    free(px);
}

static void get(const WCHAR *path, const char *name, int w, int h, int flags, int mine) {
    IShellItemImageFactory *f;
    HBITMAP b = (HBITMAP)0x1234;
    SIZE s = {w, h};
    HRESULT hr = SHCreateItemFromParsingName(path, NULL, &IID_IShellItemImageFactory, (void **)&f);
    if (hr) { printf("%s 建不出 %lx\n", name, hr); return; }
    hr = IShellItemImageFactory_GetImage(f, s, flags, &b);
    printf("%s %dx%d 标志%x\t%lx ", name, w, h, flags, hr);
    if (!hr && b) { describe(b, mine); DeleteObject(b); } else printf(b == (HBITMAP)0x1234 ? "没动" : b ? "别的" : "空");
    printf("\n"); fflush(stdout);
    IShellItemImageFactory_Release(f);
}

static void handler(const WCHAR *path, const char *name, int size) {
    IShellItem *item;
    IThumbnailProvider *p = NULL;
    IExtractImage *x = NULL;
    HBITMAP b = NULL;
    WTS_ALPHATYPE a = 9;
    if (SHCreateItemFromParsingName(path, NULL, &IID_IShellItem, (void **)&item)) return;
    HRESULT hr = IShellItem_BindToHandler(item, NULL, &ThumbnailHandler, &IID_IThumbnailProvider, (void **)&p);
    printf("%s 缩略图处理 %lx", name, hr);
    if (!hr) { hr = IThumbnailProvider_GetThumbnail(p, size, &b, &a); printf(" 取%d %lx 透明%d ", size, hr, a); if (!hr) describe(b, 1); IThumbnailProvider_Release(p); }
    hr = IShellItem_BindToHandler(item, NULL, &ThumbnailHandler, &IID_IExtractImage, (void **)&x);
    printf(" | 老接口 %lx\n", hr);
    if (x) IExtractImage_Release(x);
    IThumbnailCache *c; ISharedBitmap *sb = NULL;
    hr = CoCreateInstance(&CLSID_LocalThumbnailCache, NULL, CLSCTX_INPROC_SERVER, &IID_IThumbnailCache, (void **)&c);
    printf("%s 缓存 %lx", name, hr);
    if (!hr) {
        WTS_CACHEFLAGS fl = 0;
        hr = IThumbnailCache_GetThumbnail(c, item, size, WTS_EXTRACT, &sb, &fl, NULL);
        printf(" 取 %lx 标志%x ", hr, fl);
        if (!hr) { SIZE s; ISharedBitmap_GetSize(sb, &s); ISharedBitmap_GetFormat(sb, &a); printf("%ldx%ld 透明%d ", s.cx, s.cy, a); b = NULL; if (!ISharedBitmap_GetSharedBitmap(sb, &b)) describe(b, 1); ISharedBitmap_Release(sb); }
        IThumbnailCache_Release(c);
    }
    printf("\n"); fflush(stdout);
    IShellItem_Release(item);
}

/* 资源管理器「始终显示图标，从不显示缩略图」那个开关：服务器版默认开着，平常的电脑默认关着 */
static void icons_only(int on) {
    SHELLSTATEW st = {0};
    DWORD v = on;
    HKEY k;
    RegCreateKeyW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced", &k);
    RegSetValueExW(k, L"IconsOnly", 0, REG_DWORD, (BYTE *)&v, 4); RegCloseKey(k);
    st.fIconsOnly = on;
    SHGetSetSettings((SHELLSTATEA *)&st, SSF_ICONSONLY, TRUE);
}

int main(int argc, char **argv) {
    static const int sides[] = {16, 32, 48, 64, 96, 128, 256, 300};
    static const int flags[] = {0, 1, 2, 4, 5, 8, 9, 0x10, 0x20, 0x21, 0x40, 0x80, 0x100, 0x108, 0x104, 0xc, 0x200, 0x28};
    static const WCHAR *const pics[] = {L"wide.png", L"tall.jpg", L"small.bmp", L"mid.gif", L"wide.tif"};
    static const char *const names[] = {"wide.png", "tall.jpg", "small.bmp", "mid.gif", "wide.tif"};
    const char *what = argc > 1 ? argv[1] : "pics";
    ULONG_PTR token;
    Startup s = {1};
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    GdiplusStartup(&token, &s, NULL);
    GetTempPathW(MAX_PATH, dir); wsprintfW(dir + lstrlenW(dir), L"fi%lu", GetCurrentProcessId()); CreateDirectoryW(dir, NULL);
    icons_only(!strcmp(what, "off"));
    picture(L"wide.png", 400, 200, 6); picture(L"tall.jpg", 90, 300, 1); picture(L"small.bmp", 20, 12, 0);
    picture(L"mid.gif", 100, 100, 2); picture(L"wide.tif", 300, 150, 5);
    file(L"note.txt", "hello\r\n", 7); file(L"nothing.zzq", "?", 1); file(L"broken.png", "not a picture", 13); file(L"empty.jpg", "", 0);
    icon(L"three.ico"); CreateDirectoryW(in_dir(L"folder"), NULL);
    if (!strcmp(what, "pics")) {
        for (int p = 0; p < 5; p++) for (int i = 0; i < (int)ARRAYSIZE(sides); i++) get(in_dir(pics[p]), names[p], sides[i], sides[i], 0, 1);
        for (int p = 0; p < 3; p++) { get(in_dir(pics[p]), names[p], 100, 50, 0, 1); get(in_dir(pics[p]), names[p], 50, 100, 0, 1); get(in_dir(pics[p]), names[p], 64, 64, 8, 1); get(in_dir(pics[p]), names[p], 64, 64, 4, 0); }
    } else if (!strcmp(what, "flags")) {
        for (int p = 0; p < 3; p++) for (int i = 0; i < (int)ARRAYSIZE(flags); i++) get(in_dir(pics[p]), names[p], 64, 64, flags[i], !(flags[i] & 4));
        get(in_dir(L"small.bmp"), "small.bmp", 64, 64, 0x101, 1); get(in_dir(L"small.bmp"), "small.bmp", 64, 64, 0x120, 1); get(in_dir(L"wide.png"), "wide.png", 1000, 1000, 0, 1); get(in_dir(L"wide.png"), "wide.png", 1000, 1000, 0x100, 1);
    } else if (!strcmp(what, "icons")) {
        for (int i = 0; i < (int)ARRAYSIZE(sides); i++) { get(in_dir(L"three.ico"), "three.ico", sides[i], sides[i], 0, 1); get(in_dir(L"three.ico"), "three.ico", sides[i], sides[i], 4, 1); }
        for (int i = 0; i < (int)ARRAYSIZE(flags); i++) get(in_dir(L"three.ico"), "three.ico", 40, 40, flags[i], 1);
        get(in_dir(L"three.ico"), "three.ico", 40, 20, 0, 1); get(in_dir(L"three.ico"), "three.ico", 40, 20, 4, 1);
    } else if (!strcmp(what, "others")) {
        static const WCHAR *const files[] = {L"note.txt", L"nothing.zzq", L"broken.png", L"empty.jpg", L"folder"};
        static const char *const fn[] = {"note.txt", "nothing.zzq", "broken.png", "empty.jpg", "folder"};
        for (int p = 0; p < 5; p++) { for (int i = 0; i < (int)ARRAYSIZE(sides); i++) get(in_dir(files[p]), fn[p], sides[i], sides[i], 0, 0);
            for (int i = 1; i < (int)ARRAYSIZE(flags); i++) get(in_dir(files[p]), fn[p], 64, 64, flags[i], 0); }
        get(L"C:\\", "盘", 64, 64, 0, 0); get(L"C:\\", "盘", 64, 64, 8, 0);
        get(L"C:\\Windows\\System32\\cmd.exe", "exe", 64, 64, 0, 0); get(L"C:\\Windows\\System32\\cmd.exe", "exe", 64, 64, 8, 0); get(L"C:\\Windows\\System32\\cmd.exe", "exe", 20, 20, 4, 0);
        get(L"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "电脑", 64, 64, 0, 0);
    } else if (!strcmp(what, "odd")) {
        static const SIZE odd[] = {{0, 0}, {0, 64}, {64, 0}, {-1, -1}, {-64, 64}, {1, 1}, {5, 3}, {2561, 2561}};
        for (int i = 0; i < (int)ARRAYSIZE(odd); i++) { get(in_dir(L"wide.png"), "wide.png", odd[i].cx, odd[i].cy, 0, 1); get(in_dir(L"note.txt"), "note.txt", odd[i].cx, odd[i].cy, 0, 0); }
        handler(in_dir(L"wide.png"), "wide.png", 64); handler(in_dir(L"small.bmp"), "small.bmp", 64); handler(in_dir(L"note.txt"), "note.txt", 64); handler(in_dir(L"broken.png"), "broken.png", 64); handler(in_dir(L"folder"), "folder", 64); handler(in_dir(L"three.ico"), "three.ico", 64);
    }
    if (!strcmp(what, "off")) for (int p = 0; p < 2; p++) for (int i = 0; i < (int)ARRAYSIZE(flags); i++) get(in_dir(pics[p]), names[p], 64, 64, flags[i], flags[i] & 8 && !(flags[i] & 4));
    if (!strcmp(what, "box")) {
        static const SIZE boxes[] = {{100, 50}, {50, 100}, {64, 0}, {0, 64}, {200, 30}, {30, 200}, {7, 5}, {1, 1}, {400, 200}, {500, 500}, {90, 300}, {-5, 20}};
        static const int which[] = {0, 8, 0x28, 0x108, 0x128};
        for (int p = 0; p < 3; p++) for (int i = 0; i < (int)ARRAYSIZE(boxes); i++) for (int f = 0; f < (int)ARRAYSIZE(which); f++)
            get(in_dir(pics[p]), names[p], boxes[i].cx, boxes[i].cy, which[f], 1);
    }
    if (!strcmp(what, "bigger")) {
        static const int want[] = {1, 15, 16, 17, 31, 32, 33, 48, 49, 64, 96, 97, 200, 256, 257, 300};
        for (int p = 0; p < 2; p++) for (int i = 0; i < (int)ARRAYSIZE(want); i++) { get(in_dir(pics[p]), names[p], want[i], want[i], 9, 1); get(in_dir(pics[p]), names[p], want[i], want[i] / 2, 9, 1); }
        for (int i = 0; i < (int)ARRAYSIZE(want); i++) get(in_dir(pics[0]), names[0], want[i], want[i], 0x29, 1);
        for (int i = 0; i < (int)ARRAYSIZE(want); i++) get(in_dir(pics[2]), names[2], want[i], want[i], 0x109, 1);
    }
    if (!strcmp(what, "crop")) {
        /* 第几列、第几行记在颜色里，看裁的是哪一块 */
        static const SIZE sizes[] = {{60, 300}, {60, 90}, {60, 66}, {100, 200}, {200, 250}, {300, 60}, {90, 60}, {200, 100}, {250, 200}, {100, 100}};
        for (int i = 0; i < (int)ARRAYSIZE(sizes); i++) for (int m = 0; m < 2; m++) {
            int w = sizes[i].cx, h = sizes[i].cy, side = m ? w : min(w, h);
            DWORD *px = malloc(w * h * 4);
            void *b;
            CLSID id = {0x557cf400, 0x1a04, 0x11d3, {0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e}};
            WCHAR name[30];
            IShellItemImageFactory *f;
            HBITMAP got = NULL;
            SIZE want = {side, side};
            for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) px[y * w + x] = 0xff000000 | (x >> 8) << 17 | (y >> 8) << 16 | (x & 255) << 8 | (y & 255);
            GdipCreateBitmapFromScan0(w, h, w * 4, 0x26200a, (BYTE *)px, &b); wsprintfW(name, L"crop%d_%d.bmp", i, m);
            GdipSaveImageToFile(b, in_dir(name), &id, NULL); GdipDisposeImage(b); free(px);
            SHCreateItemFromParsingName(in_dir(name), NULL, &IID_IShellItemImageFactory, (void **)&f);
            HRESULT hr = IShellItemImageFactory_GetImage(f, want, m ? 0x48 : 0x28, &got);
            printf("%dx%d %s%d\t%lx ", w, h, m ? "宽" : "方", side, hr);
            if (!hr) {
                DIBSECTION d;
                GetObjectW(got, sizeof d, &d);
                int gw = d.dsBm.bmWidth, gh = d.dsBm.bmHeight;
                DWORD *bits = d.dsBm.bmBits, a = bits[(gh - 1) * gw], z = bits[gw - 1]; /* 左上、右下 */
                printf("%dx%d 从 %lu,%lu 到 %lu,%lu", gw, gh, (a >> 8 & 255) | (a >> 17 & 1) << 8, (a & 255) | (a >> 16 & 1) << 8, (z >> 8 & 255) | (z >> 17 & 1) << 8, (z & 255) | (z >> 16 & 1) << 8);
                DeleteObject(got);
            }
            printf("\n"); fflush(stdout);
            IShellItemImageFactory_Release(f); DeleteFileW(in_dir(name));
        }
    }
    if (!strcmp(what, "turned")) for (int way = 0; way < 10; way++) {
        /* 照片里记着拍的时候怎么拿的相机（EXIF 274） */
        BYTE exif[] = {0xff, 0xe1, 0, 34, 'E', 'x', 'i', 'f', 0, 0, 'I', 'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, way, 0, 0, 0, 0, 0, 0, 0};
        BYTE *all = malloc(200000);
        DWORD n = 0;
        HANDLE h = CreateFileW(in_dir(L"tall.jpg"), GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
        char name[20];
        WCHAR wide[20];
        ReadFile(h, all + sizeof exif, 190000, &n, NULL); CloseHandle(h);
        memmove(all, all + sizeof exif, 2); memcpy(all + 2, exif, sizeof exif);
        sprintf(name, "way%d.jpg", way); wsprintfW(wide, L"way%d.jpg", way);
        file(wide, all, n + sizeof exif); free(all);
        get(in_dir(wide), name, 96, 96, 8, 1); get(in_dir(wide), name, 60, 60, 0x28, 1);
        DeleteFileW(in_dir(wide));
    }
    fflush(stdout);
    icons_only(0);
    for (int p = 0; p < 5; p++) DeleteFileW(in_dir(pics[p]));
    DeleteFileW(in_dir(L"note.txt")); DeleteFileW(in_dir(L"nothing.zzq")); DeleteFileW(in_dir(L"broken.png")); DeleteFileW(in_dir(L"empty.jpg")); DeleteFileW(in_dir(L"three.ico"));
    RemoveDirectoryW(in_dir(L"folder")); RemoveDirectoryW(dir);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
