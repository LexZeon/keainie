/* SPDX-License-Identifier: MIT
 * Windows.UI.Composition.CompositionCapabilities：程序画毛玻璃一类的特效以前先问这台机器支不支持、快不快。
 * 没有派发队列的线程答拒绝访问，要先建一个。参数：who 工厂认哪些接口；window 给哪些窗口；ask 问出来什么；changed 变了告诉我那个事件；view 「当前视图」那一头；bare 没有派发队列、队列是哪种公寓。 */
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdio.h>
#include <string.h>
#define G(n, ...) static const GUID n = __VA_ARGS__
G(unk, {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}); G(insp, {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}}); G(factory, {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}});
G(agile, {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}); G(weak, {0x38, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}); G(marshal, {3, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}});
G(statics, {0xf7b7a86e, 0x6416, 0x49e5, {0x8d, 0xdf, 0xaf, 0xe9, 0x49, 0xe2, 0x05, 0x62}}); G(interop, {0x2c9db356, 0xe70d, 0x4642, {0x82, 0x98, 0xbc, 0x4a, 0xa5, 0xb4, 0x86, 0x5c}});
G(caps, {0x8253353e, 0xb517, 0x48bc, {0xb1, 0xe8, 0x4b, 0x35, 0x61, 0xa2, 0xe1, 0x81}}); G(closable, {0x30d5a829, 0x7fa4, 0x4026, {0x83, 0xbb, 0xd7, 0x5b, 0xae, 0x4e, 0xa9, 0x9e}});
/* TypedEventHandler<CompositionCapabilities, Object>，按公开的编号规则算的 */
G(delegate, {0x6e8cc6f4, 0x6cf5, 0x5994, {0x94, 0x47, 0x72, 0x61, 0x71, 0x23, 0x6e, 0xa8}});
#define V(o, n) ((*(void ***)(o))[n])
typedef HRESULT (WINAPI *Q)(void *, const GUID *, void **); typedef ULONG (WINAPI *R)(void *); typedef HRESULT (WINAPI *P)(void *, void *); typedef HRESULT (WINAPI *W)(void *, HWND, void **); typedef HRESULT (WINAPI *A)(void *, void *, INT64 *); typedef HRESULT (WINAPI *T)(void *, INT64);
static int count(void *o) { ((R)V(o, 1))(o); return ((R)V(o, 2))(o); }
static void yes(void *o) { static const GUID *id[] = {&unk, &insp, &factory, &agile, &weak, &marshal, &statics, &interop, &caps, &closable}; static const char *n[] = {"unknown", "inspectable", "factory", "agile", "weak", "marshal", "statics", "interop", "caps", "closable"}; int i; for (i = 0; i < 10; i++) { void *p = (void *)7; HRESULT hr = ((Q)V(o, 0))(o, id[i], &p); printf(" %s %08lx%s", n[i], hr, FAILED(hr) && p ? " (not cleared)" : ""); if (SUCCEEDED(hr)) ((R)V(p, 2))(p); } printf("\n"); }
static void name(void *o) { HSTRING s = 0; int trust = 9; HRESULT hr = ((P)V(o, 4))(o, &s); printf(" name %08lx %ls", hr, WindowsGetStringRawBuffer(s, 0)); hr = ((P)V(o, 5))(o, &trust); printf(", trust %08lx %d\n", hr, trust); }
static void ask(const char *what, void *o) { unsigned char a = 0x55, b = 0x55; HRESULT x = ((P)V(o, 6))(o, &a), y = ((P)V(o, 7))(o, &b); printf("%s: supported %08lx %x, fast %08lx %x\n", what, x, a, y, b); }
/* 一个接事件的 */
static LONG refs = 1, fired; static HRESULT WINAPI hq(void *i, const GUID *g, void **o) { *o = 0; if (memcmp(g, &unk, 16) && memcmp(g, &agile, 16) && memcmp(g, &delegate, 16)) return E_NOINTERFACE; *o = i; InterlockedIncrement(&refs); return S_OK; } static ULONG WINAPI ha(void *i) { return InterlockedIncrement(&refs); } static ULONG WINAPI hr_(void *i) { return InterlockedDecrement(&refs); } static HRESULT WINAPI hi(void *i, void *s, void *a) { fired++; return S_OK; }
static void *handler_table[] = {hq, ha, hr_, hi}; static void **handler = handler_table;
static void pump(int ms) { DWORD e = GetTickCount() + ms; MSG m; while ((int)(e - GetTickCount()) > 0) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(10); } }
struct options { DWORD size; int thread, apartment; };
static void queue(int apartment)
{
    struct options o = {sizeof o, 2 /* 就在这条线程上 */, apartment}; static void *c; if (!apartment) RoInitialize(RO_INIT_MULTITHREADED);
    ((HRESULT (WINAPI *)(struct options, void **))GetProcAddress(LoadLibraryA("CoreMessaging.dll"), "CreateDispatcherQueueController"))(o, &c);
}
int main(int argc, char **argv)
{
    const char *d = argc > 1 ? argv[1] : "who"; static const WCHAR cls[] = L"Windows.UI.Composition.CompositionCapabilities"; HSTRING h; void *f = 0, *s = 0, *w = 0, *o = 0, *p = 0; HRESULT hr; HWND win; int i;
    setvbuf(stdout, 0, _IONBF, 0); if (strcmp(d, "bare")) queue(0); else RoInitialize(RO_INIT_MULTITHREADED); WindowsCreateString(cls, wcslen(cls), &h); hr = RoGetActivationFactory(h, &factory, &f); printf("factory %08lx\n", hr); if (FAILED(hr)) return 0;
    ((Q)V(f, 0))(f, &statics, &s); ((Q)V(f, 0))(f, &interop, &w); win = CreateWindowExA(0, "static", "x", WS_POPUP | WS_VISIBLE, 0, 0, 90, 90, 0, 0, 0, 0);
    if (!strcmp(d, "who")) {
        yes(f); name(f); p = (void *)7; hr = ((P)V(f, 6))(f, &p); printf("activate %08lx %d\n", hr, !!p);
        if (w && SUCCEEDED(((W)V(w, 6))(w, win, &o))) { void *q = 0; yes(o); name(o); printf("counts %d", count(o)); ((W)V(w, 6))(w, win, &q); printf(", again %s, counts %d\n", q == o ? "the same" : "another", count(o)); }
    } else if (!strcmp(d, "window")) {
        HWND child = CreateWindowExA(0, "static", "x", WS_CHILD, 0, 0, 9, 9, win, 0, 0, 0), hid = CreateWindowExA(0, "static", "x", WS_POPUP, 0, 0, 90, 90, 0, 0, 0, 0), msg = CreateWindowExA(0, "static", "x", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, 0), gone = CreateWindowExA(0, "static", "x", WS_POPUP, 0, 0, 9, 9, 0, 0, 0, 0);
        HWND at[8]; static const char *n[] = {"own", "child", "hidden", "message only", "desktop", "gone", "none", "another process"}; DestroyWindow(gone); at[0] = win; at[1] = child; at[2] = hid; at[3] = msg; at[4] = GetDesktopWindow(); at[5] = gone; at[6] = 0; at[7] = FindWindowA("Shell_TrayWnd", 0); if (!w) { printf("no interop\n"); return 0; }
        for (i = 0; i < 8; i++) { if (i == 7 && !at[7]) { printf("no other window\n"); break; } o = (void *)7; hr = ((W)V(w, 6))(w, at[i], &o); printf("%s: %08lx %s\n", n[i], hr, !o ? "none" : o == (void *)7 ? "untouched" : "given"); if (SUCCEEDED(hr) && o) ask("  so", o); }
    } else if (!strcmp(d, "ask") && w) {
        ((W)V(w, 6))(w, win, &o); if (!o) return 0; ask("own window", o); DestroyWindow(win); ask("window gone", o); pump(300); ask("later", o);
    } else if (!strcmp(d, "changed") && w) {
        INT64 t = 7, u = 7; ((W)V(w, 6))(w, win, &o); if (!o) return 0; hr = ((A)V(o, 8))(o, 0, &t); printf("nothing: %08lx %d\n", hr, t != 0); t = 0; hr = ((A)V(o, 8))(o, &handler, &t); printf("add %08lx, token %d, held %d\n", hr, t != 0, refs > 1); hr = ((A)V(o, 8))(o, &handler, &u); printf("again %08lx, another token %d\n", hr, u != t); pump(500); printf("fired %ld\n", fired);
        hr = ((T)V(o, 9))(o, t); printf("remove %08lx", hr); hr = ((T)V(o, 9))(o, t); printf(", twice %08lx", hr); hr = ((T)V(o, 9))(o, 12345); printf(", unknown %08lx", hr); hr = ((T)V(o, 9))(o, u); printf(", the other %08lx, held %d\n", hr, refs > 1);
    } else if (!strcmp(d, "bare")) {
        o = (void *)7; hr = ((W)V(w, 6))(w, win, &o); printf("no queue: %08lx %s\n", hr, !o ? "none" : o == (void *)7 ? "untouched" : "given"); queue(0); o = 0; hr = ((W)V(w, 6))(w, win, &o); printf("with a queue: %08lx %s\n", hr, o ? "given" : "none");
    } else if (!strcmp(d, "view")) {
        p = (void *)7; hr = ((P)V(s, 6))(s, &p); printf("a thread with a window: %08lx %s\n", hr, !p ? "none" : p == (void *)7 ? "untouched" : "given"); if (SUCCEEDED(hr) && p) ask("  so", p);
    }
    printf("done\n"); return 0;
}
