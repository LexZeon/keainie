// SPDX-License-Identifier: MIT
// 「不要底图」（WS_EX_NOREDIRECTIONBITMAP）和「分层」（WS_EX_LAYERED）配在一起时，窗口自己画的看不看得见、合成的内容怎么混。
// WinUI 3 右上角那三个按钮就是这样一个子窗口。底下是蓝的，窗口自己画绿的，合成的内容左边一条实心红、中间一条半透明红，右边没有。
// 每行：左、中、右三个点抄屏的颜色。
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_3.h>
#include <dcomp.h>
#include <stdio.h>
#include <string.h>
#ifdef __MINGW32__  /* 那边的头文件没给这几个接口记号码 */
__CRT_UUID_DECL(IDCompositionTarget, 0xeacdd04c, 0x117e, 0x4e17, 0x88, 0xf4, 0xd1, 0xb1, 0x2b, 0x0e, 0x3d, 0x89)
__CRT_UUID_DECL(IDCompositionVisual, 0x4d93059d, 0x097b, 0x4651, 0x9a, 0x60, 0xf0, 0xf2, 0x51, 0x16, 0xe2, 0xf3)
__CRT_UUID_DECL(IDCompositionSurface, 0xbb8a4953, 0x2c99, 0x4f5a, 0x96, 0xf5, 0x48, 0x19, 0x02, 0x7f, 0xa3, 0xac)
#endif
static ID3D11Device *gpu; static ID3D11DeviceContext *ctx; static IDCompositionDesktopDevice *dev; static int paints; static bool told;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC h = BeginPaint(w, &p); if (told) { RECT c; int b = GetClipBox(h, &c); printf("  paint %ld,%ld,%ld,%ld clip %d %ld,%ld,%ld,%ld\n", p.rcPaint.left, p.rcPaint.top, p.rcPaint.right, p.rcPaint.bottom, b, c.left, c.top, c.right, c.bottom); } RECT r = {0, 0, 2000, 2000}; HBRUSH u = CreateSolidBrush((COLORREF)GetWindowLongPtrW(w, GWLP_USERDATA)); FillRect(h, &r, u); DeleteObject(u); EndPaint(w, &p); paints++; return 0; }
    if (m == WM_NCCREATE) SetWindowLongPtrW(w, GWLP_USERDATA, (LONG_PTR)((CREATESTRUCTW *)b)->lpCreateParams);
    return DefWindowProcW(w, m, a, b);
}
static void settle(int n = 25) { MSG m; for (int i = 0; i < n; i++) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(20); } }
static HWND open(DWORD ex, DWORD style, HWND parent, int x, int y, int w, int h, COLORREF c) { return CreateWindowExW(ex, L"barewin", L"barewin", style | WS_VISIBLE, x, y, w, h, parent, 0, GetModuleHandleW(0), (void *)(LONG_PTR)c); }
static IDCompositionVisual2 *strip(float x, float red, float alpha)
{
    IDCompositionVisual2 *v = 0; IDCompositionSurface *f = 0; ID3D11Texture2D *t = 0; ID3D11RenderTargetView *rt = 0; POINT off; float c[4] = {red, 0, 0, alpha};
    dev->CreateVisual(&v); dev->CreateSurface(20, 60, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &f);
    if (f && SUCCEEDED(f->BeginDraw(0, __uuidof(ID3D11Texture2D), (void **)&t, &off))) { gpu->CreateRenderTargetView(t, 0, &rt); ctx->ClearRenderTargetView(rt, c); rt->Release(); t->Release(); f->EndDraw(); }
    v->SetContent(f); v->SetOffsetX(x); if (f) f->Release(); return v;
}
static IDCompositionTarget *fill(HWND w, BOOL top)
{
    IDCompositionTarget *t = 0; IDCompositionVisual2 *root = 0; HRESULT hr = dev->CreateTargetForHwnd(w, top, &t); if (FAILED(hr)) { printf(" target=%08lx", hr); return 0; }
    dev->CreateVisual(&root); IDCompositionVisual2 *a = strip(0, 1, 1), *b = strip(20, 128 / 255.f, 128 / 255.f); root->AddVisual(a, FALSE, 0); root->AddVisual(b, FALSE, 0); t->SetRoot(root); dev->Commit(); a->Release(); b->Release(); root->Release(); return t;
}
static void look(int x, int y) { HDC h = GetDC(0); printf(" %06lx %06lx %06lx\n", GetPixel(h, x + 10, y + 30), GetPixel(h, x + 30, y + 30), GetPixel(h, x + 50, y + 30)); ReleaseDC(0, h); }
static void region(const char *who, HWND w, DWORD flags)
{
    HDC h = GetDCEx(w, 0, DCX_CACHE | flags); HRGN r = CreateRectRgn(0, 0, 0, 0); int k = GetRandomRgn(h, r, 4); union { RGNDATA d; char room[2048]; } u; DWORD n = GetRegionData(r, sizeof u, &u.d); RECT c; int b = GetClipBox(h, &c);
    printf("  %s: %d box %d", who, k, b); if (n) for (DWORD i = 0; i < u.d.rdh.nCount; i++) { RECT *q = (RECT *)u.d.Buffer + i; printf(" %ld,%ld,%ld,%ld", q->left - 100, q->top - 100, q->right - 100, q->bottom - 100); } printf("\n"); DeleteObject(r); ReleaseDC(w, h);
}
static HRESULT attr(HWND w, int k)
{
    BOOL ok = TRUE; if (k == 1) ok = SetLayeredWindowAttributes(w, 0, 255, LWA_ALPHA); if (k == 2) ok = SetLayeredWindowAttributes(w, 0, 128, LWA_ALPHA); if (k == 3) ok = SetLayeredWindowAttributes(w, RGB(0, 255, 0), 0, LWA_COLORKEY);
    return ok ? 0 : GetLastError();
}
int main(int argc, char **argv)
{
    static const DWORD exs[] = {0, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP}; static const char *const names[] = {"plain", "layered", "bare", "both"}, *const attrs[] = {"none", "255", "128", "key"}, *const fills[] = {"empty", "below", "above"};
    const char *part = argc > 1 && argv[1][0] ? argv[1] : "child"; WNDCLASSW k = {}; k.lpfnWndProc = proc; k.hInstance = GetModuleHandleW(0); k.lpszClassName = L"barewin"; k.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, COINIT_APARTMENTTHREADED); SetProcessDPIAware(); RegisterClassW(&k);
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx);
    HRESULT hr = ((HRESULT(WINAPI *)(IUnknown *, REFIID, void **))GetProcAddress(LoadLibraryW(L"dcomp.dll"), "DCompositionCreateDevice3"))(gpu, __uuidof(IDCompositionDesktopDevice), (void **)&dev); if (FAILED(hr)) { printf("device %08lx\n", hr); return 1; }
    { HWND warm = open(WS_EX_TOPMOST, WS_POPUP, 0, 400, 400, 60, 60, 0); IDCompositionTarget *t = fill(warm, TRUE); settle(40); if (t) t->Release(); DestroyWindow(warm); settle(2); } /* 显卡、合成头一回慢，先热一次 */
    if (!strcmp(part, "child") || !strcmp(part, "popup")) {
        bool child = part[0] == 'c';
        for (int e = 0; e < 4; e++) for (int a = 0; a < ((exs[e] & WS_EX_LAYERED) ? 4 : 1); a++) for (int f = 0; f < 3; f++) {
            HWND back = open(WS_EX_TOPMOST, WS_POPUP, 0, 100, 100, 200, 100, RGB(0, 0, 255)); settle(4); paints = 0; HWND w = open(exs[e] | (child ? 0 : WS_EX_TOPMOST), child ? WS_CHILD : WS_POPUP, back, child ? 20 : 120, child ? 20 : 120, 60, 60, RGB(0, 255, 0));
            printf("%s %s %s:", names[e], attrs[a], fills[f]); if (!w) printf(" window %lu", GetLastError()); hr = attr(w, a); if (hr) printf(" attr=%ld", hr); IDCompositionTarget *t = f ? fill(w, f == 2) : 0; settle(); printf(" %s", paints ? "paints" : "quiet"); look(120, 120); if (t) t->Release(); DestroyWindow(w); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "stack")) { /* 压在另一个有合成内容的子窗口上面；父窗口剪不剪子窗口 */
        for (int clip = 0; clip < 2; clip++) for (int e = 0; e < 4; e++) {
            HWND back = open(WS_EX_TOPMOST, WS_POPUP | (clip ? WS_CLIPCHILDREN : 0), 0, 100, 100, 200, 100, RGB(0, 0, 255)); HWND low = open(WS_EX_NOREDIRECTIONBITMAP, WS_CHILD | WS_CLIPSIBLINGS, back, 40, 20, 100, 60, RGB(255, 255, 0)); IDCompositionTarget *u = fill(low, TRUE);
            HWND w = open(exs[e], WS_CHILD | WS_CLIPSIBLINGS, back, 20, 20, 60, 60, RGB(0, 255, 0)); SetWindowPos(w, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); if (e & 1) attr(w, 1); IDCompositionTarget *t = fill(w, TRUE); settle(); printf("%s %s:", clip ? "clips" : "covers", names[e]); look(120, 120); printf("  the low one:"); look(140, 120);
            if (t) t->Release(); if (u) u->Release(); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "later")) { /* 建好以后才加上、去掉这两种样式 */
        for (int e = 0; e < 4; e++) for (int to = 0; to < 4; to++) if (e != to) {
            HWND back = open(WS_EX_TOPMOST, WS_POPUP, 0, 100, 100, 200, 100, RGB(0, 0, 255)); HWND w = open(exs[e], WS_CHILD, back, 20, 20, 60, 60, RGB(0, 255, 0)); if (e & 1) attr(w, 1); settle(4); SetWindowLongW(w, GWL_EXSTYLE, exs[to]); DWORD now = GetWindowLongW(w, GWL_EXSTYLE); if (to & 1 && !(e & 1)) attr(w, 1);
            RedrawWindow(w, 0, 0, RDW_INVALIDATE | RDW_UPDATENOW); IDCompositionTarget *t = fill(w, TRUE); settle(); printf("%s to %s: %06lx", names[e], names[to], now); look(120, 120); if (t) t->Release(); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "region")) { /* 谁的可见区域里挖掉谁 */
        for (int e = 0; e < 4; e++) for (int a = 0; a < ((e & 1) ? 3 : 1); a++) { HWND back = open(WS_EX_TOPMOST, WS_POPUP | WS_CLIPCHILDREN, 0, 100, 100, 200, 100, RGB(0, 0, 255)), low = open(0, WS_CHILD | WS_CLIPSIBLINGS, back, 40, 20, 100, 60, RGB(255, 255, 0)), w = open(exs[e], WS_CHILD | WS_CLIPSIBLINGS, back, 20, 20, 60, 60, RGB(0, 255, 0)), in = open(0, WS_CHILD, w, 10, 10, 20, 20, 0); SetWindowPos(w, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); if (a) attr(w, a); settle(4);
            printf("%s %s\n", names[e], attrs[a]); region("parent", back, DCX_CLIPCHILDREN); region("low", low, DCX_CLIPSIBLINGS); region("it", w, DCX_CLIPSIBLINGS); region("it, children cut", w, DCX_CLIPCHILDREN); region("in it", in, 0); region("window", w, DCX_WINDOW); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "update")) { /* 要重画的那一块、WM_PAINT 里拿到多大；挪开、藏起来以后底下的要不要重画 */
        for (int e = 0; e < 4; e++) for (int a = 0; a < ((e & 1) ? 3 : 1); a++) { HWND back = open(WS_EX_TOPMOST, WS_POPUP | WS_CLIPCHILDREN, 0, 100, 100, 200, 100, RGB(0, 0, 255)); settle(4); printf("%s %s\n", names[e], attrs[a]); told = true; HWND w = open(exs[e], WS_CHILD, back, 20, 20, 60, 60, RGB(0, 255, 0)); RECT r = {}; BOOL is = GetUpdateRect(w, &r, FALSE); printf("  new: %d %ld,%ld,%ld,%ld\n", is, r.left, r.top, r.right, r.bottom); settle(4); puts("  set:"); if (a) attr(w, a); r = {}; is = GetUpdateRect(w, &r, FALSE); printf("  wants: %d %ld,%ld,%ld,%ld\n", is, r.left, r.top, r.right, r.bottom); settle(4);
            puts("  told to:"); InvalidateRect(w, 0, FALSE); r = {}; is = GetUpdateRect(w, &r, FALSE); printf("  wants: %d %ld,%ld,%ld,%ld\n", is, r.left, r.top, r.right, r.bottom); settle(4); puts("  moved:"); MoveWindow(w, 60, 20, 60, 60, TRUE); settle(4); puts("  hidden:"); ShowWindow(w, SW_HIDE); settle(4); puts("  shown:"); ShowWindow(w, SW_SHOWNA); settle(4); told = false; DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "hit")) { /* 点在哪扇窗口上 */
        for (int e = 0; e < 4; e++) for (int a = 0; a < ((e & 1) ? 4 : 1); a++) for (int f = 0; f < 3; f += 2) for (int child = 0; child < 2; child++) { HWND back = open(WS_EX_TOPMOST, WS_POPUP, 0, 100, 100, 200, 100, RGB(0, 0, 255)), w = open(exs[e] | (child ? 0 : WS_EX_TOPMOST), child ? WS_CHILD : WS_POPUP, back, child ? 20 : 120, child ? 20 : 120, 60, 60, RGB(0, 255, 0)); if (a) attr(w, a); IDCompositionTarget *t = f ? fill(w, TRUE) : 0; settle(6);
            printf("%s %s %s %s:", child ? "child" : "popup", names[e], attrs[a], fills[f]); for (int x = 130; x < 180; x += 20) { POINT p = {x, 150}; HWND h = WindowFromPoint(p); printf(" %s", h == w ? "it" : h == back ? "back" : "none"); } POINT c = {30, 50}; HWND h = child ? RealChildWindowFromPoint(back, c) : 0, g = child ? ChildWindowFromPointEx(back, c, CWP_SKIPTRANSPARENT) : 0; printf(" %s %s\n", h == w ? "it" : h ? "back" : "-", g == w ? "it" : g ? "back" : "-"); if (t) t->Release(); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "framed")) { /* 有边框的顶层窗口 */
        static const DWORD styles[] = {WS_POPUP | WS_THICKFRAME, WS_OVERLAPPEDWINDOW, WS_POPUP | WS_BORDER};
        for (int s = 0; s < 3; s++) for (int e = 0; e < 4; e++) for (int a = 0; a < ((e & 1) ? 3 : 1); a++) for (int f = 0; f < 2; f++) { HWND back = open(WS_EX_TOPMOST, WS_POPUP, 0, 60, 60, 300, 300, RGB(0, 0, 255)); settle(4); paints = 0; RECT r = {120, 120, 260, 260}; AdjustWindowRectEx(&r, styles[s], FALSE, exs[e]); HWND w = open(exs[e] | WS_EX_TOPMOST, styles[s], back, r.left, r.top, r.right - r.left, r.bottom - r.top, RGB(0, 255, 0)); if (a) attr(w, a); IDCompositionTarget *t = f ? fill(w, TRUE) : 0; settle(16);
            HDC h = GetDC(w); COLORREF was = GetPixel(h, 100, 100); RECT c; int box = GetClipBox(h, &c); ReleaseDC(w, h); POINT o = {0, 0}; ClientToScreen(w, &o); printf("%d %s %s %s: %s %06lx clip %d", s, names[e], attrs[a], fills[f * 2], paints ? "paints" : "quiet", was, box); look(o.x, o.y); if (t) t->Release(); DestroyWindow(w); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "island")) { /* 下面的子窗口里还套着一层，盖在上面的那扇看得透；再上面还有一扇平常的 */
        for (int e = 0; e < 4; e++) for (int a = 0; a < ((e & 1) ? 3 : 1); a++) { HWND back = open(WS_EX_TOPMOST, WS_POPUP | WS_CLIPCHILDREN, 0, 100, 100, 200, 100, RGB(0, 0, 255)), low = open(WS_EX_NOREDIRECTIONBITMAP, WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, back, 0, 0, 200, 100, RGB(255, 255, 0)), deep = open(WS_EX_NOREDIRECTIONBITMAP, WS_CHILD, low, 40, 20, 100, 60, RGB(255, 0, 255)); IDCompositionTarget *u = fill(deep, FALSE);
            HWND w = open(exs[e], WS_CHILD | WS_CLIPSIBLINGS, back, 20, 20, 60, 60, RGB(0, 255, 0)), high = open(0, WS_CHILD | WS_CLIPSIBLINGS, back, 65, 20, 10, 60, RGB(0, 255, 255)); SetWindowPos(w, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); SetWindowPos(high, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); if (a) attr(w, a); IDCompositionTarget *t = fill(w, TRUE); settle();
            printf("%s %s:", names[e], attrs[a]); look(120, 120); printf("  deep:"); look(140, 120); SetWindowPos(w, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); settle(); printf("  sent down:"); look(120, 120); if (t) t->Release(); if (u) u->Release(); DestroyWindow(back); settle(2); }
    } else if (!strcmp(part, "readtop")) {
        for (int e = 0; e < 4; e++) for (int a = 0; a < ((e & 1) ? 3 : 1); a++) { HWND w = open(exs[e] | WS_EX_TOPMOST, WS_POPUP, 0, 120, 120, 60, 60, RGB(0, 255, 0)); if (a) attr(w, a); settle(); HDC h = GetDC(w); COLORREF was = GetPixel(h, 30, 30); SetPixel(h, 30, 30, RGB(1, 2, 3)); COLORREF is = GetPixel(h, 30, 30); RECT r; int box = GetClipBox(h, &r); ReleaseDC(w, h); printf("%s %s: %06lx %06lx clip %d %ldx%ld\n", names[e], attrs[a], was, is, box, r.right - r.left, r.bottom - r.top); DestroyWindow(w); settle(2); }
    } else if (!strcmp(part, "read")) { /* 从这种窗口自己的 DC 里画了读回来 */
        for (int e = 0; e < 4; e++) { HWND back = open(WS_EX_TOPMOST, WS_POPUP, 0, 100, 100, 200, 100, RGB(0, 0, 255)); HWND w = open(exs[e], WS_CHILD, back, 20, 20, 60, 60, RGB(0, 255, 0)); if (e & 1) attr(w, 1); settle(); HDC h = GetDC(w); COLORREF was = GetPixel(h, 30, 30); SetPixel(h, 30, 30, RGB(1, 2, 3)); COLORREF is = GetPixel(h, 30, 30); RECT r; int box = GetClipBox(h, &r); ReleaseDC(w, h); printf("%s: %06lx %06lx clip %d %ldx%ld", names[e], was, is, box, r.right - r.left, r.bottom - r.top); look(120, 120); DestroyWindow(back); settle(2); }
    }
    puts("done"); return 0;
}
