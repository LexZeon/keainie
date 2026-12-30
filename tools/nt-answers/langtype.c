// SPDX-License-Identifier: MIT
/* 库：-lgdi32 -ladvapi32
 * 每种语言的系统上，A 版、W 版的程序打本国字、存、取、撤销，字对不对（文档「WM_CHAR」：A 版的 wParam 是代码页里的字；「Code Pages」）。
 * 不带参数、系统是英语的（CI 上的真 Windows）：每种语言把自己拷一份，旁边放一份清单（文档「Application manifests」的 activeCodePage，
 * Windows 11 起可以写语言名），装上那种语言的键盘布局，开起来答。系统本来就是那种语言的（底座照 KEAINIE_BASE_LANG）：直接答那一种。
 * own_* 是程序自己的窗口收到的 WM_CHAR，照字写出来。wrap_*、dialog_AA_* 这些是编辑框套着一层只往下传的子类，字一路上来回换。
 * 别的只答对不对（和存进去的一样、撤销完还原），错的写出来。
 * 答案 answers.tsv：own_*、法语的全部是真 Windows 2025 答的，两种位数一样；别的语言的存、取、对话框问不到（控件的字照整台机器的代码页换，
 * 清单改不了，要重开机），照文档该是存什么取什么、打什么有什么，填的是法语那几行的「对」。底座上照 small.txt 一种语言跑一遍（lang=）。
 * 知道不一样的：中、日、韩的 own_A 五行，真 Windows 一条 WM_CHAR 里放两个字节，底座分成两条；own_W_sendA、own_W_postA_loopA，
 * 一个字节一条地发给 W 版的窗口，真 Windows 每条各答一个问号，底座拼回那个字。
 * list_*、half_*、rich_*、title_* 几行：直接叫 GetWindowLongPtrA 答的地址的列表，打一个本国字选中哪一项；一个本国字放在 WM_CHARTOITEM 这些消息里发给 A 版的过程（先把栈涂脏），
 * 双字节的两个字节放在一条里，头一个字节在低位（真 Windows 十三种语言都是这样；装着美式键盘、只换了代码页的中文进程里是问号）；RichEdit20A、RICHEDIT 里有本国字，W 版问长度、取字；本国字打头的标题，中间隔一层 A 版的子类。A 版的字头一个字节是 0xff（俄语的 я）时真 Windows 一律当资源号，
 * 标题空掉：CreateWindowExA 给的照它（title_A_1），CreateWindowExW 给的、中间隔一层 A 版的不学它丢（title_W_1）。
 * tail_* 几行：A 版的字尾巴是本国字的头一个字节，双字节的语言里是半个字（西文的老程序在中文系统上写 café 就是这样），换成 W 版的是几个字、后面有没有多出来。问的那台真 Windows 系统代码页是
 * 1252，别的语言的进程里 user32 有几条路照 1252 换，换出来的那个字不算数；几个字、到哪为止照它答的，字照同一台上 MultiByteToWideChar 给的（问号，日文是中点）填。
 * --titles：在系统代码页本来就是 936、950、932、949 的机器上只跑 tail_*，再把两个完整的字逐字节截短建窗。补丁 0525，补问实际的替代字符，不换布局。
 * 打的字真 Windows 照键盘布局的语言换；底座只有美式一种布局，照系统的代码页换（补丁 0034）。
 * 中、日、韩的 mask_*_A：0x95 在那些代码页里只是半个字，真 Windows 装着美式键盘时是圆点，装着那种语言的键盘时是问号；底座报的是美式，是圆点。
 * 一行：语言/题\t答 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* 语言名、语言号、代码页、键盘布局、几个本国字 */
static const struct { const char *name; WORD id; UINT page; const char *layout; WCHAR text[5]; } langs[] = {
    {"fr-FR", 0x040c, 1252, "0000040C", {0x00e9, 0x00e7, 0x0153, 0x20ac}}, {"ru-RU", 0x0419, 1251, "00000419", {0x0416, 0x044f, 0x0451, 0x2116}}, {"el-GR", 0x0408, 1253, "00000408", {0x03b1, 0x03a9, 0x03ce, 0x0390}},
    {"pl-PL", 0x0415, 1250, "00000415", {0x0142, 0x0104, 0x017c, 0x00f3}}, {"tr-TR", 0x041f, 1254, "0000041F", {0x0131, 0x0130, 0x011f, 0x015e}},
    {"th-TH", 0x041e, 874, "0000041E", {0x0e01, 0x0e33, 0x0e49, 0x0e3f}}, {"ar-SA", 0x0401, 1256, "00000401", {0x0628, 0x0644, 0x0627, 0x064b}},
    {"he-IL", 0x040d, 1255, "0000040D", {0x05d0, 0x05e9, 0x05ea, 0x05b8}}, {"vi-VN", 0x042a, 1258, "0000042A", {0x01a1, 0x0111, 0x0103, 0x0301}},
    {"zh-CN", 0x0804, 936, "00000804", {0x4e2d, 0x6587, 0x3002, 0x20ac}}, {"zh-TW", 0x0404, 950, "00000404", {0x4e2d, 0x9ad4, 0x3002, 0x7063}},
    {"ja-JP", 0x0411, 932, "00000411", {0x3042, 0x6f22, 0xff71, 0x8868}}, {"ko-KR", 0x0412, 949, "00000412", {0xac00, 0xd55c, 0xb098, 0x3131}}};
#define LANGS ((int)(sizeof langs / sizeof *langs))

static const char *lang;
static const WCHAR *native;
static HWND host;
static HINSTANCE me;
static char log_[300];
static const char *take(void) { static char t[300]; strcpy(t, log_); log_[0] = 0; return t; }
static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_CHAR && strlen(log_) < 280) sprintf(log_ + strlen(log_), "%lx ", (long)w); return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_CHAR && strlen(log_) < 280) sprintf(log_ + strlen(log_), "%lx ", (long)w); return DefWindowProcW(h, m, w, l); }
static void bytes(const char *a) { int i; printf(" "); for (i = 0; i < 30 && a[i]; i++) printf("%02x", (BYTE)a[i]); if (!i) printf("空"); }
static void words(const WCHAR *w) { int i; for (i = 0; i < 20 && w[i]; i++) printf(" %04x", w[i]); if (!i) printf(" 空"); }
static HWND make(int wide, const char *cls, DWORD style)
{
    WCHAR c[40]; int i; for (i = 0; (c[i] = (BYTE)cls[i]); i++) {}
    return wide ? CreateWindowExW(0, c, L"", WS_CHILD | style, 0, 0, 200, 100, host, NULL, me, NULL) : CreateWindowExA(0, cls, "", WS_CHILD | style, 0, 0, 200, 100, host, NULL, me, NULL);
}
static void pump(int wide) { MSG m; if (wide) while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); else while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
static char want_a[64];     /* 本国字换成代码页的字节 */
/* 窗口的字，两版各取一遍，和 w 一样的答「对」 */
static void same(HWND h, const WCHAR *w)
{
    char a[64], b[64]; WCHAR u[64]; int na, nw; memset(a, 0, sizeof a); memset(u, 0, sizeof u); WideCharToMultiByte(CP_ACP, 0, w, -1, b, 60, NULL, NULL);
    na = GetWindowTextA(h, a, 60); nw = GetWindowTextW(h, u, 60);
    if (!strcmp(a, b) && !lstrcmpW(u, w) && !memcmp(u, w, 2 * lstrlenW(w)) && na == (int)strlen(b) && nw == lstrlenW(w)) printf("对"); else { printf("错"); bytes(a); printf(" /"); words(u); printf(" %d %d", na, nw); }
}
/* 打一个字：0 发 W 版、1 按字节发 A 版、2 投 W 版 A 版循环、3 投 W 版 W 版循环、4 按字节投 A 版 A 版循环、5 发 WM_IME_CHAR、6 双字节并成一条发 A 版 */
static void type(HWND h, int how, WCHAR c)
{
    char b[8] = {0}; int i, n = WideCharToMultiByte(CP_ACP, 0, &c, 1, b, 8, NULL, NULL);
    switch (how)
    {
    case 0: SendMessageW(h, WM_CHAR, c, 1); break;
    case 1: for (i = 0; i < n; i++) SendMessageA(h, WM_CHAR, (BYTE)b[i], 1); break;
    case 2: PostMessageW(h, WM_CHAR, c, 1); pump(0); break;
    case 3: PostMessageW(h, WM_CHAR, c, 1); pump(1); break;
    case 4: for (i = 0; i < n; i++) PostMessageA(h, WM_CHAR, (BYTE)b[i], 1); pump(0); break;
    case 5: SendMessageW(h, WM_IME_CHAR, c, 1); pump(0); break;
    default: SendMessageA(h, WM_CHAR, (BYTE)b[0] | (n > 1 ? (BYTE)b[1] << 8 : 0), 1); break;
    }
}
static const char *ways[] = {"sendW", "sendA", "postW_loopA", "postW_loopW", "postA_loopA", "ime", "sendA_both"};
static void typing(void)
{
    int maker, how, i; WCHAR all[8]; lstrcpyW(all, native); lstrcatW(all, L"z");
    for (maker = 0; maker < 2; maker++) for (how = 0; how < 7; how++)
    {
        HWND h = make(maker, "Edit", ES_AUTOHSCROLL); printf("%s/type_%c_%s\t", lang, "AW"[maker], ways[how]);
        for (i = 0; native[i]; i++) type(h, how, native[i]);
        type(h, how, 'z'); same(h, all); SendMessageA(h, EM_UNDO, 0, 0); printf(" 撤销"); same(h, L""); SendMessageW(h, EM_UNDO, 0, 0); printf(" 再撤销"); same(h, all); printf("\n"); fflush(stdout); DestroyWindow(h);
    }
}
/* 编辑框套着子类打字：建、套各用哪一版；子类只往下传（文档「CallWindowProcW」） */
static WNDPROC below;
static LRESULT CALLBACK pass_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(below, h, m, w, l); }
static LRESULT CALLBACK pass_w(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW(below, h, m, w, l); }
static void wrap(HWND h, int wide) { below = (WNDPROC)(wide ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)pass_w) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)pass_a)); }
static void wrapped(void)
{
    int maker, wide, how, i; WCHAR all[8]; lstrcpyW(all, native); lstrcatW(all, L"z");
    for (maker = 0; maker < 2; maker++) for (wide = 0; wide < 2; wide++) for (how = 0; how < 7; how++)
    {
        HWND h = make(maker, "Edit", ES_AUTOHSCROLL); wrap(h, wide); printf("%s/wrap_%c%c_%s\t", lang, "AW"[maker], "AW"[wide], ways[how]);
        for (i = 0; native[i]; i++) type(h, how, native[i]);
        type(h, how, 'z'); same(h, all); printf("\n"); fflush(stdout); DestroyWindow(h);
    }
}
/* 密码框用什么遮（文档「EM_SETPASSWORDCHAR」）：A 版给 0x95（单字节的代码页里都是圆点），W 版给那种语言有的圆点；套着 A、W 版的子类各一遍。
 * 取回来的不换字：A 版建的，真 Windows 答 0x95 */
static void masks(void)
{
    int maker, sub, wide; WCHAR dot = (int)strlen(want_a) == lstrlenW(native) ? 0x2022 : 0x25cf;
    for (maker = 0; maker < 2; maker++) for (sub = 0; sub < 3; sub++) for (wide = 0; wide < 2; wide++)
    {
        HWND h = make(maker, "Edit", ES_PASSWORD); WCHAR got, want = wide ? dot : 0x2022; if (sub) wrap(h, sub - 1);
        if (wide) SendMessageW(h, EM_SETPASSWORDCHAR, dot, 0); else SendMessageA(h, EM_SETPASSWORDCHAR, 0x95, 0);
        got = (WCHAR)SendMessageW(h, EM_GETPASSWORDCHAR, 0, 0); printf("%s/mask_%c%s_%c\t%s", lang, "AW"[maker], sub ? sub > 1 ? "W" : "A" : "", "AW"[wide], got == want || got == 0x95 ? "对" : "错"); if (got != want && got != 0x95) printf(" %04x", got);
        printf("\n"); DestroyWindow(h);
    }
    fflush(stdout);
}
/* 程序自己的窗口收到什么 */
static void own(void)
{
    int wide, how; WNDCLASSA a; WNDCLASSW w; HWND h[2];
    memset(&a, 0, sizeof a); memset(&w, 0, sizeof w); a.lpfnWndProc = proc_a; a.lpszClassName = "OwnA"; w.lpfnWndProc = proc_w; w.lpszClassName = L"OwnW"; a.hInstance = w.hInstance = me; RegisterClassA(&a); RegisterClassW(&w);
    h[0] = make(0, "OwnA", 0); h[1] = make(1, "OwnW", 0); type(h[0], 0, native[0]); take();
    for (wide = 0; wide < 2; wide++) for (how = 0; how < 7; how++) { int i; printf("%s/own_%c_%s\t", lang, "AW"[wide], ways[how]); for (i = 0; native[i]; i++) type(h[wide], how, native[i]); printf("%s\n", take()); }
    fflush(stdout); DestroyWindow(h[0]); DestroyWindow(h[1]);
}
/* 存、取、插进去、撤销 */
static void storing(void)
{
    static const char *n[] = {"Edit", "Static", "Button", "ListBox", "ComboBox"}; int c, maker, wide, i, single = (int)strlen(want_a) == lstrlenW(native); WCHAR put[12];
    lstrcpynW(put, native, 2); lstrcatW(put, native); lstrcatW(put, native + 3);
    for (c = 0; c < 5; c++) for (maker = 0; maker < 2; maker++) for (wide = 0; wide < 2; wide++)
    {
        HWND h = make(maker, n[c], 0); printf("%s/text_%s_%c%c\t", lang, n[c], "AW"[maker], "AW"[wide]); if (wide) SetWindowTextW(h, native); else SetWindowTextA(h, want_a); same(h, native); printf(" 长 %d", GetWindowTextLengthA(h) == (int)strlen(want_a));
        if (!c && single) /* 双字节的代码页，选中的位置照字节还是照字，两版不一样 */
        {
            SendMessageW(h, EM_SETSEL, 1, 3); if (wide) SendMessageW(h, EM_REPLACESEL, TRUE, (LPARAM)native); else SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM)want_a);
            printf(" 换"); same(h, put); SendMessageA(h, EM_UNDO, 0, 0); printf(" 撤销"); same(h, native);
        }
        printf("\n"); DestroyWindow(h);
    }
    for (c = 0; c < 2; c++) for (maker = 0; maker < 2; maker++) for (wide = 0; wide < 2; wide++)
    {
        HWND h = make(maker, n[3 + c], c ? CBS_DROPDOWN : LBS_HASSTRINGS); char ga[64]; WCHAR gw[64]; UINT add = c ? CB_ADDSTRING : LB_ADDSTRING, get = c ? CB_GETLBTEXT : LB_GETTEXT, find = c ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT;
        printf("%s/item_%s_%c%c\t", lang, n[3 + c], "AW"[maker], "AW"[wide]); if (wide) SendMessageW(h, add, 0, (LPARAM)native); else SendMessageA(h, add, 0, (LPARAM)want_a); memset(ga, 0, sizeof ga); memset(gw, 0, sizeof gw);
        i = (int)SendMessageA(h, get, 0, (LPARAM)ga); if (i == (int)strlen(want_a) && !strcmp(ga, want_a)) printf("A 对"); else { printf("A 错 %d", i); bytes(ga); }
        i = (int)SendMessageW(h, get, 0, (LPARAM)gw); if (i == lstrlenW(native) && !memcmp(gw, native, 2 * i)) printf(" W 对"); else { printf(" W 错 %d", i); words(gw); }
        printf(" 找 %d %d", (int)SendMessageA(h, find, -1, (LPARAM)want_a), (int)SendMessageW(h, find, -1, (LPARAM)native)); if (c) { SendMessageA(h, CB_SETCURSEL, 0, 0); printf(" 选"); same(h, native); }
        printf("\n"); DestroyWindow(h);
    }
    fflush(stdout);
}
/* A 版、W 版的模态对话框：里面的编辑框打字，取字。how：0 投进队列、1 发、2 SendInput 送字（文档「KEYBDINPUT」的 KEYEVENTF_UNICODE） */
static int dialog_wide, dialog_how, dialog_wrap, waited;    /* dialog_wrap：编辑框套着 1 A 版、2 W 版的子类 */
static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM w, LPARAM l)
{
    HWND e = GetDlgItem(h, 10); int i;
    (void)l;
    if (m == WM_INITDIALOG)
    {
        SetFocus(e); waited = 0; if (dialog_wrap) wrap(e, dialog_wrap - 1); if (dialog_how < 2) for (i = 0; native[i]; i++) { if (dialog_how) SendMessageW(e, WM_CHAR, native[i], 1); else PostMessageW(e, WM_CHAR, native[i], 1); }
        SetTimer(h, dialog_how < 2 ? 2 : 1, 20, NULL); return FALSE;
    }
    if (m == WM_TIMER && w == 1)
    {
        INPUT in[8]; KillTimer(h, 1); memset(in, 0, sizeof in); SetForegroundWindow(h); SetFocus(e);
        for (i = 0; i < 8; i++) { in[i].type = INPUT_KEYBOARD; in[i].ki.wScan = native[i / 2]; in[i].ki.dwFlags = KEYEVENTF_UNICODE | (i & 1 ? KEYEVENTF_KEYUP : 0); }
        SendInput(8, in, sizeof *in); SetTimer(h, 2, 20, NULL);
    }
    if (m == WM_TIMER && w == 2 && (GetWindowTextLengthW(e) >= 4 || ++waited > 100)) { KillTimer(h, 2); same(e, native); EndDialog(h, 1); }
    return FALSE;
}
static void dialogs(void)
{
    static WORD t[64]; WORD *p = t; *(DWORD *)p = WS_POPUP | WS_VISIBLE | DS_MODALFRAME; p += 4; *p++ = 1; *p++ = 0; *p++ = 0; *p++ = 100; *p++ = 50; *p++ = 0; *p++ = 0; *p++ = 0; if ((p - t) & 1) p++;
    *(DWORD *)p = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL; p += 4; *p++ = 2; *p++ = 2; *p++ = 60; *p++ = 12; *p++ = 10; *p++ = 0xffff; *p++ = 0x81; *p++ = 0; *p++ = 0;
    for (dialog_wrap = 0; dialog_wrap < 3; dialog_wrap++) for (dialog_wide = 0; dialog_wide < 2; dialog_wide++) for (dialog_how = 0; dialog_how < 3; dialog_how++)
    {
        printf("%s/dialog_%c%s_%s\t", lang, "AW"[dialog_wide], dialog_wrap ? dialog_wrap > 1 ? "W" : "A" : "", dialog_how == 2 ? "input" : dialog_how ? "send" : "post"); fflush(stdout);
        if (dialog_wide) DialogBoxIndirectParamW(me, (void *)t, NULL, dialog, 0); else DialogBoxIndirectParamA(me, (void *)t, NULL, dialog, 0);
        printf("\n"); fflush(stdout);
    }
}
/* 直接叫老过程的列表：aaa、?bb、本国字三项，打本国字的头一个字，该选中第 2 项 */
static LRESULT CALLBACK straight(HWND h, UINT m, WPARAM w, LPARAM l) { return below(h, m, w, l); }
static void lists(void)
{
    int direct, how; WCHAR z[2] = {native[0]};
    for (direct = 0; direct < 2; direct++) for (how = 0; how < 5; how++)
    {
        HWND h = make(0, "ListBox", LBS_HASSTRINGS); SendMessageA(h, LB_ADDSTRING, 0, (LPARAM)"aaa"); SendMessageA(h, LB_ADDSTRING, 0, (LPARAM)"?bb"); SendMessageW(h, LB_ADDSTRING, 0, (LPARAM)native); SendMessageA(h, LB_SETCURSEL, 0, 0);
        if (direct) { below = (WNDPROC)GetWindowLongPtrA(h, GWLP_WNDPROC); SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)straight); } else wrap(h, 0);
        type(h, how, z[0]); printf("%s/list_%s_%s\t%d\n", lang, direct ? "direct" : "call", ways[how], (int)SendMessageA(h, LB_GETCURSEL, 0, 0)); DestroyWindow(h);
    }
    fflush(stdout);
}
/* 一个字放在 wParam 里的另外几条消息；发以前把栈涂脏 */
static int half_got;
static LRESULT CALLBACK half_a(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_CHARTOITEM || m == WM_MENUCHAR || m == WM_SYSCHAR || m == WM_DEADCHAR || m == WM_SYSDEADCHAR) { half_got = LOWORD(w); return 0; } return DefWindowProcA(h, m, w, l); }
static __attribute__((noinline)) int dirty(int c) { volatile char big[6000]; int i, n = 0; for (i = 0; i < 6000; i++) big[i] = (char)c; for (i = 0; i < 6000; i++) n += big[i]; return n; }
static void halves(void)
{
    static const UINT all[] = {WM_CHARTOITEM, WM_MENUCHAR, WM_SYSCHAR, WM_DEADCHAR, WM_SYSDEADCHAR}; static const char *names[] = {"chartoitem", "menuchar", "syschar", "deadchar", "sysdeadchar"}; int i, k; HWND h; WNDCLASSA a; memset(&a, 0, sizeof a); a.lpfnWndProc = half_a; a.lpszClassName = "HalfA"; a.hInstance = me; RegisterClassA(&a); h = make(0, "HalfA", 0);
    for (i = 0; i < 5; i++)
    {
        printf("%s/half_%s\t", lang, names[i]);
        for (k = 0; native[k]; k++) { char b[8] = {0}; int n = WideCharToMultiByte(CP_ACP, 0, native + k, 1, b, 8, NULL, NULL), want = n > 1 ? MAKEWORD(b[0], b[1]) : (BYTE)b[0]; dirty(0x41 + k); half_got = -1; SendMessageW(h, all[i], native[k], 0); if (half_got == want) printf("对"); else printf("错 %x ", half_got); }
        printf("\n");
    }
    fflush(stdout); DestroyWindow(h);
}
static void riches(void)
{
    static const char *c[] = {"RichEdit20A", "RICHEDIT", "RichEdit20W"}; int i, k, j; LoadLibraryA("riched20.dll"); LoadLibraryA("riched32.dll");
    for (i = 0; i < 3; i++) for (k = 0; k < 3; k++)
    {
        static WCHAR put[800], got[1600]; HWND h = make(1, c[i], ES_MULTILINE | ES_AUTOVSCROLL); int n, r; put[0] = 0; if (k == 0) lstrcpyW(put, L"hello "); if (k == 2) { for (j = 0; j < 700; j++) put[j] = 'a' + j % 26; put[j] = 0; put[300] = native[0]; } else lstrcatW(put, native);
        SetWindowTextW(h, put); n = GetWindowTextLengthW(h); memset(got, 0, sizeof got); r = GetWindowTextW(h, got, n + 1); printf("%s/rich_%s_%d\t长 %s 照长度取", lang, c[i], k, n == lstrlenW(put) ? "对" : "错"); if (n != lstrlenW(put)) printf(" %d", n);
        printf("%s", r == lstrlenW(put) && !lstrcmpW(got, put) ? "对" : "错"); memset(got, 0, sizeof got); r = GetWindowTextW(h, got, 1500); printf(" 多给地方%s\n", r == lstrlenW(put) && !lstrcmpW(got, put) ? "对" : "错"); DestroyWindow(h);
    }
    fflush(stdout);
}
/* 建窗口的半路套一层 A 版的子类，每个本国字各打头一回 */
static LRESULT CALLBACK halfway(int c, WPARAM w, LPARAM l) { if (c == HCBT_CREATEWND) wrap((HWND)w, 0); return CallNextHookEx(NULL, c, w, l); }
static void titles(void)
{
    int k, maker; HHOOK hook = SetWindowsHookExA(WH_CBT, halfway, NULL, GetCurrentThreadId()); char a[20];
    for (maker = 0; maker < 2; maker++) for (k = 0; k < 4; k++) { HWND h; WCHAR t[4] = {native[k], 'a', 'b'}; WideCharToMultiByte(CP_ACP, 0, t, -1, a, 20, NULL, NULL); h = maker ? CreateWindowExW(0, L"Static", t, WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL) : CreateWindowExA(0, "Static", a, WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL); printf("%s/title_%c_%d\t", lang, "AW"[maker], k); same(h, t); printf("\n"); DestroyWindow(h); }
    fflush(stdout); UnhookWindowsHookEx(hook);
}
/* 字尾是本国字的头一个字节：双字节的语言里是半个字（西文的老程序在中文系统上写 café 就是这样），A 版的字换成 W 版的以后是什么、后面有没有多出来 */
static WCHAR tail_got[64]; static char tail_a[8];
static void tail_keep(const WCHAR *w) { lstrcpynW(tail_got, w, 20); }
static LRESULT CALLBACK tail_w(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_SETTEXT || m == LB_ADDSTRING || m == EM_REPLACESEL) { tail_keep((WCHAR *)l); return 1; }
    if (m == WM_NCCREATE) { tail_keep(((CREATESTRUCTW *)l)->lpszName); return 1; }
    return DefWindowProcW(h, m, w, l);
}
static LRESULT CALLBACK tail_p(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_GETTEXT || m == LB_GETTEXT) { strcpy((char *)l, tail_a); return (LRESULT)strlen(tail_a); }
    if (m == WM_GETTEXTLENGTH || m == LB_GETTEXTLEN) return (LRESULT)strlen(tail_a);
    return DefWindowProcA(h, m, w, l);
}
static void tail_row(const char *what, int n) { printf("%s/tail_%s\t%d", lang, what, n); words(tail_got); printf("\n"); fflush(stdout); memset(tail_got, 0, sizeof tail_got); }
static void tails(void)
{
    static const char *c[] = {"Edit", "Static", "Button"}; WNDCLASSA a = {0}; WNDCLASSW w = {0}; HWND h; int i; a.hInstance = w.hInstance = me; a.lpfnWndProc = tail_p; a.lpszClassName = "TailA"; RegisterClassA(&a); w.lpfnWndProc = tail_w; w.lpszClassName = L"TailW"; RegisterClassW(&w);
    strcpy(tail_a, "caf"); tail_a[3] = want_a[0]; tail_a[4] = 0;
    i = MultiByteToWideChar(CP_ACP, 0, tail_a, -1, tail_got, 20); tail_row("convert", i); i = MultiByteToWideChar(CP_ACP, 0, tail_a, 4, tail_got, 20); tail_row("convert_4", i);
    h = CreateWindowExA(0, "TailW", tail_a, WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL); tail_row("create", h != NULL);
    dirty(0x41); SendMessageA(h, WM_SETTEXT, 0, (LPARAM)tail_a); tail_row("settext", 0); dirty(0x41); SendMessageA(h, LB_ADDSTRING, 0, (LPARAM)tail_a); tail_row("addstring", 0); dirty(0x41); SendMessageA(h, EM_REPLACESEL, 0, (LPARAM)tail_a); tail_row("replacesel", 0); DestroyWindow(h);
    for (i = 0; i < 3; i++)
    {
        int n; h = CreateWindowExA(0, c[i], tail_a, WS_CHILD, 0, 0, 90, 90, host, NULL, me, NULL); n = GetWindowTextW(h, tail_got, 20); tail_row(c[i], n); printf("%s/tail_%s_len\t%d %d\n", lang, c[i], GetWindowTextLengthW(h), GetWindowTextLengthA(h));
        dirty(0x41); SetWindowTextA(h, tail_a); n = GetWindowTextW(h, tail_got, 20); tail_row(i ? i > 1 ? "Button_set" : "Static_set" : "Edit_set", n); wrap(h, 0); dirty(0x41); SetWindowTextA(h, tail_a); n = GetWindowTextW(h, tail_got, 20); tail_row(i ? i > 1 ? "Button_sub" : "Static_sub" : "Edit_sub", n); DestroyWindow(h);
    }
    h = make(0, "ListBox", LBS_HASSTRINGS); SendMessageA(h, LB_ADDSTRING, 0, (LPARAM)tail_a); i = (int)SendMessageW(h, LB_GETTEXT, 0, (LPARAM)tail_got); tail_row("ListBox", i); DestroyWindow(h);
    h = CreateWindowExA(0, "TailA", "", WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL); i = (int)SendMessageW(h, WM_GETTEXT, 20, (LPARAM)tail_got); tail_row("gettext", i); i = (int)SendMessageW(h, LB_GETTEXT, 0, (LPARAM)tail_got); tail_row("getitem", i);
    printf("%s/tail_length\t%d %d\n", lang, (int)SendMessageW(h, WM_GETTEXTLENGTH, 0, 0), (int)SendMessageW(h, LB_GETTEXTLEN, 0, 0)); fflush(stdout); DestroyWindow(h);
}
/* 据 tail_create 和微软「MultiByteToWideChar」「WM_NCCREATE」。每次都从头转换，
 * 让出现在字尾的字节既可能是完整字的第二个字节，也可能是下一个字的开头。 */
static int title_prefixes(void)
{
    UINT cp = GetACP();
    char title[5] = {0};
    int i, n;
    for (i = 0; i < LANGS; i++) if (langs[i].page == cp) break;
    if (i == LANGS || WideCharToMultiByte(cp, 0, langs[i].text, 2, title, 4, NULL, NULL) != 4 ||
        !IsDBCSLeadByteEx(cp, (BYTE)title[0]) || !IsDBCSLeadByteEx(cp, (BYTE)title[2]))
    {
        printf("ACP=%u，需双字节代码页\n", cp);
        return 0;
    }
    lang = langs[i].name;
    me = GetModuleHandleW(NULL);
    host = CreateWindowExW(0, L"Static", L"", WS_POPUP, 0, 0, 100, 100, NULL, NULL, me, NULL);
    if (!host) return 1;
    memcpy(want_a, title, sizeof title);
    printf("%s/system\t代码页 %u\n", lang, cp);
    tails();
    for (n = 0; n <= 4; n++)
    {
        HWND h;
        WCHAR converted[6] = {0};
        char part[5] = {0};
        memcpy(part, title, n);
        memset(tail_got, 0, sizeof tail_got);
        i = MultiByteToWideChar(cp, 0, part, -1, converted, 6);
        h = CreateWindowExA(0, "TailW", part, WS_CHILD, 0, 0, 9, 9, host, NULL, me, NULL);
        printf("%s/prefix_%d\t", lang, n);
        bytes(part);
        printf(" convert=%d", i);
        words(converted);
        printf(" create=%d", h != NULL);
        words(tail_got);
        printf("\n");
        if (h) DestroyWindow(h);
    }
    DestroyWindow(host);
    return 0;
}
static int run(int i, int load)
{
    lang = langs[i].name; native = langs[i].text; me = GetModuleHandleW(NULL); if (load) { HKL k = LoadKeyboardLayoutA(langs[i].layout, KLF_ACTIVATE); ActivateKeyboardLayout(k, 0); }
    host = CreateWindowExA(0, "Static", "", WS_POPUP, 10, 10, 600, 500, NULL, NULL, me, NULL);
    WideCharToMultiByte(CP_ACP, 0, native, -1, want_a, 60, NULL, NULL);
    printf("%s/system\t代码页 %d%s\n", lang, GetACP(), GetACP() == langs[i].page ? "" : "（不对）");
    own(); typing(); wrapped(); masks(); storing(); lists(); halves(); riches(); titles(); tails(); dialogs(); printf("%s/end\tok\n", lang); fflush(stdout); DestroyWindow(host); return 0;
}
static void copy(int i)
{
    char self[MAX_PATH], to[MAX_PATH], line[MAX_PATH + 20]; FILE *f; STARTUPINFOA si; PROCESS_INFORMATION pi; DWORD code = 0;
    GetModuleFileNameA(NULL, self, MAX_PATH); sprintf(to, "langtype-%s.exe", langs[i].name); CopyFileA(self, to, FALSE); sprintf(line, "%s.manifest", to); f = fopen(line, "wb"); if (!f) return;
    fprintf(f, "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/></application></compatibility>"
        "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings><activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">%s</activeCodePage></windowsSettings></application></assembly>\n", langs[i].name); fclose(f);
    fflush(stdout); memset(&si, 0, sizeof si); si.cb = sizeof si; sprintf(line, "%s %d", to, i);
    if (!CreateProcessA(to, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("%s/system\t开不了 %lu\n", langs[i].name, GetLastError()); return; }
    WaitForSingleObject(pi.hProcess, 30000); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("%s/system\t退出码 %lx\n", langs[i].name, code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    sprintf(line, "%s.manifest", to); DeleteFileA(line); DeleteFileA(to);
}
int main(int c, char **v)
{
    int i; SetConsoleOutputCP(CP_UTF8); setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    if (c == 2 && !strcmp(v[1], "--titles")) return title_prefixes();
    if (c > 1) return run(atoi(v[1]) % LANGS, 1);
    for (i = 0; i < LANGS; i++) if (langs[i].id == GetSystemDefaultLangID()) return run(i, 0);
    for (i = 0; i < LANGS; i++) copy(i);
    return 0;
}
