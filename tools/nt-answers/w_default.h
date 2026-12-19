/* SPDX-License-Identifier: MIT
 * 建窗口时给 CW_USEDEFAULT（ADR 0307；文档「CreateWindowExW」：x 是 CW_USEDEFAULT 时系统挑左上角、不管 y，只对重叠窗口有效，
 * 弹出窗口、子窗口给了就当 0；nWidth 是 CW_USEDEFAULT 时重叠窗口系统挑宽高、不管 nHeight，弹出窗口、子窗口当 0）。
 * 7-Zip 的 7zFM 建一个弹出窗口时给了它，底座原样当坐标交给 Mac，AppKit 不收、整个程序崩。
 * default_popup_*、default_child_*：弹出窗口、子窗口各种给法，GetWindowRect 答的（子窗口换成父窗口客户区里的）。
 * default_overlapped_*：重叠窗口（WS_OVERLAPPEDWINDOW，不可见）各种给法；位置记成离主显示器工作区左上角多远，
 * 再记工作区、屏幕多大，好看出系统怎么挑；连着建第二个看挪多少。
 * window.c 在 main 前包含这个文件，probe_display() 以后调 probe_default()。 */

static LRESULT CALLBACK default_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    return DefWindowProcW(w, m, wp, lp);
}

/* 第一遍（两台、各两遍）看出：系统挑的位置一个比一个往右下错 26，起点跟这台机器上之前建过的窗口有关，两遍不一样；
 * 系统挑的大小跟工作区有关。所以重叠窗口不记坐标，记不随机器、不随遍数变的：
 * size4 = 宽×4 − 工作区宽×3、高×4 − 工作区高×3；diag = 左、上离工作区一样远；grid = 离工作区左边是 26 的几倍余几。 */
static void default_line(const char *name, HWND w, HWND parent, RECT *work)
{
    RECT r;
    long ww, wh;
    if (!w) {
        printf("Window/%s\tcreate=0 error=%lu\n", name, (unsigned long)GetLastError());
        return;
    }
    GetWindowRect(w, &r);
    if (parent)
        MapWindowPoints(NULL, parent, (POINT *)&r, 2);
    if (work) {
        ww = work->right - work->left;
        wh = work->bottom - work->top;
        printf("Window/%s\tsize4=%ld,%ld diag=%d grid=%ld\n", name, (r.right - r.left) * 4 - ww * 3,
               (r.bottom - r.top) * 4 - wh * 3, r.left - work->left == r.top - work->top ? 1 : 0,
               (r.left - work->left) % 26);
    } else
        printf("Window/%s\tleft=%ld top=%ld width=%ld height=%ld\n", name, r.left, r.top, r.right - r.left,
               r.bottom - r.top);
}

static void probe_default(void)
{
    WNDCLASSW wc = {0};
    HINSTANCE inst = GetModuleHandleW(NULL);
    HWND w, parent, first, second;
    RECT work, a, b;
    MONITORINFO mi;
    const int D = CW_USEDEFAULT;
    const DWORD OV = WS_OVERLAPPEDWINDOW;

    wc.lpfnWndProc = default_proc;
    wc.hInstance = inst;
    wc.lpszClassName = L"KeainieDefault";
    RegisterClassW(&wc);

    w = CreateWindowExW(0, L"KeainieDefault", L"p", WS_POPUP, D, D, D, D, NULL, NULL, inst, NULL);
    default_line("default_popup_all", w, NULL, NULL);
    DestroyWindow(w);
    w = CreateWindowExW(0, L"KeainieDefault", L"p", WS_POPUP, D, 50, 120, 33, NULL, NULL, inst, NULL);
    default_line("default_popup_x", w, NULL, NULL);
    DestroyWindow(w);
    w = CreateWindowExW(0, L"KeainieDefault", L"p", WS_POPUP, 10, 20, D, 40, NULL, NULL, inst, NULL);
    default_line("default_popup_width", w, NULL, NULL);
    DestroyWindow(w);
    w = CreateWindowExW(0, L"KeainieDefault", L"p", WS_POPUP | WS_CAPTION, D, D, 200, 100, NULL, NULL, inst, NULL);
    default_line("default_popup_caption", w, NULL, NULL);
    DestroyWindow(w);

    parent = CreateWindowExW(0, L"KeainieDefault", L"parent", WS_POPUP, 100, 100, 300, 200, NULL, NULL, inst, NULL);
    w = CreateWindowExW(0, L"KeainieDefault", L"c", WS_CHILD, D, D, D, D, parent, NULL, inst, NULL);
    default_line("default_child_all", w, parent, NULL);
    w = CreateWindowExW(0, L"KeainieDefault", L"c", WS_CHILD, D, 30, 50, 60, parent, NULL, inst, NULL);
    default_line("default_child_x", w, parent, NULL);
    DestroyWindow(parent);

    memset(&mi, 0, sizeof(mi));
    mi.cbSize = sizeof(mi);
    GetMonitorInfoW(MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY), (MONITORINFO *)&mi);
    work = mi.rcWork;

    first = CreateWindowExW(0, L"KeainieDefault", L"o1", OV, D, D, D, D, NULL, NULL, inst, NULL);
    default_line("default_overlapped_all", first, NULL, &work);
    second = CreateWindowExW(0, L"KeainieDefault", L"o2", OV, D, D, D, D, NULL, NULL, inst, NULL);
    default_line("default_overlapped_second", second, NULL, &work);
    if (first && second) {
        GetWindowRect(first, &a);
        GetWindowRect(second, &b);
        printf("Window/default_overlapped_step\tdx=%ld dy=%ld\n", b.left - a.left, b.top - a.top);
    }
    DestroyWindow(second);
    DestroyWindow(first);
    /* 大小是自己给的：照原样记宽高，位置记在不在对角线上、离工作区左边余几 */
    w = CreateWindowExW(0, L"KeainieDefault", L"o", OV, D, 77, 300, 200, NULL, NULL, inst, NULL);
    if (w) {
        GetWindowRect(w, &a);
        printf("Window/default_overlapped_x\twidth=%ld height=%ld diag=%d grid=%ld\n", a.right - a.left, a.bottom - a.top,
               a.left - work.left == a.top - work.top ? 1 : 0, (a.left - work.left) % 26);
    } else
        default_line("default_overlapped_x", w, NULL, &work);
    DestroyWindow(w);
    /* 位置给了、宽给 CW_USEDEFAULT：第一遍看出右下角是下一个系统挑的位置加上系统挑的大小，左上角照给的 */
    w = CreateWindowExW(0, L"KeainieDefault", L"o", OV, 60, 70, D, 123, NULL, NULL, inst, NULL);
    if (w) {
        GetWindowRect(w, &a);
        printf("Window/default_overlapped_width\tleft=%ld top=%ld diag=%d grid=%ld\n", a.left, a.top,
               (a.right - work.left) - (a.bottom - work.top) == (work.right - work.left) * 3 / 4 - ((work.bottom - work.top) * 3 - 84) / 4 ? 1 : 0,
               ((a.right - work.left) - (work.right - work.left) * 3 / 4) % 26);
    } else
        default_line("default_overlapped_width", w, NULL, NULL);
    DestroyWindow(w);
    w = CreateWindowExW(0, L"KeainieDefault", L"o", OV, 60, 70, 300, D, NULL, NULL, inst, NULL);
    default_line("default_overlapped_height", w, NULL, NULL);
    DestroyWindow(w);
    w = CreateWindowExW(0, L"KeainieDefault", L"o", WS_OVERLAPPED, D, D, D, D, NULL, NULL, inst, NULL);
    default_line("default_overlapped_plain", w, NULL, &work);
    DestroyWindow(w);
    UnregisterClassW(L"KeainieDefault", inst);
}
