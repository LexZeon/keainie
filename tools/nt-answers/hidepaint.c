/* SPDX-License-Identifier: MIT
 * 真 Windows 2025 repaint.c 的 Mix/78、161、175：中层隐藏后，里面一层的更新区也空了。
 * 分开问 GetUpdateRgn、GetUpdateRect 和 WM_PAINT。只在自己的窗口里画，不送真输入。
 * check 只报回归计数。无参数还看父窗擦背景时、改标志、重显和程序投递的消息。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND outer, branch, leaf, deep, other;
static int watch, during, queued, paints;
static HRGN region;

static int owed(HWND h)
{
    int kind = GetUpdateRgn(h, region, FALSE);
    if (kind == ERROR) return 4;
    return (kind != NULLREGION) | (!!GetUpdateRect(h, NULL, FALSE) << 1);
}

static int next_paint(HWND h)
{
    MSG m;
    return !!PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        if (h == deep) paints++;
        BeginPaint(h, &ps);
        EndPaint(h, &ps);
        return 0;
    }
    if (m == WM_WINDOWPOSCHANGING && h == branch && watch == 2)
        ((WINDOWPOS *)l)->flags &= ~SWP_HIDEWINDOW;
    if (m == WM_ERASEBKGND) {
        if (watch && h == outer && !IsWindowVisible(branch) && during < 0) {
            during = owed(deep);
            /* Window/last_filter_*：队首是父窗时会挡住孩子。只消去父窗的更新区，
             * 看见旧消息也不派发，最多取八次（Window/paint_queue）。 */
            if (watch == 3) {
                MSG msg;
                RedrawWindow(h, NULL, NULL, RDW_VALIDATE | RDW_NOCHILDREN);
                queued = 0;
                while (queued < 8 && PeekMessageW(&msg, branch, WM_PAINT, WM_PAINT, PM_REMOVE))
                    queued++;
            } else queued = next_paint(branch);
        }
        return 1;
    }
    return DefWindowProcW(h, m, w, l);
}

static HWND make(HWND parent, DWORD style, int x, int size)
{
    return CreateWindowExW(0, L"HidePaint", L"", style | (parent ? WS_CHILD | WS_VISIBLE : WS_POPUP),
                           x, 8, size, size, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static int drain(void)
{
    MSG m;
    for (int i = 0; i < 128; i++) {
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) return 1;
        DispatchMessageW(&m);
    }
    return 0;
}

static const char *names[] = {"still", "move", "size", "show", "batch", "redraw", "keep", "posted", "inside"};
static int check;

static int one(int how, unsigned clip, int dirt)
{
    const UINT stay = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE;
    UINT flags = stay | SWP_HIDEWINDOW;
    RECT part = {3, 4, 13, 15};
    MSG msg;
    int posted = 0, ok = 1;
    outer = make(NULL, clip & 1 ? WS_CLIPCHILDREN : 0, 20, 320);
    branch = make(outer, clip & 2 ? WS_CLIPCHILDREN : 0, 15, 180);
    leaf = make(branch, WS_BORDER | (clip & 4 ? WS_CLIPSIBLINGS : 0), 10, 120);
    deep = make(leaf, WS_CLIPSIBLINGS, 12, 70);
    other = make(outer, WS_CLIPSIBLINGS, 240, 50);
    if (!outer || !branch || !leaf || !deep || !other) return -1;
    ShowWindow(outer, SW_SHOWNA);
    if (!drain()) return -1;
    if (!dirt) {
        ok = RedrawWindow(branch, NULL, NULL, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME | RDW_ERASE);
    } else {
        ok = InvalidateRect(deep, &part, FALSE) && InvalidateRect(leaf, &part, TRUE);
    }
    if (!ok || !InvalidateRect(other, &part, FALSE) || owed(deep) != 3 || owed(leaf) != 3 ||
        !next_paint(branch)) return -1;
    if (how == 7 && !PostMessageW(deep, WM_PAINT, 123, 456)) return -1;
    paints = 0;
    during = queued = -1;
    watch = how == 6 ? 2 : how == 8 ? 3 : 1;
    if (how == 3) {
        ShowWindow(branch, SW_HIDE);
    } else if (how == 4) {
        HDWP batch = BeginDeferWindowPos(2);
        if (batch) batch = DeferWindowPos(batch, branch, NULL, 0, 0, 0, 0, flags);
        if (batch) batch = DeferWindowPos(batch, other, NULL, 245, 10, 0, 0, stay & ~SWP_NOMOVE);
        ok = batch && EndDeferWindowPos(batch);
    } else if (how == 5) {
        SendMessageW(branch, WM_SETREDRAW, FALSE, 0);
    } else {
        if (how == 1) flags &= ~SWP_NOMOVE;
        if (how == 2) flags = (flags & ~(SWP_NOMOVE | SWP_NOSIZE)) | SWP_NOCOPYBITS;
        ok = SetWindowPos(branch, NULL, 30, 25, 160, 150, flags);
    }
    watch = 0;
    if (!ok) return -1;
    if (how == 7 && PeekMessageW(&msg, deep, WM_PAINT, WM_PAINT, PM_REMOVE))
        posted = msg.hwnd == deep && msg.wParam == 123 && msg.lParam == 456;
    int b = owed(branch), c = owed(leaf), d = owed(deep), s = owed(other), q = next_paint(branch);
    if (!drain()) return -1;
    int hidden = paints;
    if (how == 5) SendMessageW(branch, WM_SETREDRAW, TRUE, 0);
    else ShowWindow(branch, SW_SHOWNA);
    int back = owed(deep);
    if (!drain()) return -1;
    int failed = how != 6 && (b || c || d || q || hidden || s != 3 || (how == 7 && !posted));
    if (!check)
        printf("HidePaint/%s_%u_%d during=%d,%d owe=%d%d%d side=%d queue=%d post=%d hidden=%d back=%d painted=%d failed=%d\n",
               names[how], clip, dirt, during, queued, b, c, d, s, q, posted, hidden, back, paints - hidden, failed);
    DestroyWindow(outer);
    return drain() ? failed : -1;
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"HidePaint";
    check = argc == 2 && !strcmp(argv[1], "check");
    region = CreateRectRgn(0, 0, 0, 0);
    if (!RegisterClassW(&wc) || !region) return 1;
    for (int how = 0; how < (check ? 5 : (int)(sizeof names / sizeof names[0])); how++) {
        int failures = 0;
        for (unsigned clip = 0; clip < 8; clip++) for (int dirt = 0; dirt < 2; dirt++) {
            int result = one(how, clip, dirt);
            if (result < 0) {
                fprintf(stderr, "HidePaint/%s_%u_%d error=%lu\n", names[how], clip, dirt, GetLastError());
                return 2;
            }
            failures += result;
        }
        if (check) printf("HidePaint/%s count=16 failed=%d\n", names[how], failures);
    }
    DeleteObject(region);
    return 0;
}
