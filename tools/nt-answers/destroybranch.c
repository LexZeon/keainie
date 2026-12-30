/* SPDX-License-Identifier: MIT
 * 微软 DestroyWindow、SetParent 和 Window/destroy_tree。销毁父窗时，先收到
 * WM_DESTROY 的孩子把兄弟移给自己或另一扇顶层窗。旧父窗还会通知它吗？
 * 另试在 WM_NCDESTROY 时移出。全是同线程隐藏窗。链接 -luser32。 */
#include <windows.h>
#include <stdio.h>

static HWND parent, other, a, b, moved;
static UINT when;
static int under, changed, destroy_count, nc_count;

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (w == moved && m == WM_DESTROY) ++destroy_count;
    if (w == moved && m == WM_NCDESTROY) ++nc_count;
    if (when && m == when && !moved && (w == a || w == b)) {
        HWND to = under ? w : other;
        moved = w == a ? b : a;
        changed = SetParent(moved, to) == parent && GetParent(moved) == to;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND make(HWND p)
{
    return CreateWindowW(L"DestroyBranch", L"", p ? WS_CHILD : WS_POPUP,
                         0, 0, 20, 20, p, NULL, NULL, NULL);
}

static int probe(UINT step, int inside)
{
    parent = make(NULL);
    other = make(NULL);
    if (!parent || !other) return 1;
    a = make(parent);
    b = make(parent);
    if (!a || !b) return 1;
    moved = NULL;
    changed = destroy_count = nc_count = 0;
    under = inside;
    when = step;
    BOOL ok = DestroyWindow(parent);
    when = 0;
    printf("DestroyBranch/%x_%d\tok=%d changed=%d destroy=%d nc=%d alive=%d\n",
           step, inside, !!ok, changed, destroy_count, nc_count, !!IsWindow(moved));
    DestroyWindow(other);
    return 0;
}

int main(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"DestroyBranch";
    if (!RegisterClassW(&wc)) return 1;
    return probe(WM_DESTROY, 1) || probe(WM_DESTROY, 0) || probe(WM_NCDESTROY, 0);
}
