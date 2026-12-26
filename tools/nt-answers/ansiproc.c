// SPDX-License-Identifier: MIT
/* 库：-lgdi32
 * 窗口过程的 A 版、W 版：GetClassInfoA/W 答哪一个、GetWindowLongPtrA/W 答哪一个、换过程以后 IsWindowUnicode 答什么、
 * 过程收到的字是哪一种（文档「CallWindowProc」：GetWindowLongPtr、GetClassInfo 答的可能是只给 CallWindowProc 用的句柄）。
 * 照 GetClassInfoA 拿来的过程再做一个类，是老的 A 版程序包装自带控件的常见写法。
 * 一行：组/题\t答；问过程答的是哪一种、IsWindowUnicode 答什么另起一行 Kind/组/题。过程的种类：A、W 是 GetClassInfoA、GetClassInfoW 对系统的类答的，own 是程序自己给的，handle 是句柄，other 都不是 */
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static ULONG_PTR sys_a, sys_w;      /* 正在问的那个系统的类 */
static WNDPROC next_a, next_w, next_a2, next_w2;
static char seen[64];               /* 过程收到的 WM_SETTEXT 是哪一种字 */
static HWND host;
static HINSTANCE me;

static char title[60], kinds[300];
static void row(const char *format, ...) { va_list l; va_start(l, format); vsprintf(title, format, l); va_end(l); kinds[0] = 0; printf("%s\t", title); }
static void end(void) { printf("\n"); if (kinds[0]) printf("Kind/%s\t%s\n", title, kinds); fflush(stdout); }
static int is_handle(ULONG_PTR p) { return (p >> 16) == 0xffff; }
static void saw(const char *who, UINT m, LPARAM l)
{
    if (m == WM_SETTEXT && l) { const BYTE *b = (const BYTE *)l; strcat(seen, who); strcat(seen, b[0] && !b[1] ? "w" : "a"); }
    if (m == WM_CHAR) { strcat(seen, who); strcat(seen, "c"); }
}
/* 自己的过程：叫下一个，A 版、W 版 */
static LRESULT CALLBACK sub_a(HWND h, UINT m, WPARAM w, LPARAM l) { saw("A", m, l); return CallWindowProcA(next_a, h, m, w, l); }
static LRESULT CALLBACK sub_w(HWND h, UINT m, WPARAM w, LPARAM l) { saw("W", m, l); return CallWindowProcW(next_w, h, m, w, l); }
/* 又换一层的 */
static LRESULT CALLBACK sub_a2(HWND h, UINT m, WPARAM w, LPARAM l) { saw("B", m, l); return CallWindowProcA(next_a2, h, m, w, l); }
static LRESULT CALLBACK sub_w2(HWND h, UINT m, WPARAM w, LPARAM l) { saw("X", m, l); return CallWindowProcW(next_w2, h, m, w, l); }
static LRESULT CALLBACK base_a(HWND h, UINT m, WPARAM w, LPARAM l) { saw("a", m, l); return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK base_w(HWND h, UINT m, WPARAM w, LPARAM l) { saw("w", m, l); return DefWindowProcW(h, m, w, l); }

static const char *kind(ULONG_PTR p)
{
    if (!p) return "0";
    if (is_handle(p)) return "handle";
    if (p == sys_a && p == sys_w) return "A=W";
#ifdef _WIN64
    if (p == sys_a) return "A";
    if (p == sys_w) return "W";
#endif
    if (p == (ULONG_PTR)sub_a || p == (ULONG_PTR)sub_w || p == (ULONG_PTR)sub_a2 || p == (ULONG_PTR)sub_w2 || p == (ULONG_PTR)base_a || p == (ULONG_PTR)base_w) return "own";
#ifdef _WIN64
    return "other";
#else
    return "sys"; /* 32 位的真 Windows 上，窗口记的不是 GetClassInfo 答的那个地址（在 ntdll 里），只分得出是系统的 */
#endif
}
/* 不是 ASCII 的打成 ? */
static const char *plain(const WCHAR *w) { static char t[2][40]; static int which; char *o = t[which ^= 1]; int i; for (i = 0; i < 39 && w[i]; i++) o[i] = w[i] >= 32 && w[i] < 127 ? (char)w[i] : '?'; o[i] = 0; return o; }
static void widen(const char *a, WCHAR *w) { while ((*w++ = (BYTE)*a++)) {} }
static void ask_class(HINSTANCE from, const char *name)
{
    WNDCLASSA a; WNDCLASSW w; WCHAR u[40]; widen(name, u); memset(&a, 0, sizeof a); memset(&w, 0, sizeof w);
    sys_a = GetClassInfoA(from, name, &a) ? (ULONG_PTR)a.lpfnWndProc : 0; sys_w = GetClassInfoW(from, u, &w) ? (ULONG_PTR)w.lpfnWndProc : 0;
}
static HWND make(int wide, const char *cls, const char *text, DWORD style)
{
    WCHAR c[40], t[40]; if (!wide) return CreateWindowExA(0, cls, text, WS_CHILD | style, 5, 5, 200, 30, host, NULL, me, NULL);
    widen(cls, c); widen(text, t); return CreateWindowExW(0, c, t, WS_CHILD | style, 5, 5, 200, 30, host, NULL, me, NULL);
}
/* 发一次 A 版、一次 W 版的 WM_SETTEXT，过程各收到哪一种；最后存下的字 */
static void texts(HWND h)
{
    WCHAR u[40]; char a[40]; int na, nw; seen[0] = 0;
    SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"one"); strcat(seen, "/"); SendMessageW(h, WM_SETTEXT, 0, (LPARAM)L"three");
    printf(" 收到 %s", seen); memset(a, 0, sizeof a); memset(u, 0, sizeof u);
    na = (int)SendMessageA(h, WM_GETTEXT, 30, (LPARAM)a); nw = (int)SendMessageW(h, WM_GETTEXT, 30, (LPARAM)u); u[30] = 0; a[30] = 0;
    { WCHAR wa[40]; widen(a, wa); printf(" 字 %d %s %d %s", na, plain(wa), nw, plain(u)); }
}
static void longs(HWND h) { sprintf(kinds + strlen(kinds), " %s %s %d", kind(GetWindowLongPtrA(h, GWLP_WNDPROC)), kind(GetWindowLongPtrW(h, GWLP_WNDPROC)), IsWindowUnicode(h)); }

static void classes(void)
{
    static const char *n[] = {"Edit", "Static", "Button", "ListBox", "ComboBox", "ScrollBar", "ComboLBox", "MDIClient", "#32770"}; int i, wide;
    for (i = 0; i < 9; i++)
    {
        ask_class(NULL, n[i]); printf("Class/%s\tA%sW A %s W %s\n", n[i], sys_a == sys_w ? "==" : "!=", is_handle(sys_a) ? "handle" : "proc", is_handle(sys_w) ? "handle" : "proc");
        if (!strcmp(n[i], "MDIClient")) continue;
        for (wide = 0; wide < 2; wide++) { HWND h = make(wide, n[i], "x", 0); row("Class/%s_made_%c", n[i], wide ? 'W' : 'A'); printf("%s", h ? "有" : "没有"); if (h) longs(h); end(); if (h) DestroyWindow(h); }
        fflush(stdout);
    }
}
static void own_classes(void)
{
    WNDCLASSA a; WNDCLASSW w; int i; memset(&a, 0, sizeof a); memset(&w, 0, sizeof w);
    a.lpfnWndProc = base_a; a.hInstance = me; a.lpszClassName = "OwnA"; RegisterClassA(&a); w.lpfnWndProc = base_w; w.hInstance = me; w.lpszClassName = L"OwnW"; RegisterClassW(&w);
    for (i = 0; i < 4; i++)
    {
        const char *name = i & 1 ? "OwnW" : "OwnA"; HWND h; ULONG_PTR pa, pw; ask_class(me, name); pa = sys_a; pw = sys_w; sys_a = sys_w = 0;
        row("Own/%s_by_%c", name, i & 2 ? 'W' : 'A'); printf("类 %s %s", kind(pa), kind(pw)); h = make(i >> 1, name, "x", 0); longs(h); texts(h); end(); DestroyWindow(h);
    }
    fflush(stdout);
}
/* 换一次、两次过程：谁建的窗口、头一回用哪一版换、第二回用哪一版换 */
static void subs(const char *cls, int maker, int first, int second)
{
    HWND h; ULONG_PTR old1, old2 = 0; ask_class(NULL, cls); if (!sys_a) { ask_class(me, cls); sys_a = sys_w = 0; }
    h = make(maker, cls, "hello", 0); row("Sub/%s_%c%c%c", cls, "AW"[maker], "AW"[first], second < 0 ? '-' : "AW"[second]);
    old1 = first ? GetWindowLongPtrW(h, GWLP_WNDPROC) : GetWindowLongPtrA(h, GWLP_WNDPROC); if (first) next_w = (WNDPROC)old1; else next_a = (WNDPROC)old1;
    old1 = first ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)sub_w) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)sub_a);
    sprintf(kinds, "原来 %s", kind(old1)); longs(h); texts(h);
    if (second >= 0)
    {
        old2 = second ? GetWindowLongPtrW(h, GWLP_WNDPROC) : GetWindowLongPtrA(h, GWLP_WNDPROC); if (second) next_w2 = (WNDPROC)old2; else next_a2 = (WNDPROC)old2;
        old2 = second ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)sub_w2) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)sub_a2);
        sprintf(kinds + strlen(kinds), " ; 又 %s", kind(old2)); printf(" ; 又"); longs(h); texts(h);
        if (second) SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)old2); else SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)old2);
        printf(" ; 退一层"); longs(h); texts(h);
    }
    if (first) SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)old1); else SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)old1);
    printf(" ; 退回"); longs(h); texts(h); end(); DestroyWindow(h);
}
/* 拿这一版问来的过程（或者包一层自己的），照这一版、那一版登记，再建；bits：1 问 W、2 登记 W、4 包一层、8 建 W */
static void super(const char *cls, HINSTANCE from, int bits)
{
    WNDCLASSA a; WNDCLASSW w; WCHAR u[40], uname[40]; char name[40]; HWND h; ULONG_PTR p; int ok, i; WCHAR t[40];
    if ((bits & 3) == 1 && strcmp(cls, "OwnA")) return; /* 同上 */
    if ((bits & 7) == 0 && !strcmp(cls, "OwnW")) return; /* 登记时句柄只拿地址，也同上 */
    widen(cls, u); sprintf(name, "S%s%d", cls, bits); widen(name, uname); ask_class(from, cls); memset(&a, 0, sizeof a); memset(&w, 0, sizeof w); GetClassInfoA(from, cls, &a); GetClassInfoW(from, u, &w);
    p = bits & 1 ? sys_w : sys_a; row("Super/%s_%c%c%s_%c", cls, "AW"[bits & 1], "AW"[bits >> 1 & 1], bits & 4 ? "_own" : "", "AW"[bits >> 3 & 1]); printf("拿到 %s", from ? (is_handle(p) ? "handle" : p == (ULONG_PTR)base_a || p == (ULONG_PTR)base_w ? "own" : "other") : kind(p));
    if (from) sys_a = sys_w = 0;
    if (bits & 4) { if (bits & 2) { next_w = (WNDPROC)p; p = (ULONG_PTR)sub_w; } else { next_a = (WNDPROC)p; p = (ULONG_PTR)sub_a; } }
    a.lpfnWndProc = w.lpfnWndProc = (WNDPROC)p; a.hInstance = w.hInstance = me; a.lpszClassName = name; w.lpszClassName = uname; a.lpszMenuName = NULL; w.lpszMenuName = NULL;
    ok = (bits & 2 ? RegisterClassW(&w) : RegisterClassA(&a)) != 0; seen[0] = 0; h = make(bits >> 3 & 1, name, "hello", 0); printf(" 登记 %d 建了 %d", ok, h != 0);
    if (h)
    {
        longs(h); memset(t, 0, sizeof t); i = (int)SendMessageW(h, WM_GETTEXT, 30, (LPARAM)t); t[30] = 0; printf(" 起先 %d %s", i, plain(t)); texts(h);
        SendMessageA(h, EM_SETSEL, 1, 3); SendMessageA(h, EM_REPLACESEL, 0, (LPARAM)"XYZ"); SendMessageW(h, WM_CHAR, 'q', 0); SendMessageA(h, WM_CHAR, 'r', 0);
        memset(t, 0, sizeof t); i = (int)SendMessageW(h, WM_GETTEXT, 30, (LPARAM)t); t[30] = 0; printf(" 改完 %d %s 长 %d %d", i, plain(t), (int)SendMessageA(h, WM_GETTEXTLENGTH, 0, 0), (int)SendMessageW(h, WM_GETTEXTLENGTH, 0, 0)); DestroyWindow(h);
    }
    end();
}
/* 从这一版拿、交给那一版的 CallWindowProc，直接发 */
static void calls(const char *cls)
{
    int i;
    for (i = 0; i < 8; i++)
    {
        HWND h; WNDPROC p; if ((i & 3) == 1) continue; /* W 版的过程直接收 A 版的字，读到字后面不定的内存 */
        ask_class(NULL, cls); h = make(i >> 2, cls, "hello", 0); p = (WNDPROC)(i & 1 ? sys_w : sys_a); row("Call/%s_%c%c_%c", cls, "AW"[i >> 2], "AW"[i & 1], "AW"[i >> 1 & 1]);
        if (i & 2) CallWindowProcW(p, h, WM_SETTEXT, 0, (LPARAM)L"three"); else CallWindowProcA(p, h, WM_SETTEXT, 0, (LPARAM)"one"); longs(h);
        { WCHAR t[40]; int n = GetWindowTextW(h, t, 30); printf(" 字 %d %s", n, plain(t)); } end(); DestroyWindow(h);
    }
}
/* 类的过程：GetClassLongPtrA/W */
static void class_longs(void)
{
    static const char *n[] = {"Edit", "Button", "OwnA", "OwnW"}; int i;
    for (i = 0; i < 4; i++) { HWND h; ask_class(NULL, n[i]); h = make(0, n[i], "x", 0); printf("ClassLong/%s\t%s %s\n", n[i], kind(GetClassLongPtrA(h, GCLP_WNDPROC)), kind(GetClassLongPtrW(h, GCLP_WNDPROC))); DestroyWindow(h); }
    fflush(stdout);
}
/* 换类的过程、再换回去，以后建的窗口算哪一版。每次用新的类 */
static void class_sets(void)
{
    int i;
    for (i = 0; i < 16; i++)
    {
        WNDCLASSA a; WNDCLASSW w; char name[20]; WCHAR u[20]; int made = i & 1, set = i >> 1 & 1, ask = i >> 2 & 1, back = i >> 3 & 1; ULONG_PTR old, was; HWND h, k; sys_a = sys_w = 0; memset(&a, 0, sizeof a); memset(&w, 0, sizeof w);
        sprintf(name, "Set%d", i); widen(name, u); a.hInstance = w.hInstance = me; a.lpfnWndProc = base_a; w.lpfnWndProc = base_w; a.lpszClassName = name; w.lpszClassName = u; if (made) RegisterClassW(&w); else RegisterClassA(&a);
        h = make(0, name, "x", 0); row("ClassSet/%c%c%c%c", "AW"[made], "AW"[set], "AW"[ask], "AW"[back]); was = ask ? GetClassLongPtrW(h, GCLP_WNDPROC) : GetClassLongPtrA(h, GCLP_WNDPROC);
        old = set ? SetClassLongPtrW(h, GCLP_WNDPROC, (LONG_PTR)base_w) : SetClassLongPtrA(h, GCLP_WNDPROC, (LONG_PTR)base_a); printf("拿到 %s 原来 %s", kind(was), kind(old)); k = make(0, name, "x", 0); longs(k); DestroyWindow(k);
        old = back ? SetClassLongPtrW(h, GCLP_WNDPROC, was) : SetClassLongPtrA(h, GCLP_WNDPROC, was); printf(" ; 退回 %s", kind(old)); k = make(0, name, "x", 0); longs(k); DestroyWindow(k); printf(" ; 早先的窗口"); longs(h); end(); DestroyWindow(h);
    }
    fflush(stdout);
}
static WNDPROC olda; static LRESULT CALLBACK suba(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(olda, h, m, w, l); }
static void show(HWND h, const char *what) { char t[40]; int n; memset(t, '#', 40); n = (int)SendMessageA(h, WM_GETTEXT, 30, (LPARAM)t); t[39] = 0; printf(" %s=%.12s(%d,len %d)", what, t, n, (int)SendMessageA(h, WM_GETTEXTLENGTH, 0, 0)); }
/* 一整套编辑：照原样登记、包一层登记、换过程 */
static void edits(const char *cls, int step)
{
    WNDCLASSA k; HWND h; int i; const char *use = cls; char nm[30];
    GetClassInfoA(NULL, cls, &k); olda = k.lpfnWndProc; row("Edit/%s_%d", cls, step); sprintf(nm, "E%s%d", cls, step);
    if (step & 3) { k.lpszClassName = nm; k.hInstance = me; if (step & 1) k.lpfnWndProc = suba; printf("登记 %d ", RegisterClassA(&k) != 0); use = nm; }
    h = CreateWindowExA(0, use, "hello", WS_CHILD | (step & 4 ? ES_AUTOHSCROLL : 0) | (step & 32 ? ES_MULTILINE : 0), 5, 5, 200, 30, host, NULL, me, NULL); sprintf(kinds, "%d", IsWindowUnicode(h));
    if (step & 64) { olda = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)suba); printf(" 原来是类的 %d", olda == k.lpfnWndProc); }
    show(h, "start"); SendMessageA(h, EM_SETSEL, 1, 3); SendMessageA(h, EM_REPLACESEL, 0, (LPARAM)"XYZ"); show(h, "replace"); printf(" sel %lx", (long)SendMessageA(h, EM_GETSEL, 0, 0));
    SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"hello"); show(h, "set"); SendMessageA(h, EM_SETSEL, 5, 5); for (i = 0; i < 3; i++) SendMessageA(h, WM_CHAR, 'a' + i, 0); show(h, "type"); SendMessageA(h, WM_CHAR, 8, 0); show(h, "back"); SendMessageA(h, EM_SETSEL, 0, -1); SendMessageA(h, WM_CHAR, 'q', 0); show(h, "all"); SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"abcdefgh"); SendMessageA(h, EM_SETSEL, 2, 4); SendMessageA(h, WM_CLEAR, 0, 0); show(h, "clear"); end(); DestroyWindow(h);
}
/* 列表、下拉框、按钮、静态字照 A 版再做一个类 */
static void lists(int wrap)
{
    static const char *n[] = {"ListBox", "ComboBox", "Button", "Static"}; int i;
    for (i = 0; i < 4; i++)
    {
        WNDCLASSA k; HWND h; char nm[30], t[40]; int box = i < 2, add = i ? CB_ADDSTRING : LB_ADDSTRING, get = i ? CB_GETLBTEXT : LB_GETTEXT, find = i ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT;
        GetClassInfoA(NULL, n[i], &k); olda = k.lpfnWndProc; sprintf(nm, "L%s%d", n[i], wrap); k.lpszClassName = nm; k.hInstance = me; if (wrap) k.lpfnWndProc = suba; RegisterClassA(&k);
        h = CreateWindowExA(0, nm, "hello", WS_CHILD | (i == 0 ? LBS_HASSTRINGS | LBS_SORT : i == 1 ? CBS_DROPDOWN | CBS_HASSTRINGS : 0), 5, 5, 200, 90, host, NULL, me, NULL); row("List/%s_%d", n[i], wrap); sprintf(kinds, "%d", IsWindowUnicode(h));
        if (box)
        {
            SendMessageA(h, add, 0, (LPARAM)"pear"); SendMessageA(h, add, 0, (LPARAM)"apple"); SendMessageW(h, add, 0, (LPARAM)L"fig"); memset(t, 0, 40); SendMessageA(h, get, 1, (LPARAM)t);
            printf(" 第一项 %.12s 找 %d", t, (int)SendMessageA(h, find, -1, (LPARAM)"apple"));
        }
        SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"word"); show(h, "set"); end(); DestroyWindow(h);
    }
}
int main(void)
{
    int i, j; me = GetModuleHandleW(NULL); SetConsoleOutputCP(CP_UTF8); setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    host = CreateWindowExA(0, "Static", "", WS_POPUP, 10, 10, 600, 500, NULL, NULL, me, NULL);
    classes(); own_classes(); class_longs(); class_sets(); calls("Edit"); calls("Button"); calls("Static");
    for (i = 0; i < 12; i++) for (j = 0; j < 4; j++) { static const char *n[] = {"Edit", "Button", "OwnA", "OwnW"}; subs(n[j], i & 1, i >> 1 & 1, (i >> 2) - 1); }
    for (i = 0; i < 48; i++) super(i < 16 ? "Edit" : i < 32 ? "OwnA" : "OwnW", i < 16 ? NULL : me, i & 15);
    edits("Edit", 0); edits("Edit", 1); edits("Edit", 2); edits("Edit", 33); edits("Edit", 64); edits("Edit", 6);
    lists(0); lists(1); printf("END/\tok\n"); fflush(stdout); DestroyWindow(host); return 0;
}
