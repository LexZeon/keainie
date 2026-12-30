/* SPDX-License-Identifier: MIT
 * 据微软 SetWindowPos、WM_WINDOWPOSCHANGING、GetWindowPlacement 和 Window/zn_min_place。
 * 最小化后挪窗，直接给位置或在窗口过程里改。--normal 另问未最小化的隐藏窗口。
 * 只用自己建的窗口。链接 -luser32。 */
#include <windows.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>

static int recording, edit;
static POINT target;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (recording) {
        if (msg == WM_WINDOWPOSCHANGING || msg == WM_WINDOWPOSCHANGED) {
            WINDOWPOS *p = (WINDOWPOS *)lp;
            printf(" %x[%d,%d %dx%d %x]", msg, p->x, p->y, p->cx, p->cy, p->flags);
            if (msg == WM_WINDOWPOSCHANGING && edit) {
                LRESULT result = DefWindowProcW(w, msg, wp, lp);
                p->x = target.x;
                p->y = target.y;
                return result;
            }
        } else if (msg == WM_GETMINMAXINFO || msg == WM_NCCALCSIZE || msg == WM_MOVE || msg == WM_SIZE) {
            printf(" %x", msg);
        }
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static int ask(const WNDCLASSW *wc, int normal, int index, UINT flags)
{
    HWND w = CreateWindowW(wc->lpszClassName, L"", WS_OVERLAPPEDWINDOW,
                           60, 50, 300, 200, NULL, NULL, wc->hInstance, NULL);
    RECT before, after;
    WINDOWPLACEMENT a = {0}, b = {0};
    int failed = 1;
    if (!w) return 1;
    if (!normal) ShowWindow(w, SW_SHOWMINNOACTIVE);
    a.length = b.length = sizeof a;
    if (!!IsIconic(w) == normal || !GetWindowRect(w, &before) || !GetWindowPlacement(w, &a)) goto done;
    printf("MinPos/%s_%d_%d_%x\t", normal ? "normal" : "min", index, edit, flags);
    recording = 1;
    BOOL ok = SetWindowPos(w, NULL, edit ? 11 : target.x, edit ? 12 : target.y, 210, 190,
                           SWP_NOZORDER | SWP_NOACTIVATE | flags);
    recording = 0;
    if (!GetWindowRect(w, &after) || !GetWindowPlacement(w, &b)) goto done;
    printf(" ok=%d iconic=%d same=%d normal=%d rect=%ld,%ld,%ld,%ld\n", !!ok, !!IsIconic(w),
           !!EqualRect(&before, &after), !!EqualRect(&a.rcNormalPosition, &b.rcNormalPosition),
           after.left, after.top, after.right, after.bottom);
    failed = 0;
done:
    DestroyWindow(w);
    return failed;
}

int main(int argc, char **argv)
{
    const POINT points[] = {{77, 88}, {INT_MAX, 88}, {77, INT_MAX}, {INT_MIN, INT_MIN}};
    const UINT flags[] = {0, SWP_NOMOVE, SWP_NOSIZE, SWP_NOMOVE | SWP_NOSIZE};
    WNDCLASSW wc = {0};
    int normal = argc == 2 && !strcmp(argv[1], "--normal");
    if ((argc != 1 && !normal) || !SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"MinPos";
    wc.lpfnWndProc = proc;
    if (!RegisterClassW(&wc)) return 1;
    for (int i = 0; i < (int)ARRAYSIZE(points); ++i) {
        target = points[i];
        for (edit = 0; edit < 2; ++edit)
            for (size_t j = 0; j < ARRAYSIZE(flags); ++j)
                if (ask(&wc, normal, i, flags[j])) return 1;
    }
    return 0;
}
