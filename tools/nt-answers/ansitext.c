// SPDX-License-Identifier: MIT
/* 库：-lgdi32
 * A 版、W 版的消息送到自带控件、送到程序自己的过程，字对不对（文档「LB_GETTEXT」「CB_GETLBTEXT」「WM_GETTEXT」「SetWindowLongPtrW」）：
 * 一项很长的列表、下拉框，用两版各取一遍；换过程用一版装、另一版拆；程序自己的过程收到换过字的消息时，缓冲够不够大。
 * 一行：组/题\t答；IsWindowUnicode 答什么另起一行 Kind/组/题。对不对写 1、0，不照字写 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND host;
static HINSTANCE me;
static const char *where = "";
static LONG WINAPI crashed(EXCEPTION_POINTERS *e) { printf(" 崩在 %s %08lx\n", where, e->ExceptionRecord->ExceptionCode); fflush(stdout); ExitProcess(9); return 0; }

static HWND make(int wide, const char *cls, DWORD style)
{
    WCHAR c[40]; int i; for (i = 0; (c[i] = (BYTE)cls[i]); i++) {}
    return wide ? CreateWindowExW(0, c, L"", WS_CHILD | style, 0, 0, 200, 100, host, NULL, me, NULL) : CreateWindowExA(0, cls, "", WS_CHILD | style, 0, 0, 200, 100, host, NULL, me, NULL);
}
static LONG_PTR put(HWND h, LONG_PTR p, int wide) { return wide ? SetWindowLongPtrW(h, GWLP_WNDPROC, p) : SetWindowLongPtrA(h, GWLP_WNDPROC, p); }
/* n 个字，每十个里有一个不是 ASCII 的（两版的字一样多） */
static char *text_a(int n) { char *s = malloc(n + 1); int i; for (i = 0; i < n; i++) s[i] = i % 10 == 7 ? (char)0xe9 : 'a' + i % 26; s[n] = 0; return s; }
static WCHAR *text_w(int n) { WCHAR *s = malloc(2 * n + 2); int i; for (i = 0; i < n; i++) s[i] = i % 10 == 7 ? 0xe9 : 'a' + i % 26; s[n] = 0; return s; }

/* 程序自己的过程：记下头一条收到的是取字还是问长度，lParam 是不是发的人给的那块 */
static WNDPROC next_a, next_w;
static const void *given;
static int quiet;                   /* 下拉框里面的列表收到什么，要看下拉框自己怎么转，不写 */
static char seen[40];
static void saw(char who, UINT m, LPARAM l)
{
    const char *n = m == LB_GETTEXT || m == CB_GETLBTEXT ? "取" : m == LB_GETTEXTLEN || m == CB_GETLBTEXTLEN ? "长" : m == WM_GETTEXT ? "字" : m == WM_GETTEXTLENGTH ? "多长" : NULL;
    if (n && !seen[0]) sprintf(seen, "%c%s%s", who, n, l && (const void *)l == given ? "原" : "");
}
static LRESULT CALLBACK sub_a(HWND h, UINT m, WPARAM w, LPARAM l) { saw('A', m, l); return CallWindowProcA(next_a, h, m, w, l); }
static LRESULT CALLBACK sub_w(HWND h, UINT m, WPARAM w, LPARAM l) { saw('W', m, l); return CallWindowProcW(next_w, h, m, w, l); }
static void wrap(HWND h, int wide)
{
    if (wide) { next_w = (WNDPROC)GetWindowLongPtrW(h, GWLP_WNDPROC); put(h, (LONG_PTR)sub_w, 1); } else { next_a = (WNDPROC)GetWindowLongPtrA(h, GWLP_WNDPROC); put(h, (LONG_PTR)sub_a, 0); }
}
static const struct { const char *name, *cls; DWORD style; } boxes[] = {
    {"list", "ListBox", LBS_HASSTRINGS}, {"simple", "ComboBox", CBS_SIMPLE}, {"drop", "ComboBox", CBS_DROPDOWN}, {"droplist", "ComboBox", CBS_DROPDOWNLIST}};

/* 取第 0 项，长多少；缓冲后面多写了没有。两版各一遍 */
static void items(HWND h, int combo, int n, const char *a, const WCHAR *w)
{
    char *ga = malloc(2 * n + 64); WCHAR *gw = malloc(4 * n + 64); int r, wide;
    for (wide = 0; wide < 2; wide++)
    {
        memset(ga, 0x77, 2 * n + 64); memset(gw, 0x77, 4 * n + 64); given = wide ? (void *)gw : ga; where = wide ? "取 W" : "取 A"; seen[0] = 0;
        r = (int)(wide ? SendMessageW(h, combo ? CB_GETLBTEXT : LB_GETTEXT, 0, (LPARAM)gw) : SendMessageA(h, combo ? CB_GETLBTEXT : LB_GETTEXT, 0, (LPARAM)ga));
        printf(" %c 取 %d 对 %d 过界 %d", "AW"[wide], r, wide ? !memcmp(gw, w, 2 * n + 2) : !memcmp(ga, a, n + 1), wide ? gw[n + 1] != 0x7777 : ga[n + 1] != 0x77); if (seen[0] && !quiet) printf(" [%s]", seen); seen[0] = 0;
        r = (int)(wide ? SendMessageW(h, combo ? CB_GETLBTEXTLEN : LB_GETTEXTLEN, 0, 0) : SendMessageA(h, combo ? CB_GETLBTEXTLEN : LB_GETTEXTLEN, 0, 0)); printf(" 长 %d", r); if (seen[0] && !quiet) printf(" [%s]", seen);
    }
    free(ga); free(gw);
}
static void texts(HWND h, int n, const char *a, const WCHAR *w)
{
    char *ga = calloc(n + 8, 1); WCHAR *gw = calloc(n + 8, 2); int ra, rw; where = "窗口的字";
    ra = GetWindowTextA(h, ga, n + 5); rw = GetWindowTextW(h, gw, n + 5); printf(" 窗口 %d %d 长 %d %d 对 %d %d", ra, rw, GetWindowTextLengthA(h), GetWindowTextLengthW(h), !strcmp(ga, a), !memcmp(gw, w, 2 * n + 2)); free(ga); free(gw);
}
static void longs(void)
{
    static const int lengths[] = {5, 511, 512, 767, 768, 1024, 1100, 4000}; int b, maker, i;
    for (b = 0; b < 4; b++) for (maker = 0; maker < 2; maker++) for (i = 0; i < 8; i++)
    {
        int n = lengths[i], combo = b > 0; char *a = text_a(n); WCHAR *w = text_w(n); HWND h = make(maker, boxes[b].cls, boxes[b].style);
        printf("Long/%s_%c_%d\t", boxes[b].name, "AW"[maker], n); fflush(stdout); where = "加"; if (combo) SendMessageA(h, CB_LIMITTEXT, 0, 0);
        printf("加 %d", (int)(i & 1 ? SendMessageW(h, combo ? CB_ADDSTRING : LB_ADDSTRING, 0, (LPARAM)w) : SendMessageA(h, combo ? CB_ADDSTRING : LB_ADDSTRING, 0, (LPARAM)a)));
        items(h, combo, n, a, w); where = "找"; printf(" 找 %d %d", (int)SendMessageA(h, combo ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT, -1, (LPARAM)a), (int)SendMessageW(h, combo ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT, -1, (LPARAM)w));
        where = "选"; printf(" 选 %d", (int)SendMessageA(h, combo ? CB_SETCURSEL : LB_SETCURSEL, 0, 0)); if (combo) texts(h, n, a, w); printf("\n"); fflush(stdout); DestroyWindow(h); free(a); free(w);
    }
}
/* 列表、下拉框、下拉框里面的列表套一层程序自己的过程 */
static void wraps(void)
{
    static const int lengths[] = {5, 1000, 4000}; int b, maker, sub, i;
    for (b = 0; b < 3; b++) for (maker = 0; maker < 2; maker++) for (sub = 0; sub < 2; sub++) for (i = 0; i < 3; i++)
    {
        int n = lengths[i], combo = b > 0; char *a = text_a(n); WCHAR *w = text_w(n); HWND h = make(maker, combo ? "ComboBox" : "ListBox", combo ? CBS_DROPDOWN : LBS_HASSTRINGS), t = h;
        printf("Wrap/%s_%c%c_%d\t", b == 0 ? "list" : b == 1 ? "combo" : "inner", "AW"[maker], "AW"[sub], n); fflush(stdout); where = "加"; if (combo) SendMessageA(h, CB_LIMITTEXT, 0, 0);
        if (b == 2) { COMBOBOXINFO ci; memset(&ci, 0, sizeof ci); ci.cbSize = sizeof ci; GetComboBoxInfo(h, &ci); t = ci.hwndList; }
        wrap(t, sub); SendMessageA(h, combo ? CB_ADDSTRING : LB_ADDSTRING, 0, (LPARAM)a); quiet = b == 2; items(h, combo, n, a, w); quiet = 0;
        if (combo) { where = "选"; seen[0] = 0; printf(" 选 %d", (int)SendMessageA(h, CB_SETCURSEL, 0, 0)); given = NULL; seen[0] = 0; texts(h, n, a, w); }
        printf("\n"); fflush(stdout); DestroyWindow(h); free(a); free(w);
    }
}
static void probe(HWND h)
{
    char a[64]; WCHAR u[64]; int n, i; where = "取字"; memset(a, 0, sizeof a); memset(u, 0, sizeof u);
    SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"one\xe9"); n = (int)SendMessageW(h, WM_GETTEXT, 30, (LPARAM)u); printf(" %d", n); for (i = 0; i < 12 && u[i]; i++) printf(" %x", u[i]);
    SendMessageW(h, WM_SETTEXT, 0, (LPARAM)L"th\xe9"); n = (int)SendMessageA(h, WM_GETTEXT, 30, (LPARAM)a); printf(" / %d", n); for (i = 0; i < 12 && a[i]; i++) printf(" %x", (BYTE)a[i]);
}
/* 换过程：建、装、拆各用哪一版。拿回来的过程也分两种问法 */
static void mixed(void)
{
    static const char *n[] = {"Button", "Static", "Edit", "ListBox", "ComboBox", "ScrollBar"}; int c, i;
    for (c = 0; c < 6; c++) for (i = 0; i < 16; i++)
    {
        int maker = i & 1, in = i >> 1 & 1, out = i >> 2 & 1, how = i >> 3 & 1; HWND h = make(maker, n[c], 0); LONG_PTR old, was; where = "换过程";
        was = in ? GetWindowLongPtrW(h, GWLP_WNDPROC) : GetWindowLongPtrA(h, GWLP_WNDPROC); if (in) next_w = (WNDPROC)was; else next_a = (WNDPROC)was; old = put(h, (LONG_PTR)(in ? sub_w : sub_a), in);
        int on = IsWindowUnicode(h); char title[40]; sprintf(title, "Mixed/%s_%c%c%c%s", n[c], "AW"[maker], "AW"[in], "AW"[out], how ? "_get" : "");
        printf("%s\t装着", title); probe(h); put(h, how ? was : old, out); printf(" ; 拆了"); probe(h); printf("\nKind/%s\t装着 %d 拆了 %d\n", title, on, IsWindowUnicode(h)); fflush(stdout); DestroyWindow(h);
    }
}
/* 换自带类的过程（GCLP_WNDPROC）：换、换回去各用哪一版，换着、换回去以后各建一扇窗口 */
static void class_mixed(void)
{
    static const char *n[] = {"Button", "Static", "Edit", "ListBox"}; int c, i;
    for (c = 0; c < 4; c++) for (i = 0; i < 8; i++)
    {
        int maker = i & 1, in = i >> 1 & 1, out = i >> 2 & 1; HWND h = make(0, n[c], 0), k; int on; LONG_PTR clean = GetClassLongPtrA(h, GCLP_WNDPROC), was; where = "换类的过程";
        was = in ? GetClassLongPtrW(h, GCLP_WNDPROC) : clean; if (in) next_w = (WNDPROC)was; else next_a = (WNDPROC)was;
        if (in) SetClassLongPtrW(h, GCLP_WNDPROC, (LONG_PTR)sub_w); else SetClassLongPtrA(h, GCLP_WNDPROC, (LONG_PTR)sub_a);
        printf("ClassMixed/%s_%c%c%c\t", n[c], "AW"[maker], "AW"[in], "AW"[out]); k = make(maker, n[c], 0); on = IsWindowUnicode(k); printf("换着"); probe(k); DestroyWindow(k);
        if (out) SetClassLongPtrW(h, GCLP_WNDPROC, was); else SetClassLongPtrA(h, GCLP_WNDPROC, was);
        k = make(maker, n[c], 0); printf(" ; 换回"); probe(k); printf("\nKind/ClassMixed/%s_%c%c%c\t换着 %d 换回 %d\n", n[c], "AW"[maker], "AW"[in], "AW"[out], on, IsWindowUnicode(k)); fflush(stdout); DestroyWindow(k); SetClassLongPtrA(h, GCLP_WNDPROC, clean); DestroyWindow(h);
    }
}
/* 拆了以后只给 20 字节、20 个字的地方，写到第几个字节；再存取九千个字 */
static void over(void)
{
    static const char *n[] = {"Edit", "Button", "Static"}; int c, i, k; char *a = text_a(9000), *ga = malloc(9010); WCHAR *w = text_w(9000), *gw = malloc(18020);
    for (c = 0; c < 3; c++) for (i = 0; i < 8; i++)
    {
        int maker = i & 1, in = i >> 1 & 1, out = i >> 2 & 1, r, last[2]; HWND h = make(maker, n[c], 0); LONG_PTR old; BYTE b[200]; where = "给得小"; SetWindowTextA(h, "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz");
        old = in ? GetWindowLongPtrW(h, GWLP_WNDPROC) : GetWindowLongPtrA(h, GWLP_WNDPROC); if (in) next_w = (WNDPROC)old; else next_a = (WNDPROC)old; put(h, (LONG_PTR)(in ? sub_w : sub_a), in); put(h, old, out);
        printf("Over/%s_%c%c%c\t", n[c], "AW"[maker], "AW"[in], "AW"[out]);
        for (k = 0; k < 2; k++) { memset(b, 0x77, sizeof b); if (k) GetWindowTextW(h, (WCHAR *)b, 20); else GetWindowTextA(h, (char *)b, 20); for (r = 199; r >= 0 && b[r] == 0x77; r--) {} last[k] = r; }
        printf("写到 %d %d", last[0], last[1]); where = "长字"; SetWindowTextA(h, a); r = GetWindowTextA(h, ga, 9001); printf(" 长 %d %d", r, !strcmp(a, ga)); SetWindowTextW(h, w); r = GetWindowTextW(h, gw, 9001); printf(" %d %d\n", r, !memcmp(w, gw, 18002)); fflush(stdout); DestroyWindow(h);
    }
    free(a); free(w); free(ga); free(gw);
}
/* 缓冲说得比真的大得多 */
static void huge(void)
{
    static const unsigned sizes[] = {1000, 100000}; int maker, sub, i; char *a = calloc(1 << 20, 1); WCHAR *w = calloc(1 << 20, 2);
    for (maker = 0; maker < 2; maker++) for (sub = 0; sub < 3; sub++) for (i = 0; i < 2; i++)
    {
        HWND h = make(maker, "Edit", 0); int ra, rw; if (sub) wrap(h, sub - 1); SetWindowTextA(h, "hello"); where = "大缓冲"; printf("Huge/%c%s_%x\t", "AW"[maker], sub ? sub == 1 ? "_A" : "_W" : "", sizes[i]); fflush(stdout);
        ra = (int)SendMessageA(h, WM_GETTEXT, sizes[i], (LPARAM)a); rw = (int)SendMessageW(h, WM_GETTEXT, sizes[i], (LPARAM)w); printf("%d %s %d %d\n", ra, a, rw, !wcscmp(w, L"hello")); fflush(stdout); a[0] = 0; w[0] = 0; DestroyWindow(h);
    }
    free(a); free(w);
}
/* EM_GETLINE 给的地方有大有小（文档「EM_GETLINE」：头一个 WORD 写能放几个字），答几个、对不对 */
static void lines(void)
{
    static const int rooms[] = {0, 1, 2}; int made, asked, i, k, n;
    for (made = 0; made < 2; made++) for (asked = 0; asked < 2; asked++) for (i = 0; i < 3; i++)
    {
        HWND h = make(made, "Edit", 0); char a[80]; WCHAR w[40]; int right = 1, room = rooms[i];
        SetWindowTextW(h, L"a\x00e9\x00f6xyz!"); memset(a, 0x55, sizeof a); memset(w, 0x55, sizeof w); *(WORD *)a = room; *(WORD *)w = room;
        n = (int)(asked ? SendMessageW(h, EM_GETLINE, 0, (LPARAM)w) : SendMessageA(h, EM_GETLINE, 0, (LPARAM)a));
        for (k = 0; k < n && k < 7; k++) right &= asked ? w[k] == L"a\x00e9\x00f6xyz!"[k] : a[k] == "a\xe9\xf6xyz!"[k];
        printf("Line/%c_%c_%d\t%d 对 %d\n", made ? 'W' : 'A', asked ? 'W' : 'A', room, n, n > 0 ? right : 1); fflush(stdout); DestroyWindow(h);
    }
}
int main(void)
{
    me = GetModuleHandleW(NULL); AddVectoredExceptionHandler(1, crashed); SetConsoleOutputCP(CP_UTF8); setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    host = CreateWindowExA(0, "Static", "", WS_POPUP, 10, 10, 600, 500, NULL, NULL, me, NULL);
    mixed(); over(); longs(); huge(); wraps(); class_mixed(); lines(); printf("END/\tok\n"); fflush(stdout); DestroyWindow(host); return 0;
}
