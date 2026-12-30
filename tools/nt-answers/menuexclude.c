/* SPDX-License-Identifier: MIT
 * 微软《TrackPopupMenuEx》《TPMPARAMS》《GetMenuItemRect》《MenuItemFromPoint》。
 * 在 WM_ENTERIDLE 里查真实弹窗和第一项。只给自己的菜单投按键。隔离桌面，-luser32。
 * check 看容得下时有没有盖住、挪后能否命中。默认另问回调改参数、结构长度和无处放。
 * screens 在每台显示器上各问一轮。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HMENU menu;
static RECT box, first;
static TPMPARAMS args;
static int seen, hit, expired, change, screens, failed;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_MEASUREITEM) {
        MEASUREITEMSTRUCT *m = (MEASUREITEMSTRUCT *)lp;
        if (m->CtlType == ODT_MENU) {
            m->itemWidth = 115;
            m->itemHeight = 29;
            return TRUE;
        }
    }
    if (msg == WM_DRAWITEM && ((DRAWITEMSTRUCT *)lp)->CtlType == ODT_MENU) return TRUE;
    if (msg == WM_INITMENUPOPUP && change) SetRectEmpty(&args.rcExclude);
    if (msg == WM_ENTERIDLE && wp == MSGF_MENU) {
        if (!seen && GetWindowRect((HWND)lp, &box) && GetMenuItemRect(NULL, menu, 0, &first)) {
            POINT p = {first.left + (first.right - first.left) / 2, first.top + (first.bottom - first.top) / 2};
            hit = PtInRect(&box, p) && MenuItemFromPoint(NULL, menu, p) == 0;
            seen = 1;
            if (PostMessageW(w, WM_KEYDOWN, VK_DOWN, 1) && PostMessageW(w, WM_KEYDOWN, VK_RETURN, 1))
                return 0;
        }
        EndMenu();
        return 0;
    }
    if (msg == WM_TIMER && wp == 1) { expired = 1; EndMenu(); return 0; }
    return DefWindowProcW(w, msg, wp, lp);
}

static int ask(HWND w, const char *kind, const char *name, UINT flags, POINT p, const RECT *avoid,
               const RECT *same, int check, int score)
{
    RECT overlap;
    seen = hit = expired = 0;
    SetRectEmpty(&box);
    SetRectEmpty(&first);
    args.cbSize = sizeof args;
    if (avoid) args.rcExclude = *avoid;
    if (!SetTimer(w, 1, 1500, NULL)) return 1;
    int result = TrackPopupMenuEx(menu, flags | TPM_RETURNCMD, p.x, p.y, w, avoid ? &args : NULL);
    KillTimer(w, 1);
    int covered = avoid && IntersectRect(&overlap, avoid, &box);
    int bad = !seen || !hit || expired || result != 41 || (score && covered) || (same && !EqualRect(same, &box));
    if (!check || bad)
        printf("Exclude/%s_%s_%02x\tat=%ld,%ld box=%ld,%ld,%ld,%ld item=%ld,%ld,%ld,%ld hit=%d ret=%d cover=%d failed=%d\n",
               kind, name, flags, p.x, p.y, box.left, box.top, box.right, box.bottom,
               first.left, first.top, first.right, first.bottom, hit, result, covered, bad);
    return bad;
}

static int probe(HWND w, RECT work, const char *kind, int check)
{
    int failures = 0;
    POINT p = {work.left + (work.right - work.left) / 2, work.top + (work.bottom - work.top) / 2};
    RECT r = {p.x - 25, p.y - 15, p.x + 25, p.y + 15};
    const UINT xs[] = {0, TPM_CENTERALIGN, TPM_RIGHTALIGN}, ys[] = {0, TPM_VCENTERALIGN, TPM_BOTTOMALIGN};
    for (int v = 0; v < 2; ++v) {
        UINT axis = v ? TPM_VERTICAL : TPM_HORIZONTAL;
        for (int i = 0; i < 3; ++i)
            for (int j = 0; j < 3; ++j)
                failures += ask(w, kind, "center", axis | xs[i] | ys[j], p, &r, NULL, check, 1);
        failures += ask(w, kind, "plain", axis, p, NULL, NULL, check, 1);
        RECT before = box;
        RECT touch = {p.x - 25, p.y, p.x, p.y + 15};
        failures += ask(w, kind, "touch", axis, p, &touch, &before, check, 1);
        failures += ask(w, kind, "empty", axis, p, &(RECT){p.x, p.y, p.x, p.y}, &before, check, 1);
        for (int end = 0; end < 2; ++end) {
            POINT q = p;
            if (v) q.y = end ? work.bottom - 10 : work.top + 10;
            else q.x = end ? work.right - 10 : work.left + 10;
            RECT edge = {q.x - 10, q.y - 10, q.x + 10, q.y + 10};
            UINT flags = axis | (end ? 0 : v ? TPM_BOTTOMALIGN : TPM_RIGHTALIGN);
            failures += ask(w, kind, "edge", flags, q, &edge, NULL, check, 1);
        }
        if (!check) {
            RECT strip = v ? (RECT){r.left, work.top, r.right, work.bottom}
                           : (RECT){work.left, r.top, work.right, r.bottom};
            failures += ask(w, kind, "strip", axis, p, &strip, NULL, check, 0);
            failures += ask(w, kind, "full", axis, p, &work, NULL, check, 0);
            change = 1;
            failures += ask(w, kind, "change", axis, p, &r, NULL, check, 0);
            change = 0;
        }
    }
    if (check) printf("Exclude/%s\tfailed=%d\n", kind, failures);
    return failures;
}

/* 只记录，给足底层空间，不传越界指针。用同一个菜单再弹一次，查收尾。 */
static int sizes(HWND w, POINT p)
{
    const UINT sizes[] = {0, 4, sizeof args - 1, sizeof args};
    for (int i = 0; i < 4; ++i) {
        args.cbSize = sizes[i];
        args.rcExclude = (RECT){p.x - 25, p.y - 15, p.x + 25, p.y + 15};
        seen = hit = expired = 0;
        if (!SetTimer(w, 1, 1500, NULL)) return 1;
        SetLastError(0xdead);
        int result = TrackPopupMenuEx(menu, TPM_RETURNCMD, p.x, p.y, w, &args);
        DWORD error = GetLastError();
        KillTimer(w, 1);
        printf("Exclude/size_%u\tseen=%d ret=%d error=%lx timeout=%d\n", sizes[i], seen, result, error, expired);
        if (expired || (sizes[i] == sizeof args && result != 41)) return 1;
    }
    return 0;
}

static int run(HINSTANCE instance, RECT work, int check)
{
    int failures = 0;
    const char *kinds[] = {"plain", "own", "scroll"};
    HWND w = CreateWindowW(L"MenuExclude", L"", WS_POPUP | WS_VISIBLE, work.left + 30, work.top + 40,
                           80, 80, NULL, NULL, instance, NULL);
    if (!w) return 1;
    for (int k = 0; k < 3; ++k) {
        menu = CreatePopupMenu();
        if (!menu) return 1;
        for (int i = 0; i < (k == 2 ? 12 : 2); ++i)
            if (!AppendMenuW(menu, k == 1 ? MF_OWNERDRAW : MF_STRING, 41 + i, k == 1 ? NULL : L"One")) return 1;
        MENUINFO limit = {.cbSize = sizeof limit, .fMask = MIM_MAXHEIGHT, .cyMax = 120};
        if (k == 2 && !SetMenuInfo(menu, &limit)) return 1;
        failures += probe(w, work, kinds[k], check);
        if (!check && k == 0) failures += sizes(w, (POINT){work.left + 200, work.top + 200});
        if (!DestroyMenu(menu)) return 1;
    }
    DestroyWindow(w);
    return failures != 0;
}

static BOOL CALLBACK visit(HMONITOR monitor, HDC dc, RECT *rect, LPARAM data)
{
    MONITORINFO info = {.cbSize = sizeof info};
    (void)dc;
    (void)rect;
    if (!GetMonitorInfoW(monitor, &info)) return FALSE;
    RECT r = info.rcWork;
    printf("Exclude/screen_%d\twork=%ld,%ld,%ld,%ld\n", ++screens, r.left, r.top, r.right, r.bottom);
    failed |= run((HINSTANCE)data, r, 0);
    return TRUE;
}

int main(int argc, char **argv)
{
    int all = argc == 2 && !strcmp(argv[1], "screens");
    WNDCLASSW cls = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuExclude"};
    MONITORINFO info = {.cbSize = sizeof info};
    if (all && !SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    if (!RegisterClassW(&cls)) return 1;
    if (all) return !EnumDisplayMonitors(NULL, NULL, visit, (LPARAM)cls.hInstance) || !screens || failed;
    if (!GetMonitorInfoW(MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY), &info)) return 1;
    return run(cls.hInstance, info.rcWork, argc == 2 && !strcmp(argv[1], "check"));
}
