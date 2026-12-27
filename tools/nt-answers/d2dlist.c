// 画到一半换画到哪（SetTarget）：换到命令列表、换回来、套着换，画的进了谁、Close 答什么、状态带不带过去
// SPDX-License-Identifier: MIT
// x86_64-w64-mingw32-gcc -O2 -static d2dlist.c -o d2dlist.exe -ld2d1 -ld3d11 -ldxguid -luuid -lole32
// Learn「ID2D1DeviceContext::SetTarget」「ID2D1CommandList::Close」「ID2D1DeviceContext::GetTarget」。每段一个新的上下文。
#include "d2dprobe.h"
#define SLOT(o, n, ret, ...) ((ret (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
#define RT ((ID2D1RenderTarget *)dc)
#define SETTARGET(t) SLOT(dc, 74, void, void *)(dc, t)
#define GETTARGET(t) SLOT(dc, 75, void, void **)(dc, t)
static const char *part;
static ID2D1Device *device;
static ID2D1Bitmap1 *back, *second, *cpu;
static ID2D1SolidColorBrush *red, *blue;
static UINT64 tag1, tag2;

static HRESULT surface(UINT options, ID2D1Bitmap1 **out) {
    D2D1_BITMAP_PROPERTIES1 p = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, options, NULL};
    D2D1_SIZE_U size = {16, 16};
    return SLOT(dc, 57, HRESULT, D2D1_SIZE_U, const void *, UINT32, const void *, void *)(dc, size, NULL, 0, &p, out);
}

static ID2D1CommandList *list(void) {
    ID2D1CommandList *l = NULL;
    HRESULT hr = SLOT(dc, 67, HRESULT, void *)(dc, &l);
    if (FAILED(hr)) printf("%s/list\t%08lx\n", part, hr);
    return l;
}

static void rect(float x, float y, ID2D1SolidColorBrush *b) {
    D2D1_RECT_F r = {x, y, x + 4, y + 4};
    CALL(RT, FillRectangle, &r, (ID2D1Brush *)b);
}

static void paint(void *image, float x, float y) {
    D2D1_POINT_2F at = {x, y};
    SLOT(dc, 83, void, void *, const D2D1_POINT_2F *, const D2D1_RECT_F *, int, int)(dc, image, &at, NULL, 0, 0);
}

static void ask(const char *what, HRESULT hr) { printf("%s/%s\t%08lx\n", part, what, hr); }

static void now(const char *what, const char *const *names, void *const *all, int n) {
    IUnknown *t = NULL;
    const char *who = "别的";
    D2D1_SIZE_U px = {0};
    D2D1_MATRIX_3X2_F m;
    GETTARGET((void **)&t);
    if (!t) who = "空";
    for (int i = 0; i < n; i++) if (t && (void *)t == all[i]) who = names[i];
    DROP(t);
    SLOT(dc, 54, void, D2D1_SIZE_U *)(dc, &px);
    CALL(RT, GetTransform, &m);
    printf("%s/%s\t在 %s 大小 %u,%u 移到 %g,%g\n", part, what, who, px.width, px.height, m._31, m._32);
}

static void end(void) {
    HRESULT hr = CALL(RT, EndDraw, &tag1, &tag2);
    printf("%s/end\t%08lx %llu %llu\n", part, hr, tag1, tag2);
}

static void pixels(const char *what, ID2D1Bitmap1 *from) {
    D2D1_MAPPED_RECT map = {0};
    HRESULT hr = SLOT(cpu, 8, HRESULT, void *, void *, void *)(cpu, NULL, from, NULL);
    if (SUCCEEDED(hr)) hr = SLOT(cpu, 14, HRESULT, int, void *)(cpu, 1, &map);
    printf("%s/%s\t%08lx", part, what, hr);
    if (SUCCEEDED(hr)) {
        for (int y = 1; y < 16; y += 4) {
            printf(" ");
            for (int x = 1; x < 16; x += 4) {
                UINT c = *(UINT *)(map.bits + y * map.pitch + x * 4);
                putchar(!c ? '.' : c == 0xffff0000 ? 'R' : c == 0xff0000ff ? 'B' : c == 0xffffffff ? 'W' : '?');
            }
        }
        SLOT(cpu, 15, HRESULT)(cpu);
    }
    puts("");
}

static void fresh(const char *name) {
    D2D1_COLOR_F none = {0}, r = {1, 0, 0, 1}, b = {0, 0, 1, 1};
    D2D1_BRUSH_PROPERTIES bp = {1, {{{1, 0, 0, 1, 0, 0}}}};
    static ID2D1DeviceContext *first;
    part = name;
    if (!first) first = dc, SLOT(dc, 73, void, void *)(dc, &device);
    else if (dc != first) DROP(dc);
    DROP(back); DROP(second); DROP(cpu); DROP(red); DROP(blue);
    back = second = cpu = NULL, red = blue = NULL, dc = NULL;
    HRESULT hr = CALL(device, CreateDeviceContext, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    if (SUCCEEDED(hr)) hr = surface(1, &back);
    if (SUCCEEDED(hr)) hr = surface(1, &second);
    if (SUCCEEDED(hr)) hr = surface(6, &cpu);
    if (SUCCEEDED(hr)) hr = CALL(RT, CreateSolidColorBrush, &r, &bp, &red);
    if (SUCCEEDED(hr)) hr = CALL(RT, CreateSolidColorBrush, &b, &bp, &blue);
    if (FAILED(hr)) ask("fresh", hr);
    ID2D1Bitmap1 *both[] = {second, back};
    for (int i = 0; i < 2; i++) SETTARGET(both[i]), CALL(RT, BeginDraw), CALL(RT, Clear, &none), CALL(RT, EndDraw, NULL, NULL);
}

static void move(float x, float y) {
    D2D1_MATRIX_3X2_F m = {{{1, 0, 0, 1, x, y}}};
    CALL(RT, SetTransform, &m);
}

int main(void) {
    static const char *names[] = {"底", "二", "甲", "乙"};
    ID2D1CommandList *a, *b;
    D2D1_RECT_F half = {0, 0, 8, 16};
    if (!start()) return finish();

    fresh("中途换到列表");
    a = list();
    void *all[] = {back, second, a, NULL};
    CALL(RT, SetTags, 7, 8);
    CALL(RT, BeginDraw), rect(0, 0, red);
    move(4, 0), now("换前", names, all, 3);
    SETTARGET(a), now("换后", names, all, 3);
    rect(0, 4, blue);
    SETTARGET(back), now("换回", names, all, 3);
    ask("close", SLOT(a, 5, HRESULT)(a));
    move(0, 0), paint(a, 0, 4), rect(12, 12, red);
    end(), pixels("px", back);
    ask("close2", SLOT(a, 5, HRESULT)(a));
    DROP(a);

    fresh("关了还在画");
    a = list(), all[0] = back, all[1] = second, all[2] = a;
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue);
    ask("close", SLOT(a, 5, HRESULT)(a)), now("关后", names, all, 3);
    rect(4, 4, red);
    SETTARGET(back), paint(a, 4, 0);
    end(), pixels("px", back); DROP(a);

    fresh("没画过就关");
    a = list();
    ask("close", SLOT(a, 5, HRESULT)(a));
    CALL(RT, BeginDraw), paint(a, 0, 0), rect(0, 0, red), end(), pixels("px", back); DROP(a);

    fresh("不画只换");
    a = list();
    SETTARGET(a), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a)); DROP(a);

    fresh("不在画时换再画");
    a = list(), all[0] = back, all[1] = second, all[2] = a;
    SETTARGET(a), now("换后", names, all, 3);
    CALL(RT, BeginDraw), rect(0, 0, blue), end();
    now("画后", names, all, 3);
    ask("close", SLOT(a, 5, HRESULT)(a)), now("关后", names, all, 3);
    SETTARGET(back), CALL(RT, BeginDraw), paint(a, 8, 8), end(), pixels("px", back); DROP(a);

    fresh("分两回画进列表");
    a = list();
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue), SETTARGET(back), rect(0, 12, red), SETTARGET(a), rect(4, 4, red), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a));
    paint(a, 0, 0), end(), pixels("px", back); DROP(a);

    fresh("两次画进列表");
    a = list();
    SETTARGET(a);
    CALL(RT, BeginDraw), rect(0, 0, blue), end();
    CALL(RT, BeginDraw), rect(4, 4, red), end();
    ask("close", SLOT(a, 5, HRESULT)(a));
    SETTARGET(back), CALL(RT, BeginDraw), paint(a, 0, 0), end(), pixels("px", back); DROP(a);

    fresh("套着换");
    a = list(), b = list();
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue), SETTARGET(b), rect(0, 0, red), SETTARGET(a);
    ask("close乙", SLOT(b, 5, HRESULT)(b));
    paint(b, 4, 4), SETTARGET(back);
    ask("close甲", SLOT(a, 5, HRESULT)(a));
    paint(a, 4, 4), end(), pixels("px", back); DROP(a); DROP(b);

    fresh("关了的当目标");
    a = list();
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a));
    all[0] = back, all[1] = second, all[2] = a;
    SETTARGET(a), now("换后", names, all, 3), rect(4, 0, red), SETTARGET(back), rect(0, 12, red);
    end(), pixels("px", back); DROP(a);

    fresh("没关就画");
    a = list();
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue), SETTARGET(back), paint(a, 0, 0), rect(12, 0, red);
    end(), pixels("px", back);
    ask("close", SLOT(a, 5, HRESULT)(a)); DROP(a);

    fresh("换到另一张图");
    all[0] = back, all[1] = second;
    CALL(RT, BeginDraw), rect(0, 0, red), SETTARGET(second), rect(4, 4, blue), now("换后", names, all, 2), SETTARGET(back), rect(8, 8, red);
    end(), pixels("px", back), pixels("px二", second);

    fresh("裁着换");
    a = list();
    CALL(RT, BeginDraw), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED);
    SETTARGET(a), rect(12, 0, blue), rect(0, 0, blue), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a));
    paint(a, 0, 0), rect(12, 12, red), rect(4, 12, red), CALL(RT, PopAxisAlignedClip), paint(a, 0, 8);
    end(), pixels("px", back); DROP(a);

    fresh("列表里裁一半");
    a = list();
    CALL(RT, BeginDraw), SETTARGET(a), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED);
    rect(12, 0, blue), rect(0, 0, blue), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a));
    rect(12, 12, red), CALL(RT, PopAxisAlignedClip), paint(a, 0, 0);
    end(), pixels("px", back); DROP(a);

    fresh("换成空");
    CALL(RT, BeginDraw), rect(0, 0, red), SETTARGET(NULL), rect(4, 4, blue), all[0] = back;
    now("换后", names, all, 1), SETTARGET(back), rect(8, 8, red);
    end(), pixels("px", back);

    fresh("列表里换变换");
    a = list();
    CALL(RT, BeginDraw), move(4, 4), SETTARGET(a), rect(0, 0, blue), move(0, 0), rect(12, 0, red), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a));
    rect(0, 12, red), move(0, 4), paint(a, 0, 0);
    end(), pixels("px", back); DROP(a);

    fresh("裁着换到另一张图");
    CALL(RT, BeginDraw), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED);
    SETTARGET(second), rect(0, 0, blue), rect(12, 0, blue), SETTARGET(back), rect(0, 4, red), rect(12, 4, red);
    CALL(RT, PopAxisAlignedClip), rect(12, 12, red), end(), pixels("px", back), pixels("px二", second);

    fresh("裁着换走就结束");
    CALL(RT, BeginDraw), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED);
    SETTARGET(second), rect(12, 0, blue), end(), pixels("px二", second);
    SETTARGET(back), CALL(RT, BeginDraw), rect(12, 0, red), end(), pixels("px", back);

    fresh("裁着换走再弹");
    CALL(RT, BeginDraw), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED);
    SETTARGET(second), CALL(RT, PopAxisAlignedClip), rect(12, 0, blue), end(), pixels("px二", second);

    fresh("裁着换成空再回");
    CALL(RT, BeginDraw), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED);
    SETTARGET(NULL), SETTARGET(back), rect(0, 0, red), rect(12, 0, red), CALL(RT, PopAxisAlignedClip), end(), pixels("px", back);

    fresh("列表里裁了没弹就结束");
    a = list();
    SETTARGET(a), CALL(RT, BeginDraw), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED), rect(0, 0, blue), end();
    ask("close", SLOT(a, 5, HRESULT)(a));
    DROP(a);

    fresh("列表里裁了分两回弹");
    a = list();
    CALL(RT, BeginDraw), SETTARGET(a), CALL(RT, PushAxisAlignedClip, &half, D2D1_ANTIALIAS_MODE_ALIASED), rect(12, 0, blue), SETTARGET(back);
    SETTARGET(a), rect(0, 4, blue), rect(12, 4, blue), CALL(RT, PopAxisAlignedClip), rect(12, 8, red), SETTARGET(back);
    ask("close", SLOT(a, 5, HRESULT)(a));
    paint(a, 0, 0), end(), pixels("px", back);
    DROP(a);

    fresh("层里换到列表");
    a = list();
    D2D1_LAYER_PARAMETERS1 lp = {{0, 0, 8, 16}, NULL, 0, {{{1, 0, 0, 1, 0, 0}}}, 1, NULL, 0};
    CALL(RT, BeginDraw), SLOT(dc, 86, void, void *, void *)(dc, &lp, NULL);
    SETTARGET(a), rect(0, 0, blue), SETTARGET(back), rect(0, 4, red), rect(12, 4, red), CALL(RT, PopLayer);
    ask("close", SLOT(a, 5, HRESULT)(a));
    paint(a, 0, 8), end(), pixels("px", back);
    DROP(a);

    fresh("录的时候关别人");
    a = list(), b = list();
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue), SETTARGET(b), rect(4, 0, red);
    ask("close甲", SLOT(a, 5, HRESULT)(a));
    paint(a, 0, 0), SETTARGET(back);
    ask("close乙", SLOT(b, 5, HRESULT)(b));
    paint(b, 0, 4), end(), pixels("px", back);
    DROP(a); DROP(b);

    fresh("不在画时关了的当目标");
    a = list(), all[0] = back, all[1] = second, all[2] = a;
    ask("close", SLOT(a, 5, HRESULT)(a));
    SETTARGET(a), now("换后", names, all, 3);
    CALL(RT, BeginDraw), rect(0, 0, red), end(), pixels("px", back);
    DROP(a);

    fresh("没关就放手");
    a = list();
    CALL(RT, BeginDraw), SETTARGET(a), rect(0, 0, blue);
    DROP(a);
    a = NULL, SETTARGET(back), rect(4, 0, red), end(), pixels("px", back);
    return finish();
}
