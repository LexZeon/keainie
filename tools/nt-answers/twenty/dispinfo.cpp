// SPDX-License-Identifier: MIT
// 显示器信息（Windows.Graphics.Display.DisplayInformation）：桌面程序怎么拿到它、拿到的答什么。
// Win2D 的画布一建就要它的工厂；接口都是公开的（系统自己的元数据，和公开的 IDisplayInformationStaticsInterop）。
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#define SLOT(u, k, ...) ((HRESULT(STDMETHODCALLTYPE *)(void *, ##__VA_ARGS__))(*(void ***)(u))[k])
static const GUID kActivation = {0x00000035, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kInspectable = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}};
static const GUID kStatics = {0xc6a02a6c, 0xd452, 0x44dc, {0xba, 0x07, 0x96, 0xf3, 0xc6, 0xad, 0xf9, 0xd1}}, kInterop = {0x7449121c, 0x382b, 0x4705, {0x8d, 0xa7, 0xa7, 0x95, 0xba, 0x48, 0x20, 0x13}};
static const GUID kInfo = {0xbed112ae, 0xadc3, 0x4dc9, {0xae, 0x65, 0x85, 0x1f, 0x4d, 0x7d, 0x47, 0x99}}, kInfo2 = {0x4dcd0021, 0xfad1, 0x4b8e, {0x8e, 0xdf, 0x77, 0x58, 0x87, 0xb8, 0xbf, 0x19}};
static const GUID kInfo3 = {0xdb15011d, 0x0f09, 0x4466, {0x8f, 0xf3, 0x11, 0xde, 0x9a, 0x3c, 0x92, 0x9a}}, kInfo4 = {0xc972ce2f, 0x1242, 0x46be, {0xb5, 0x36, 0xe1, 0xaa, 0xfe, 0x9e, 0x7a, 0xcf}};
static const GUID kInfo5 = {0x3a5442dc, 0x2cde, 0x4a8d, {0x80, 0xd1, 0x21, 0xdc, 0x5a, 0xdc, 0xc1, 0xaa}}, kAsyncInfo = {0x36, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID kAgile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}, kMarshal = {3, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kWeak = {0x38, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID kNone = {0x12345678, 0, 0, {0, 0, 0, 0, 0, 0, 0, 1}};

struct Heard /* 什么事件都收，记一笔 */
{
    void **table; const char *name; LONG refs; int calls;
    static HRESULT STDMETHODCALLTYPE qi(Heard *t, REFIID i, void **o) { *o = t; t->refs++; return S_OK; }
    static ULONG STDMETHODCALLTYPE add(Heard *t) { return ++t->refs; }
    static ULONG STDMETHODCALLTYPE rel(Heard *t) { return --t->refs; }
    static HRESULT STDMETHODCALLTYPE call(Heard *t, void *who, void *what) { t->calls++; printf("    heard %s: %d %d\n", t->name, !!who, !!what); return S_OK; }
};
static void *heardTable[] = {(void *)Heard::qi, (void *)Heard::add, (void *)Heard::rel, (void *)Heard::call};
static void *statics, *interop;
static void *as(void *o, const GUID &iid) { void *r = 0; return o && !((IUnknown *)o)->QueryInterface(iid, &r) ? r : 0; }
static void who(void *o)
{
    static const struct { const GUID *g; const char *n; } all[] = {{&kStatics, "statics"}, {&kInterop, "interop"}, {&kInfo, "info"}, {&kInfo2, "2"}, {&kInfo3, "3"}, {&kInfo4, "4"}, {&kInfo5, "5"}, {&kActivation, "activation"}, {&kAgile, "agile"}, {&kMarshal, "marshal"}, {&kWeak, "weak"}};
    void *p = as(o, kInspectable); HSTRING h = 0; int trust = -1; HRESULT hr = p ? SLOT(p, 4, HSTRING *)(p, &h) : E_FAIL; if (p) SLOT(p, 5, int *)(p, &trust);
    printf("  \"%ls\" %08lx trust %d:", WindowsGetStringRawBuffer(h, 0), hr, trust); for (auto &a : all) if (as(o, *a.g)) printf(" %s", a.n); printf("\n");
}
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; while ((int)(end - GetTickCount()) > 0) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } Sleep(5); } }
static void tell(void *o) /* 每一项答什么 */
{
    void *i = as(o, kInfo), *p; HRESULT hr; UINT32 n; float f; double d; boolean b; if (!i) { printf("  no info\n"); return; }
    n = 77; hr = SLOT(i, 6, UINT32 *)(i, &n); printf("  current orientation %08lx %u", hr, n); n = 77; hr = SLOT(i, 7, UINT32 *)(i, &n); printf(", native %08lx %u", hr, n); n = 77; hr = SLOT(i, 10, UINT32 *)(i, &n); printf(", scale %08lx %u\n", hr, n);
    f = 7; hr = SLOT(i, 11, float *)(i, &f); printf("  logical dpi %08lx %g", hr, f); f = 7; hr = SLOT(i, 12, float *)(i, &f); printf(", raw %08lx %g", hr, f); f = 7; hr = SLOT(i, 13, float *)(i, &f); printf(" %08lx %g", hr, f); b = 7; hr = SLOT(i, 16, boolean *)(i, &b); printf(", stereo %08lx %d\n", hr, b);
    if ((p = as(o, kInfo2))) { d = 7; hr = SLOT(p, 6, double *)(p, &d); printf("  pixels per view pixel %08lx %g\n", hr, d); }
    if ((p = as(o, kInfo3))) { void *r = (void *)7; hr = SLOT(p, 6, void **)(p, &r); printf("  diagonal %08lx %s\n", hr, !r ? "none" : r == (void *)7 ? "untouched" : "some"); }
    if ((p = as(o, kInfo4))) { n = 7; hr = SLOT(p, 6, UINT32 *)(p, &n); UINT32 m = 7; HRESULT h2 = SLOT(p, 7, UINT32 *)(p, &m); printf("  screen %08lx %d %08lx %d\n", hr, n == (UINT32)GetSystemMetrics(SM_CXSCREEN), h2, m == (UINT32)GetSystemMetrics(SM_CYSCREEN)); }
    if ((p = as(o, kInfo5))) { void *c = 0; hr = SLOT(p, 6, void **)(p, &c); printf("  colour %08lx %d\n", hr, !!c); if (c) { who(c); n = 77; hr = SLOT(c, 6, UINT32 *)(c, &n); printf("  kind %08lx %u", hr, n); for (int k = 7; k < 11; k++) { float xy[2] = {7, 7}; hr = SLOT(c, k, float *)(c, xy); printf(", %08lx %.4f %.4f", hr, xy[0], xy[1]); }
        for (int k = 11; k < 15; k++) { f = 7; hr = SLOT(c, k, float *)(c, &f); printf(", %08lx %g", hr, f); } printf("\n "); for (int k : {-1, 0, 1, 2}) { b = 7; hr = SLOT(c, 15, int, boolean *)(c, k, &b); printf(" format %d: %08lx %d", k, hr, b); } for (int k : {-1, 0, 1, 2, 3}) { b = 7; hr = SLOT(c, 16, int, boolean *)(c, k, &b); printf(" kind %d: %08lx %d", k, hr, b); } printf("\n"); } }
}
static void events(void *o)
{
    void *i = as(o, kInfo), *five = as(o, kInfo5); if (!i) return; Heard h = {heardTable, "it", 1, 0};
    for (int k : {8, 14, 17, 20}) { INT64 t = 7; HRESULT hr = SLOT(i, k, void *, INT64 *)(i, &h, &t); printf("  event %d: %08lx token %d refs %d", k, hr, !!t, h.refs > 1); hr = SLOT(i, k + 1, INT64)(i, t); printf(" off %08lx refs %ld", hr, h.refs); hr = SLOT(i, k + 1, INT64)(i, t); printf(" again %08lx", hr); hr = SLOT(i, k + 1, INT64)(i, (INT64)0); printf(" none %08lx\n", hr); }
    if (five) { INT64 t = 7; HRESULT hr = SLOT(five, 7, void *, INT64 *)(five, &h, &t); printf("  colour event: %08lx token %d", hr, !!t); hr = SLOT(five, 8, INT64)(five, t); printf(" off %08lx refs %ld\n", hr, h.refs); }
}
static void profile(void *o) /* 颜色配置：要等一会儿 */
{
    void *i = as(o, kInfo), *op = 0; if (!i) return; HRESULT hr = SLOT(i, 19, void **)(i, &op); printf("  profile %08lx %d", hr, !!op); void *a = as(op, kAsyncInfo); int st = 0; for (int n = 0; a && n < 300; n++) { SLOT(a, 7, int *)(a, &st); if (st) break; pump(10); } HRESULT err = 7; if (a) SLOT(a, 8, HRESULT *)(a, &err); void *r = 0; hr = op ? SLOT(op, 8, void **)(op, &r) : E_FAIL; printf(" status %d %08lx, result %08lx %s\n", st, err, hr, r ? "some" : "none");
}
static void *forWindow(const char *what, HWND w, const GUID &g = kInfo) { void *o = (void *)7; HRESULT hr = SLOT(interop, 6, HWND, REFIID, void **)(interop, w, g, &o); printf("%s: %08lx %s\n", what, hr, !o ? "none" : o == (void *)7 ? "untouched" : "some"); return hr ? 0 : o; }
static void *forMonitor(const char *what, HMONITOR w, const GUID &g = kInfo) { void *o = (void *)7; HRESULT hr = SLOT(interop, 7, HMONITOR, REFIID, void **)(interop, w, g, &o); printf("%s: %08lx %s\n", what, hr, !o ? "none" : o == (void *)7 ? "untouched" : "some"); return hr ? 0 : o; }
static HWND window(DWORD style = WS_OVERLAPPEDWINDOW) { return CreateWindowExW(0, L"dispinfo", L"dispinfo", style, 50, 60, 300, 200, 0, 0, 0, 0); }
static bool get(const char *what)
{
    HSTRING h; WindowsCreateString(L"Windows.Graphics.Display.DisplayInformation", 43, &h); HRESULT hr = RoGetActivationFactory(h, kStatics, &statics); HRESULT h2 = RoGetActivationFactory(h, kInterop, &interop); printf("%s: %08lx %08lx\n", what, hr, h2); return statics && interop;
}
static void still() /* 不用实例的那几格 */
{
    void *o = (void *)7; HRESULT hr = SLOT(statics, 6, void **)(statics, &o); printf("for this view: %08lx %s\n", hr, !o ? "none" : o == (void *)7 ? "untouched" : "some"); UINT32 n = 77; hr = SLOT(statics, 7, UINT32 *)(statics, &n); printf("rotation %08lx %u:", hr, n);
    for (UINT32 v : {1u, 5u, 15u, 16u, 0u}) { hr = SLOT(statics, 8, UINT32)(statics, v); n = 77; HRESULT h2 = SLOT(statics, 7, UINT32 *)(statics, &n); printf(" set %u %08lx %08lx %u", v, hr, h2, n); } printf("\n");
    Heard h = {heardTable, "it", 1, 0}; INT64 t = 7; hr = SLOT(statics, 9, void *, INT64 *)(statics, &h, &t); printf("contents event: %08lx token %d", hr, t != 7 && t); hr = SLOT(statics, 10, INT64)(statics, t); printf(" off %08lx refs %ld\n", hr, h.refs);
}
static DWORD WINAPI elsewhere(void *w) { RoInitialize(RO_INIT_MULTITHREADED); forWindow("another thread's window", (HWND)w); forMonitor("a monitor, from a free thread", MonitorFromPoint({}, MONITOR_DEFAULTTOPRIMARY)); still(); return 0; }
struct Options { DWORD size; int thread, apartment; }; /* DispatcherQueueOptions */
static HRESULT queue(int kind) { Options q = {sizeof q, 2, kind}; void *c = 0; auto f = (HRESULT(WINAPI *)(Options, void **))GetProcAddress(LoadLibraryW(L"coremessaging.dll"), "CreateDispatcherQueueController"); return f ? f(q, &c) : E_NOTIMPL; }
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); const char *what = argc > 1 ? argv[1] : "free"; SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); WNDCLASSW wc = {0, DefWindowProcW, 0, 0, 0, 0, 0, 0, 0, L"dispinfo"}; RegisterClassW(&wc); HMONITOR mon = MonitorFromPoint({}, MONITOR_DEFAULTTOPRIMARY);
    if (!strcmp(what, "free")) { RoInitialize(RO_INIT_MULTITHREADED); if (!get("factory")) return 0; who(statics); void *f = as(statics, kActivation), *o = 0; if (f) printf("activate %08lx\n", SLOT(f, 6, void **)(f, &o)); still(); HWND w = window(); forWindow("my window", w); if (void *m = forMonitor("the monitor", mon)) { who(m); tell(m); events(m); } }
    if (!strcmp(what, "window")) { RoInitialize(RO_INIT_SINGLETHREADED); if (!get("factory")) return 0; still(); HWND w = window(); forWindow("no queue", w); printf("queue %08lx\n", queue(0)); still(); forWindow("nothing", 0); forWindow("not a window", (HWND)0x1234567); forWindow("the desktop", GetDesktopWindow()); forWindow("the shell's", FindWindowW(L"Shell_TrayWnd", 0));
        void *a = forWindow("my window", w), *b = forWindow("again", w); printf("the same one %d\n", a == b); forWindow("another interface", w, kInfo4); forWindow("an odd interface", w, kNone); HWND kid = CreateWindowExW(0, L"dispinfo", 0, WS_CHILD, 0, 0, 10, 10, w, 0, 0, 0); void *c = forWindow("a child", kid); printf("the same one %d\n", a == c); if (a) { who(a); tell(a); events(a); profile(a); }
        HWND v = window(); void *second = forWindow("a second window", v); printf("the same one %d\n", a == second); DWORD id; HANDLE t = CreateThread(0, 0, elsewhere, w, 0, &id); while (MsgWaitForMultipleObjects(1, &t, 0, INFINITE, QS_ALLINPUT) == 1) pump(1);
        DestroyWindow(w); pump(50); if (a) { printf("the window gone\n"); tell(a); } }
    if (!strcmp(what, "monitor")) { RoInitialize(RO_INIT_SINGLETHREADED); if (!get("factory")) return 0; forMonitor("no queue", mon); printf("queue %08lx\n", queue(0)); forMonitor("nothing", 0); forMonitor("not a monitor", (HMONITOR)0x1234567); void *a = forMonitor("the monitor", mon), *b = forMonitor("again", mon); printf("the same one %d\n", a == b); if (a) { who(a); tell(a); events(a); profile(a); } HWND w = window(); void *c = forWindow("a window there", w); printf("the same one %d\n", a == c); }
    if (!strcmp(what, "size")) { RoInitialize(RO_INIT_SINGLETHREADED); if (!get("factory")) return 0; queue(0); HWND w = window(WS_OVERLAPPEDWINDOW | WS_VISIBLE); void *a = forWindow("my window", w), *i = as(a, kInfo), *five = as(a, kInfo5); if (!i) return 0; Heard h1 = {heardTable, "orientation", 1}, h2 = {heardTable, "dpi", 1}, h3 = {heardTable, "stereo", 1}, h4 = {heardTable, "profile", 1}, h5 = {heardTable, "colour", 1}, h6 = {heardTable, "contents", 1}; INT64 t; SLOT(i, 8, void *, INT64 *)(i, &h1, &t); SLOT(i, 14, void *, INT64 *)(i, &h2, &t); SLOT(i, 17, void *, INT64 *)(i, &h3, &t); SLOT(i, 20, void *, INT64 *)(i, &h4, &t); if (five) SLOT(five, 7, void *, INT64 *)(five, &h5, &t); SLOT(statics, 9, void *, INT64 *)(statics, &h6, &t); pump(300);
        DEVMODEW was = {}, dm = {}; was.dmSize = dm.dmSize = sizeof dm; EnumDisplaySettingsW(0, ENUM_CURRENT_SETTINGS, &was); dm = was; dm.dmPelsWidth = 800; dm.dmPelsHeight = 600; dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT; printf("smaller: %ld\n", ChangeDisplaySettingsW(&dm, 0)); pump(800); tell(a); printf("back: %ld\n", ChangeDisplaySettingsW(&was, 0)); pump(800); tell(a); printf("tell it the scale changed\n"); RECT r = {50, 60, 500, 400}; SendMessageW(w, WM_DPICHANGED, MAKEWPARAM(144, 144), (LPARAM)&r); pump(300); tell(a); }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
