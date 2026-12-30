// SPDX-License-Identifier: MIT
/* 微软 WM_HSCROLL、WM_VSCROLL、SCROLLINFO、GetScrollInfo，真机 Window/ba_drag、ba_ctl_drag。
 * 窗口摆在光标旁，只给本线程投消息，不移动鼠标。连续拖两次，不把第一次的位置写回。
 * check 核拖动时的完整位置、通知低 16 位和方向。无参数另记超大范围和松手后的值。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>

static HWND target;
static int which, vertical, control, running, tracks, first, last, ended, failed, write_back;
static int before, after, final_pos;
static SCROLLINFO read_bar(UINT mask)
{
    SCROLLINFO s = {sizeof s, mask, 0, 0, 0, 0, 0};
    if (!GetScrollInfo(target, which, &s)) ExitProcess(3);
    return s;
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (running && (m == WM_VSCROLL || m == WM_HSCROLL)) {
        if ((m == WM_VSCROLL) != vertical || lp != (control ? (LPARAM)target : 0)) failed = 1;
        if (LOWORD(wp) == SB_THUMBTRACK) {
            SCROLLINFO s = read_bar(SIF_ALL);
            last = s.nTrackPos;
            if (!tracks++) first = last;
            if ((WORD)last != HIWORD(wp) || read_bar(SIF_TRACKPOS).nTrackPos != last) failed = 1;
            /* SCROLLINFO 只写 fMask 点到的格子，老结构没有最后一格。 */
            SCROLLINFO only = {sizeof only, SIF_POS, 0, 0, 0, 0, 12345};
            if (!GetScrollInfo(target, which, &only) || only.nTrackPos != 12345 || only.nPos != before) failed = 1;
            only.cbSize -= sizeof only.nTrackPos;
            only.fMask = SIF_POS | SIF_TRACKPOS;
            if (!GetScrollInfo(target, which, &only) || only.nTrackPos != 12345) failed = 1;
            if (!control) {
                SCROLLINFO other = {sizeof other, SIF_TRACKPOS, 0, 0, 0, 0, 0};
                if (!GetScrollInfo(target, vertical ? SB_HORZ : SB_VERT, &other) || other.nTrackPos != 0) failed = 1;
            }
            if (write_back) {
                /* 例如程序只能滚到整行。先不动正文，再问滑块在哪。 */
                SetScrollPos(target, which, s.nPos, FALSE);
                after = read_bar(SIF_TRACKPOS).nTrackPos;
                if (last != after) failed = 1;
            }
        } else if (LOWORD(wp) == SB_THUMBPOSITION) {
            final_pos = read_bar(SIF_TRACKPOS).nTrackPos;
        } else if (LOWORD(wp) == SB_ENDSCROLL) ++ended;
        else failed = 1;
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static SCROLLBARINFO geometry(void)
{
    SCROLLBARINFO g = {0};
    g.cbSize = sizeof g;
    if (!GetScrollBarInfo(target, control ? OBJID_CLIENT : vertical ? OBJID_VSCROLL : OBJID_HSCROLL, &g))
        ExitProcess(4);
    return g;
}

static POINT thumb(SCROLLBARINFO g)
{
    POINT p = {g.rcScrollBar.left + 3, g.rcScrollBar.top + 3};
    if (vertical) p.y += g.xyThumbTop;
    else p.x += g.xyThumbTop;
    return p;
}

static int run(HWND top, int distance, int detail, int round)
{
    POINT p = thumb(geometry()), cursor;
    RECT r;
    MSG msg;
    if (!GetCursorPos(&cursor) || !GetWindowRect(top, &r)) ExitProcess(5);
    if (!SetWindowPos(top, NULL, r.left + cursor.x - p.x - (vertical ? 0 : distance),
                      r.top + cursor.y - p.y - (vertical ? distance : 0), 0, 0,
                      SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER)) ExitProcess(6);
    p = thumb(geometry());
    if (cursor.x - p.x != (vertical ? 0 : distance) || cursor.y - p.y != (vertical ? distance : 0)) ExitProcess(7);
    before = read_bar(SIF_POS).nPos;
    tracks = ended = failed = 0;
    first = last = after = final_pos = -1;
    POINT to = cursor;
    ScreenToClient(target, &to);
    if (!PostMessageW(target, WM_APP, 0, 0) ||
        !PostMessageW(target, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(to.x, to.y)) ||
        !PostMessageW(target, WM_LBUTTONUP, 0, MAKELPARAM(to.x, to.y))) ExitProcess(8);
    running = 1;
    if (control) {
        ScreenToClient(target, &p);
        SendMessageW(target, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(p.x, p.y));
    } else {
        SendMessageW(target, WM_SYSCOMMAND, vertical ? SC_VSCROLL | HTVSCROLL : SC_HSCROLL | HTHSCROLL,
                     MAKELPARAM(p.x, p.y));
    }
    running = 0;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    if (!tracks || first != before || ended != 1 || GetCapture() || read_bar(SIF_POS).nPos != before ||
        (distance > 0 ? last <= before : distance < 0 ? last >= before : last != before)) failed = 1;
    if (detail)
        printf("Track/%c%c_%d_%d_%d pos=%d first=%d last=%d write=%d release=%d outside=%d count=%d end=%d failed=%d\n",
               control ? 'c' : 'w', vertical ? 'v' : 'h', write_back, round, distance,
               before, first, last, after, final_pos, read_bar(SIF_TRACKPOS).nTrackPos, tracks, ended, failed);
    return failed;
}

int main(int argc, char **argv)
{
    int detail = argc == 1 || !strcmp(argv[1], "drag"), bad, count;
    WNDCLASSW wc = {0};
    if (!detail && strcmp(argv[1], "check")) return 1;
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"ScrollTrack";
    wc.hInstance = GetModuleHandleW(NULL);
    if (!RegisterClassW(&wc)) return 2;
    for (control = 0; control <= 1; control++) for (vertical = 0; vertical <= 1; vertical++) {
        HWND top = CreateWindowW(wc.lpszClassName, NULL, WS_POPUP | (control ? 0 : vertical ? WS_VSCROLL : WS_HSCROLL),
                                 10, 10, 240, 240, NULL, NULL, wc.hInstance, NULL);
        if (!top) return 9;
        target = control ? CreateWindowW(L"SCROLLBAR", NULL, WS_CHILD | WS_VISIBLE | (vertical ? SBS_VERT : 0),
                                         0, 0, vertical ? 17 : 240, vertical ? 240 : 17,
                                         top, NULL, wc.hInstance, NULL) : top;
        if (!target) return 10;
        which = control ? SB_CTL : vertical ? SB_VERT : SB_HORZ;
        bad = count = 0;
        for (write_back = 0; write_back <= 1; write_back++) {
            SCROLLINFO cases[] = {
                {sizeof(SCROLLINFO), SIF_ALL, 0, 100, 20, 30, 0},
                {sizeof(SCROLLINFO), SIF_ALL, 0, 2000000, 50, 765432, 0},
                {sizeof(SCROLLINFO), SIF_ALL, -800000, 900000, 0, -124567, 0},
                {sizeof(SCROLLINFO), SIF_ALL, INT_MIN, INT_MAX, 1, 0, 0},
            };
            for (int i = 0; i < (detail ? 4 : 3); i++) {
                SetScrollInfo(target, which, &cases[i], FALSE);
                bad += run(top, 32, detail, i);
                bad += run(top, -32, detail, i);
                bad += run(top, 0, detail, i);
                count += 3;
            }
        }
        if (argc == 1) {
            SCROLLINFO s = {sizeof s, SIF_ALL, 0, INT_MAX, 0x80000000u, INT_MAX, 0};
            SetScrollInfo(target, which, &s, FALSE);
            s = read_bar(SIF_ALL);
            printf("Page/%d%d min=%d max=%d page=%u pos=%d\n", control, vertical, s.nMin, s.nMax, s.nPage, s.nPos);
        } else if (!detail) printf("Track/%c%c count=%d failed=%d\n", control ? 'c' : 'w', vertical ? 'v' : 'h', count, bad);
        DestroyWindow(top);
    }
    return 0;
}
