/* inputsink.cpp：DirectComposition 的可视块上挂「输入口」（可视块没文档那一面的第 35 格），鼠标就归输入口说的那个窗口，
 * 不归画着这一块的窗口。WinUI 3 的每个内容区都靠它收鼠标。接口号、参数是从公开程序叫系统时的样子看来的。参数：
 * plain 平常；off 没开「鼠标当指针给」；eat 收下的自己不往下交；same 两个窗口同一条线程；empty 可视块什么都没画；top 直接挂在顶层窗口上；
 * two 两个输入口叠着；rec0 到 rec3 描述里只写第几份；moved 可视块挪过放大过；kid 上面盖着普通子窗口；calls 各接口的错误号；gone 句柄关了、窗口没了以后。 */
#define _WIN32_WINNT 0x0A00
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <dcomp.h>
#include <stdio.h>
#include <string.h>
#include <stdarg.h>
typedef LONG NTSTATUS_;
/* 32 位的也照 64 位的摆：wow64 不替它换，句柄也写八个字节 */
struct side { UINT type, none; union { HWND hwnd; UINT64 whole; }; UINT rest[10]; };
struct sheet { UINT size, none; side s[4]; };
static HWND top, bridge, sinks[2], cover, other; static const char *mode; static int quiet = 1, eat, told; static CRITICAL_SECTION lock; static char text[4][20000]; static int len[4];
static BOOL (WINAPI *p_enable)(BOOL), (WINAPI *p_info)(UINT32, POINTER_INFO *), (WINAPI *p_src)(INPUT_MESSAGE_SOURCE *);
static NTSTATUS_ (WINAPI *p_sink)(const void *, HANDLE *), (WINAPI *p_luid)(HANDLE, LUID *);
static const struct { UINT m; const char *n; } known[] = {
    {0x06,"ACTIVATE"},{0x07,"SETFOCUS"},{0x08,"KILLFOCUS"},{0x20,"SETCURSOR"},{0x21,"MOUSEACTIVATE"},{0x84,"NCHITTEST"},{0x86,"NCACTIVATE"},{0xa0,"NCMOUSEMOVE"},{0xa1,"NCLBUTTONDOWN"},{0xa2,"NCLBUTTONUP"},{0x7b,"CONTEXTMENU"},{0x112,"SYSCOMMAND"},
    {0x100,"KEYDOWN"},{0x101,"KEYUP"},{0x200,"MOUSEMOVE"},{0x201,"LBUTTONDOWN"},{0x202,"LBUTTONUP"},{0x203,"LBUTTONDBLCLK"},{0x204,"RBUTTONDOWN"},{0x205,"RBUTTONUP"},{0x20a,"MOUSEWHEEL"},{0x20e,"MOUSEHWHEEL"},{0x210,"PARENTNOTIFY"},{0x215,"CAPTURECHANGED"},{0x2a2,"NCMOUSELEAVE"},{0x2a3,"MOUSELEAVE"},
    {0x241,"NCPOINTERUPDATE"},{0x242,"NCPOINTERDOWN"},{0x243,"NCPOINTERUP"},{0x245,"POINTERUPDATE"},{0x246,"POINTERDOWN"},{0x247,"POINTERUP"},{0x249,"POINTERENTER"},{0x24a,"POINTERLEAVE"},{0x24b,"POINTERACTIVATE"},{0x24c,"POINTERCAPTURECHANGED"},
    {0x24e,"POINTERWHEEL"},{0x24f,"POINTERHWHEEL"},{0x251,"POINTERROUTEDTO"},{0x252,"POINTERROUTEDAWAY"},{0x253,"POINTERROUTEDRELEASED"} };
static const char *who(HWND h) { return !h ? "none" : h == top ? "top" : h == bridge ? "bridge" : h == sinks[0] ? "sink" : h == sinks[1] ? "sink2" : h == cover ? "cover" : h == other ? "other" : "?"; }
static void say(int s, const char *f, ...) { va_list a; va_start(a, f); EnterCriticalSection(&lock); len[s] += vsnprintf(text[s] + len[s], sizeof text[s] - len[s] - 1, f, a); LeaveCriticalSection(&lock); va_end(a); }
static BOOL (WINAPI *p_turn)(UINT32, UINT32, INPUT_TRANSFORM *); static int turns;
static void transform(int s, UINT32 id)
{
    INPUT_TRANSFORM t[2]; int i; memset(t, 0, sizeof t); SetLastError(0xdead); if (!p_turn(id, 1, t)) { say(s, "      no transform %lu\n", GetLastError()); return; }
    POINT o = {0,0}; ClientToScreen(top, &o); say(s, "      transform"); for (i = 0; i < 16; i++) { float f = t[0].m[i / 4][i % 4]; if (i == 12 && f) say(s, " x%+.3f", f - o.x); else if (i == 13 && f) say(s, " y%+.3f", f - o.y); else say(s, " %.3f", f); } say(s, "\n");
}
static int slot(HWND h) { return h == sinks[0] ? 1 : h == sinks[1] ? 2 : 0; }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    int k, n = sizeof known / sizeof *known, s = slot(h); POINT o = {0,0}; LRESULT r; INPUT_MESSAGE_SOURCE src; memset(&src, 0, sizeof src);
    for (k = 0; k < n; k++) if (known[k].m == m) break;
    if (k == n || quiet) return DefWindowProcW(h, m, w, l);
    ClientToScreen(top, &o); say(s, "  %s %s", who(h), known[k].n);
    if (m >= 0x241 && m <= 0x24f && m != 0x24c) say(s, " id %u hi %x at %d,%d", LOWORD(w), HIWORD(w), (short)LOWORD(l) - (int)o.x, (short)HIWORD(l) - (int)o.y);
    else if (m == 0x24c || m == 0x215) say(s, " to %s", who((HWND)l));
    else if (m == 0x20 || m == 0x21) say(s, " for %s hit %d by %x", who((HWND)w), (short)LOWORD(l), HIWORD(l));
    else if (m == 7 || m == 8) say(s, " %s", who((HWND)w));
    else if (m == 6 || m == 0x86) say(s, " %x", (unsigned)w);
    else if (m == 0x100 || m == 0x101) say(s, " %x", (unsigned)w);
    else if (m == 0x84 || (m >= 0xa0 && m <= 0xa5) || m == 0x20a || m == 0x20e) say(s, " %llx at %d,%d", (unsigned long long)w, (short)LOWORD(l) - (int)o.x, (short)HIWORD(l) - (int)o.y);
    else if (m == 0x7b) say(s, " %s at %d,%d", who((HWND)w), (short)LOWORD(l), (short)HIWORD(l));
    else say(s, " %llx at %d,%d", (unsigned long long)w, (short)LOWORD(l), (short)HIWORD(l));
    if (p_src && p_src(&src)) say(s, " from %d/%d", (int)src.deviceType, (int)src.originId);
    say(s, " sent %d\n", !!InSendMessage());
    if (m >= 0x241 && m <= 0x24f && m != 0x24c && told++ < 6) {
        POINTER_INFO i; memset(&i, 0, sizeof i);
        if (!p_info(LOWORD(w), &i)) say(s, "      no info %lu\n", GetLastError());
        else say(s, "      type %d flags %x target %s at %ld,%ld keys %lx change %d data %d history %u device %d\n", (int)i.pointerType, (unsigned)i.pointerFlags, who(i.hwndTarget), i.ptPixelLocation.x - o.x, i.ptPixelLocation.y - o.y, i.dwKeyStates, (int)i.ButtonChangeType, (int)i.InputData, i.historyCount, !!i.sourceDevice);
    }
    if (turns && m >= 0x241 && m <= 0x24f && m != 0x24c) transform(s, LOWORD(w));
    if (eat && m >= 0x241 && m <= 0x24f) return 0;
    if (m == 0x112 || m == 0x7b || m == 0xa1) return 0;
    r = DefWindowProcW(h, m, w, l); if (r && (m != 0x84 || s)) say(s, "  %s %s answered %lld\n", who(h), known[k].n, (long long)r); return r;
}
static void pump(int ms) { MSG m; DWORD end = GetTickCount() + ms; for (;;) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } if ((int)(end - GetTickCount()) <= 0) break; MsgWaitForMultipleObjects(0, 0, 0, end - GetTickCount(), QS_ALLINPUT); } }
static void hand(DWORD f, int x, int y, DWORD data)
{
    INPUT i; int W = GetSystemMetrics(SM_CXSCREEN), H = GetSystemMetrics(SM_CYSCREEN); POINT p = {x, y}; memset(&i, 0, sizeof i); ClientToScreen(top, &p); i.type = INPUT_MOUSE; i.mi.dwFlags = f; i.mi.mouseData = data;
    if (f & MOUSEEVENTF_MOVE) { i.mi.dwFlags |= MOUSEEVENTF_ABSOLUTE; i.mi.dx = (p.x * 65536 + W - 1) / W; i.mi.dy = (p.y * 65536 + H - 1) / H; } SendInput(1, &i, sizeof i);
}
static void show(const char *n) { int i; EnterCriticalSection(&lock); printf("- %s\n", n); for (i = 0; i < 3; i++) if (len[i]) { fwrite(text[i], 1, len[i], stdout); len[i] = 0; } LeaveCriticalSection(&lock); fflush(stdout); }
#define STEP(name, ...) do { hand(__VA_ARGS__); pump(130); show(name); } while (0)
static int only, shown, deleg, forthread;
static HWND make_sink(void) { return CreateWindowExW(WS_EX_NOACTIVATE, L"inputsink", L"s", WS_POPUP | WS_CLIPSIBLINGS | (shown ? WS_VISIBLE : 0), 0, 0, shown ? 50 : 0, shown ? 50 : 0, only ? HWND_MESSAGE : 0, 0, GetModuleHandleW(0), 0); }
static LRESULT CALLBACK given(void *a, void *b, void *c, void *d) { say(1, "  delegate called %p %p %p %p\n", a, b, c, d); return 0; }
static HANDLE ready; static DWORD sink_thread, front;
static DWORD WINAPI run(void *p) { MSG m; int k = (int)(INT_PTR)p; sinks[k] = make_sink(); sink_thread = GetCurrentThreadId();
    if (forthread) { BOOL (WINAPI *f)(void) = (BOOL (WINAPI *)(void))GetProcAddress(GetModuleHandleA("user32"), (char *)2561); printf("for the thread %d\n", f ? f() : -1); }
    if (deleg) { BOOL (WINAPI *f)(DWORD, void *, void *, HWND) = (BOOL (WINAPI *)(DWORD, void *, void *, HWND))GetProcAddress(GetModuleHandleA("user32"), (char *)2503); SetLastError(0xdead); BOOL ok = f(front, (void *)given, 0, sinks[k]); printf("delegate %d %lx\n", ok, ok ? 0 : GetLastError()); }
    SetEvent(ready); while (GetMessageW(&m, 0, 0, 0)) { if (!quiet && m.message != WM_APP) say(1 + k, "  got %x for %s\n", m.message, who(m.hwnd)); if (m.message == WM_APP) { DestroyWindow(sinks[k]); continue; } TranslateMessage(&m); DispatchMessageW(&m); } return 0; }
static HANDLE sink_for(HWND h, int which, NTSTATUS_ *st)
{
    __declspec(align(8)) sheet d; __declspec(align(8)) UINT64 out = 0; int i; memset(&d, 0, sizeof d); d.size = sizeof d; for (i = 0; i < 4; i++) if (which < 0 || which == i) { d.s[i].type = 2; d.s[i].hwnd = h; }
    if (!told) printf("size %x each %x\n", (unsigned)sizeof d, (unsigned)sizeof(side)); told = 0; NTSTATUS_ r = p_sink(&d, (HANDLE *)&out); if (st) *st = r; return (HANDLE)(UINT_PTR)out;
}
DEFINE_GUID(hidden, 0x2c4eef28, 0x1bc0, 0x4736, 0xb7, 0xdd, 0xb6, 0x26, 0x92, 0xf9, 0xbd, 0x67);
static ID3D11Device *gpu; static IDCompositionDesktopDevice *dev; static IDCompositionTarget *target;
static HRESULT set_sink(IUnknown *v, HANDLE h) { IUnknown *x = 0; HRESULT hr = v->QueryInterface(hidden, (void **)&x); if (FAILED(hr)) return hr; hr = ((HRESULT (WINAPI *)(void *, HANDLE))(*(void ***)x)[35])(x, h); x->Release(); return hr; }
static IDCompositionVisual2 *block(int w, int h, float x, float y, int paint)
{
    IDCompositionVisual2 *v = 0; IDCompositionSurface *s = 0; ID3D11Texture2D *t = 0; ID3D11RenderTargetView *r = 0; ID3D11DeviceContext *c = 0; POINT at; HRESULT hr = dev->CreateVisual(&v); v->SetOffsetX(x); v->SetOffsetY(y);
    if (paint) { hr = dev->CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &s); if (SUCCEEDED(hr)) hr = s->BeginDraw(0, __uuidof(ID3D11Texture2D), (void **)&t, &at); if (SUCCEEDED(hr)) { float f[4] = {0,0.5f,1,1}; if (paint == 2) memset(f, 0, sizeof f); gpu->GetImmediateContext(&c); gpu->CreateRenderTargetView(t, 0, &r); if (r) { c->ClearRenderTargetView(r, f); r->Release(); } t->Release(); c->Release(); hr = s->EndDraw(); } v->SetContent(s); if (s) s->Release(); }
    if (FAILED(hr)) printf("block %lx\n", (unsigned long)hr); return v;
}
static void trip(void)
{
    STEP("onto the visual", MOUSEEVENTF_MOVE, 80, 70, 0); STEP("along it", MOUSEEVENTF_MOVE, 90, 75, 0); STEP("down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("drag", MOUSEEVENTF_MOVE, 95, 80, 0); STEP("up", MOUSEEVENTF_LEFTUP, 0, 0, 0);
    STEP("beside it", MOUSEEVENTF_MOVE, 300, 200, 0); STEP("down beside", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("drag onto it", MOUSEEVENTF_MOVE, 100, 70, 0); STEP("up on it", MOUSEEVENTF_LEFTUP, 0, 0, 0);
    STEP("wheel", MOUSEEVENTF_WHEEL, 0, 0, 120); STEP("right down", MOUSEEVENTF_RIGHTDOWN, 0, 0, 0); STEP("right up", MOUSEEVENTF_RIGHTUP, 0, 0, 0);
    STEP("down again", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("drag beside", MOUSEEVENTF_MOVE, 300, 200, 0); STEP("drag outside", MOUSEEVENTF_MOVE, 600, 250, 0); STEP("up outside", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("back on", MOUSEEVENTF_MOVE, 80, 70, 0); STEP("away", MOUSEEVENTF_MOVE, 600, 260, 0);
    SetForegroundWindow(other); pump(150); show("another in front"); STEP("move on it", MOUSEEVENTF_MOVE, 80, 70, 0); STEP("click it", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("let go", MOUSEEVENTF_LEFTUP, 0, 0, 0); printf("in front %s focus %s active %s\n", who(GetForegroundWindow()), who(GetFocus()), who(GetActiveWindow()));
    keybd_event('A', 0, 0, 0); keybd_event('A', 0, KEYEVENTF_KEYUP, 0); pump(100); show("key");
}
int main(int c, char **v)
{
    HMODULE u = GetModuleHandleA("user32"), w = LoadLibraryA("win32u"), dc = LoadLibraryA("dcomp"), dx = LoadLibraryA("d3d11"); WNDCLASSW k; HANDLE h, h2 = 0; NTSTATUS_ st = 0, st2; HRESULT hr; IDXGIDevice *g = 0; IDCompositionVisual2 *root = 0, *a = 0, *b = 0; int same, which = -1; DWORD t;
    setvbuf(stdout, 0, _IONBF, 0); InitializeCriticalSection(&lock); { static char first[40]; snprintf(first, 40, "%s", c > 1 ? v[1] : "plain"); mode = first; } same = !strcmp(mode, "same"); front = GetCurrentThreadId(); shown = !!strstr(mode, "shown"); only = !shown && !strstr(mode, "hidden"); deleg = !!strstr(mode, "deleg"); forthread = !!strstr(mode, "thread"); eat = !strcmp(mode, "eat"); if (!strncmp(mode, "rec", 3)) which = mode[3] - '0'; { char *comma = strchr((char *)mode, ','); if (comma) *comma = 0; if (!*mode) mode = "plain"; }
    p_enable = (BOOL (WINAPI *)(BOOL))GetProcAddress(u, "EnableMouseInPointer"); p_info = (BOOL (WINAPI *)(UINT32, POINTER_INFO *))GetProcAddress(u, "GetPointerInfo"); p_src = (BOOL (WINAPI *)(INPUT_MESSAGE_SOURCE *))GetProcAddress(u, "GetCurrentInputMessageSource");
    p_sink = (NTSTATUS_ (WINAPI *)(const void *, HANDLE *))GetProcAddress(w, "NtCreateCompositionInputSink"); p_luid = (NTSTATUS_ (WINAPI *)(HANDLE, LUID *))GetProcAddress(w, "NtQueryCompositionInputSinkLuid"); if (!p_sink) { printf("no sinks here\n"); return 0; }
    memset(&k, 0, sizeof k); k.lpfnWndProc = proc; k.hInstance = GetModuleHandleW(0); k.lpszClassName = L"inputsink"; k.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW); RegisterClassW(&k); ready = CreateEventW(0, 0, 0, 0); p_turn = (BOOL (WINAPI *)(UINT32, UINT32, INPUT_TRANSFORM *))GetProcAddress(u, "GetPointerInputTransform");
    if (strcmp(mode, "off")) printf("enable %d\n", p_enable(TRUE));
    other = CreateWindowExW(0, L"inputsink", L"o", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 700, 500, 200, 120, 0, 0, k.hInstance, 0);
    top = CreateWindowExW(0, L"inputsink", L"t", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VISIBLE, 100, 100, 420, 320, 0, 0, k.hInstance, 0);
    if (strcmp(mode, "top")) bridge = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, L"inputsink", L"b", WS_CHILD | WS_VISIBLE, 0, 0, 390, 270, top, 0, k.hInstance, 0);
    if (!strcmp(mode, "kid")) cover = CreateWindowExW(0, L"inputsink", L"c", WS_CHILD | WS_VISIBLE, 60, 50, 50, 50, top, 0, k.hInstance, 0), SetWindowPos(cover, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    if (!strncmp(mode, "glass", 5)) { cover = CreateWindowExW(WS_EX_LAYERED | (!strcmp(mode, "glassy") ? WS_EX_NOREDIRECTIONBITMAP : 0), L"inputsink", L"c", WS_CHILD | WS_VISIBLE, 60, 50, 50, 50, top, 0, k.hInstance, 0); if (strcmp(mode, "glassy")) SetLayeredWindowAttributes(cover, 0, 200, LWA_ALPHA); SetWindowPos(cover, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); }
    if (!strcmp(mode, "low") || !strcmp(mode, "high")) cover = CreateWindowExW(0, L"inputsink", L"c", WS_CHILD | WS_VISIBLE, 60, 50, 50, 50, bridge, 0, k.hInstance, 0);
    if (same) sinks[0] = make_sink(); else { CloseHandle(CreateThread(0, 0, run, 0, 0, &t)); WaitForSingleObject(ready, 5000); } if (!strcmp(mode, "two") || !strcmp(mode, "nested2")) { CloseHandle(CreateThread(0, 0, run, (void *)1, 0, &t)); WaitForSingleObject(ready, 5000); }
    h = sink_for(sinks[0], which, &st); printf("sink %lx %d\n", (unsigned long)st, !!h); if (sinks[1]) h2 = sink_for(sinks[1], -1, 0);
    hr = ((HRESULT (WINAPI *)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL *, UINT, UINT, ID3D11Device **, D3D_FEATURE_LEVEL *, ID3D11DeviceContext **))GetProcAddress(dx, "D3D11CreateDevice"))(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, 0);
    if (SUCCEEDED(hr)) hr = gpu->QueryInterface(__uuidof(IDXGIDevice), (void **)&g); if (SUCCEEDED(hr)) hr = ((HRESULT (WINAPI *)(IUnknown *, REFIID, void **))GetProcAddress(dc, "DCompositionCreateDevice2"))(g, __uuidof(IDCompositionDesktopDevice), (void **)&dev);
    if (SUCCEEDED(hr)) hr = dev->CreateTargetForHwnd(bridge ? bridge : top, strcmp(mode, "low") != 0, &target); if (FAILED(hr)) { printf("device %lx\n", (unsigned long)hr); return 0; }
    dev->CreateVisual(&root); a = block(200, 100, 50, 40, !strcmp(mode, "clear") ? 2 : strcmp(mode, "empty") != 0); root->AddVisual(a, FALSE, 0);
    if (!strcmp(mode, "moved")) { D2D_MATRIX_3X2_F m = {{{1.5f, 0, 0, 1.5f, 10, 10}}}; root->SetTransform(m); }
    if (!strcmp(mode, "clip")) { D2D_RECT_F f = {20, 10, 90, 60}; a->SetClip(f); }
    if (!strcmp(mode, "invis") || !strcmp(mode, "faded")) { IUnknown *x = 0; a->QueryInterface(hidden, (void **)&x); if (x) { if (!strcmp(mode, "faded")) ((HRESULT (WINAPI *)(void *, float))(*(void ***)x)[30])(x, 0.0f); else ((HRESULT (WINAPI *)(void *, BOOL))(*(void ***)x)[33])(x, FALSE); x->Release(); } }
    if (!strcmp(mode, "under") || !strcmp(mode, "apart")) { b = block(100, 60, !strcmp(mode, "apart") ? 260 : 100, 100, 1); root->AddVisual(b, TRUE, a); }
    if (!strncmp(mode, "nested", 6)) { b = block(100, 60, 160, 80, 1); a->AddVisual(b, TRUE, 0); if (h2) printf("set 2 %lx\n", (unsigned long)set_sink(b, h2)); }
    if (!strcmp(mode, "root") || !strcmp(mode, "apart")) hr = set_sink(root, h); else hr = set_sink(a, h); printf("set %lx\n", (unsigned long)hr);
    if (h2 && !strcmp(mode, "two")) { b = block(200, 100, 100, 60, 1); root->AddVisual(b, TRUE, a); printf("set 2 %lx\n", (unsigned long)set_sink(b, h2)); }
    if (!strcmp(mode, "layout")) { /* 哪几格写「2、一个不存在的窗口」会被拒绝，哪几格就是一份的开头 */
        static __declspec(align(8)) UINT raw[256]; int i; __declspec(align(8)) UINT64 o; for (i = 0; i < 80; i++) { memset(raw, 0, sizeof raw); raw[0] = 0xe8; raw[i] = 2; raw[i + 2] = 0x1234; o = 0; st = p_sink(raw, (HANDLE *)&o); if (st) printf("at %x: %lx\n", i * 4, (unsigned long)st); } return 0;
    }
    if (!strcmp(mode, "calls")) {
        __declspec(align(8)) sheet d; HANDLE e = CreateEventW(0, 0, 0, 0), n = 0; __declspec(align(8)) UINT64 o = 0; LUID id = {0}, id2 = {0}; WCHAR name[200]; ULONG got = 0; int i; NTSTATUS_ (WINAPI *q)(HANDLE, int, void *, ULONG, ULONG *) = (NTSTATUS_ (WINAPI *)(HANDLE, int, void *, ULONG, ULONG *))GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryObject"); USHORT *us = (USHORT *)name;
        st = q(h, 2, name, sizeof name, &got); printf("kind %lx %.*ls\n", (unsigned long)st, us[0] / 2, *(WCHAR **)(name + (sizeof(void *) == 8 ? 4 : 2))); st = p_luid(h, &id); st2 = p_luid(h, &id2); printf("luid %lx %d same %d\n", (unsigned long)st, id.LowPart || id.HighPart, !memcmp(&id, &id2, sizeof id));
        printf("luid of an event %lx, of none %lx, to nowhere %lx\n", (unsigned long)p_luid(e, &id), (unsigned long)p_luid(0, &id), (unsigned long)p_luid(h, 0)); printf("wait %lx\n", WaitForSingleObject(h, 0)); DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &n, 0, 0, DUPLICATE_SAME_ACCESS); p_luid(n, &id2); p_luid(h, &id); printf("copy same %d\n", !memcmp(&id, &id2, sizeof id));
#define T(what, ...) do { memset(&d, 0, sizeof d); d.size = sizeof d; for (i = 0; i < 4; i++) { d.s[i].type = 2; d.s[i].hwnd = sinks[0]; } __VA_ARGS__; o = 0; st = p_sink(&d, (HANDLE *)&o); printf("%s: %lx %d\n", what, (unsigned long)st, !!o); } while (0)
        T("as is"); T("size less", d.size -= 4); T("size more", d.size += 8); T("size 0", d.size = 0); T("no window", for (i = 0; i < 4; i++) d.s[i].hwnd = 0); T("bad window", for (i = 0; i < 4; i++) d.s[i].hwnd = (HWND)0x1234); T("other thread", for (i = 0; i < 4; i++) d.s[i].hwnd = top); T("desktop", for (i = 0; i < 4; i++) d.s[i].hwnd = GetDesktopWindow());
        for (int y = 0; y < 5; y++) { char s[20]; sprintf(s, "type %d", y); T(s, for (i = 0; i < 4; i++) d.s[i].type = y); } T("first only", for (i = 1; i < 4; i++) memset(&d.s[i], 0, sizeof d.s[i])); T("second bad", d.s[1].hwnd = (HWND)0x1234); T("third bad", d.s[2].hwnd = (HWND)0x1234); T("fourth bad", d.s[3].hwnd = (HWND)0x1234); T("none", memset(d.s, 0, sizeof d.s));
        printf("null: %lx, nowhere to put: %lx\n", (unsigned long)p_sink(0, (HANDLE *)&o), (unsigned long)p_sink(&d, 0));
        printf("set none %lx, event %lx, bad %lx, again %lx\n", (unsigned long)set_sink(a, 0), (unsigned long)set_sink(a, e), (unsigned long)set_sink(a, (HANDLE)0x7777), (unsigned long)set_sink(a, h)); { NTSTATUS_ (WINAPI *shut)(HANDLE) = (NTSTATUS_ (WINAPI *)(HANDLE))GetProcAddress(GetModuleHandleA("win32u.dll"), "NtCloseCompositionInputSink"); HANDLE one = 0, two = 0; DWORD flags = 0;
            for (i = 0; i < 4; i++) { d.s[i].type = 2; d.s[i].hwnd = sinks[0]; } d.size = sizeof d; p_sink(&d, &one); DuplicateHandle(GetCurrentProcess(), one, GetCurrentProcess(), &two, 0, 0, DUPLICATE_SAME_ACCESS);
            printf("shut none %lx, event %lx, still there %d, bad %lx\n", (unsigned long)shut(0), (unsigned long)shut(e), GetHandleInformation(e, &flags), (unsigned long)shut((HANDLE)0x7777));
            printf("shut %lx", (unsigned long)shut(one)); printf(" there %d", GetHandleInformation(one, &flags)); printf(" again %lx", (unsigned long)shut(one)); printf(", copy %lx", (unsigned long)p_luid(two, &id)); printf(" shut %lx there %d\n", (unsigned long)shut(two), GetHandleInformation(two, &flags));
            printf("in use %lx\n", (unsigned long)shut(h)); }
        printf("commit %lx\n", (unsigned long)dev->Commit()); return 0;
    }
    target->SetRoot(root); hr = dev->Commit(); if (SUCCEEDED(hr)) hr = dev->WaitForCommitCompletion(); printf("commit %lx\n", (unsigned long)hr);
    ShowWindow(top, SW_SHOWNORMAL); SetForegroundWindow(top); hand(MOUSEEVENTF_MOVE, 600, 260, 0); pump(500); quiet = 0; told = 0;
    if (!strcmp(mode, "gone")) {
        STEP("on", MOUSEEVENTF_MOVE, 80, 70, 0); CloseHandle(h); STEP("closed", MOUSEEVENTF_MOVE, 85, 70, 0); set_sink(a, 0); dev->Commit(); dev->WaitForCommitCompletion(); pump(100); STEP("taken off", MOUSEEVENTF_MOVE, 90, 70, 0);
        h = sink_for(sinks[0], -1, &st); set_sink(a, h); dev->Commit(); dev->WaitForCommitCompletion(); pump(100); STEP("put back", MOUSEEVENTF_MOVE, 95, 70, 0); PostThreadMessageW(sink_thread, WM_APP, 0, 0); pump(100); show("no window any more"); STEP("move", MOUSEEVENTF_MOVE, 80, 70, 0); STEP("down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("up", MOUSEEVENTF_LEFTUP, 0, 0, 0); return 0;
    }
    if (!strcmp(mode, "two")) { STEP("first", MOUSEEVENTF_MOVE, 70, 60, 0); STEP("both", MOUSEEVENTF_MOVE, 150, 110, 0); STEP("second", MOUSEEVENTF_MOVE, 280, 150, 0); STEP("down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("to the first", MOUSEEVENTF_MOVE, 70, 60, 0); STEP("up", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("away", MOUSEEVENTF_MOVE, 600, 260, 0); return 0; }
    if (!strcmp(mode, "moved") || which >= 0 || strcmp(mode, "plain") && strcmp(mode, "off") && strcmp(mode, "eat") && strcmp(mode, "same") && strcmp(mode, "empty") && strcmp(mode, "top")) { static const int at[][2] = {{40,40},{60,50},{80,70},{120,75},{150,120},{200,120},{255,145},{300,150},{300,190},{380,240}}; char s[40]; turns = !strcmp(mode, "moved") || !strncmp(mode, "nested", 6) || !strcmp(mode, "root"); if (!strcmp(mode, "captured")) { printf("capture %s\n", who(SetCapture(top))); } for (int i = 0; i < 10; i++) { sprintf(s, "at %d,%d", at[i][0], at[i][1]); STEP(s, MOUSEEVENTF_MOVE, at[i][0], at[i][1], 0); } return 0; }
    trip(); return 0;
}
