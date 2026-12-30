// SPDX-License-Identifier: MIT
/* 真机 ncclip 的 Clip/caption_empty 在空区域外也有 16 个点，Told/caption_0 缺两个上角。
 * 画前、画后各读一次 GetWindowDC，分清第一次涂色就没涂到和 WM_NCPAINT 画出的点。
 * 微软 WM_NCCALCSIZE、WM_NCPAINT、GetWindowDC、BitBlt。隔离桌面，100% 缩放。 */
#include <windows.h>
#include <stdio.h>

enum { W = 180, H = 140 };
static int full;
static DWORD before[W * H], after[W * H];

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_NCCALCSIZE && w && full && (GetWindowLongW(h, GWL_STYLE) & WS_CHILD)) return 0;
    return DefWindowProcW(h, m, w, l);
}

static int read_back(HWND h, HDC mem, DWORD *bits, DWORD *out)
{
    HDC dc = GetWindowDC(h);
    int ok;
    if (!dc) return 0;
    ok = PatBlt(mem, 0, 0, W, H, BLACKNESS) && BitBlt(mem, 0, 0, W, H, dc, 0, 0, SRCCOPY) && GdiFlush();
    ReleaseDC(h, dc);
    if (ok) CopyMemory(out, bits, sizeof before);
    return ok;
}

static int sample(HWND h, HDC mem, DWORD *bits, const char *name, int mode)
{
    const DWORD mark = 0xfa03fc;
    RECT r = {0, 0, W, H}, win, client;
    HRGN clip = NULL;
    HDC dc;
    int i, ok, missed = 0, changed = 0, outside = 0, corner = 0;
    unsigned left = 0, right = 0;
    if (!GetWindowRect(h, &win) || !GetClientRect(h, &client)) return 0;
    dc = GetWindowDC(h);
    if (!dc) return 0;
    SetBkColor(dc, RGB(250, 3, 252));
    ok = ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, NULL, 0, NULL);
    ReleaseDC(h, dc);
    if (!ok || !read_back(h, mem, bits, before)) return 0;
    if (mode == 1) SetRectEmpty(&r);
    if (mode == 2) SetRect(&r, 0, 0, 90, 50);
    if (mode == 3) SetRect(&r, W - 9, H - 7, W, H);
    if (mode) {
        clip = CreateRectRgn(win.left + r.left, win.top + r.top, win.left + r.right, win.top + r.bottom);
        if (!clip) return 0;
    }
    DefWindowProcW(h, WM_NCPAINT, mode ? (WPARAM)clip : 1, 0);
    if (clip) DeleteObject(clip);
    if (!read_back(h, mem, bits, after)) return 0;
    for (i = 0; i < W * H; i++) {
        int x = i % W, y = i / W;
        if ((before[i] & 0xffffff) != mark) {
            missed++;
            if (y < 4 && x < 4) left |= 1u << (4 * y + x);
            if (y < 4 && x >= W - 4) right |= 1u << (4 * y + W - 1 - x);
        }
        if (!((before[i] ^ after[i]) & 0xffffff)) continue;
        changed++;
        outside += x < r.left || y < r.top || x >= r.right || y >= r.bottom;
        corner += x >= W - 17 && y >= H - 17;
    }
    printf("Full/%s_%d\t%ldx%ld missed=%d upper=%04x,%04x changed=%d outside=%d corner=%d\n",
           name, mode, client.right, client.bottom, missed, left, right, changed, outside, corner);
    return 1;
}

int main(void)
{
    static const struct { const char *name; DWORD style; int bare; } cases[] = {
        {"caption", WS_CAPTION, 0}, {"full", WS_CAPTION, 1}, {"late", 0, 1},
        {"bars", WS_VSCROLL | WS_HSCROLL, 1}, {"edge", WS_BORDER | WS_VSCROLL, 1},
        {"mixed", WS_CAPTION | WS_VSCROLL | WS_HSCROLL, 1}
    };
    WNDCLASSW wc = {0};
    BITMAPINFO info = {0};
    HDC mem;
    HBITMAP dib;
    HGDIOBJ old;
    HWND top;
    void *bits = NULL;
    unsigned i;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"full-client";
    wc.lpfnWndProc = proc;
    if (!RegisterClassW(&wc)) return 1;
    info.bmiHeader.biSize = sizeof info.bmiHeader;
    info.bmiHeader.biWidth = W;
    info.bmiHeader.biHeight = -H;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    mem = CreateCompatibleDC(NULL);
    dib = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    if (!mem || !dib || !bits || !(old = SelectObject(mem, dib))) return 2;
    top = CreateWindowW(wc.lpszClassName, L"", WS_POPUP, 20, 20, 300, 240, NULL, NULL, wc.hInstance, NULL);
    if (!top) return 3;
    ShowWindow(top, SW_SHOWNA);
    for (i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        HWND h;
        int mode;
        full = cases[i].bare;
        h = CreateWindowW(wc.lpszClassName, L"Title", WS_CHILD | WS_VISIBLE | cases[i].style,
                          60, 50, W, H, top, NULL, wc.hInstance, NULL);
        if (!h || !SetWindowPos(h, NULL, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER |
                                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED)) return 4;
        UpdateWindow(top);
        UpdateWindow(h);
        if (!cases[i].style && !SetWindowLongW(h, GWL_STYLE, WS_CHILD | WS_VISIBLE | WS_CAPTION)) return 5;
        for (mode = 0; mode < 4; mode++) if (!sample(h, mem, bits, cases[i].name, mode)) return 6;
        DestroyWindow(h);
    }
    DestroyWindow(top);
    SelectObject(mem, old);
    DeleteObject(dib);
    DeleteDC(mem);
    return 0;
}
