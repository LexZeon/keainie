// SPDX-License-Identifier: MIT
// 系统合成器（Windows.UI.Composition）给一扇普通桌面窗口当画布：效果画刷、圆角、随窗口大小、画布交 ID3D11Texture2D、
// 拿 ICompositor5.RequestCommitAsync 当节拍器。新写的跨平台界面库都这么用，次序照 Avalonia（MIT）的 WinUiCompositorConnection.cs、
// WinUiCompositionUtils.cs、WinUiCompositedWindow.cs。接口编号和槽号照它的 winrt.idl（MIT），和公开的 Windows SDK 对过。答案在 comprt/
// 依据：微软「Compositor.RequestCommitAsync」「Compositor.CreateEffectFactory」「Visual.RelativeSizeAdjustment」「Composition native interoperation」
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef void *RtString;
struct V2 { float x, y; }; struct V3 { float x, y, z; };
template <class... A> static HRESULT call(void *o, int slot, A... a) {
    return ((HRESULT(WINAPI *)(void *, A...))(*(void ***)o)[slot])(o, a...);
}
static ULONG drop(void *o) { return o ? ((IUnknown *)o)->Release() : 0; }
static LARGE_INTEGER F;
static double now() { LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart * 1000.0 / F.QuadPart; }
#define ID(n, ...) static const IID n = __VA_ARGS__
ID(ICompositor_, {0xb403ca50, 0x7f8c, 0x4e83, {0x98, 0x5f, 0xcc, 0x45, 0x06, 0x00, 0x36, 0xd8}});
ID(ICompositor2_, {0x735081dc, 0x5e24, 0x45da, {0xa3, 0x8f, 0xe3, 0x2c, 0xc3, 0x49, 0xa9, 0xa0}});
ID(ICompositor3_, {0xc9dd8ef0, 0x6eb1, 0x4e3c, {0xa6, 0x58, 0x67, 0x5d, 0x9c, 0x64, 0xd4, 0xab}});
ID(ICompositor5_, {0x48ea31ad, 0x7fcd, 0x4076, {0xa7, 0x9c, 0x90, 0xcc, 0x4b, 0x85, 0x2c, 0x9b}});
ID(ICompositor6_, {0x7a38b2bd, 0xcec8, 0x4eeb, {0x83, 0x0f, 0xd8, 0xd0, 0x7a, 0xed, 0xeb, 0xc3}});
ID(IBlurredWallpaper_, {0x0d8fb190, 0xf122, 0x5b8d, {0x9f, 0xdd, 0x54, 0x3b, 0x0d, 0x8e, 0xb7, 0xf3}});
ID(IDesktopInterop_, {0x29e691fa, 0x4567, 0x4dca, {0xb3, 0x19, 0xd0, 0xf2, 0x07, 0xeb, 0x68, 0x07}});
ID(ICompositorInterop_, {0x25297d5c, 0x3ad4, 0x4c9c, {0xb5, 0xcf, 0xe3, 0x6a, 0x38, 0x51, 0x23, 0x30}});
ID(ICompositionTarget_, {0xa1bea8ba, 0xd726, 0x4663, {0x81, 0x29, 0x6b, 0x5e, 0x79, 0x27, 0xff, 0xa6}});
ID(IVisual_, {0x117e202d, 0xa859, 0x4c89, {0x87, 0x3b, 0xc2, 0xaa, 0x56, 0x67, 0x88, 0xe3}});
ID(IVisual2_, {0x3052b611, 0x56c3, 0x4c3e, {0x8b, 0xf3, 0xf6, 0xe1, 0xad, 0x47, 0x3f, 0x06}});
ID(IBrush_, {0xab0d7608, 0x30c0, 0x40e9, {0xb5, 0x68, 0xb6, 0x0a, 0x6b, 0xd1, 0xfb, 0x46}});
ID(IClip_, {0x1ccd2a52, 0xcfc7, 0x4ace, {0x99, 0x83, 0x14, 0x6b, 0xb8, 0xeb, 0x6a, 0x3c}});
ID(IGeometry_, {0xe985217c, 0x6a17, 0x4207, {0xab, 0xd8, 0x5f, 0xd3, 0xdd, 0x61, 0x2a, 0x9d}});
ID(IGraphics2_, {0x0fb8bdf6, 0xc0f0, 0x4bcc, {0x9f, 0xb8, 0x08, 0x49, 0x82, 0x49, 0x0d, 0x7d}});
ID(ISurface_, {0x1527540d, 0x42c7, 0x47a6, {0xa4, 0x08, 0x66, 0x8f, 0x79, 0xa9, 0x0d, 0xfb}});
ID(IDrawingInterop_, {0xfd04e6e3, 0xfe0c, 0x4c3c, {0xab, 0x19, 0xa0, 0x76, 0x01, 0xa5, 0x76, 0xee}});
ID(IParameterFactory_, {0xb3d9f276, 0xaba3, 0x4724, {0xac, 0xf3, 0xd0, 0x39, 0x74, 0x64, 0xdb, 0x1c}});
ID(IEffect_, {0xcb51c0ce, 0x8fe6, 0x4636, {0xb2, 0x02, 0x86, 0x1f, 0xaa, 0x07, 0xd8, 0xf3}});
ID(ISource_, {0x2d8f9ddc, 0x4339, 0x4eb9, {0x92, 0x16, 0xf9, 0xde, 0xb7, 0x56, 0x58, 0xa2}});
ID(IEffectInterop_, {0x2fc57384, 0xa068, 0x44d7, {0xa3, 0x31, 0x30, 0x98, 0x2f, 0xcf, 0x71, 0x77}});
ID(IValues_, {0x629bdbc8, 0xd932, 0x4ff4, {0x96, 0xb9, 0x8d, 0x96, 0xc5, 0xc1, 0xe8, 0x58}});
ID(IInspectable_, {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}});
ID(IAsyncInfo_, {0x00000036, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}});
ID(IHandler_, {0xa4ed5c81, 0x76c9, 0x40bd, {0x8b, 0xe6, 0xb1, 0xd9, 0x0f, 0xb2, 0x0a, 0xe7}});
ID(Blur_, {0x1feb6d69, 0x2fe6, 0x4ac9, {0x8c, 0x58, 0x1d, 0x7f, 0x93, 0xe7, 0xa6, 0xa5}});
ID(Saturation_, {0x5cb2d9cf, 0x327d, 0x459f, {0xa0, 0xce, 0x40, 0xc0, 0xb2, 0x08, 0x6b, 0xf7}});
ID(Opacity_, {0x811d79a4, 0xde28, 0x4454, {0x80, 0x94, 0xc6, 0x46, 0x85, 0xf8, 0xbd, 0x4c}});
ID(Flood_, {0x61c23c20, 0xae69, 0x4d8e, {0x94, 0xcf, 0x50, 0x07, 0x8d, 0xf6, 0x38, 0xf2}});
ID(Blend_, {0x81c5b77b, 0x13f8, 0x4cdd, {0xad, 0x20, 0xc8, 0x90, 0x54, 0x7a, 0xc6, 0x5d}});
ID(Unknown_, {0x12345678, 0x13f8, 0x4cdd, {0xad, 0x20, 0xc8, 0x90, 0x54, 0x7a, 0xc6, 0x5d}});

static HRESULT(WINAPI *make_string)(const WCHAR *, UINT32, RtString *);
static const WCHAR *(WINAPI *read_string)(RtString, UINT32 *);
static HRESULT(WINAPI *activate)(RtString, void **);
static HRESULT(WINAPI *factory)(RtString, REFIID, void **);
static RtString str(const WCHAR *s) { RtString h = 0; make_string(s, lstrlenW(s), &h); return h; }
template <class T> static T as(void *o, const IID &id) { void *v = 0; if (o) ((IUnknown *)o)->QueryInterface(id, &v); return (T)v; }
static void *as(void *o, const IID &id) { return as<void *>(o, id); }
static void named(const char *what, HRESULT hr, void *o) {
    RtString s = 0; if (o) call(o, 4, &s);
    if (s) printf("%s\t%08lx\t%ls\n", what, hr, read_string(s, 0));
    else printf("%s\t%08lx\t没有\n", what, hr);
}

// 自己写的效果：编号、属性、来源都照 IGraphicsEffectD2D1Interop 交
static void *values;
struct Effect {
    void *const *effect, *const *source, *const *interop;
    LONG refs; IID id; int props; void *value[3]; int inputs; void *input[2];
};
static Effect *from(void *i) {
    void **p = (void **)i;
    extern void *const effect_table[], *const source_table[];
    return (Effect *)(*p == (void *)effect_table ? p : *p == (void *)source_table ? p - 1 : p - 2);
}
static HRESULT WINAPI e_query(void *i, REFIID id, void **out) {
    Effect *e = from(i); *out = 0;
    if (id == IEffect_ || id == IID_IUnknown || id == IInspectable_) *out = &e->effect;
    else if (id == ISource_) *out = &e->source;
    else if (id == IEffectInterop_) *out = &e->interop;
    else return E_NOINTERFACE;
    InterlockedIncrement(&e->refs);
    return S_OK;
}
static ULONG WINAPI e_add(void *i) { return InterlockedIncrement(&from(i)->refs); }
static ULONG WINAPI e_drop(void *i) { return InterlockedDecrement(&from(i)->refs); } // 不放，题里一直用着
static HRESULT WINAPI e_iids(void *, ULONG *n, IID **out) { *n = 0; *out = 0; return S_OK; }
static HRESULT WINAPI e_class(void *, RtString *s) { *s = 0; return S_OK; }
static HRESULT WINAPI e_trust(void *, int *v) { *v = 0; return S_OK; }
static HRESULT WINAPI e_name(void *, RtString *s) { *s = 0; return S_OK; }
static HRESULT WINAPI e_rename(void *, RtString) { return S_OK; }
static HRESULT WINAPI e_id(void *i, GUID *id) { *id = from(i)->id; return S_OK; }
static HRESULT WINAPI e_map(void *, const WCHAR *, UINT *, int *) { return E_NOTIMPL; }
static HRESULT WINAPI e_props(void *i, UINT *n) { *n = from(i)->props; return S_OK; }
static HRESULT WINAPI e_prop(void *i, UINT n, void **v) {
    Effect *e = from(i); if (n >= (UINT)e->props) return E_INVALIDARG;
    ((IUnknown *)(*v = e->value[n]))->AddRef(); return S_OK;
}
static HRESULT WINAPI e_input(void *i, UINT n, void **v) {
    Effect *e = from(i); if (n >= (UINT)e->inputs) return E_INVALIDARG;
    ((IUnknown *)(*v = e->input[n]))->AddRef(); return S_OK;
}
static HRESULT WINAPI e_inputs(void *i, UINT *n) { *n = from(i)->inputs; return S_OK; }
extern void *const effect_table[] = {(void *)e_query, (void *)e_add, (void *)e_drop, (void *)e_iids, (void *)e_class, (void *)e_trust, (void *)e_name, (void *)e_rename};
extern void *const source_table[] = {(void *)e_query, (void *)e_add, (void *)e_drop, (void *)e_iids, (void *)e_class, (void *)e_trust};
static void *const interop_table[] = {(void *)e_query, (void *)e_add, (void *)e_drop, (void *)e_id, (void *)e_map, (void *)e_props, (void *)e_prop, (void *)e_input, (void *)e_inputs};
static void *number(float v) { void *o = 0; call(values, 14, v, &o); return as(o, IID{0x4bd682dd, 0x7554, 0x40e9, {0x9a, 0x9b, 0x82, 0x65, 0x4e, 0xde, 0x7e, 0x62}}); }
static void *whole(UINT v) { void *o = 0; call(values, 11, v, &o); return as(o, IID{0x4bd682dd, 0x7554, 0x40e9, {0x9a, 0x9b, 0x82, 0x65, 0x4e, 0xde, 0x7e, 0x62}}); }
static void *color(float r, float g, float b, float a) {
    float v[4] = {r, g, b, a}; void *o = 0; call(values, 33, (UINT)4, (float *)v, &o);
    return as(o, IID{0x4bd682dd, 0x7554, 0x40e9, {0x9a, 0x9b, 0x82, 0x65, 0x4e, 0xde, 0x7e, 0x62}});
}
static Effect *effect(const IID &id, int props, void *a, void *b, void *c, int inputs, void *x, void *y) {
    Effect *e = (Effect *)calloc(1, sizeof *e);
    e->effect = effect_table; e->source = source_table; e->interop = interop_table; e->refs = 1; e->id = id;
    e->props = props; e->value[0] = a; e->value[1] = b; e->value[2] = c; e->inputs = inputs; e->input[0] = x; e->input[1] = y;
    return e;
}
static void *parameter(const WCHAR *name) {
    static void *f; void *p = 0;
    if (!f) { HRESULT hr = factory(str(L"Windows.UI.Composition.CompositionEffectSourceParameter"), IParameterFactory_, &f); if (FAILED(hr)) { printf("效果来源的工厂\t%08lx\n", hr); return 0; } }
    call(f, 6, str(name), &p);
    return as(p, ISource_);
}

static void *compositor, *second, *third, *fifth, *sixth;
static void *brush_of(Effect *e, const char *what, bool say) {
    void *f = 0, *b = 0; HRESULT hr = call(compositor, 11, (void *)&e->effect, &f);
    int status = -9; HRESULT more = 0x11111111;
    if (say) { named(what, hr, f); if (f) { call(f, 8, &status); call(f, 7, &more); printf("%s\t状态 %d 详情 %08lx\n", what, status, more); } }
    if (f) { hr = call(f, 6, &b); if (say) named(what, hr, b); }
    return b;
}
static void pump(int ms) {
    double end = now() + ms; MSG m;
    do { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } Sleep(5); } while (now() < end);
}
static void pixel(const char *what, int x, int y) {
    HDC h = GetDC(0); COLORREF p = GetPixel(h, x, y); ReleaseDC(0, h);
    printf("%s\t屏上 %06lx\n", what, p);
}
static LRESULT CALLBACK window(HWND w, UINT m, WPARAM a, LPARAM b) {
    if (m == WM_ERASEBKGND) { RECT r; GetClientRect(w, &r); HBRUSH h = CreateSolidBrush((COLORREF)GetWindowLongPtrW(w, GWLP_USERDATA)); FillRect((HDC)a, &r, h); DeleteObject(h); return 1; }
    return DefWindowProcW(w, m, a, b);
}
static HWND open(DWORD style, int x, int y, int cx, int cy, COLORREF c) {
    HWND w = CreateWindowExW(style | WS_EX_TOPMOST, L"comprt", L"comprt", WS_POPUP, x, y, cx, cy, 0, 0, GetModuleHandleW(0), 0);
    SetWindowLongPtrW(w, GWLP_USERDATA, c); ShowWindow(w, SW_SHOWNOACTIVATE); UpdateWindow(w); pump(60);
    return w;
}
static void *sprite(void *brush) {
    void *s = 0; call(compositor, 22, &s);
    void *b = as(brush, IBrush_); call(s, 7, b); drop(b);
    void *v = as(s, IVisual_), *v2 = as(s, IVisual2_); drop(s);
    if (v2) { call(v2, 11, V2{1, 1}); drop(v2); }
    return v;
}
static void *solid(BYTE a, BYTE r, BYTE g, BYTE b) { void *o = 0; DWORD c = a | r << 8 | g << 16 | b << 24; call(compositor, 8, c, &o); return o; }
// 一扇窗口：跟着窗口大小走的容器做根
static void *stage(HWND w, void **target) {
    void *interop = as(compositor, IDesktopInterop_), *t = 0, *c = 0;
    printf("窗口的目标\t%08lx\n", call(interop, 3, w, (BOOL)FALSE, &t));
    *target = as(t, ICompositionTarget_);
    call(compositor, 9, &c);
    void *v = as(c, IVisual_), *v2 = as(c, IVisual2_), *list = 0;
    if (v2) call(v2, 11, V2{1, 1});
    call(*target, 7, v); call(c, 6, &list);
    return list;
}

// 等一回提交完：回调在哪条线程、在取消息里还是派消息里来
static DWORD main_thread; static int inside; static int calls; static void *last_info; static int last_status, last_inside, same_thread;
struct Handler { void *const *table; LONG refs; };
static HRESULT WINAPI h_query(void *i, REFIID id, void **out) {
    *out = id == IID_IUnknown || id == IHandler_ || id == IID_IAgileObject ? i : 0;
    if (*out) InterlockedIncrement(&((Handler *)i)->refs);
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG WINAPI h_add(void *i) { return InterlockedIncrement(&((Handler *)i)->refs); }
static ULONG WINAPI h_drop(void *i) { return InterlockedDecrement(&((Handler *)i)->refs); }
static HRESULT WINAPI h_invoke(void *, void *info, int status) {
    ++calls; last_info = info; last_status = status; last_inside = inside; same_thread = GetCurrentThreadId() == main_thread;
    return S_OK;
}
static void *const h_table[] = {(void *)h_query, (void *)h_add, (void *)h_drop, (void *)h_invoke};
static Handler handler = {h_table, 1};
static HRESULT request(void **action) {
    *action = 0; HRESULT hr = call(fifth, 25, action);
    if (SUCCEEDED(hr)) hr = call(*action, 6, (void *)&handler);
    return hr;
}
static bool until(int want) {
    MSG m; double end = now() + 3000;
    UINT_PTR t = SetTimer(0, 0, 500, 0);
    while (calls < want && now() < end) { inside = 1; GetMessageW(&m, 0, 0, 0); inside = 2; DispatchMessageW(&m); inside = 0; }
    KillTimer(0, t);
    return calls >= want;
}
static ID3D11Device *d3d; static ID3D11DeviceContext *ctx;
static HRESULT paint(void *draw, float r, float g, float b) {
    ID3D11Texture2D *t = 0; POINT off; HRESULT hr = call(draw, 3, (const RECT *)0, &IID_ID3D11Texture2D, (void **)&t, &off);
    if (FAILED(hr)) return hr;
    ID3D11RenderTargetView *v = 0; float c[4] = {r, g, b, 1}; d3d->CreateRenderTargetView(t, 0, &v);
    if (v) { ctx->ClearRenderTargetView(v, c); v->Release(); }
    t->Release();
    return call(draw, 4);
}
static void *canvas(void **draw, void **shown) {
    void *interop = as(compositor, ICompositorInterop_), *g = 0, *s = 0, *b = 0;
    printf("画布的设备\t%08lx\n", call(interop, 5, (void *)d3d, &g));
    void *g2 = as(g, IGraphics2_);
    if (!g2) { puts("画布的设备\t没有第二版"); return 0; }
    printf("画布\t%08lx\n", call(g2, 6, SIZE{0, 0}, (int)87, (int)1, &s));
    *draw = as(s, IDrawingInterop_); *shown = as(s, ISurface_);
    call(compositor, 23, &b); call(b, 13, *shown);
    return b;
}
int main(int argc, char **argv) {
    const char *part = argc > 1 ? argv[1] : "objects";
    setvbuf(stdout, 0, _IONBF, 0);
    QueryPerformanceFrequency(&F); main_thread = GetCurrentThreadId();
    HMODULE base = LoadLibraryW(L"combase.dll");
#define GET(v, n) v = (decltype(v))(void *)GetProcAddress(base, n)
    GET(make_string, "WindowsCreateString"); GET(read_string, "WindowsGetStringRawBuffer"); GET(activate, "RoActivateInstance"); GET(factory, "RoGetActivationFactory");
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    struct { DWORD size; int thread, apartment; } options = {12, 2, 0}; void *queue = 0;
    HRESULT(WINAPI *make_queue)(decltype(options), void **) = (decltype(make_queue))(void *)GetProcAddress(LoadLibraryW(L"coremessaging.dll"), "CreateDispatcherQueueController");
    printf("队列\t%08lx\n", make_queue(options, &queue));
    printf("属性值\t%08lx\n", factory(str(L"Windows.Foundation.PropertyValue"), IValues_, &values));
    void *made = 0; HRESULT hr = activate(str(L"Windows.UI.Composition.Compositor"), &made);
    named("合成器", hr, made); compositor = as(made, ICompositor_);
    second = as(made, ICompositor2_); third = as(made, ICompositor3_); fifth = as(made, ICompositor5_); sixth = as(made, ICompositor6_);
    void *paper = as(made, IBlurredWallpaper_);
    printf("各版接口\t二 %d 三 %d 五 %d 六 %d 壁纸 %d\n", second != 0, third != 0, fifth != 0, sixth != 0, paper != 0);
    if (!second || !third || !fifth || !sixth || !paper) { puts("END"); return 1; }
    WNDCLASSW c = {}; c.lpfnWndProc = window; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"comprt"; RegisterClassW(&c);
    void *source = parameter(L"backdrop");
    named("效果的来源", source ? S_OK : E_FAIL, source);
    Effect *blur = effect(Blur_, 3, number(30), whole(1), whole(1), 1, source, 0);
    void *backdrop = 0, *host = 0, *wall = 0;
    hr = call(second, 8, &backdrop); HRESULT hr2 = call(third, 6, &host), hr3 = call(paper, 6, &wall);
    if (!strcmp(part, "objects")) {
        named("背后画刷", hr, backdrop); named("窗口背后画刷", hr2, host); printf("壁纸画刷\t%08lx\t%s\n", hr3, wall ? "有" : "没有");
        void *b = brush_of(blur, "模糊", true), *got = (void *)1;
        printf("没给来源\t%08lx %s\n", call(b, 6, str(L"backdrop"), &got), got ? "有" : "空");
        got = (void *)1; hr = call(b, 6, str(L"nothing"), &got); printf("没有的名字\t%08lx %s\n", hr, got == (void *)1 ? "没动" : got ? "有" : "空");
        void *hb = as(backdrop, IBrush_);
        printf("给没有的名字\t%08lx\n", call(b, 7, str(L"nothing"), hb));
        printf("给来源\t%08lx\n", call(b, 7, str(L"backdrop"), hb));
        got = 0; hr = call(b, 6, str(L"backdrop"), &got); printf("取来源\t%08lx 同一个 %d\n", hr, got == hb);
        printf("来源给空\t%08lx\n", call(b, 7, str(L"backdrop"), (void *)0));
        brush_of(effect(Saturation_, 1, number(2), 0, 0, 1, &blur->source, 0), "饱和套模糊", true);
        Effect *flood = effect(Flood_, 1, color(1, 0, 0, 1), 0, 0, 0, 0, 0);
        brush_of(effect(Opacity_, 1, number(1), 0, 0, 1, &flood->source, 0), "透明套底色", true);
        brush_of(effect(Blend_, 1, whole(23), 0, 0, 2, parameter(L"Background"), parameter(L"Foreground")), "混合两个来源", true);
        brush_of(effect(Unknown_, 0, 0, 0, 0, 0, 0, 0), "没有的效果", true);
        brush_of(effect(Blur_, 0, 0, 0, 0, 1, source, 0), "少给属性", true);
        brush_of(effect(Blur_, 3, whole(3), whole(1), whole(1), 1, source, 0), "属性类型不对", true);
        void *f = 0; printf("效果给空\t%08lx\n", call(compositor, 11, (void *)0, &f));
        void *round = 0, *clip = 0; hr = call(fifth, 20, &round); named("圆角矩形", hr, round);
        V2 v = {9, 9}; hr = call(round, 10, &v); printf("圆角矩形的大小\t%08lx %g %g\n", hr, v.x, v.y);
        hr = call(sixth, 7, as(round, IGeometry_), &clip); named("几何裁剪", hr, clip);
        void *s = sprite(solid(255, 255, 0, 0)); void *s2 = as(s, IVisual2_);
        call(s2, 10, &v); printf("跟着上一级的比例\t%g %g\n", v.x, v.y);
        hr = call(s, 35, &v); printf("自己的大小\t%08lx %g %g\n", hr, v.x, v.y);
        printf("挂几何裁剪\t%08lx\n", call(s, 15, as(clip, IClip_)));
    } else if (!strcmp(part, "window")) {
        // 后面垫一扇蓝窗口，前面这扇什么都不画、只有合成的内容
        HWND back = open(0, 40, 40, 320, 320, RGB(0, 0, 255)), w = open(WS_EX_NOREDIRECTIONBITMAP, 100, 100, 200, 200, 0);
        void *target = 0, *list = stage(w, &target), *action;
        void *red = sprite(solid(255, 255, 0, 0));
        call(list, 9, red); request(&action); until(1); pump(200);
        pixel("满窗口的红\t左上", 101, 101); pixel("满窗口的红\t右下", 298, 298);
        SetWindowPos(w, 0, 0, 0, 240, 240, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); pump(300);
        pixel("窗口变大没有提交\t右下", 336, 336);
        void *v2 = as(red, IVisual2_); call(v2, 11, V2{0.5f, 0}); call(red, 36, V2{10, 60}); call(v2, 9, V3{0.25f, 0, 0}); request(&action); until(calls + 1); pump(200);
        pixel("一半宽加十、高六十、右移四分之一\t里面", 165, 120); pixel("一半宽加十、高六十、右移四分之一\t左边", 155, 120); pixel("一半宽加十、高六十、右移四分之一\t右边缘", 288, 120); pixel("一半宽加十、高六十、右移四分之一\t外面", 295, 120); pixel("一半宽加十、高六十、右移四分之一\t底下", 200, 170);
        // 圆角裁剪
        void *round = 0, *clip = 0; call(fifth, 20, &round); call(round, 7, V2{40, 40}); call(round, 11, V2{120, 120}); call(sixth, 7, as(round, IGeometry_), &clip);
        call(v2, 11, V2{1, 1}); call(v2, 9, V3{0, 0, 0}); call(red, 36, V2{0, 0}); call(red, 15, as(clip, IClip_)); request(&action); until(calls + 1); pump(200);
        pixel("圆角\t角上", 103, 103); pixel("圆角\t里面", 160, 160); pixel("圆角\t直边", 160, 102); pixel("圆角\t圆弧里", 114, 114); pixel("圆角\t大小以外", 230, 160);
        call(round, 9, V2{60, 0}); request(&action); until(calls + 1); pump(200); pixel("圆角挪过\t原来的左边", 120, 160); pixel("圆角挪过\t新的右边", 230, 160);
        call(red, 15, (void *)0);
        // 毛玻璃三样：背后画刷、窗口背后画刷、云母，露出来各是什么颜色
        call(red, 19, (BYTE)0);
        void *bb = brush_of(blur, 0, false); call(bb, 7, str(L"backdrop"), as(backdrop, IBrush_)); void *first = sprite(bb); call(list, 9, first); request(&action); until(calls + 1); pump(400); pixel("模糊背后画刷\t中间", 200, 200);
        call(first, 19, (BYTE)0);
        void *hb = brush_of(blur, 0, false); call(hb, 7, str(L"backdrop"), as(host, IBrush_)); void *next = sprite(hb); call(list, 9, next); request(&action); until(calls + 1); pump(400); pixel("模糊窗口背后画刷\t中间", 200, 200);
        call(next, 19, (BYTE)0);
        void *plain = sprite(host); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("窗口背后画刷\t中间", 200, 200); call(plain, 19, (BYTE)0);
        plain = sprite(backdrop); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("背后画刷\t中间", 200, 200); call(plain, 19, (BYTE)0);
        void *empty = brush_of(blur, 0, false); plain = sprite(empty); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("没给来源的模糊\t中间", 200, 200); call(plain, 19, (BYTE)0);
        Effect *flood = effect(Flood_, 1, color(0, 1, 0, 1), 0, 0, 0, 0, 0);
        plain = sprite(brush_of(effect(Opacity_, 1, number(0.5f), 0, 0, 1, &flood->source, 0), 0, false)); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("半透明的绿\t中间", 200, 200); call(plain, 19, (BYTE)0);
        void *mix = brush_of(effect(Blend_, 1, whole(22), 0, 0, 2, parameter(L"Background"), parameter(L"Foreground")), 0, false);
        call(mix, 7, str(L"Background"), as(solid(255, 200, 100, 50), IBrush_)); call(mix, 7, str(L"Foreground"), as(solid(255, 242, 242, 242), IBrush_));
        plain = sprite(mix); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("按颜色混合\t中间", 200, 200); call(plain, 19, (BYTE)0);
        mix = brush_of(effect(Blend_, 1, whole(23), 0, 0, 2, parameter(L"Background"), parameter(L"Foreground")), 0, false);
        call(mix, 7, str(L"Background"), as(solid(255, 200, 100, 50), IBrush_)); call(mix, 7, str(L"Foreground"), as(solid(255, 242, 242, 242), IBrush_));
        plain = sprite(mix); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("按明暗混合\t中间", 200, 200);
        call(plain, 19, (BYTE)0);
        // 窗口说了要窗口背后画刷（DWMWA_USE_HOSTBACKDROPBRUSH），再看这几种；最后一种是壁纸画刷
        HRESULT(WINAPI *dwm)(HWND, DWORD, const void *, DWORD) = (decltype(dwm))(void *)GetProcAddress(LoadLibraryW(L"dwmapi.dll"), "DwmSetWindowAttribute");
        BOOL on = TRUE; printf("说要窗口背后画刷\t%08lx\n", dwm(w, 17, &on, 4));
        call(next, 19, (BYTE)1); request(&action); until(calls + 1); pump(400); pixel("说要以后模糊窗口背后画刷\t中间", 200, 200); call(next, 19, (BYTE)0);
        plain = sprite(host); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("说要以后窗口背后画刷\t中间", 200, 200); call(plain, 19, (BYTE)0);
        if (wall) { plain = sprite(wall); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("壁纸画刷\t中间", 200, 200); call(plain, 19, (BYTE)0); }
        // 自己这棵树里垫一块红再盖背后画刷：背后画刷取的是同一棵树里在它底下的
        call(red, 19, (BYTE)1); call(red, 36, V2{50, 0}); call(v2, 11, V2{0, 1}); plain = sprite(backdrop); call(list, 9, plain); request(&action); until(calls + 1); pump(400); pixel("垫红盖背后画刷\t红上", 120, 200); pixel("垫红盖背后画刷\t红外", 300, 200);
        call(plain, 19, (BYTE)0); call(first, 19, (BYTE)1); request(&action); until(calls + 1); pump(400); pixel("垫红盖模糊背后画刷\t红外近", 165, 200); pixel("垫红盖模糊背后画刷\t红外远", 330, 200);
        DestroyWindow(w); DestroyWindow(back);
    } else {
        // 画布和节拍
        if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d3d, 0, &ctx)))
            D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d3d, 0, &ctx);
        HWND w = open(WS_EX_NOREDIRECTIONBITMAP, 100, 100, 200, 200, 0);
        void *target = 0, *list = stage(w, &target), *draw = 0, *shown = 0, *brush = canvas(&draw, &shown), *action = 0, *other = 0;
        if (!brush) { puts("END"); return 1; }
        void *v = sprite(brush); call(as(v, IVisual2_), 11, V2{0, 0}); call(v, 36, V2{200, 200}); call(list, 9, v);
        printf("画布变大\t%08lx\n", call(draw, 5, SIZE{200, 200}));
        printf("画布上画\t%08lx\n", paint(draw, 1, 0, 0));
        printf("要一次提交\t%08lx\n", request(&action));
        void *info = as(action, IAsyncInfo_); int status = -9; call(info, 7, &status);
        printf("刚要完\t状态 %d 结果 %08lx 回调 %d 回\n", status, call(action, 8), calls);
        named("操作", S_OK, action);
        int done = until(1); printf("等到\t%d 状态 %d 同一个 %d 同一条线程 %d 在取消息里 %d\n", done, last_status, last_info == action, same_thread, last_inside == 1);
        call(info, 7, &status); printf("完了\t状态 %d 结果 %08lx\n", status, call(action, 8));
        pump(200); pixel("画布", 200, 200);
        // 一口气要两次；什么都没改也要
        calls = 0; hr = call(fifth, 25, &action); printf("再要\t%08lx\n", hr); hr = call(fifth, 25, &other); printf("紧接着又要\t%08lx 同一个 %d\n", hr, action == other);
        call(action, 6, (void *)&handler); if (action != other) call(other, 6, (void *)&handler);
        printf("两回都等到\t%d\n", until(action == other ? 1 : 2));
        void *late = 0; calls = 0; call(fifth, 25, &late); pump(200); call(late, 6, (void *)&handler); printf("完了才挂回调\t当场 %d 回", calls); pump(100); printf(" 过一会 %d 回\n", calls);
        // 不泵消息就不来；别的线程要也行不行；完了再挂第二个
        calls = 0; request(&action); Sleep(200); printf("不取消息\t%d 回", calls); pump(100); printf(" 取了 %d 回\n", calls);
        printf("再挂一个回调\t%08lx\n", call(action, 6, (void *)&handler));
        void *held = (void *)1; hr = call(action, 7, &held); printf("完了取回调\t%08lx %d\n", hr, held != 0);
        info = as(action, IAsyncInfo_); UINT number_of = 0; hr = call(info, 6, &number_of); printf("编号\t%08lx %d\n", hr, number_of != 0);
        call(fifth, 25, &action); info = as(action, IAsyncInfo_); printf("取消\t%08lx", call(info, 9)); calls = 0; call(action, 6, (void *)&handler); done = until(1); printf(" 等到 %d 状态 %d\n", done, last_status);
        printf("关掉\t%08lx", call(info, 10)); status = -9; hr = call(info, 7, &status); printf(" 再问状态 %08lx %d\n", hr, status);
        // 屏幕的刷新率各台不同，只看是不是每回都等了
        for (int kind = 0; kind < 4; kind++) {
            const int n = 60; calls = 0; request(&action); until(1); double start = now();
            for (int i = 0; i < n; i++) {
                if (kind == 1) paint(draw, i & 1, 0, 1);
                if (kind == 2) call(v, 21, V3{(float)(i & 1), 0, 0});
                if (kind == 3) Sleep(5);
                drop(action); calls = 0; request(&action); if (!until(1)) break;
            }
            const char *names[] = {"什么都没改", "每回重画", "每回挪一点", "中间干五毫秒活"};
            printf("节拍\t%s\t立刻 %d\n", names[kind], (now() - start) / n < 2);
        }
        DestroyWindow(w);
    }
    puts("END");
}
