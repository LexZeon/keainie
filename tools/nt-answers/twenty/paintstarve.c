/* 一直有东西要画、一直有寄来的消息时，定时器排不排得上；滑块自绘时把自己弄脏，还画不画 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
static int mode, paints, timers, posts, stage, draws; static HWND other; static char order[64]; static int recording;
static void note(char c) { size_t n = strlen(order); if (recording && n < 40) { order[n] = c; order[n + 1] = 0; } }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    PAINTSTRUCT ps;
    switch (m) {
    case WM_PAINT: paints++; note('p');
        if (mode == 3) return 0;
        BeginPaint(w, &ps); if (mode == 1 || mode == 5 || mode == 6) InvalidateRect(w, NULL, TRUE); EndPaint(w, &ps);
        if (mode == 2) InvalidateRect(w, NULL, FALSE);
        if (mode == 7) InvalidateRect(other, NULL, FALSE);
        return 0;
    case WM_TIMER: timers++; note('t'); return 0;
    case WM_APP: posts++; note('a'); if (mode == 4 || mode == 5) PostMessageW(w, WM_APP, 0, 0); return 0;
    case WM_NOTIFY: {
        NMCUSTOMDRAW *d = (NMCUSTOMDRAW *)lp;
        if (d->hdr.code != NM_CUSTOMDRAW) break;
        if (d->dwDrawStage == CDDS_PREPAINT) { draws++; if (stage == 1) InvalidateRect(d->hdr.hwndFrom, NULL, TRUE); return CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT; }
        if (d->dwDrawStage == CDDS_ITEMPREPAINT && stage == 2) InvalidateRect(d->hdr.hwndFrom, &d->rc, TRUE);
        if (d->dwDrawStage == CDDS_ITEMPREPAINT && stage == 4) InvalidateRect(d->hdr.hwndFrom, &d->rc, FALSE);
        if (d->dwDrawStage == CDDS_POSTPAINT && stage == 3) InvalidateRect(d->hdr.hwndFrom, NULL, TRUE);
        return CDRF_DODEFAULT; }
    }
    return DefWindowProcW(w, m, wp, lp);
}
static void spin(DWORD ms) { DWORD end = GetTickCount() + ms; MSG m; while ((int)(end - GetTickCount()) > 0) if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } else Sleep(1); }
static const char *many(int n, int all) { return !n ? "none" : n < 3 ? "one or two" : n * 3 < all ? "a few" : n * 10 < all * 7 ? "about half" : n < all * 2 ? "all" : "lots"; }
int main(void)
{
    WNDCLASSW c = {0}; HWND w, bar; MSG m; int i; INITCOMMONCONTROLSEX icc = {sizeof(icc), ICC_BAR_CLASSES};
    static const char *const names[] = {"", "dirtied between begin and end", "dirtied after end", "never begins", "posts to itself", "posts and dirties", "timer on another window", "dirties another window"};
    setvbuf(stdout, NULL, _IONBF, 0); InitCommonControlsEx(&icc);
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"starve"; c.hbrBackground = GetStockObject(WHITE_BRUSH); RegisterClassW(&c);
    w = CreateWindowExW(0, L"starve", L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 200, 150, 0, 0, c.hInstance, 0);
    other = CreateWindowExW(0, L"starve", L"b", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 300, 40, 200, 150, 0, 0, c.hInstance, 0);
    spin(300);
    for (i = 1; i < 8; i++) {
        mode = i; paints = timers = posts = 0; SetTimer(i == 6 ? other : w, 1, 20, NULL); InvalidateRect(w, NULL, FALSE); if (i == 4 || i == 5) PostMessageW(w, WM_APP, 0, 0);
        spin(640); printf("%s: paints %s, timers %s, posts %s\n", names[i], many(paints, 32), many(timers, 32), many(posts, 32));
        KillTimer(w, 1); KillTimer(other, 1); mode = 0; ValidateRect(w, NULL); ValidateRect(other, NULL); while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
    /* 都等着的时候谁先 */
    for (i = 0; i < 3; i++) {
        int k; SetTimer(w, 1, 20, NULL); Sleep(60); order[0] = 0; recording = 1; mode = i == 1 ? 1 : i == 2 ? 3 : 0; InvalidateRect(w, NULL, FALSE); PostMessageW(w, WM_APP, 0, 0);
        for (k = 0; k < 12; k++) { if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) break; DispatchMessageW(&m); }
        recording = 0; mode = 0; KillTimer(w, 1); ValidateRect(w, NULL); while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        printf("order %d: %s\n", i, order);
    }
    bar = CreateWindowExW(0, TRACKBAR_CLASSW, L"", WS_CHILD | WS_VISIBLE, 5, 5, 150, 40, w, (HMENU)5, c.hInstance, 0); spin(200);
    for (i = 0; i < 5; i++) {
        stage = i; draws = timers = 0; SetTimer(w, 1, 20, NULL); InvalidateRect(bar, NULL, FALSE); spin(640);
        printf("slider dirtied at stage %d: draws %s, timers %s, still dirty %d\n", i, many(draws, 32), many(timers, 32), GetUpdateRect(bar, NULL, FALSE)); stage = 0; KillTimer(w, 1); spin(60);
    }
    return 0;
}
