// SPDX-License-Identifier: MIT
// 据微软 WM_NCCALCSIZE、NCCALCSIZE_PARAMS、WINDOWPOS：子窗口的三个矩形从父窗口的客户区算起，顶层的从屏幕算起；
// 带着的 WINDOWPOS 里写着什么。建、摆、改大小、只重算边框、最大化、还原、最小化、换父窗口、一批摆，
// 顶层、子窗口、孙窗口、镜像的父窗口里的各问一遍，再问窗口过程改了矩形以后客户区在哪。只用自己的窗口。库：-luser32
#include <windows.h>
#include <stdio.h>

static HWND watched;
static int on, inset;
static WCHAR name[] = L"NcCoords";

static void rect(const RECT *r) { printf("%ld,%ld,%ld,%ld", r->left, r->top, r->right, r->bottom); }

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NCCREATE && on) watched = w;
    if (on && w == watched && m == WM_NCCALCSIZE) {
        NCCALCSIZE_PARAMS *p = (NCCALCSIZE_PARAMS *)lp;
        printf(" %d(", (int)wp); rect(&p->rgrc[0]);
        if (wp) {
            printf("|"); rect(&p->rgrc[1]); printf("|"); rect(&p->rgrc[2]);
            WINDOWPOS *q = p->lppos;
            if (q) printf("|%s%s,%d,%d,%d,%d,%x", q->hwnd == w ? "" : "?", q->hwndInsertAfter ? "z" : "0", q->x, q->y, q->cx, q->cy, q->flags);
        }
        printf(")");
        if (inset) { InflateRect(&p->rgrc[0], -inset, -inset); return 0; }
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD extra;

static HWND make(HWND parent, DWORD style, int x, int y, int cx, int cy)
{
    return CreateWindowExW(extra, name, L"", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void where(void)
{
    RECT c, w; POINT p = {0, 0};
    GetClientRect(watched, &c); GetWindowRect(watched, &w); ClientToScreen(watched, &p);
    printf(" at=%ld,%ld+%ldx%ld\n", p.x - w.left, p.y - w.top, c.right, c.bottom);
}

static void all(const char *kind, HWND parent, HWND other, DWORD style)
{
    UINT keep = SWP_NOZORDER | SWP_NOACTIVATE;
    printf("NC/%s_create", kind); on = 1; make(parent, style, 30, 40, 300, 200); where();
    HWND w = watched;
#define ONE(what, call) do { printf("NC/%s_%s", kind, what); call; where(); } while (0)
    ONE("move", SetWindowPos(w, NULL, 50, 60, 0, 0, keep | SWP_NOSIZE));
    ONE("size", SetWindowPos(w, NULL, 0, 0, 260, 180, keep | SWP_NOMOVE));
    ONE("both", SetWindowPos(w, NULL, 20, 30, 240, 170, keep));
    ONE("frame", SetWindowPos(w, NULL, 0, 0, 0, 0, keep | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED));
    ONE("frame_move", SetWindowPos(w, NULL, 25, 35, 0, 0, keep | SWP_NOSIZE | SWP_FRAMECHANGED));
    ONE("same", SetWindowPos(w, NULL, 25, 35, 240, 170, keep));
    ONE("top", SetWindowPos(w, HWND_TOP, 25, 35, 250, 175, SWP_NOACTIVATE));
    ONE("movewindow", MoveWindow(w, 15, 25, 230, 160, TRUE));
    ONE("show", ShowWindow(w, SW_SHOWNA));
    ONE("shown_size", SetWindowPos(w, NULL, 0, 0, 220, 150, keep | SWP_NOMOVE));
    ONE("noredraw", SetWindowPos(w, NULL, 0, 0, 210, 140, keep | SWP_NOMOVE | SWP_NOREDRAW));
    ONE("nocopy", SetWindowPos(w, NULL, 0, 0, 200, 130, keep | SWP_NOMOVE | SWP_NOCOPYBITS));
    HDWP d = BeginDeferWindowPos(1);
    ONE("defer", (d = DeferWindowPos(d, w, NULL, 10, 20, 220, 150, keep), EndDeferWindowPos(d)));
    if (style & WS_CHILD) {
        ONE("min", ShowWindow(w, SW_SHOWMINNOACTIVE));
        ONE("restore", ShowWindow(w, SW_SHOWNOACTIVATE));
        ONE("parent", SetParent(w, other));
        ONE("back", SetParent(w, parent));
    }
    inset = 9;
    ONE("inset", SetWindowPos(w, NULL, 40, 50, 180, 120, keep));
    ONE("inset_frame", SetWindowPos(w, NULL, 0, 0, 0, 0, keep | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED));
    inset = 0;
    on = 0;
    DestroyWindow(w);
}

int main(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = name;
    if (!RegisterClassW(&c)) return 1;
    HWND top = make(NULL, WS_POPUP | WS_BORDER | WS_VISIBLE, 100, 80, 500, 400);
    HWND second = make(NULL, WS_POPUP | WS_VISIBLE, 200, 150, 400, 300);
    HWND middle = make(top, WS_CHILD | WS_BORDER | WS_VISIBLE, 11, 13, 450, 350);
    if (!top || !second || !middle) return 2;
    all("popup", NULL, NULL, WS_POPUP | WS_BORDER);
    all("child", top, second, WS_CHILD);
    all("child_border", top, second, WS_CHILD | WS_BORDER);
    all("grand", middle, second, WS_CHILD | WS_BORDER);
    // 从右往左排的父窗口：孩子跟着镜像的、不跟着的
    extra = WS_EX_LAYOUTRTL;
    HWND mirror = make(NULL, WS_POPUP | WS_BORDER | WS_VISIBLE, 120, 90, 520, 420);
    extra = 0;
    if (!mirror) return 3;
    all("mirror", mirror, second, WS_CHILD | WS_VSCROLL);
    extra = WS_EX_NOINHERITLAYOUT;
    HWND half = make(mirror, WS_CHILD | WS_VISIBLE, 10, 10, 400, 300);
    extra = 0;
    all("half", half, second, WS_CHILD | WS_VSCROLL);
    DestroyWindow(mirror);
    DestroyWindow(second); DestroyWindow(top);
    return 0;
}
