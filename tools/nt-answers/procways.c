// SPDX-License-Identifier: MIT
/* 库：-lgdi32
 * 程序套子类的全部走法：窗口是什么类、哪一版建的，原来的过程用哪个函数、哪一版问来，自己的过程用哪一版装，原来的用哪一版的 CallWindowProc 叫。
 * 问来的是地址还是句柄、每一步的字对不对、有没有写到缓冲外面、IsWindowUnicode 答什么
 * （文档「SetWindowLongPtrW」「GetClassInfoW」「CallWindowProcW」「WNDCLASSW」「Window Procedures」的 superclassing）。
 *
 * 一格一行，行名是 类.登记/哪版建_哪版问，后面有两个字母的是哪版装、哪版叫（AA、WW 是同一版，AW、WA 是不同版，真 Windows 自己也多半错）：
 *   没有这两个字母的一行：给的是什么、A 版装时的 IsWindowUnicode、W 版装时的；有的一行：每一步的字对不对。
 *   类：Edit、Button、ListBox、Static、ComboBox、ScrollBar、MDIClient、#32770 是 user32 的；5: 是第 5 版公共控件的，6: 是第 6 版清单下的同名类；
 *     OwnA、OwnW 是程序自己的（过程用 DefWindowProcA、W），DlgA_A 是拿 DefDlgProcA 用 RegisterClassA 登记的，MdiW_A 是 DefMDIChildProcW 用 RegisterClassA 登记的，等等。
 *   登记：没有就是直接用；I_AW 是 GetClassInfoA 问来、RegisterClassW 登记成自己的类；L_AW 是 GetClassLongPtrA 问来的；两截的是照自己登记的类再登记一层。
 *   问：Get、Set 是 GetWindowLongPtr、SetWindowLongPtr（换过程时答的旧过程），Info 是 GetClassInfo，Long 是 GetClassLongPtr。
 *   给的：p 地址、h 句柄（0xffff 打头）、0 没有。
 *   IsWindowUnicode 四位：刚建、装着、同一版拆了、装上再用另一版拆了。
 *   字一步一个字母：1 W 版取建时的字，2 A 版取，3 W 版设（带 é 和「你」）再取，4 A 版设、只给 9 个字节取，编辑框的 5、6 是两版的 EM_GETLINE，
 *     列表、下拉框的 5、6 是两版加进去的项各用自己那版取，最后一个是拆了以后取存着的。
 *     o 全对，q「你」变成问号、别的对，n 字对、答的个数不对，x 字错，! 写到缓冲外面。
 *     W 版的函数用 A 版登记的（OwnW.*_WA、MdiW_A、DlgW_A），建时的短字被当成宽字读，读到哪停看后面那块内存剩着什么，
 *     哪一种错每次编都可能不同，真 Windows 也一样，所以 n、! 都写成 x。
 *     列表框用 A 版问来、W 版装的也是这样：项已经读错了，来回一趟又碰巧对上的 o 也写成 x。
 * Class/…：SetClassLongPtr 换类的过程（以后建的窗口就都套上了），装和问是同一次。
 * Fn/…：DefWindowProc、DefDlgProc、DefMDIChildProc、DefFrameProc 当函数直接叫、交给 CallWindowProcA、W 叫：给哪一版的字才对。
 * Put/…：把 GetClassInfoA、W 问来的自带的地址装到窗口上（自己的、同一种的、别的控件的），再用 A、W 两版问给什么、IsWindowUnicode、字。
 * Same/…：GetClassInfo、GetClassLongPtr、GetWindowLongPtr 问来的是不是同一个地址（两位的是 A 版、W 版各一个）。
 * Info/…：GetClassInfoEx 和 GetClassInfo 答的是不是同一个。
 * DlgProc/…：对话框过程（DWLP_DLGPROC）同样三步：装、叫以后旧的对话框过程收到的 WM_SETTEXT 是哪一版的字。
 *
 * 没问的格子：DefFrameProc 有五个参数，当不了窗口过程，只在 Fn/ 里直接叫；ComboLBox 和 ListBox 是同一个过程，程序也不自己建；
 * GetWindowLong、SetClassLong 不带 Ptr 的，64 位的拿不到过程，32 位的就是带 Ptr 的那个；别的公共控件和 SysListView32 一样都是 W 版登记的；
 * Static、ComboBox 的 L_、照自己登记的类再登记一层的别的控件：规矩和 Button、Edit 的一样；MDIClient 建的时候要另带一份数据，没有程序拿它登记自己的类；
 * SetWindowSubclass、提示套的在 ansilayer.c。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

static HINSTANCE me; static HWND top, client; static WNDPROC old; static int callw; static char line[600];
static BOOL is_handle(ULONG_PTR p) { return p >> 16 == 0xffff; }
static char given(ULONG_PTR p) { return !p ? '0' : is_handle(p) ? 'h' : 'p'; }
static void widen(const char *a, WCHAR *w) { while ((*w++ = (BYTE)*a++)) {} }
static LRESULT CALLBACK mine(HWND h, UINT m, WPARAM w, LPARAM l) { return callw ? CallWindowProcW(old, h, m, w, l) : CallWindowProcA(old, h, m, w, l); }
static LRESULT CALLBACK base_a(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK base_w(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

/* 取一回字、判一个字母。缓冲后面垫 0x7e，看写到哪 */
static char get_w(HWND h, UINT m, WPARAM w, int room, const WCHAR *want)
{
    static WCHAR b[600]; int i, n, len = lstrlenW(want), q = 0; memset(b, 0x7e, sizeof b); if (m == EM_GETLINE) b[0] = (WCHAR)room;
    n = (int)SendMessageW(h, m, w, (LPARAM)b);
    for (i = room; i < 600; i++) if (b[i] != 0x7e7e) return '!';
    for (i = 0; i < len; i++) { if (b[i] == want[i]) continue; if (want[i] == 0x4f60 && b[i] == '?') q = 1; else return 'x'; }
    if (m != EM_GETLINE && b[len]) return 'x';
    return n != len ? 'n' : q ? 'q' : 'o';
}
static char get_a(HWND h, UINT m, WPARAM w, int room, const char *want)
{
    static char b[1200]; int i, n, len = (int)strlen(want); memset(b, 0x7e, sizeof b); if (m == EM_GETLINE) *(WORD *)b = (WORD)room;
    n = (int)SendMessageA(h, m, w, (LPARAM)b);
    for (i = room; i < 1200; i++) if (b[i] != 0x7e) return '!';
    if (memcmp(b, want, len) || (m != EM_GETLINE && b[len])) return 'x';
    return n != len ? 'n' : 'o';
}
static void put(char c) { char t[2] = { c, 0 }; strcat(line, t); }
static void install(HWND h, WNDPROC p, int wide) { if (wide) SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)p); else SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)p); }
/* 装着的时候各样取、设一遍 */
static void texts(HWND h, const char *cls)
{
    static const WCHAR both[] = L"ab\xe9" L"defgh\x4f60"; static const char eight[] = "zz\xe9" "zzzzz"; int edit = !strcmp(cls, "Edit"), list = !strcmp(cls, "ListBox"), combo = !strcmp(cls, "ComboBox");
    if (!list) {
        put(get_w(h, WM_GETTEXT, 20, 20, L"first123")); put(get_a(h, WM_GETTEXT, 20, 20, "first123"));
        SendMessageW(h, WM_SETTEXT, 0, (LPARAM)both); put(get_w(h, WM_GETTEXT, 20, 20, both)); SendMessageA(h, WM_SETTEXT, 0, (LPARAM)eight); put(get_a(h, WM_GETTEXT, 9, 9, eight));
    }
    if (edit) { put(get_w(h, EM_GETLINE, 0, 20, L"zz\xe9" L"zzzzz")); put(get_a(h, EM_GETLINE, 0, 20, eight)); }
    if (list || combo) {
        UINT add = list ? LB_ADDSTRING : CB_ADDSTRING, get = list ? LB_GETTEXT : CB_GETLBTEXT;
        SendMessageW(h, add, 0, (LPARAM)both); SendMessageA(h, add, 0, (LPARAM)eight); put(get_w(h, get, 0, 60, both)); put(get_a(h, get, 1, 60, eight));
    }
}
static void after(HWND h, const char *cls)
{
    if (!strcmp(cls, "ListBox")) put(get_w(h, LB_GETTEXT, 0, 60, L"ab\xe9" L"defgh\x4f60")); else put(get_w(h, WM_GETTEXT, 20, 20, L"zz\xe9" L"zzzzz"));
}

/* 窗口的类：直接用的，或者照问来的过程再登记一个 */
typedef struct { const char *label, *cls, *use; char how; int ask, reg, child; } Kind;
static HWND make(const Kind *k, int wide)
{
    WCHAR c[60]; CLIENTCREATESTRUCT cc = { 0, 100 }; void *extra = !strcmp(k->cls, "MDIClient") ? &cc : NULL; DWORD style = WS_CHILD | (!strcmp(k->cls, "Edit") ? ES_AUTOHSCROLL : !strcmp(k->cls, "ComboBox") ? CBS_DROPDOWN | CBS_HASSTRINGS : 0);
    widen(k->use, c);
    if (k->child) return wide ? CreateWindowExW(WS_EX_MDICHILD, c, L"first123", WS_CHILD, 0, 0, 90, 60, client, NULL, me, NULL) : CreateWindowExA(WS_EX_MDICHILD, k->use, "first123", WS_CHILD, 0, 0, 90, 60, client, NULL, me, NULL);
    return wide ? CreateWindowExW(0, c, L"first123", style, 0, 0, 90, 20, top, NULL, me, extra) : CreateWindowExA(0, k->use, "first123", style, 0, 0, 90, 20, top, NULL, me, extra);
}
static ULONG_PTR ask(HWND h, const Kind *k, int how, int wide)
{
    WCHAR c[60]; WNDCLASSA a = {0}; WNDCLASSW w = {0}; widen(k->use, c);
    switch (how) {
    case 0: return wide ? GetWindowLongPtrW(h, GWLP_WNDPROC) : GetWindowLongPtrA(h, GWLP_WNDPROC);
    case 1: return wide ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)mine) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)mine);
    case 2: { HINSTANCE from = k->use != k->cls || k->child || !strncmp(k->use, "Own", 3) || !strncmp(k->use, "Dlg", 3) ? me : NULL;
        if (wide) { GetClassInfoW(from, c, &w); return (ULONG_PTR)w.lpfnWndProc; } GetClassInfoA(from, k->use, &a); return (ULONG_PTR)a.lpfnWndProc; }
    }
    return wide ? GetClassLongPtrW(h, GCLP_WNDPROC) : GetClassLongPtrA(h, GCLP_WNDPROC);
}
static BOOL loose(const char *l) { return !strncmp(l, "OwnW.", 5) && !strncmp(l + 6, "_WA", 3) || !strncmp(l, "MdiW_A", 6) || !strncmp(l, "DlgW_A", 6); }
static void ways(const Kind *k)
{
    static const char *asks[] = { "Get", "Set", "Info", "Long" }; int made, how, q, way;
    for (made = 0; made < 2; made++) for (how = 0; how < 4; how++) for (q = 0; q < 2; q++) {
        char what = 0, uni[2][5] = { "----", "----" }, text[4][16]; memset(text, 0, sizeof text);
        for (way = 0; way < 4; way++) {
            int inst = way & 1; HWND h; ULONG_PTR p; char *u = uni[inst]; callw = way > 1 ? !inst : inst; old = base_w; h = make(k, made); line[0] = 0;
            if (!h) { strcpy(text[way], "没建成"); continue; }
            u[0] = '0' + IsWindowUnicode(h); p = ask(h, k, how, q); old = (WNDPROC)p; what = given(p);
            install(h, mine, inst); u[1] = '0' + IsWindowUnicode(h); texts(h, k->cls); install(h, old, inst); u[2] = '0' + IsWindowUnicode(h); after(h, k->cls);
            install(h, mine, inst); install(h, old, !inst); u[3] = '0' + IsWindowUnicode(h); DestroyWindow(h); strcpy(text[way], line);
        }
        if (loose(k->label)) for (way = 0; way < 4; way++) { char *t; for (t = strncmp(text[way], "没", 3) ? text[way] : ""; *t; t++) if (*t == 'n' || *t == '!') *t = 'x'; }
        if (!q && !strncmp(k->label, "ListBox", 7)) for (way = 1; way < 4; way += 2) if (strchr(text[way], 'x')) for (char *t = text[way]; *t; t++) if (*t == 'o') *t = 'x';
        printf("%s/%c_%s%c\t%c %s %s\n", k->label, "AW"[made], asks[how], "AW"[q], what, uni[0], uni[1]);
        for (way = 0; way < 4; way++) printf("%s/%c_%s%c_%c%c\t%s\n", k->label, "AW"[made], asks[how], "AW"[q], "AW"[way & 1], "AW"[way > 1 ? !(way & 1) : way & 1], text[way]);
        fflush(stdout);
    }
}
/* 直接用的，和照它再登记的四种（问 A、W × 登记 A、W） */
static char last[4][40]; /* 刚登记的四个，再登记一层用 */
static void family(const char *shown, const char *cls, const char *from, int info, int longs, int child)
{
    static int count; Kind k = { shown, cls, from, 'd', 0, 0, child }; int i, how; char label[60], name[40]; WCHAR wide[60], wname[40]; BOOL again = !strncmp(from, "Way", 3); if (!again) ways(&k);
    for (how = 0; how < 2; how++) if (how ? longs : info) for (i = 0; i < 4; i++) {
        WNDCLASSA a = {0}; WNDCLASSW w = {0}; HINSTANCE at = again || !strncmp(from, "Own", 3) || !strncmp(from, "Dlg", 3) ? me : NULL; ULONG_PTR p; Kind n = { label, cls, name, 'n', i & 1, i >> 1, child };
        widen(from, wide); GetClassInfoA(at, from, &a); GetClassInfoW(at, wide, &w); p = (ULONG_PTR)(i & 1 ? w.lpfnWndProc : a.lpfnWndProc);
        if (how) { HWND h = make(&k, i & 1); p = ask(h, &k, 3, i & 1); DestroyWindow(h); }
        sprintf(name, "Way%d", count++); widen(name, wname); a.lpfnWndProc = w.lpfnWndProc = (WNDPROC)p; a.hInstance = w.hInstance = me; a.lpszClassName = name; w.lpszClassName = wname; a.lpszMenuName = NULL; w.lpszMenuName = NULL;
        sprintf(label, "%s.%c_%c%c", shown, "IL"[how], "AW"[i & 1], "AW"[i >> 1]);
        if (!(i >> 1 ? RegisterClassW(&w) : RegisterClassA(&a))) { printf("%s\t登记不了\n", label); continue; }
        printf("Reg/%s\t%c\n", label, given(p)); ways(&n); if (!again) strcpy(last[i], name);
    }
}
/* 把 GetClassInfo 问来的自带的地址装到窗口上（自己的、同一种的、别的控件的），再问、再取字 */
static void puts_(void)
{
    static const char *hosts[] = { "OwnA", "OwnW", "Edit", "Edit", "Button", "Button" }, *from[] = { "Edit", "Button" }; int i, j, v, inst;
    for (i = 0; i < 6; i++) for (j = 0; j < 2; j++) for (v = 0; v < 2; v++) for (inst = 0; inst < 2; inst++) {
        Kind k = { "", hosts[i], hosts[i], 'd', 0, 0, 0 }; HWND h; WNDCLASSA a = {0}; WNDCLASSW w = {0}; WCHAR c[20]; char asks[3];
        if (!strcmp(hosts[i], "Button") && !strcmp(from[j], "Edit")) continue; /* 编辑框的过程要自己建时备好的东西，装到按钮上没有意思 */
        if (i < 2 && !j) continue;
        widen(from[j], c); GetClassInfoA(NULL, from[j], &a); GetClassInfoW(NULL, c, &w); h = make(&k, i & 1); line[0] = 0;
        install(h, v ? w.lpfnWndProc : a.lpfnWndProc, inst); asks[0] = given(GetWindowLongPtrA(h, GWLP_WNDPROC)); asks[1] = given(GetWindowLongPtrW(h, GWLP_WNDPROC)); asks[2] = 0; texts(h, "Static");
        printf("Put/%s_建%c_放%s%c_装%c\t%s %d %s\n", hosts[i], "AW"[i & 1], from[j], "AW"[v], "AW"[inst], asks, IsWindowUnicode(h), line); fflush(stdout); DestroyWindow(h);
    }
}
/* 换类的过程：换了以后建的窗口；换回去再建的 */
static void class_sets(const char *cls)
{
    int set, back, call; Kind k = { "", cls, cls, 'd', 0, 0, 0 };
    for (set = 0; set < 2; set++) for (call = 0; call < 2; call++) for (back = 0; back < 2; back++) {
        HWND h, a, w; old = base_w; callw = call; line[0] = 0; h = make(&k, 1);
        { ULONG_PTR p = set ? GetClassLongPtrW(h, GCLP_WNDPROC) : GetClassLongPtrA(h, GCLP_WNDPROC); old = (WNDPROC)p; p = set ? SetClassLongPtrW(h, GCLP_WNDPROC, (LONG_PTR)mine) : SetClassLongPtrA(h, GCLP_WNDPROC, (LONG_PTR)mine); put(given(p)); old = (WNDPROC)p; }
        a = make(&k, 0); w = make(&k, 1);
        if (a) { sprintf(line + strlen(line), " A:%d", IsWindowUnicode(a)); texts(a, cls); DestroyWindow(a); } else strcat(line, " A:没建成");
        if (w) { sprintf(line + strlen(line), " W:%d", IsWindowUnicode(w)); texts(w, cls); DestroyWindow(w); } else strcat(line, " W:没建成");
        if (back) SetClassLongPtrW(h, GCLP_WNDPROC, (LONG_PTR)old); else SetClassLongPtrA(h, GCLP_WNDPROC, (LONG_PTR)old);
        a = make(&k, 0); w = make(&k, 1); sprintf(line + strlen(line), " 换回 %d%d", a ? IsWindowUnicode(a) : 9, w ? IsWindowUnicode(w) : 9); if (a) { texts(a, cls); DestroyWindow(a); } if (w) { put(' '); texts(w, cls); DestroyWindow(w); }
        printf("Class/%s_换%c叫%c回%c\t%s\n", cls, "AW"[set], "AW"[call], "AW"[back], line); fflush(stdout); DestroyWindow(h);
    }
}
/* 导出的那几个函数 */
static HWND frame;
static LRESULT CALLBACK frame_a(HWND h, UINT m, WPARAM w, LPARAM l) { return DefFrameProcA(h, client, m, w, l); }
static LRESULT CALLBACK frame_w(HWND h, UINT m, WPARAM w, LPARAM l) { return DefFrameProcW(h, client, m, w, l); }
/* 几处问来的自带的过程是不是同一个地址 */
static void same(void)
{
    static const char *names[] = { "Edit", "Button", "ListBox", "ScrollBar", "#32770" }; int i;
    for (i = 0; i < 5; i++) {
        WNDCLASSA a = {0}; WNDCLASSW w = {0}; WCHAR c[20]; Kind k = { "", names[i], names[i], 'd', 0, 0, 0 }; HWND ha = make(&k, 0), hw = make(&k, 1); ULONG_PTR ia, iw, la, lw, ga, gw;
        widen(names[i], c); GetClassInfoA(NULL, names[i], &a); GetClassInfoW(NULL, c, &w); ia = (ULONG_PTR)a.lpfnWndProc; iw = (ULONG_PTR)w.lpfnWndProc;
        la = GetClassLongPtrA(ha, GCLP_WNDPROC); lw = GetClassLongPtrW(hw, GCLP_WNDPROC); ga = GetWindowLongPtrA(ha, GWLP_WNDPROC); gw = GetWindowLongPtrW(hw, GWLP_WNDPROC);
        printf("Same/%s\tInfoA和InfoW %d Info和Long %d%d Info和Get %d%d Long和Get %d%d\n", names[i], ia == iw, ia == la, iw == lw, ia == ga, iw == gw, la == ga, lw == gw); DestroyWindow(ha); DestroyWindow(hw);
    }
    printf("Same/DefDlgProc\tInfo、Long 和导出的函数");
    { WNDCLASSA a = {0}; WNDCLASSW w = {0}; Kind k = { "", "#32770", "#32770", 'd', 0, 0, 0 }; HWND ha = make(&k, 0), hw = make(&k, 1); GetClassInfoA(NULL, "#32770", &a); GetClassInfoW(NULL, L"#32770", &w);
      printf(" %d%d %d%d\n", a.lpfnWndProc == (WNDPROC)DefDlgProcA, w.lpfnWndProc == (WNDPROC)DefDlgProcW, GetClassLongPtrA(ha, GCLP_WNDPROC) == (ULONG_PTR)DefDlgProcA, GetClassLongPtrW(hw, GCLP_WNDPROC) == (ULONG_PTR)DefDlgProcW); DestroyWindow(ha); DestroyWindow(hw); }
}
static void functions(void)
{
    static const char *names[] = { "DefWindowProc", "DefDlgProc", "DefMDIChildProc", "DefFrameProc" }; WNDPROC f[4][2] = { { DefWindowProcA, DefWindowProcW }, { (WNDPROC)DefDlgProcA, (WNDPROC)DefDlgProcW }, { DefMDIChildProcA, DefMDIChildProcW }, { frame_a, frame_w } };
    static const char *cls[] = { "OwnW", "#32770", "MdiW_W", "OwnW" }; int i, v, way, text, made;
    for (i = 0; i < 4; i++) for (made = 0; made < 2; made++) for (v = 0; v < 2; v++) for (way = 0; way < 3; way++) for (text = 0; text < 2; text++) {
        Kind k = { "", cls[i], cls[i], 'd', 0, 0, i == 2 }; HWND h = make(&k, made); WPARAM w = 0; LPARAM l = text ? (LPARAM)L"three" : (LPARAM)"three\0\0"; WCHAR b[40] = L""; int n, j; WNDPROC p = f[i][v];
        if (!h) { printf("Fn/%s 没建成\n", names[i]); continue; }
        SetWindowTextW(h, L"-"); if (way == 0) p(h, WM_SETTEXT, w, l); else if (way == 1) CallWindowProcA(p, h, WM_SETTEXT, w, l); else CallWindowProcW(p, h, WM_SETTEXT, w, l);
        n = GetWindowTextW(h, b, 40); printf("Fn/%s%c_建%c_%s_给%c\t%d ", names[i], "AW"[v], "AW"[made], way == 0 ? "直接叫" : way == 1 ? "CallA" : "CallW", "AW"[text], n); for (j = 0; b[j] && j < 8; j++) printf(b[j] > 32 && b[j] < 127 ? "%c" : "<%04x>", b[j]); printf("\n"); DestroyWindow(h);
    }
    fflush(stdout);
}
static void infos(const char *cls)
{
    WNDCLASSA a = {0}; WNDCLASSW w = {0}; WNDCLASSEXA xa = { sizeof xa }; WNDCLASSEXW xw = { sizeof xw }; WCHAR c[40]; widen(cls, c);
    GetClassInfoA(NULL, cls, &a); GetClassInfoW(NULL, c, &w); GetClassInfoExA(NULL, cls, &xa); GetClassInfoExW(NULL, c, &xw);
    printf("Info/%s\tA %c W %c 一样 %d Ex 同 %d %d\n", cls, given((ULONG_PTR)a.lpfnWndProc), given((ULONG_PTR)w.lpfnWndProc), a.lpfnWndProc == w.lpfnWndProc, a.lpfnWndProc == xa.lpfnWndProc, w.lpfnWndProc == xw.lpfnWndProc);
}
/* 对话框过程。原来的和新的各记下收到的是哪一版的字 */
static char seen[20]; static DLGPROC dlg_old;
static char form(LPARAM l) { const BYTE *b = (const BYTE *)l; return b[0] && !b[1] ? 'w' : 'a'; }
static INT_PTR CALLBACK first_dlg(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_SETTEXT) { char t[2] = { form(l), 0 }; strcat(seen, t); } return 0; }
static INT_PTR CALLBACK second_dlg(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_SETTEXT) { char t[3] = { form(l) - 32, '>', 0 }; strcat(seen, t); }
    return callw ? CallWindowProcW((WNDPROC)dlg_old, h, m, w, l) : CallWindowProcA((WNDPROC)dlg_old, h, m, w, l);
}
static void dialogs(void)
{
    static const DWORD tpl[8] = { WS_POPUP | WS_CAPTION, 0, 0, 0x00400040, 0, 0 }; int made, how, q, inst, call;
    for (made = 0; made < 2; made++) for (how = 0; how < 2; how++) for (q = 0; q < 2; q++) for (inst = 0; inst < 2; inst++) for (call = 0; call < 2; call++) {
        HWND h = made ? CreateDialogIndirectParamW(me, (LPCDLGTEMPLATEW)tpl, top, first_dlg, 0) : CreateDialogIndirectParamA(me, (LPCDLGTEMPLATEA)tpl, top, first_dlg, 0); LONG_PTR p; WCHAR b[20] = L"";
        if (!h) { printf("DlgProc 没建成\n"); return; }
        callw = call; dlg_old = first_dlg;
        p = how ? (q ? SetWindowLongPtrW(h, DWLP_DLGPROC, (LONG_PTR)second_dlg) : SetWindowLongPtrA(h, DWLP_DLGPROC, (LONG_PTR)second_dlg)) : q ? GetWindowLongPtrW(h, DWLP_DLGPROC) : GetWindowLongPtrA(h, DWLP_DLGPROC); dlg_old = (DLGPROC)p;
        if (inst) SetWindowLongPtrW(h, DWLP_DLGPROC, (LONG_PTR)second_dlg); else SetWindowLongPtrA(h, DWLP_DLGPROC, (LONG_PTR)second_dlg);
        seen[0] = 0; SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"title"); strcat(seen, "/"); SendMessageW(h, WM_SETTEXT, 0, (LPARAM)L"title"); GetWindowTextW(h, b, 20);
        printf("DlgProc/建%c_%s%c_装%c叫%c\t%c %d %s %d\n", "AW"[made], how ? "Set" : "Get", "AW"[q], "AW"[inst], "AW"[call], given(p), IsWindowUnicode(h), seen, !lstrcmpW(b, L"title")); DestroyWindow(h);
    }
    fflush(stdout);
}
static BOOL load(int want)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    INITCOMMONCONTROLSEX all = { sizeof all, ICC_WIN95_CLASSES }; HMODULE m; BOOL (WINAPI *init)(const INITCOMMONCONTROLSEX *);
    if (want == 6) {
        char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie;
        GetTempPathA(MAX_PATH - 20, path); strcat(path, "procways.manifest"); if (!(f = fopen(path, "wb"))) return FALSE;
        fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path); if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    }
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControlsEx"); return init && init(&all);
}
/* 拿一个函数，用哪一版登记 */
static void own(const char *name, WNDPROC p, int wide)
{
    WCHAR u[40]; WNDCLASSA a = {0}; WNDCLASSW w = {0}; widen(name, u); a.lpfnWndProc = w.lpfnWndProc = p; a.hInstance = w.hInstance = me; a.cbWndExtra = w.cbWndExtra = DLGWINDOWEXTRA; a.lpszClassName = name; w.lpszClassName = u;
    if (wide) RegisterClassW(&w); else RegisterClassA(&a);
}
int main(void)
{
    static const char *plain[] = { "Static", "ComboBox", "ScrollBar", "MDIClient" }; CLIENTCREATESTRUCT cc = { 0, 100 }; int i; me = GetModuleHandleW(NULL); setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    top = CreateWindowExA(0, "Static", "p", WS_OVERLAPPEDWINDOW, 0, 0, 300, 300, 0, 0, me, 0); if (!load(5)) return 1;
    own("OwnA", base_a, 0); own("OwnW", base_w, 1); own("DlgA_A", (WNDPROC)DefDlgProcA, 0); own("DlgW_W", (WNDPROC)DefDlgProcW, 1); own("DlgW_A", (WNDPROC)DefDlgProcW, 0); own("DlgA_W", (WNDPROC)DefDlgProcA, 1);
    own("MdiA_A", DefMDIChildProcA, 0); own("MdiW_W", DefMDIChildProcW, 1); own("MdiW_A", DefMDIChildProcW, 0); own("MdiA_W", DefMDIChildProcA, 1);
    frame = CreateWindowExA(0, "OwnA", "frame", WS_OVERLAPPEDWINDOW, 0, 0, 300, 300, 0, 0, me, 0); client = CreateWindowExA(0, "MDIClient", "", WS_CHILD, 0, 0, 200, 200, frame, 0, me, &cc);
    infos("Edit"); infos("Button"); infos("#32770"); infos("SysListView32"); same();
    family("Edit", "Edit", "Edit", 1, 1, 0); { char aa[40], ww[40]; strcpy(aa, last[0]); strcpy(ww, last[3]); family("Edit.I_AA", "Edit", aa, 1, 0, 0); family("Edit.I_WW", "Edit", ww, 1, 0, 0); } family("Button", "Button", "Button", 1, 1, 0); family("ListBox", "ListBox", "ListBox", 1, 1, 0);
    for (i = 0; i < 4; i++) family(plain[i], plain[i], plain[i], i < 3, i == 2, 0);
    family("OwnA", "Own", "OwnA", 1, 0, 0); family("OwnW", "Own", "OwnW", 1, 0, 0);
    family("#32770", "#32770", "#32770", 1, 1, 0); family("DlgA_A", "Dlg", "DlgA_A", 0, 0, 0); family("DlgW_W", "Dlg", "DlgW_W", 0, 0, 0); family("DlgW_A", "Dlg", "DlgW_A", 0, 0, 0); family("DlgA_W", "Dlg", "DlgA_W", 0, 0, 0);
    family("MdiA_A", "Mdi", "MdiA_A", 0, 0, 1); family("MdiW_W", "Mdi", "MdiW_W", 0, 0, 1); family("MdiW_A", "Mdi", "MdiW_A", 0, 0, 1); family("MdiA_W", "Mdi", "MdiA_W", 0, 0, 1);
    family("5:SysListView32", "SysListView32", "SysListView32", 1, 0, 0);
    functions(); dialogs(); puts_(); class_sets("Edit"); class_sets("Button"); class_sets("ListBox");
    if (!load(6)) return 1;
    family("6:Edit", "Edit", "Edit", 1, 0, 0); family("6:Button", "Button", "Button", 0, 0, 0); family("6:SysListView32", "SysListView32", "SysListView32", 0, 0, 0);
    printf("END/\tok\n"); return 0;
}
