/* SPDX-License-Identifier: MIT
 * 给别的进程的窗口发带指针的系统消息（文档「SendMessageW」：系统消息 0 到 WM_USER-1 由系统搬，WM_USER 以上的要自己搬），
 * 给别的进程的编辑框、列表框、组合框发消息，还有问别的进程的线程（文档「GetGUIThreadInfo」）。
 * 父进程开窗口、收消息；参数是 child 时是子进程，后面跟着窗口句柄。
 * 头一组（shape_*）父进程的窗口不认这些消息，只记收到的 wParam、lParam 还是不是子进程给的那个数、指着的内容对不对。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define SAY(name, ...) do { printf("答 XM2/" name " "); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
#define E(x) (SetLastError(777), (x))
#define ASK (WM_APP + 1)
#define SEEN (WM_APP + 2)
#define DEAF (WM_APP + 3)
#define SIZE_IS (WM_APP + 4)
#define LONG_IS (WM_APP + 5)
/* 子进程里那一块放在这儿：父进程的这个地方什么也没有 */
#define PLACE ((char *)0x5A0000000)
#define EACH 16
static HWND logs, frame, edit, list, raw, combo, bar;

/* 父进程的窗口收到了什么：头一条和子进程给的数一样不一样 */
/* 文档说 lParam 指着的结构：多大，字段之间空着的 4 个字节在哪（系统不一定搬），-1 是只往回写的、不看带没带过去 */
static const struct { UINT m; int size, gaps[3]; } shapes[] = {
    { 0x24, 40 }, { 0x2c, 32, { 20 } }, { 0x2d, 32, { 12 } }, { 0x39, 56, { 20, 36, 52 } }, { 0x46, 40, { 36 } }, { 0x47, 40, { 36 } }, { 0x7c, 8 }, { 0x7d, 8 }, { 0x87, 48, { 12, 44 } },
    { 0x213, 24 }, { 0x214, 16 }, { 0x216, 16 }, { 0x229, 4, { -1 } }, { 0x2e0, 16 }, { 0x2e4, 8 }, { 0xb2, 16, { -1 } }, { 0xb3, 16 }, { 0xb4, 16 }, { 0xe9, 28 }, { 0xea, 28 }, { 0xeb, 60 },
    { 0x152, 16, { -1 } }, { 0x164, 64 }, { 0x198, 16 } };
static LRESULT seen_l, seen_w, seen_n, seen_0; static UINT expect, others[8]; static LRESULT long_is; static int other_count, deaf, size_is, size_ok;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (h != logs) return DefWindowProcW(h, m, w, l);
    if (m == ASK) { expect = (UINT)w; seen_n = 0; other_count = 0; return 1; }
    /* 0 没收到；1 收到了；2 lParam 换了；4 wParam 换了；8 路上还收到别的消息；16 lParam 成了 0 */
    if (m == SEEN) return w ? (w <= (WPARAM)other_count ? (LRESULT)others[w - 1] : 0) : (seen_n ? 1 | (seen_l ? 2 : 0) | (seen_w ? 4 : 0) | (seen_0 ? 16 : 0) : 0) | (other_count ? 8 : 0);
    if (m == DEAF) { deaf = (int)w; return 1; }
    if (m == SIZE_IS) { if (w) size_is = (int)w; return size_ok; }
    /* 问一项的字多长，答得离谱 */
    if (m == LONG_IS) { long_is = (LRESULT)w; return 1; }
    if (long_is && m == LB_GETTEXTLEN) return long_is;
    if (long_is && m == LB_GETTEXT) return 0;
    /* 投递来的什么也不做：里头有 WM_CLOSE */
    if (deaf) return 0;
    /* 指着的内容（子进程写成 0、1、2……）收全了没有，头一个、最后一个字节各改一下，看子进程那边变不变 */
    if (m == expect && size_is) {
        const int *gap = shapes[size_is - 1].gaps; int size = shapes[size_is - 1].size, i; BYTE *p = (BYTE *)l; size_ok = 0;
        if (((WPARAM)p >> 20) == ((WPARAM)PLACE >> 20) || !p) return 0;
        for (i = 0; i < size && (p[i] == i || gap[0] < 0 || (gap[0] && i / 4 * 4 == gap[0]) || (gap[1] && i / 4 * 4 == gap[1]) || (gap[2] && i / 4 * 4 == gap[2])); i++) { }
        size_ok = i; p[0] = 0xEE; p[size - 1] = 0xDD; return 0;
    }
    if (m == expect) { seen_n++; seen_l = (l >> 20) != ((LPARAM)PLACE >> 20); seen_w = (w >> 20) != ((WPARAM)PLACE >> 20); seen_0 = !l; return 0; }
    if (expect && other_count < 8) others[other_count++] = m;
    return DefWindowProcW(h, m, w, l);
}

static int skipped(UINT m) { return m >= 0x3E0 && m <= 0x3E8; }

static void range(char *out, size_t room, int *first, int from, int to)
{
    size_t n = strlen(out);
    if (from < 0) return;
    snprintf(out + n, room - n, from == to ? "%s%x" : "%s%x-%x", *first ? "" : ",", from, to); *first = 0;
}

/* 0 到 WM_USER-1 里 `test` 说是的，连着的写成一段 */
static void sweep(const char *name, int (*test)(UINT))
{
    static char out[4000]; int first = 1, from = -1; UINT m;
    out[0] = 0;
    for (m = 0; m < WM_USER; m++) {
        int yes = !skipped(m) && test(m);
        if (yes && from < 0) from = (int)m;
        if (!yes && from >= 0) { range(out, sizeof(out), &first, from, (int)m - 1); from = -1; }
    }
    range(out, sizeof(out), &first, from, WM_USER - 1);
    printf("答 XM2/%s %s\n", name, out); fflush(stdout);
}

static int sent(UINT m, WPARAM w, LPARAM l)
{
    DWORD_PTR r = 0; memset(PLACE, 0, 0x1000);
    SendMessageW(logs, ASK, m, 0);
    SendMessageTimeoutW(logs, m, w, l, SMTO_ABORTIFHUNG, 3000, &r);
    return (int)SendMessageW(logs, SEEN, 0, 0);
}
static int l_moved(UINT m) { int s = sent(m, EACH, (LPARAM)PLACE); return (s & 0x13) == 3; }
static int l_zero(UINT m) { int s = sent(m, EACH, (LPARAM)PLACE); return (s & 0x11) == 0x11; }
static int l_lost(UINT m) { int s = sent(m, EACH, (LPARAM)PLACE); return !(s & 1); }
static int w_moved(UINT m) { int s = sent(m, (WPARAM)PLACE, 0); return (s & 5) == 5; }
static int more(UINT m) { int s = sent(m, EACH, (LPARAM)PLACE); return (s & 8) != 0; }
/* 那边收到几个、改了带不带回来 */
static void shaped(int which)
{
    UINT m = shapes[which].m; int i, ok, size = shapes[which].size; DWORD_PTR r; BYTE *p = (BYTE *)PLACE;
    SendMessageW(logs, ASK, m, 0); SendMessageW(logs, SIZE_IS, which + 1, 0); for (i = 0; i < 0x100; i++) p[i] = (BYTE)i;
    SetLastError(777); LRESULT n = SendMessageTimeoutW(logs, m, 0, (LPARAM)p, SMTO_ABORTIFHUNG, 3000, &r); DWORD e = GetLastError(); ok = (int)SendMessageW(logs, SIZE_IS, 0, 0);
    printf("答 XM2/size_%x %d arrived=%d back=%d,%d e=%lu\n", m, n != 0, ok, p[0] == 0xEE, p[size - 1] == 0xDD, e); fflush(stdout);
}
/* 不送的：答什么、错误码 */
static void lost(UINT m, WPARAM w)
{
    DWORD_PTR r = 5; LRESULT n; DWORD e; memset(PLACE, 0, 0x1000); SendMessageW(logs, ASK, m, 0);
    n = E(SendMessageW(logs, m, w, (LPARAM)PLACE)); e = GetLastError(); SetLastError(777);
    LRESULT t = SendMessageTimeoutW(logs, m, w, (LPARAM)PLACE, SMTO_ABORTIFHUNG, 3000, &r); DWORD te = GetLastError();
    printf("答 XM2/lost_%x %lld e=%lu timeout=%lld e=%lu\n", m, (long long)n, e, (long long)t, te); fflush(stdout);
}
static int post_no(UINT m) { return !E(PostMessageW(logs, m, 0, 0)) && GetLastError() == ERROR_MESSAGE_SYNC_ONLY; }
static int post_fails(UINT m) { return !E(PostMessageW(logs, m, 0, 0)) && GetLastError() != ERROR_MESSAGE_SYNC_ONLY; }
static int notify_no(UINT m) { return !E(SendNotifyMessageW(logs, m, 0, 0)) && GetLastError() == ERROR_MESSAGE_SYNC_ONLY; }
static HWND own;
static int own_post_no(UINT m) { MSG g; int no = !E(PostMessageW(own, m, 0, 0)) && GetLastError() == ERROR_MESSAGE_SYNC_ONLY; while (PeekMessageW(&g, own, 0, 0, PM_REMOVE)) { } return no; }

static const char *plain(LPARAM p) { return p == (LPARAM)PLACE ? "same" : p ? "other" : "0"; }
static void lines(const char *name, LRESULT r) { DWORD e = GetLastError(); printf("答 XM2/%s %lld e=%lu\n", name, (long long)r, e); fflush(stdout); }

static void controls(void)
{
    WCHAR *text = (WCHAR *)PLACE; char *narrow = PLACE; DWORD a = 0, b = 0; RECT r; LRESULT n; int some[6] = { 0 }; int i;
    /* 列表框 */
    lines("lb_add", E(SendMessageW(list, LB_ADDSTRING, 0, (LPARAM)L"beta")));
    lines("lb_add_2", E(SendMessageW(list, LB_ADDSTRING, 0, (LPARAM)L"alpha one")));
    lines("lb_insert", E(SendMessageW(list, LB_INSERTSTRING, 0, (LPARAM)L"\x4e2d\x6587")));
    lines("lb_add_a", E(SendMessageA(list, LB_ADDSTRING, 0, (LPARAM)"narrow")));
    memset(PLACE, 0x55, 256); n = E(SendMessageW(list, LB_GETTEXT, 1, (LPARAM)text)); SAY("lb_get", "%lld %ls e=%lu after=%x", (long long)n, text, GetLastError(), text[n > 0 ? n + 1 : 0]);
    memset(PLACE, 0x55, 256); n = E(SendMessageW(list, LB_GETTEXT, 0, (LPARAM)text)); SAY("lb_get_wide", "%lld %x %x %x e=%lu", (long long)n, text[0], text[1], text[2], GetLastError());
    memset(PLACE, 0x55, 256); n = E(SendMessageA(list, LB_GETTEXT, 1, (LPARAM)narrow)); SAY("lb_get_a", "%lld %s e=%lu", (long long)n, narrow, GetLastError());
    memset(PLACE, 0x55, 256); n = E(SendMessageW(list, LB_GETTEXT, 99, (LPARAM)text)); SAY("lb_get_past", "%lld %x e=%lu", (long long)n, text[0], GetLastError());
    n = E(SendMessageW(list, LB_GETTEXT, 1, 0)); lines("lb_get_null", n);
    { DWORD_PTR got = 9; memset(PLACE, 0x55, 256); n = E(SendMessageTimeoutW(list, LB_GETTEXT, 2, (LPARAM)text, SMTO_ABORTIFHUNG, 5000, &got)); SAY("lb_get_timeout", "%lld got=%lld %ls e=%lu after=%x", (long long)n, (long long)got, text, GetLastError(), text[10]); }
    lines("lb_len", E(SendMessageW(list, LB_GETTEXTLEN, 1, 0)));
    lines("lb_find", E(SendMessageW(list, LB_FINDSTRING, (WPARAM)-1, (LPARAM)L"alp")));
    lines("lb_find_exact", E(SendMessageW(list, LB_FINDSTRINGEXACT, (WPARAM)-1, (LPARAM)L"narrow")));
    lines("lb_find_null", E(SendMessageW(list, LB_FINDSTRING, (WPARAM)-1, 0)));
    SendMessageW(list, LB_SETSEL, TRUE, 1); SendMessageW(list, LB_SETSEL, TRUE, 3);
    n = E(SendMessageW(list, LB_GETSELITEMS, 5, (LPARAM)some)); SAY("lb_sel_items", "%lld %d,%d e=%lu", (long long)n, some[0], some[1], GetLastError());
    memset(&r, 7, sizeof(r)); n = E(SendMessageW(list, LB_GETITEMRECT, 1, (LPARAM)&r)); SAY("lb_item_rect", "%lld left=%ld top=%d wide=%d high=%d e=%lu", (long long)n, r.left, r.top > 0, r.right > 50 && r.right < 200, r.bottom > r.top, GetLastError());
    some[0] = 20; some[1] = 40; lines("lb_tabs", E(SendMessageW(list, LB_SETTABSTOPS, 2, (LPARAM)some)));
    /* 自己画的、不存字的列表框：lParam 是项的数据，不是指针 */
    lines("raw_add", E(SendMessageW(raw, LB_ADDSTRING, 0, (LPARAM)PLACE)));
    lines("raw_add_small", E(SendMessageW(raw, LB_ADDSTRING, 0, 0x1234)));
    SAY("raw_data", "%s %llx", plain(SendMessageW(raw, LB_GETITEMDATA, 0, 0)), (unsigned long long)SendMessageW(raw, LB_GETITEMDATA, 1, 0));
    lines("raw_len", E(SendMessageW(raw, LB_GETTEXTLEN, 1, 0)));
    memset(PLACE, 0x55, 64); n = E(SendMessageW(raw, LB_GETTEXT, 1, (LPARAM)PLACE)); SAY("raw_get", "%lld %llx e=%lu", (long long)n, *(unsigned long long *)PLACE, GetLastError());
    lines("raw_find", E(SendMessageW(raw, LB_FINDSTRING, (WPARAM)-1, 0x1234)));
    /* 组合框 */
    lines("cb_add", E(SendMessageW(combo, CB_ADDSTRING, 0, (LPARAM)L"first")));
    lines("cb_insert", E(SendMessageW(combo, CB_INSERTSTRING, 0, (LPARAM)L"zero")));
    memset(PLACE, 0x55, 256); n = E(SendMessageW(combo, CB_GETLBTEXT, 1, (LPARAM)text)); SAY("cb_get", "%lld %ls e=%lu", (long long)n, text, GetLastError());
    memset(PLACE, 0x55, 256); n = E(SendMessageA(combo, CB_GETLBTEXT, 1, (LPARAM)narrow)); SAY("cb_get_a", "%lld %s e=%lu", (long long)n, narrow, GetLastError());
    memset(PLACE, 0x55, 256); n = E(SendMessageW(combo, CB_GETLBTEXT, 7, (LPARAM)text)); SAY("cb_get_past", "%lld %x e=%lu", (long long)n, text[0], GetLastError());
    lines("cb_find", E(SendMessageW(combo, CB_FINDSTRING, (WPARAM)-1, (LPARAM)L"fir")));
    lines("cb_find_exact", E(SendMessageW(combo, CB_FINDSTRINGEXACT, (WPARAM)-1, (LPARAM)L"zero")));
    lines("cb_select", E(SendMessageW(combo, CB_SELECTSTRING, (WPARAM)-1, (LPARAM)L"first")));
    SendMessageW(combo, CB_SETEDITSEL, 0, MAKELPARAM(1, 4)); n = E(SendMessageW(combo, CB_GETEDITSEL, (WPARAM)&a, (LPARAM)&b)); SAY("cb_sel", "%llx %lu,%lu e=%lu", (unsigned long long)n, a, b, GetLastError());
    memset(&r, 7, sizeof(r)); n = E(SendMessageW(combo, CB_GETDROPPEDCONTROLRECT, 0, (LPARAM)&r)); SAY("cb_rect", "%lld wide=%ld e=%lu", (long long)n, r.right - r.left, GetLastError());
    COMBOBOXINFO info = { sizeof(info) }; n = E(SendMessageW(combo, CB_GETCOMBOBOXINFO, 0, (LPARAM)&info)); SAY("cb_info", "%lld self=%d item=%d e=%lu", (long long)n, info.hwndCombo == combo, IsWindow(info.hwndItem), GetLastError());
    /* 编辑框 */
    lines("em_set", E(SendMessageW(edit, WM_SETTEXT, 0, (LPARAM)L"line one\r\nline two\r\nthree")));
    SendMessageW(edit, EM_SETSEL, 2, 7); a = b = 99; n = E(SendMessageW(edit, EM_GETSEL, (WPARAM)&a, (LPARAM)&b)); SAY("em_sel", "%llx %lu,%lu e=%lu", (unsigned long long)n, a, b, GetLastError());
    a = 99; n = E(SendMessageW(edit, EM_GETSEL, (WPARAM)&a, 0)); SAY("em_sel_one", "%llx %lu e=%lu", (unsigned long long)n, a, GetLastError());
    n = E(SendMessageW(edit, EM_GETSEL, 0, 0)); SAY("em_sel_null", "%llx e=%lu", (unsigned long long)n, GetLastError());
    memset(PLACE, 0x55, 256); *(WORD *)PLACE = 60; n = E(SendMessageW(edit, EM_GETLINE, 1, (LPARAM)text)); SAY("em_line", "%lld %.8ls e=%lu", (long long)n, text, GetLastError());
    memset(PLACE, 0x55, 256); *(WORD *)PLACE = 4; n = E(SendMessageW(edit, EM_GETLINE, 1, (LPARAM)text)); SAY("em_line_short", "%lld %.4ls next=%x e=%lu", (long long)n, text, text[4], GetLastError());
    memset(PLACE, 0x55, 256); *(WORD *)PLACE = 60; n = E(SendMessageA(edit, EM_GETLINE, 0, (LPARAM)narrow)); SAY("em_line_a", "%lld %.8s e=%lu", (long long)n, narrow, GetLastError());
    lines("em_replace", E(SendMessageW(edit, EM_REPLACESEL, TRUE, (LPARAM)L"NEW")));
    memset(PLACE, 0, 256); SendMessageW(edit, WM_GETTEXT, 100, (LPARAM)text); for (i = 0; text[i]; i++) if (text[i] < 32) text[i] = '|';
    SAY("em_text", "%ls", text);
    memset(&r, 7, sizeof(r)); n = E(SendMessageW(edit, EM_GETRECT, 0, (LPARAM)&r)); SAY("em_rect", "wide=%d high=%d e=%lu", r.right - r.left > 100 && r.right - r.left < 200, r.bottom - r.top > 40 && r.bottom - r.top < 100, GetLastError());
    SetRect(&r, 3, 4, 90, 60); E(SendMessageW(edit, EM_SETRECT, 0, (LPARAM)&r)); memset(&r, 7, sizeof(r)); SendMessageW(edit, EM_GETRECT, 0, (LPARAM)&r); SAY("em_set_rect", "%ld,%ld right=%ld", r.left, r.top, r.right);
    /* 只读的 RECT（写死在程序里的常量） */
    { DWORD old; SetRect((RECT *)(PLACE + 0x2000), 5, 6, 91, 61); VirtualProtect(PLACE + 0x2000, 0x1000, PAGE_READONLY, &old); n = E(SendMessageW(edit, EM_SETRECT, 0, (LPARAM)(PLACE + 0x2000))); DWORD e = GetLastError(); VirtualProtect(PLACE + 0x2000, 0x1000, old, &old);
      memset(&r, 7, sizeof(r)); SendMessageW(edit, EM_GETRECT, 0, (LPARAM)&r); SAY("em_set_rect_const", "%ld,%ld right=%ld e=%lu", r.left, r.top, r.right, e); }
    some[0] = 16; lines("em_tabs", E(SendMessageW(edit, EM_SETTABSTOPS, 1, (LPARAM)some)));
    /* 滚动条 */
    SCROLLINFO si = { sizeof(si), SIF_ALL, 0, 99, 10, 25, 0 }; lines("sb_set", E(SendMessageW(bar, SBM_SETSCROLLINFO, FALSE, (LPARAM)&si)));
    memset(&si, 0, sizeof(si)); si.cbSize = sizeof(si); si.fMask = SIF_ALL; n = E(SendMessageW(bar, SBM_GETSCROLLINFO, 0, (LPARAM)&si)); SAY("sb_get", "%lld %d-%d page=%u pos=%d e=%lu", (long long)n, si.nMin, si.nMax, si.nPage, si.nPos, GetLastError());
    a = b = 7; n = E(SendMessageW(bar, SBM_GETRANGE, (WPARAM)&a, (LPARAM)&b)); SAY("sb_range", "%lu,%lu e=%lu", a, b, GetLastError());
    /* 读不了的地方、投递 */
    lines("bad_line", E(SendMessageW(edit, EM_GETSEL, (WPARAM)0x5B0000000, 0)));
    lines("post_add", E(PostMessageW(list, LB_ADDSTRING, 0, (LPARAM)L"posted")));
    lines("notify_add", E(SendNotifyMessageW(list, LB_ADDSTRING, 0, (LPARAM)L"told")));
    lines("post_raw", E(PostMessageW(raw, LB_ADDSTRING, 0, 5)));
    lines("lb_count", E(SendMessageW(list, LB_GETCOUNT, 0, 0)));
}

static const char *which(HWND h) { return !h ? "none" : h == logs ? "logs" : h == frame ? "frame" : h == edit ? "edit" : h == list ? "list" : "other"; }
static void gui(const char *name, DWORD thread)
{
    GUITHREADINFO g; memset(&g, 0x77, sizeof(g)); g.cbSize = sizeof(g);
    BOOL b = E(GetGUIThreadInfo(thread, &g)); DWORD e = GetLastError();
    if (!b) { printf("答 XM2/%s 0 e=%lu\n", name, e); fflush(stdout); return; }
    printf("答 XM2/%s 1 e=%lu active=%s focus=%s capture=%s caret=%s %ld,%ld,%ld,%ld menu=%s move=%s flags=%lx\n", name, e, which(g.hwndActive), which(g.hwndFocus), which(g.hwndCapture), which(g.hwndCaret),
           g.rcCaret.left, g.rcCaret.top, g.rcCaret.right - g.rcCaret.left, g.rcCaret.bottom - g.rcCaret.top, which(g.hwndMenuOwner), which(g.hwndMoveSize), g.flags & ~1ul);
    fflush(stdout);
}

static DWORD WINAPI quiet(void *p) { WaitForSingleObject((HANDLE)p, INFINITE); return 0; }

static int child(char **v)
{
    HWND *at[] = { &logs, &frame, &edit, &list, &raw, &combo, &bar }; int i;
    for (i = 0; i < 7; i++) *at[i] = (HWND)(ULONG_PTR)strtoull(v[i], NULL, 16);
    DWORD thread = strtoul(v[7], NULL, 10), silent = strtoul(v[8], NULL, 10), process = strtoul(v[9], NULL, 10);
    if (VirtualAlloc(PLACE, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) != PLACE) { SAY("place", "e=%lu", GetLastError()); return 1; }
    /* 别的进程的线程；这时子进程自己还没有窗口、没有队列 */
    gui("gui_other", thread);
    gui("gui_front", 0);
    gui("gui_no_queue", silent);
    gui("gui_nobody", 0x7ffffffc);
    gui("gui_process_id", process);
    gui("gui_self", GetCurrentThreadId());
    HANDLE stop = CreateEventW(NULL, TRUE, FALSE, NULL); DWORD id; HANDLE t = CreateThread(NULL, 0, quiet, stop, 0, &id); Sleep(100);
    gui("gui_own_quiet", id); SetEvent(stop); WaitForSingleObject(t, 5000); CloseHandle(t); Sleep(100);
    gui("gui_own_gone", id);
    controls();
    sweep("shape_l", l_moved); sweep("shape_zero", l_zero); sweep("shape_w", w_moved); sweep("shape_more", more); sweep("shape_lost", l_lost);
    { static const UINT m[] = { 0x1, 0x2b, 0x4e, 0x53, 0x81, 0x83, 0x110, 0x33f }; for (i = 0; i < 8; i++) lost(m[i], 0); }
    for (i = 0; i < (int)(sizeof(shapes) / sizeof(*shapes)); i++) shaped(i);
    SendMessageW(logs, DEAF, 1, 0);
    sweep("post_sync_only", post_no); sweep("post_fails", post_fails);
    sweep("notify_sync_only", notify_no);
    own = CreateWindowExW(0, L"XctlFrame", L"own", 0, 0, 0, 10, 10, HWND_MESSAGE, NULL, GetModuleHandleW(NULL), NULL);
    if (!own) { WNDCLASSW c = { 0 }; c.lpfnWndProc = DefWindowProcW; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"XctlOwn"; RegisterClassW(&c); own = CreateWindowExW(0, L"XctlOwn", L"own", 0, 0, 0, 10, 10, HWND_MESSAGE, NULL, c.hInstance, NULL); }
    sweep("own_post_sync_only", own_post_no);
    { static const LRESULT longs[] = { 0x7fffffff, 0x7fffffffffffffffLL, 0x100000000LL }; DWORD_PTR got; LRESULT n;
      for (i = 0; i < 3; i++) { SendMessageW(logs, LONG_IS, (WPARAM)longs[i], 0); got = 9; n = E(SendMessageTimeoutW(logs, LB_GETTEXT, 0, (LPARAM)PLACE, SMTO_ABORTIFHUNG, 5000, &got)); DWORD e = GetLastError();
        printf("答 XM2/long_%d %lld got=%lld e=%lu alive=%d\n", i, (long long)n, (long long)got, e, IsWindow(logs)); fflush(stdout); } }
    return 0;
}

int main(int argc, char **argv)
{
    if (argc > 11) return child(argv + 2);
    HINSTANCE me = GetModuleHandleW(NULL);
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = me; c.lpszClassName = L"XctlFrame"; RegisterClassW(&c);
    logs = CreateWindowExW(0, L"XctlFrame", L"xctl logs", WS_POPUP, 500, 80, 100, 100, NULL, NULL, me, NULL);
    frame = CreateWindowExW(0, L"XctlFrame", L"xctl frame", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 60, 60, 420, 360, NULL, NULL, me, NULL);
    edit = CreateWindowExW(0, L"Edit", L"", WS_CHILD | WS_VISIBLE | ES_MULTILINE, 0, 0, 150, 80, frame, (HMENU)1, me, NULL);
    list = CreateWindowExW(0, L"ListBox", L"", WS_CHILD | WS_VISIBLE | LBS_EXTENDEDSEL | LBS_USETABSTOPS, 160, 0, 150, 120, frame, (HMENU)2, me, NULL);
    raw = CreateWindowExW(0, L"ListBox", L"", WS_CHILD | LBS_OWNERDRAWFIXED, 0, 90, 100, 60, frame, (HMENU)3, me, NULL);
    combo = CreateWindowExW(0, L"ComboBox", L"", WS_CHILD | WS_VISIBLE | CBS_DROPDOWN, 0, 160, 120, 100, frame, (HMENU)4, me, NULL);
    bar = CreateWindowExW(0, L"ScrollBar", L"", WS_CHILD | WS_VISIBLE | SBS_VERT, 330, 0, 20, 100, frame, (HMENU)5, me, NULL);
    HANDLE stop = CreateEventW(NULL, TRUE, FALSE, NULL); DWORD silent; HANDLE thread = CreateThread(NULL, 0, quiet, stop, 0, &silent);
    ShowWindow(frame, SW_SHOW); SetForegroundWindow(frame); SetActiveWindow(frame); SetFocus(edit); SetCapture(list);
    char line[600], path[300]; GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" child %llx %llx %llx %llx %llx %llx %llx %lu %lu %lu", path, (ULONG64)(ULONG_PTR)logs, (ULONG64)(ULONG_PTR)frame, (ULONG64)(ULONG_PTR)edit, (ULONG64)(ULONG_PTR)list,
             (ULONG64)(ULONG_PTR)raw, (ULONG64)(ULONG_PTR)combo, (ULONG64)(ULONG_PTR)bar, GetCurrentThreadId(), silent, GetCurrentProcessId());
    MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
    SAY("mine", "active=%s focus=%s capture=%s", which(GetActiveWindow()), which(GetFocus()), which(GetCapture()));
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); return 1; }
    DWORD until = GetTickCount() + 50000;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 1000, QS_ALLINPUT);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        if (w == WAIT_OBJECT_0) break;
        if (GetTickCount() > until) { SAY("child", "timeout"); TerminateProcess(pi.hProcess, 9); break; }
    }
    DWORD code = 0; WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code);
    SetEvent(stop); WaitForSingleObject(thread, 5000);
    SAY("child_exit", "%lx", code);
    return 0;
}
