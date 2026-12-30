/* SPDX-License-Identifier: MIT
 * 真机 repaint.c Mix/15、174、186、187、203、230：分开量挪窗后的新更新区、原来欠的和最后的颜色。
 * Mix/62、94、150 另问前窗里面有孩子时，是后窗少画还是孩子后画。只读自己窗口的六个点。
 * 库：-lgdi32 -luser32。check 只报底座回归计数，无参数保留逐项结果。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND top, front, rear, inner;
static HRGN area;
static char order[32];
static size_t used;
static const char *names[] = {"grow", "move", "again", "nocopy", "nested", "uncover"};
static const COLORREF ink[] = {RGB(15, 30, 60), RGB(45, 60, 90), RGB(75, 90, 120), RGB(105, 120, 150)};

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        int i = h == front ? 1 : h == rear ? 2 : h == inner ? 3 : 0;
        HDC dc = BeginPaint(h, &ps);
        SetBkColor(dc, ink[i]);
        ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &ps.rcPaint, NULL, 0, NULL);
        EndPaint(h, &ps);
        if (used + 1 < sizeof order) order[used++] = "PFRI"[i];
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static int drain(void)
{
    MSG msg;
    for (int i = 0; i < 128; i++) {
        if (!PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) return 1;
        DispatchMessageW(&msg);
    }
    return 0;
}

static HWND make(HWND parent, DWORD style, int x, int width)
{
    return CreateWindowExW(0, L"SharePaint", L"", style | (parent ? WS_VISIBLE | WS_CHILD : WS_POPUP),
                           x, parent && parent == front ? 0 : 20, width, parent ? 80 : 120,
                           parent, NULL, GetModuleHandleW(NULL), NULL);
}

/* 从低位到高位是外窗客户区 x=50、70、90、110、130、150，y=60。 */
static int pending(HWND h)
{
    if (!h) return 0;
    if (GetUpdateRgn(h, area, FALSE) == ERROR) return -1;
    int mask = 0;
    for (int i = 0; i < 6; i++) {
        POINT p = {50 + i * 20, 60};
        MapWindowPoints(top, h, &p, 1);
        if (PtInRegion(area, p.x, p.y)) mask |= 1 << i;
    }
    return mask;
}

static int check;
static int one(int how, unsigned flags)
{
    UINT keep = SWP_NOACTIVATE | SWP_NOZORDER;
    DWORD f = flags & 2 ? WS_CLIPSIBLINGS : 0;
    int nested = how >= 4;
    HWND lid = NULL;
    front = inner = NULL;
    top = make(NULL, flags & 1 ? WS_CLIPCHILDREN : 0, 40, 220);
    if (!top) return -1;
    if (how == 5 && !(lid = make(top, WS_CLIPSIBLINGS, 80, 80))) return -1;
    front = make(top, f | (nested && (flags & 4) ? WS_CLIPCHILDREN : 0), 80, 80);
    rear = make(top, 0, how == 1 ? 0 : 20, how == 5 ? 140 : 40);
    if (!front || !rear) return -1;
    if (nested && !(inner = make(front, flags & 8 ? WS_CLIPSIBLINGS : 0, 20, 40))) return -1;
    if (how == 2 && !SetWindowPos(rear, HWND_TOP, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE)) return -1;
    ShowWindow(top, SW_SHOWNA);
    if (!drain()) return -1;
    used = 0;
    int before = pending(rear);
    if (how == 2) {
        if (!SetWindowPos(rear, NULL, 20, 20, 100, 80, keep)) return -1;
        before = pending(rear);
    }
    if (how == 5) {
        ShowWindow(lid, SW_HIDE);
    } else {
        if (how == 3) keep |= SWP_NOCOPYBITS;
        if (!nested && (flags & 4)) keep |= SWP_DEFERERASE;
        if (how == 2) keep &= ~SWP_NOZORDER;
        if (!SetWindowPos(rear, HWND_BOTTOM, 20, 20, 140, 80, keep)) return -1;
    }
    int p = pending(top), a = pending(front), b = pending(rear), k = pending(inner);
    if (before < 0 || p < 0 || a < 0 || b < 0 || k < 0 || !drain()) return -1;
    order[used] = 0;
    HDC dc = GetDCEx(top, NULL, DCX_CACHE);
    if (!dc) return -1;
    char pixels[7] = {0};
    for (int i = 0; i < 6; i++) {
        COLORREF color = GetPixel(dc, 50 + i * 20, 60);
        pixels[i] = '?';
        for (int j = 0; j < 4; j++) if (color == ink[j]) pixels[i] = "PFRI"[j];
    }
    ReleaseDC(top, dc);
    /* 其余组合只问真机。again 的旧更新区在后放到底下前已经记下。 */
    int blocked = (flags & 3) == 3;
    int want = blocked ? (how == 2 ? 14 : 2) : 62;
    const char *expected = blocked ? (how == 2 ? "RRRRFF" : "RRFFFF") : "RRRRRR";
    int failed = how < 3 && (b != want || strcmp(pixels, expected));
    if (!check)
        printf("Share/%s_%u before=%02x owe=%02x,%02x,%02x,%02x paint=%s pixels=%s failed=%d\n",
               names[how], flags, before, p, a, b, k, order, pixels, failed);
    if (!DestroyWindow(top) || !drain()) return -1;
    return failed;
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"SharePaint";
    check = argc == 2 && !strcmp(argv[1], "check");
    area = CreateRectRgn(0, 0, 0, 0);
    if (!RegisterClassW(&wc) || !area) return 1;
    for (int how = 0; how < (check ? 3 : 6); how++) {
        int failures = 0;
        for (unsigned flags = 0; flags < (how >= 4 ? 16u : 8u); flags++) {
            int result = one(how, flags);
            if (result < 0) {
                fprintf(stderr, "Share/%s_%u error=%lu\n", names[how], flags, GetLastError());
                return 2;
            }
            failures += result;
        }
        if (check) printf("Share/%s failures=%d\n", names[how], failures);
    }
    DeleteObject(area);
    return 0;
}
