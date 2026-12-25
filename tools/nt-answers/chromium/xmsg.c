/* SPDX-License-Identifier: MIT
 * 给别的进程的窗口发带指针的系统消息（文档「SendMessageW」：0 到 WM_USER-1 的由系统把指着的内容搬过去，WM_USER 以上的不搬）。
 * 父进程开窗口、控件，收消息；参数是 child 时是子进程，发消息，每行一个答案：XP/<题>\t<答案>。
 * sweep_*：0 到 3FF 每条消息发一遍，wParam 是 3，lParam 指着 512 个字节（第 200、201 个是 0，别的都不是 0）。父进程的窗口过程数收到的
 * 那块前面有几个字节和发的一样（in），把它们全改掉；out 是子进程这边改到了第几个字节。照原样收到指针的不打。
 * 库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define SAY(name, ...) do { printf("XP/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
#define E(x) (SetLastError(777), (x))
/* 子进程的指针都从这里起（先用 MODE、PLACE 告诉父进程），照原样收到的一看就知道。留了 FAR_SIZE，只提交了前面 1 MB，BAD_AT 一定读不了 */
static ULONG_PTR far_at; enum { FAR_SIZE = 0x600000 };
#define BAD_AT (far_at + 0x500000)
/* 从哪找到哪、一步多大：32 位的在 2 GB 以内找（0x300000000 截成 32 位是 0，等于让系统随便给，照原样收到的就认不出了） */
#ifdef _WIN64
#define FAR_FROM 0x300000000ull
#define FAR_TO 0x4000000000ull
#define FAR_STEP 0x100000000ull
#else
#define FAR_FROM 0x30000000u
#define FAR_TO 0x60000000u
#define FAR_STEP 0x1000000u
#endif
enum { LONG_BUFFER = 512, MODE = WM_APP + 1, QUIET = 0, ONE = 1, TWO = 2, OWN = 3, PLACE = 4 };
static int mode = OWN;
/* first 不是 0 的，头 4 个字节是这个数：要说自己多大的结构 */
static unsigned char pattern(int i, int first) { if (i == 200 || i == 201) return 0; if (first && i < 4) return i ? 0 : (unsigned char)first; return (unsigned char)(1 + i * 37 % 250); }
static int small_first;

/* 收到的这块前面有几个字节和发的一样，把它们改掉 */
static int same_bytes(ULONG_PTR at)
{
    int n = 0; volatile unsigned char *p = (volatile unsigned char *)at;
    if (at < 0x10000) return 0;
    for (; n < LONG_BUFFER; n++) if (((!n || !((at + n) & 0xfff)) && IsBadReadPtr((void *)(at + n), 1)) || p[n] != pattern(n, small_first)) break;
    if (n && IsBadWritePtr((void *)at, n)) return n | 0x4000;
    for (int i = 0; i < n; i++) p[i] = (unsigned char)~p[i];
    return n;
}
static int far_away(ULONG_PTR v) { return v >= far_at && v < far_at + FAR_SIZE; }

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == MODE && w == PLACE) { far_at = l; return 1; }
    if (m == MODE) { mode = (int)w; small_first = (int)l; return 1; }
    if (mode != OWN && m < WM_USER) {
        if (mode == QUIET) return 0;
        if (mode == ONE) return far_away(l) ? 0x10000 : !l ? 0x20000 : same_bytes(l);
        return (far_away(w) || far_away(l)) ? 0x10000000 : (LRESULT)same_bytes(w) | (LRESULT)same_bytes(l) << 12;
    }
    if (m == WM_GETMINMAXINFO) { LRESULT r = DefWindowProcW(h, m, w, l); ((MINMAXINFO *)l)->ptMinTrackSize.x = 321; return r; }
    if (m == WM_STYLECHANGING) { STYLESTRUCT *s = (STYLESTRUCT *)l; s->styleNew ^= 0xff; return s->styleOld; }
    if (m == WM_SETTINGCHANGE) return l ? lstrlenW((WCHAR *)l) * 100 + ((WCHAR *)l)[0] : -5;
    if (m == WM_DEVICECHANGE) return l ? *(DWORD *)l * 100 + ((BYTE *)l)[*(DWORD *)l - 1] : -5;
    if (m == WM_POWERBROADCAST) return l ? ((DWORD *)l)[4] * 1000 + ((BYTE *)l)[20] : -5;
    if (m == WM_NCCALCSIZE && w && l) { NCCALCSIZE_PARAMS *p = (NCCALCSIZE_PARAMS *)l; LRESULT r = p->rgrc[0].left * 1000 + p->rgrc[2].bottom * 100 + p->lppos->cx; p->rgrc[0].left = 11; p->lppos->cx = 22; return r; }
    if (m == WM_MDICREATE) { MDICREATESTRUCTW *c = (MDICREATESTRUCTW *)l; return lstrlenW(c->szClass) * 1000 + lstrlenW(c->szTitle) * 100 + c->cx + (LRESULT)c->lParam; }
    if (m == WM_NCCALCSIZE && !w && l) { ((RECT *)l)->left += 1000; return 0; }
    return DefWindowProcW(h, m, w, l);
}

static HWND own, own_items, edit, list, many, items, combo, combo_items, bar; static HWND *const all[] = { &own, &own_items, &edit, &list, &many, &items, &combo, &combo_items, &bar };
enum { COUNT = sizeof(all) / sizeof(all[0]) };
static unsigned char *buffer;
static void fill(unsigned char *at, int small) { for (int i = 0; i < LONG_BUFFER; i++) at[i] = pattern(i, small); }
/* 改到第几个字节；中间有没改的说有几个 */
static void changed(const unsigned char *at, int small, char *out)
{
    int last = 0, n = 0; for (int i = 0; i < LONG_BUFFER; i++) if (at[i] != pattern(i, small)) { last = i + 1; n++; }
    if (n == last) sprintf(out, "%d", last); else sprintf(out, "%d(%d)", last, n);
}
static LRESULT send_to(HWND h, UINT m, WPARAM w, LPARAM l, int *ok) { DWORD_PTR r = 0; *ok = E(SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG, 5000, &r)) != 0; return (LRESULT)r; }
static void sweep_one(HWND h, UINT m, WPARAM w, int small, char *line)
{
    int ok; char out[40]; fill(buffer, small); LRESULT r = send_to(h, m, w, (LPARAM)buffer, &ok); DWORD e = GetLastError(); changed(buffer, small, out);
    if (!ok) sprintf(line, "fails e=%lu", e); else if (r == 0x10000) strcpy(line, "value"); else if (r == 0x20000) strcpy(line, "null"); else sprintf(line, "in=%d%s out=%s", (int)r & 0x3fff, r & 0x4000 ? " readonly" : "", out);
}
/* 32 位的收 WM_DEVICECHANGE 照结构里写的样子搬，收 WM_DDE_*（3E0 到 3E8）去拆 lParam，给乱的就把收的那个进程弄没了（真 Windows 2025 也是）：扫的时候跳过 */
static int deadly(UINT m) { return sizeof(void *) == 4 && (m == WM_DEVICECHANGE || (m >= 0x3e0 && m <= 0x3e8)); }
static void sweep(void)
{
    char a[80], b[80], name[40]; static char first[0x400][80];
    SendMessageW(own, MODE, ONE, 0);
    for (UINT m = 0; m < 0x400; m++) { if (deadly(m)) { strcpy(first[m], "value"); continue; } sweep_one(own, m, 3, 0, first[m]); if (strcmp(first[m], "value")) { sprintf(name, "sweep_%x", m); SAY(name, "%s", first[m]); } }
    SendMessageW(own, MODE, ONE, 60);
    for (UINT m = 0; m < 0x400; m++) { if (deadly(m) || (sizeof(void *) == 4 && m == EM_GETLINE)) continue; /* 32 位的 EM_GETLINE 这一遍带回来的有没初始化的，每回不一样 */ sweep_one(own, m, 3, 60, a); if (strcmp(first[m], a)) { sprintf(name, "sweep_60_%x", m); SAY(name, "%s", a); } }
    /* lParam 给空指针，发不出去的 */
    printf("XP/sweep_null_fails\t"); for (UINT m = 0; m < 0x400; m++) { int ok; LRESULT r = send_to(own, m, 3, 0, &ok); if (!ok || r != 0x20000) printf("%x:%lu ", m, ok ? 0 : GetLastError()); } printf("\n");
    /* 类不是列表框，样式里有列表框、组合框的 OWNERDRAWFIXED（10）、OWNERDRAWVARIABLE（20）、HASSTRINGS（40、200）这几位的：看不看类 */
    SendMessageW(own, MODE, ONE, 0);
    static const UINT items_of[] = { 0x180, 0x181, 0x189, 0x18c, 0x18f, 0x1a2, 0x143, 0x148, 0x14a, 0x14c, 0x14d, 0x158 }; static const LONG bits[] = { 0, 0x10, 0x20, 0x40, 0x50, 0x200, 0x210 };
    for (int k = 0; k < 7; k++) { SetWindowLongW(own_items, GWL_STYLE, WS_CHILD | bits[k]); sprintf(name, "own_items_%lx", bits[k]); printf("XP/%s\t", name); for (int i = 0; i < 12; i++) { sweep_one(own_items, items_of[i], 3, 0, b); printf("%x:%s ", items_of[i], b); } printf("\n"); }
    static const struct { UINT m; WPARAM w; } few[] = { { 0x83, 0 }, { 0x83, 1 }, { 0x219, 0x8000 }, { 0x219, 7 }, { 0x218, 7 }, { 0x218, 4 }, { 0xcb, 0 }, { 0x191, 0 }, { 0xd, 0 }, { 0x192, 1 }, { 0x283, 5 }, { 0x283, 7 }, { 0x283, 9 }, { 0x283, 11 }, { 0x283, 12 }, { 0x288, 1 }, { 0x288, 6 } };
    SendMessageW(own, MODE, ONE, 60);
    for (int i = 0; i < 17; i++) { if (few[i].w == 7 && deadly(few[i].m)) continue; sweep_one(own, few[i].m, few[i].w, 60, a); sprintf(name, "wparam_%x_%x", few[i].m, (UINT)few[i].w); SAY(name, "%s", a); }
    static const struct { UINT m; int first; } sized[] = { { 0x53, 40 }, { 0x33f, 140 }, { 0x164, 64 }, { 0x3a, 12 } };
    for (int i = 0; i < 4; i++) { SendMessageW(own, MODE, ONE, sized[i].first); sweep_one(own, sized[i].m, 0, sized[i].first, a); sprintf(name, "sized_%x", sized[i].m); SAY(name, "%s", a); }
    /* 两个参数都指着东西的 */
    SendMessageW(own, MODE, TWO, 0);
    static const UINT both[] = { 0xb0, 0xe3, 0x140 };
    for (int i = 0; i < 3; i++) {
        int ok; fill(buffer, 0); fill(buffer + 0x400, 0); LRESULT r = send_to(own, both[i], (WPARAM)buffer, (LPARAM)(buffer + 0x400), &ok); changed(buffer, 0, a); changed(buffer + 0x400, 0, b);
        sprintf(name, "both_%x", both[i]); SAY(name, "ok=%d in=%d,%d out=%s,%s raw=%d", ok, (int)r & 0xfff, (int)(r >> 12) & 0xfff, a, b, (int)(r >> 28));
        fill(buffer + 0x400, 0); r = send_to(own, both[i], 0, (LPARAM)(buffer + 0x400), &ok); changed(buffer + 0x400, 0, b); sprintf(name, "both_%x_null", both[i]); SAY(name, "ok=%d in=%d out=%s", ok, (int)(r >> 12) & 0xfff, b);
    }
    /* 投递、不等答案的，发不了的是哪几条 */
    SendMessageW(own, MODE, QUIET, 0);
    printf("XP/post_refused\t"); for (UINT m = 0; m < 0x400; m++) { if (!E(PostMessageW(own, m, 0, 0))) { DWORD e = GetLastError(); printf(e == 1159 ? "%x " : "%x:%lu ", m, e); } if (m % 64 == 63) SendMessageW(own, MODE, QUIET, 0); } printf("\n"); 
    printf("XP/notify_refused\t"); for (UINT m = 0; m < 0x400; m++) { if (!E(SendNotifyMessageW(own, m, 0, 0))) { DWORD e = GetLastError(); printf(e == 1159 ? "%x " : "%x:%lu ", m, e); } if (m % 64 == 63) SendMessageW(own, MODE, QUIET, 0); } printf("\n"); fflush(stdout);
    SendMessageW(own, MODE, OWN, 0);
}
static const char *show(const WCHAR *t) { static char out[8][400]; static int turn; char *o = out[turn = (turn + 1) % 8]; int n = 0; for (int i = 0; t[i] && i < 60; i++) n += t[i] < 127 && t[i] > 31 ? sprintf(o + n, "%c", t[i]) : sprintf(o + n, "<%x>", t[i]); o[n] = 0; return o; }
static WCHAR *text; static char *narrow;
static WCHAR *put(const WCHAR *s) { static int turn; WCHAR *at = (WCHAR *)(buffer + 0x2000 + 0x200 * (turn = (turn + 1) % 8)); lstrcpyW(at, s); return at; }
static void blank(void) { for (int i = 0; i < 6000; i++) text[i] = L'Z'; text[6000] = 0; }

static int child(char **v)
{
    for (int i = 0; i < COUNT; i++) *all[i] = (HWND)(ULONG_PTR)strtoull(v[i], NULL, 16);
    for (far_at = FAR_FROM; far_at < FAR_TO && !VirtualAlloc((void *)far_at, FAR_SIZE, MEM_RESERVE, PAGE_READWRITE);) far_at += FAR_STEP;
    buffer = VirtualAlloc((void *)far_at, 0x100000, MEM_COMMIT, PAGE_READWRITE); if (!buffer) { SAY("alloc", "e=%lu", GetLastError()); return 1; }
    text = (WCHAR *)(buffer + 0x10000); narrow = (char *)(buffer + 0x8000);
    LRESULT r; DWORD e; int *n = (int *)(buffer + 0x1000); RECT *rc = (RECT *)(buffer + 0x1100); DWORD_PTR dr;
    SendMessageW(own, MODE, PLACE, far_at);
    sweep();
    /* 编辑框 */
    SendMessageW(edit, WM_SETTEXT, 0, (LPARAM)put(L"first line\r\nsecond"));
    SendMessageW(edit, EM_SETSEL, 2, 5); n[0] = n[1] = n[2] = 99; r = E(SendMessageW(edit, EM_GETSEL, (WPARAM)&n[0], (LPARAM)&n[1])); SAY("em_getsel", "%llx %d,%d,%d e=%lu", r, n[0], n[1], n[2], GetLastError());
    n[1] = 99; r = E(SendMessageW(edit, EM_GETSEL, 0, (LPARAM)&n[1])); SAY("em_getsel_one", "%llx %d e=%lu", r, n[1], GetLastError());
    r = E(SendMessageW(edit, EM_GETSEL, 0, 0)); SAY("em_getsel_none", "%llx e=%lu", r, GetLastError());
    r = E(SendMessageW(edit, EM_GETSEL, (WPARAM)BAD_AT, (LPARAM)&n[1])); SAY("em_getsel_bad", "%llx e=%lu", r, GetLastError());
    blank(); text[0] = 40; r = E(SendMessageW(edit, EM_GETLINE, 0, (LPARAM)text)); e = GetLastError(); text[r + 2] = 0; SAY("em_getline", "%lld %s e=%lu", r, show(text), e);
    blank(); text[0] = 4; r = E(SendMessageW(edit, EM_GETLINE, 1, (LPARAM)text)); e = GetLastError(); text[7] = 0; SAY("em_getline_short", "%lld %s e=%lu", r, show(text), e);
    blank(); text[0] = 0; r = E(SendMessageW(edit, EM_GETLINE, 1, (LPARAM)text)); e = GetLastError(); text[3] = 0; SAY("em_getline_zero", "%lld %x %x e=%lu", r, text[0], text[1], e);
    memset(narrow, 'Z', 100); narrow[100] = 0; *(WORD *)narrow = 40; r = E(SendMessageA(edit, EM_GETLINE, 0, (LPARAM)narrow)); e = GetLastError(); narrow[r + 2] = 0; SAY("em_getline_a", "%lld %s e=%lu", r, narrow, e);
    r = E(SendMessageW(edit, EM_REPLACESEL, 0, (LPARAM)put(L"<\x96ea>"))); e = GetLastError(); text[0] = 0; SendMessageW(edit, WM_GETTEXT, 60, (LPARAM)text); SAY("em_replacesel", "%s e=%lu", show(text), e);
    SetRect(rc, 5, 6, 77, 48); r = E(SendMessageW(edit, EM_SETRECT, 0, (LPARAM)rc)); e = GetLastError(); SetRect(rc, -1, -1, -1, -1); SendMessageW(edit, EM_GETRECT, 0, (LPARAM)rc); SAY("em_rect", "%ld,%ld,%ld e=%lu", rc->left, rc->top, rc->right, e);
    n[0] = 40; r = E(SendMessageW(edit, EM_SETTABSTOPS, 1, (LPARAM)n)); SAY("em_settabstops", "%lld e=%lu", r, GetLastError());
    /* 列表框 */
    r = E(SendMessageW(list, LB_ADDSTRING, 0, (LPARAM)put(L"beta"))); SAY("lb_add", "%lld e=%lu", r, GetLastError());
    r = E(SendMessageW(list, LB_INSERTSTRING, 0, (LPARAM)put(L"\x96ea lpha"))); SAY("lb_insert", "%lld e=%lu", r, GetLastError());
    r = E(SendMessageA(list, LB_ADDSTRING, 0, (LPARAM)strcpy(narrow, "narrow"))); SAY("lb_add_a", "%lld e=%lu", r, GetLastError());
    blank(); r = E(SendMessageW(list, LB_GETTEXT, 0, (LPARAM)text)); e = GetLastError(); SAY("lb_gettext", "%lld %s next=%x e=%lu", r, show(text), text[7], e);
    blank(); r = E(SendMessageW(list, LB_GETTEXT, 2, (LPARAM)text)); e = GetLastError(); SAY("lb_gettext_2", "%lld %s next=%x e=%lu", r, show(text), text[7], e);
    memset(narrow, 'Z', 100); narrow[100] = 0; r = E(SendMessageA(list, LB_GETTEXT, 1, (LPARAM)narrow)); e = GetLastError(); SAY("lb_gettext_a", "%lld %s next=%x e=%lu", r, narrow, narrow[5], e);
    blank(); r = E(SendMessageW(list, LB_GETTEXT, 9, (LPARAM)text)); e = GetLastError(); SAY("lb_gettext_no_such", "%lld next=%x e=%lu", r, text[0], e);
    r = E(SendMessageW(list, LB_GETTEXTLEN, 0, 0)); SAY("lb_gettextlen", "%lld e=%lu", r, GetLastError());
    r = E(SendMessageW(list, LB_FINDSTRING, -1, (LPARAM)put(L"nar"))); SAY("lb_find", "%lld exact=%lld whole=%lld e=%lu", r, SendMessageW(list, LB_FINDSTRINGEXACT, -1, (LPARAM)put(L"nar")), SendMessageW(list, LB_FINDSTRINGEXACT, -1, (LPARAM)put(L"narrow")), GetLastError());
    r = E(SendMessageW(list, LB_SELECTSTRING, -1, (LPARAM)put(L"be"))); SAY("lb_select", "%lld now=%lld e=%lu", r, SendMessageW(list, LB_GETCURSEL, 0, 0), GetLastError());
    memset(rc, 0xee, sizeof(*rc)); r = E(SendMessageW(list, LB_GETITEMRECT, 1, (LPARAM)rc)); SAY("lb_getitemrect", "%d left=%ld tall=%d e=%lu", r != LB_ERR, rc->left, rc->bottom > rc->top, GetLastError());
    r = E(SendMessageW(list, LB_ADDSTRING, 0, (LPARAM)BAD_AT)); SAY("lb_add_bad", "%lld e=%lu count=%lld", r, GetLastError(), SendMessageW(list, LB_GETCOUNT, 0, 0));
    r = E(SendMessageW(list, LB_GETTEXT, 0, (LPARAM)BAD_AT)); SAY("lb_gettext_bad", "%lld e=%lu", r, GetLastError());
    for (int i = 0; i < 5000; i++) text[i] = (WCHAR)(L'a' + i % 26); 
    text[5000] = 0; r = E(SendMessageW(list, LB_ADDSTRING, 0, (LPARAM)text)); blank(); { LRESULT got = SendMessageW(list, LB_GETTEXT, r, (LPARAM)text); int good = 0; while (good < 5000 && text[good] == L'a' + good % 26) good++; SAY("lb_long", "%lld got=%lld good=%d end=%x next=%x", r, got, good, text[5000], text[5001]); }
    dr = 0; blank(); r = E(SendMessageTimeoutW(list, LB_GETTEXT, 0, (LPARAM)text, SMTO_ABORTIFHUNG, 5000, &dr)); e = GetLastError(); SAY("lb_gettext_timeout", "%lld %lld %s e=%lu", r, (LONG64)dr, show(text), e);
    r = E(PostMessageW(list, LB_ADDSTRING, 0, (LPARAM)put(L"x"))); e = GetLastError(); r = r * 10 + E(SendNotifyMessageW(list, LB_ADDSTRING, 0, (LPARAM)put(L"x"))); SAY("lb_add_no_wait", "%lld e=%lu,%lu", r, e, GetLastError());
    for (int i = 0; i < 5; i++) SendMessageW(many, LB_ADDSTRING, 0, (LPARAM)put(L"item"));
    SendMessageW(many, LB_SETSEL, 1, 1); SendMessageW(many, LB_SETSEL, 1, 3); for (int i = 0; i < 6; i++) n[i] = 99;
    r = E(SendMessageW(many, LB_GETSELITEMS, 5, (LPARAM)n)); SAY("lb_getselitems", "%lld %d,%d,%d e=%lu", r, n[0], n[1], n[2], GetLastError());
    n[0] = 30; n[1] = 60; r = E(SendMessageW(many, LB_SETTABSTOPS, 2, (LPARAM)n)); SAY("lb_settabstops", "%lld e=%lu", r, GetLastError());
    /* 不存字的：lParam 是程序自己的数 */
    r = E(SendMessageW(items, LB_ADDSTRING, 0, 0x1234567)); SAY("lb_item_add", "%lld e=%lu data=%llx", r, GetLastError(), SendMessageW(items, LB_GETITEMDATA, 0, 0));
    r = E(SendMessageW(items, LB_INSERTSTRING, 0, 0x300000000ll)); SAY("lb_item_insert", "%lld e=%lu data=%llx", r, GetLastError(), SendMessageW(items, LB_GETITEMDATA, 0, 0));
    r = E(SendMessageW(items, LB_FINDSTRING, -1, 0x1234567)); SAY("lb_item_find", "%lld e=%lu", r, GetLastError());
    blank(); r = E(SendMessageW(items, LB_GETTEXT, 1, (LPARAM)text)); SAY("lb_item_gettext", "%lld %llx next=%x e=%lu", r, *(ULONG64 *)text, text[4], GetLastError());
    /* 组合框 */
    r = E(SendMessageW(combo, CB_ADDSTRING, 0, (LPARAM)put(L"two"))); SAY("cb_add", "%lld e=%lu", r, GetLastError());
    r = E(SendMessageW(combo, CB_INSERTSTRING, 0, (LPARAM)put(L"one"))); SAY("cb_insert", "%lld e=%lu", r, GetLastError());
    blank(); r = E(SendMessageW(combo, CB_GETLBTEXT, 1, (LPARAM)text)); e = GetLastError(); SAY("cb_getlbtext", "%lld %s next=%x e=%lu", r, show(text), text[4], e);
    blank(); r = E(SendMessageW(combo, CB_GETLBTEXT, 7, (LPARAM)text)); e = GetLastError(); SAY("cb_getlbtext_no_such", "%lld next=%x e=%lu", r, text[0], e);
    r = E(SendMessageW(combo, CB_FINDSTRING, -1, (LPARAM)put(L"tw"))); SAY("cb_find", "%lld exact=%lld e=%lu", r, SendMessageW(combo, CB_FINDSTRINGEXACT, -1, (LPARAM)put(L"two")), GetLastError());
    r = E(SendMessageW(combo, CB_SELECTSTRING, -1, (LPARAM)put(L"tw"))); SAY("cb_select", "%lld now=%lld e=%lu", r, SendMessageW(combo, CB_GETCURSEL, 0, 0), GetLastError());
    SendMessageW(combo, CB_SETEDITSEL, 0, MAKELPARAM(1, 2)); n[0] = n[1] = 99; r = E(SendMessageW(combo, CB_GETEDITSEL, (WPARAM)&n[0], (LPARAM)&n[1])); SAY("cb_geteditsel", "%llx %d,%d e=%lu", r, n[0], n[1], GetLastError());
    memset(rc, 0xee, sizeof(*rc)); r = E(SendMessageW(combo, CB_GETDROPPEDCONTROLRECT, 0, (LPARAM)rc)); SAY("cb_droppedrect", "%d wide=%ld e=%lu", r != 0, rc->right - rc->left, GetLastError());
    COMBOBOXINFO *ci = (COMBOBOXINFO *)(buffer + 0x1200); memset(ci, 0, sizeof(*ci)); ci->cbSize = sizeof(*ci); r = E(SendMessageW(combo, CB_GETCOMBOBOXINFO, 0, (LPARAM)ci)); SAY("cb_info", "%lld itself=%d list=%d e=%lu", r, ci->hwndCombo == combo, ci->hwndList != NULL, GetLastError());
    r = E(SendMessageW(combo_items, CB_ADDSTRING, 0, 0x7654321)); SAY("cb_item_add", "%lld e=%lu data=%llx", r, GetLastError(), SendMessageW(combo_items, CB_GETITEMDATA, 0, 0));
    blank(); r = E(SendMessageW(combo_items, CB_GETLBTEXT, 0, (LPARAM)text)); SAY("cb_item_getlbtext", "%lld %llx next=%x e=%lu", r, *(ULONG64 *)text, text[4], GetLastError());
    /* 滚动条 */
    SCROLLINFO *si = (SCROLLINFO *)(buffer + 0x1300); memset(si, 0, sizeof(*si)); si->cbSize = sizeof(*si); si->fMask = SIF_ALL; si->nMin = 3; si->nMax = 90; si->nPage = 10; si->nPos = 20;
    r = E(SendMessageW(bar, SBM_SETSCROLLINFO, 0, (LPARAM)si)); SAY("sbm_set", "%lld e=%lu", r, GetLastError());
    memset(si, 0, sizeof(*si)); si->cbSize = sizeof(*si); si->fMask = SIF_ALL; r = E(SendMessageW(bar, SBM_GETSCROLLINFO, 0, (LPARAM)si)); SAY("sbm_get", "%lld %d,%d,%u,%d e=%lu", r, si->nMin, si->nMax, si->nPage, si->nPos, GetLastError());
    n[0] = n[1] = 99; r = E(SendMessageW(bar, SBM_GETRANGE, (WPARAM)&n[0], (LPARAM)&n[1])); SAY("sbm_getrange", "%d,%d e=%lu", n[0], n[1], GetLastError());
    /* 窗口自己的 */
    MINMAXINFO *mm = (MINMAXINFO *)(buffer + 0x1400); memset(mm, 0, sizeof(*mm)); mm->ptMaxSize.x = 7; r = E(SendMessageW(own, WM_GETMINMAXINFO, 0, (LPARAM)mm)); SAY("minmax", "%lld %ld,%ld e=%lu", r, mm->ptMaxSize.x, mm->ptMinTrackSize.x, GetLastError());
    n[0] = 0x111; n[1] = 0x222; r = E(SendMessageW(own, WM_STYLECHANGING, 1, (LPARAM)n)); SAY("stylechanging", "%llx %x,%x e=%lu", r, n[0], n[1], GetLastError());
    r = E(SendMessageW(own, WM_SETTINGCHANGE, 0, (LPARAM)put(L"Policy"))); SAY("settingchange", "%lld e=%lu", r, GetLastError());
    r = E(SendMessageW(own, WM_SETTINGCHANGE, 0, 0)); SAY("settingchange_null", "%lld e=%lu", r, GetLastError());
    memset(buffer, 9, 64); *(DWORD *)buffer = 32; r = E(SendMessageW(own, WM_DEVICECHANGE, 0x8000, (LPARAM)buffer)); SAY("devicechange", "%lld e=%lu", r, GetLastError());
    r = E(SendMessageW(own, WM_DEVICECHANGE, 7, 0)); SAY("devicechange_nodes", "%lld e=%lu", r, GetLastError());
    memset(buffer, 8, 64); ((DWORD *)buffer)[4] = 4; r = E(SendMessageW(own, WM_POWERBROADCAST, 0x8013, (LPARAM)buffer)); SAY("powerbroadcast", "%lld e=%lu", r, GetLastError());
    { NCCALCSIZE_PARAMS *p = (NCCALCSIZE_PARAMS *)(buffer + 0x1600); WINDOWPOS *wp = (WINDOWPOS *)(buffer + 0x1700); memset(p, 0, sizeof(*p)); memset(wp, 0, sizeof(*wp)); p->rgrc[0].left = 3; p->rgrc[2].bottom = 4; p->lppos = wp; wp->cx = 5;
      r = E(SendMessageW(own, WM_NCCALCSIZE, 1, (LPARAM)p)); SAY("nccalcsize_params", "%lld %ld,%d same=%d e=%lu", r, p->rgrc[0].left, wp->cx, p->lppos == wp, GetLastError()); }
    { MDICREATESTRUCTW *mc = (MDICREATESTRUCTW *)(buffer + 0x1800); memset(mc, 0, sizeof(*mc)); mc->szClass = put(L"class"); mc->szTitle = put(L"title!"); mc->cx = 40; mc->lParam = 2; r = E(SendMessageW(own, WM_MDICREATE, 0, (LPARAM)mc)); SAY("mdicreate", "%lld e=%lu", r, GetLastError()); }
    SetRect(rc, 1, 2, 300, 200); r = E(SendMessageW(own, WM_NCCALCSIZE, 0, (LPARAM)rc)); SAY("nccalcsize_rect", "%lld %ld,%ld e=%lu", r, rc->left, rc->top, GetLastError());
    return 0;
}

int main(int argc, char **argv)
{
    if (argc > COUNT + 1) return child(argv + 2);
    HINSTANCE me = GetModuleHandleW(NULL); WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = me; c.lpszClassName = L"XmsgOwn"; RegisterClassW(&c);
    own = CreateWindowExW(0, L"XmsgOwn", L"own", WS_OVERLAPPEDWINDOW, 100, 80, 600, 500, NULL, NULL, me, NULL);
    own_items = CreateWindowExW(0, L"XmsgOwn", L"items", WS_CHILD | LBS_OWNERDRAWFIXED, 0, 0, 10, 10, own, NULL, me, NULL);
    edit = CreateWindowExW(0, L"Edit", L"", WS_CHILD | ES_MULTILINE | ES_AUTOHSCROLL, 0, 0, 300, 100, own, NULL, me, NULL);
    list = CreateWindowExW(0, L"ListBox", L"", WS_CHILD, 0, 100, 200, 100, own, NULL, me, NULL);
    many = CreateWindowExW(0, L"ListBox", L"", WS_CHILD | LBS_MULTIPLESEL | LBS_USETABSTOPS, 0, 200, 200, 100, own, NULL, me, NULL);
    items = CreateWindowExW(0, L"ListBox", L"", WS_CHILD | LBS_OWNERDRAWFIXED, 0, 300, 200, 100, own, NULL, me, NULL);
    combo = CreateWindowExW(0, L"ComboBox", L"", WS_CHILD | CBS_DROPDOWN, 300, 0, 200, 200, own, NULL, me, NULL);
    combo_items = CreateWindowExW(0, L"ComboBox", L"", WS_CHILD | CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED, 300, 100, 200, 200, own, NULL, me, NULL);
    bar = CreateWindowExW(0, L"ScrollBar", L"", WS_CHILD | SBS_HORZ, 300, 300, 200, 20, own, NULL, me, NULL);
    char line[600], path[300]; GetModuleFileNameA(NULL, path, sizeof(path)); int at = snprintf(line, sizeof(line), "\"%s\" child", path);
    for (int i = 0; i < COUNT; i++) at += snprintf(line + at, sizeof(line) - at, " %llx", (ULONG64)(ULONG_PTR)*all[i]);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); return 1; }
    DWORD until = GetTickCount() + 50000;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 1000, QS_ALLINPUT);
        MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
        if (w == WAIT_OBJECT_0) break;
        if (GetTickCount() > until) { SAY("child", "timeout"); TerminateProcess(pi.hProcess, 9); break; }
    }
    DWORD code = 0; WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); SAY("child_exit", "%lu", code);
    return 0;
}
