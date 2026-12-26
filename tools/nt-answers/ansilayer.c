/* 一扇窗口上叠着几层子类：公共控件的（SetWindowSubclass、TTF_SUBCLASS 的提示）和程序自己拿 SetWindowLongPtr 套的。
   写给普通的 Windows 程序，照文档「Subclassing Controls」「CallWindowProcW」「IsWindowUnicode」「RemoveWindowSubclass」「TTTOOLINFOW」。

   Lay/类_建 装 外面：里层的子类照 IsWindowUnicode 挑 CallWindowProcA 还是 W，外面再压一层，两版各设一次字、取一次字。
     建：A、W；装：p 照 IsWindowUnicode 挑、a 一律用 A 版；外面：0 不压、1 SetWindowLongPtrW、2 SetWindowSubclass、3 提示、4 SetWindowLongPtrA。
   Big/：编辑框里先有一千五百个字，再照同样的叠法叠上去取，缓冲给几种大小，看有没有写到外面、堆坏没坏（第 5 版、第 6 版各一遍，第 6 版的编辑框是公共控件自己的）。
   往下每样公共控件第 5 版、第 6 版各一遍（5_、6_）：
   Mid/：最里是程序的甲，中间是提示，最外是乙；甲处理消息的半路关提示（0）、删那件工具（1）。
   Die/：主窗口里的编辑框、按钮先各加一个提示，程序后来又套一层；点按钮的消息里什么都不做（0）、删按钮的工具（1）、关提示（2）、删了再加（3），
     不在处理消息时删编辑框的（4）、删了再加（5）；最后照平常点叉关掉，看 WM_CLOSE、WM_DESTROY 里还取不取得到字，程序那层收没收到 WM_NCDESTROY。
   Cover/：程序那层盖着的时候删、加、换提示，RemoveWindowSubclass 再 SetWindowSubclass，过程直接换回窗口类的，程序把自己那层拿下来。Leak/：这样摘两千遍漏不漏。
   Nest/：最外层处理一条消息的半路又给自己发一条，在里头把下一层该叫的摘了（0 到 3）；回来接着往下传。
     只有它一层，在自己的消息里把自己摘了（4）、摘了又装上（5）。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

typedef BOOL (WINAPI *SetSub)(HWND, SUBCLASSPROC, UINT_PTR, DWORD_PTR);
typedef BOOL (WINAPI *RemoveSub)(HWND, SUBCLASSPROC, UINT_PTR);
typedef LRESULT (WINAPI *DefSub)(HWND, UINT, WPARAM, LPARAM);
static SetSub set_sub; static RemoveSub remove_sub; static DefSub def_sub;
static int version; static HWND top;

/* 要第 6 版的公共控件：清单临时写一份 */
static BOOL load(int want)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    INITCOMMONCONTROLSEX all = { sizeof all, ICC_WIN95_CLASSES }; HMODULE m; BOOL (WINAPI *init)(const INITCOMMONCONTROLSEX *);
    if (want == 6) {
        char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie;
        GetTempPathA(MAX_PATH - 20, path); strcat(path, "ansilayer.manifest"); if (!(f = fopen(path, "wb"))) return FALSE;
        fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path); if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    }
    m = LoadLibraryW(L"comctl32.dll"); version = want;
    set_sub = (SetSub)(void *)GetProcAddress(m, MAKEINTRESOURCEA(410)); remove_sub = (RemoveSub)(void *)GetProcAddress(m, MAKEINTRESOURCEA(412)); def_sub = (DefSub)(void *)GetProcAddress(m, MAKEINTRESOURCEA(413));
    init = (void *)GetProcAddress(m, "InitCommonControlsEx"); return set_sub && remove_sub && def_sub && init && init(&all);
}
static HWND new_tip(HWND owner) { return CreateWindowExW(0, TOOLTIPS_CLASSW, 0, WS_POPUP | TTS_ALWAYSTIP, 0, 0, 0, 0, owner, 0, 0, 0); }
static int tool(HWND tip, HWND w, UINT message)
{
    TTTOOLINFOW t = {0}; t.cbSize = TTTOOLINFOW_V1_SIZE; t.uFlags = TTF_SUBCLASS | TTF_IDISHWND; t.hwnd = GetParent(w); t.uId = (UINT_PTR)w; t.lpszText = (WCHAR *)L"tip";
    return (int)SendMessageW(tip, message, 0, (LPARAM)&t);
}
static WNDPROC now(HWND h) { return (WNDPROC)GetWindowLongPtrW(h, GWLP_WNDPROC); }

/* ---- Lay、Big */
static WNDPROC in_old, out_old; static char long_text[1501];
static LRESULT CALLBACK inner(HWND h, UINT m, WPARAM w, LPARAM l) { return IsWindowUnicode(h) ? CallWindowProcW(in_old, h, m, w, l) : CallWindowProcA(in_old, h, m, w, l); }
static LRESULT CALLBACK outer_w(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW(out_old, h, m, w, l); }
static LRESULT CALLBACK outer_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(out_old, h, m, w, l); }
static LRESULT CALLBACK plain(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR ref) { return def_sub(h, m, w, l); }
static HWND layered(const char *cls, DWORD style, char made, char how, int outer, HWND *tip, BOOL *before)
{
    WCHAR wide[32]; HWND h; MultiByteToWideChar(CP_ACP, 0, cls, -1, wide, 32);
    h = made == 'A' ? CreateWindowExA(0, cls, "start text", style, 0, 0, 90, 20, top, 0, 0, 0) : CreateWindowExW(0, wide, L"start text", style, 0, 0, 90, 20, top, 0, 0, 0);
    if (style & ES_MULTILINE) SendMessageA(h, WM_SETTEXT, 0, (LPARAM)long_text);
    *before = IsWindowUnicode(h); *tip = 0;
    in_old = (WNDPROC)(how == 'a' || !*before ? SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)inner) : SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)inner));
    if (outer == 1) out_old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)outer_w);
    if (outer == 2) set_sub(h, plain, 7, 0);
    if (outer == 3) tool(*tip = new_tip(top), h, TTM_ADDTOOLW);
    if (outer == 4) out_old = (WNDPROC)SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)outer_a);
    return h;
}
static void lay(const char *cls, char made, char how, int outer)
{
    char a[200]; WCHAR w[200] = L""; int i, n, k, over = 0; HWND tip; BOOL before, list = !strcmp(cls, "ListBox"); HWND h = layered(cls, WS_CHILD, made, how, outer, &tip, &before);
    memset(a, 0x7e, sizeof a); a[199] = 0;
    if (list) { SendMessageA(h, LB_ADDSTRING, 0, (LPARAM)"abcdefgh"); n = (int)SendMessageA(h, LB_GETTEXT, 0, (LPARAM)a); }
    else { SetWindowTextA(h, "abcdefgh"); n = GetWindowTextA(h, a, 9); }
    for (i = n < 0 ? 0 : n + 1; i < 199; i++) over += a[i] != 0x7e;
    if (n < 0 || n > 190) a[0] = 0;
    if (list) { SendMessageW(h, LB_ADDSTRING, 0, (LPARAM)L"ijklmnop"); k = (int)SendMessageW(h, LB_GETTEXT, 1, (LPARAM)w); }
    else { SetWindowTextW(h, L"ijklmnop"); k = GetWindowTextW(h, w, 100); }
    printf("Lay/%s_%c%c%d\tuni %d %d A '%s' %d over %d W '", cls, made, how, outer, before, IsWindowUnicode(h), a, n, over);
    for (i = 0; w[i] && i < 40; i++) printf(w[i] > 32 && w[i] < 127 ? "%c" : "<%04x>", w[i]);
    printf("' %d\n", k); fflush(stdout);
    if (tip) DestroyWindow(tip);
    DestroyWindow(h);
}
static void big(char made, int outer)
{
    static const int room[] = { 10, 300, 700, 1501, 3000 }; HWND tip, h; BOOL before; int i, j;
    for (i = 0; i < 1500; i++) long_text[i] = 'a' + i % 26;
    h = layered("Edit", WS_CHILD | ES_MULTILINE, made, 'p', outer, &tip, &before);
    for (i = 0; i < 5; i++) {
        BYTE *a = HeapAlloc(GetProcessHeap(), 0, room[i] + 4000); WCHAR *w = (WCHAR *)HeapAlloc(GetProcessHeap(), 0, room[i] * 2 + 4000); int n, k, over = 0, same, want = min(room[i] - 1, 1500);
        memset(a, 0x7e, room[i] + 4000); memset(w, 0x7e, room[i] * 2 + 4000);
        n = (int)SendMessageA(h, WM_GETTEXT, room[i], (LPARAM)a); k = (int)SendMessageW(h, WM_GETTEXT, room[i], (LPARAM)w);
        same = !strncmp((char *)a, long_text, want) && !a[want];
        for (j = 0; j < want && w[j] == (BYTE)long_text[j]; j++) ;
        same = same * 10 + (j == want && !w[want]);
        for (j = 0; j < 4000; j++) over += a[room[i] + j] != 0x7e;
        for (j = 0; j < 2000; j++) over += w[room[i] + j] != 0x7e7e;
        printf("Big/%d_%c%d_%d\t%d %d same %02d over %d heap %d\n", version, made, outer, room[i], n, k, same, over, HeapValidate(GetProcessHeap(), 0, 0)); fflush(stdout);
        HeapFree(GetProcessHeap(), 0, a); HeapFree(GetProcessHeap(), 0, w);
    }
    if (tip) DestroyWindow(tip);
    DestroyWindow(h);
}

/* ---- Mid */
static HWND mid_tip, mid_window; static WNDPROC a_old, b_old; static int mid_how, b_seen;
static LRESULT CALLBACK mid_a(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_APP + 1) { if (mid_how) tool(mid_tip, h, TTM_DELTOOLW); else DestroyWindow(mid_tip); return 11; }
    return CallWindowProcW(a_old, h, m, w, l);
}
static LRESULT CALLBACK mid_b(HWND h, UINT m, WPARAM w, LPARAM l) { b_seen++; return m == WM_APP + 2 ? 22 : CallWindowProcW(b_old, h, m, w, l); }
static void mid(int how, const WCHAR *cls)
{
    int one, two, three, seen; WCHAR t[64] = L""; HWND h = mid_window = CreateWindowExW(0, cls, L"abc", WS_CHILD, 0, 0, 90, 20, top, 0, 0, 0);
    mid_how = how; mid_tip = new_tip(top); a_old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)mid_a); tool(mid_tip, h, TTM_ADDTOOLW); b_old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)mid_b);
    one = (int)SendMessageW(h, WM_APP + 2, 0, 0); two = (int)SendMessageW(h, WM_APP + 1, 0, 0); b_seen = 0; three = (int)SendMessageW(h, WM_APP + 2, 0, 0); seen = b_seen; GetWindowTextW(h, t, 64);
    printf("Mid/%d_%d_%ls\t%d %d %d seen %d top %d text '%ls'\n", version, how, cls, one, two, three, seen, now(h) == mid_b, t); fflush(stdout);
    DestroyWindow(h); if (how) DestroyWindow(mid_tip);
}

/* ---- Die。套得太深就不再往下传：绕圈的时候进程不至于没了 */
static HWND main_window, edit, button, die_tip; static WNDPROC edit_old, button_old; static int button_seen, die_how, clicks, edit_gone, button_gone, depth, deepest;
static LRESULT pass(WNDPROC old, HWND h, UINT m, WPARAM w, LPARAM l)
{
    LRESULT r = 0;
    if (++depth > deepest) deepest = depth;
    if (depth < 40) r = CallWindowProcW(old, h, m, w, l);
    depth--; return r;
}
static LRESULT CALLBACK edit_proc(HWND h, UINT m, WPARAM w, LPARAM l) { edit_gone += m == WM_NCDESTROY; return pass(edit_old, h, m, w, l); }
static LRESULT CALLBACK button_proc(HWND h, UINT m, WPARAM w, LPARAM l) { button_seen++; button_gone += m == WM_NCDESTROY; return pass(button_old, h, m, w, l); }
static void say(const char *tag) { WCHAR b[64] = L"?"; int n = GetWindowTextW(edit, b, 64); printf("Die/%d_%d_%s\t'%ls' %d deep %d\n", version, die_how, tag, b, n, deepest >= 40); fflush(stdout); }
static LRESULT CALLBACK main_proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_COMMAND && HIWORD(w) == BN_CLICKED && LOWORD(w) == 5) {
        clicks++;
        if (die_how == 1 || die_how == 3) tool(die_tip, button, TTM_DELTOOLW);
        if (die_how == 2) DestroyWindow(die_tip);
        if (die_how == 3) tool(die_tip, button, TTM_ADDTOOLW);
        return 0;
    }
    if (m == WM_CLOSE) { say("close"); DestroyWindow(h); return 0; }
    if (m == WM_DESTROY) { say("destroy"); return 0; }
    return DefWindowProcW(h, m, w, l);
}
static void click(int nth)
{
    int before; SendMessageW(button, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(5, 5)); SendMessageW(button, WM_LBUTTONUP, 0, MAKELPARAM(5, 5));
    before = button_seen; SendMessageW(button, WM_APP, 0, 0);
    printf("Die/%d_%d_click%d\tclicks %d top %d seen %d\n", version, die_how, nth, clicks, now(button) == button_proc, button_seen - before); fflush(stdout);
}
static void die(int how)
{
    die_how = how; clicks = edit_gone = button_gone = depth = deepest = 0;
    main_window = CreateWindowExW(0, L"LayerMain", L"m", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 300, 200, 0, 0, 0, 0);
    edit = CreateWindowExW(0, L"Edit", L"my notes", WS_CHILD | WS_VISIBLE, 0, 0, 100, 20, main_window, (HMENU)4, 0, 0);
    button = CreateWindowExW(0, L"Button", L"go", WS_CHILD | WS_VISIBLE, 0, 40, 100, 20, main_window, (HMENU)5, 0, 0);
    die_tip = new_tip(main_window); tool(die_tip, edit, TTM_ADDTOOLW); tool(die_tip, button, TTM_ADDTOOLW);
    edit_old = (WNDPROC)SetWindowLongPtrW(edit, GWLP_WNDPROC, (LONG_PTR)edit_proc); button_old = (WNDPROC)SetWindowLongPtrW(button, GWLP_WNDPROC, (LONG_PTR)button_proc);
    click(1); click(2);
    if (how >= 4) { tool(die_tip, edit, TTM_DELTOOLW); if (how == 5) tool(die_tip, edit, TTM_ADDTOOLW); say("without"); SetWindowTextW(edit, L"second"); say("set"); }
    SendMessageW(main_window, WM_CLOSE, 0, 0); printf("Die/%d_%d_gone\tedit %d button %d\n", version, how, edit_gone, button_gone); fflush(stdout);
}

/* ---- Cover、Nest。最里的窗口过程对 WM_APP 答 77 */
static WNDPROC cover_old; static int mine, second, below, destroyed, gone;
static LRESULT CALLBACK base(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_APP) { below++; return 77; }
    destroyed += m == WM_DESTROY; gone += m == WM_NCDESTROY; return DefWindowProcW(h, m, w, l);
}
static LRESULT CALLBACK cover(HWND h, UINT m, WPARAM w, LPARAM l) { mine += m == WM_APP; return pass(cover_old, h, m, w, l); }
static LRESULT CALLBACK counted(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR ref) { second += m == WM_APP; return def_sub(h, m, w, l); }
static void ask(const char *name, HWND h, WNDPROC first)
{
    WCHAR b[40] = L"?"; int r; mine = second = below = deepest = depth = 0; r = (int)SendMessageW(h, WM_APP, 0, 0); GetWindowTextW(h, b, 40);
    printf("Cover/%d_%s\tmine %d sub %d below %d answer %d text '%ls' top %s deep %d\n", version, name, mine, second, below, r, b, now(h) == cover ? "mine" : now(h) == first ? "class" : "other", deepest >= 40); fflush(stdout);
}
static void covered(int how)
{
    static const char *names[] = { "deleted", "again", "newtip", "off", "sub", "class", "close" }; char n[40]; WNDPROC first; HWND tip;
    HWND p = CreateWindowExW(0, L"LayerBase", L"main", WS_OVERLAPPEDWINDOW, 0, 0, 300, 300, 0, 0, 0, 0), h = CreateWindowExW(0, L"LayerBase", L"ctl", WS_CHILD | WS_VISIBLE, 0, 0, 100, 30, p, (HMENU)5, 0, 0);
    first = now(h); tip = new_tip(p); destroyed = gone = 0;
    if (how == 4 || how == 5) set_sub(h, counted, 1, 0); else tool(tip, h, TTM_ADDTOOLW);
    cover_old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)cover);
    if (how == 0 || how == 1 || how == 3) tool(tip, h, TTM_DELTOOLW);
    if (how == 1) tool(tip, h, TTM_ADDTOOLW);
    if (how == 2) { DestroyWindow(tip); tip = new_tip(p); tool(tip, h, TTM_ADDTOOLW); }
    if (how == 3) SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)cover_old);
    if (how == 5) SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)first);
    if (how == 4 || how == 5) { remove_sub(h, counted, 1); sprintf(n, "%s_removed", names[how]); ask(n, h, first); set_sub(h, counted, 1, 0); }
    ask(names[how], h, first);
    if (how == 3) { set_sub(h, counted, 1, 0); ask("off_sub", h, first); }
    SendMessageW(p, WM_CLOSE, 0, 0); printf("Cover/%d_%s_gone\tdestroy %d ncdestroy %d\n", version, names[how], destroyed, gone); fflush(stdout); /* 主窗口和控件各一回 */
}
static int used(void) { PROCESS_HEAP_ENTRY e = {0}; int n = 0; HANDLE h = GetProcessHeap(); HeapLock(h); while (HeapWalk(h, &e)) if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n += e.cbData; HeapUnlock(h); return n; }
/* 程序那层盖着的时候摘，再关窗口，两千遍：堆不变大 */
static void leak(void)
{
    int i, before = 0;
    for (i = 0; i < 2100; i++) {
        HWND h = CreateWindowExW(0, L"LayerBase", L"leak", WS_CHILD, 0, 0, 100, 30, top, 0, 0, 0);
        if (i == 100) before = used();
        set_sub(h, counted, 1, 0); cover_old = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)cover); remove_sub(h, counted, 1); DestroyWindow(h);
    }
    printf("Leak/%d\tgrows %d\n", version, used() - before > 40000); fflush(stdout);
}
static HWND nest_tip; static int nest_how;
static LRESULT CALLBACK next1(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR ref) { second += m == WM_APP; return def_sub(h, m, w, l); }
static LRESULT CALLBACK outermost(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR ref)
{
    if (m == WM_APP + 3) {
        void *fill[64]; int i;
        if (nest_how == 0) tool(nest_tip, h, TTM_DELTOOLW);
        if (nest_how == 1) DestroyWindow(nest_tip);
        if (nest_how == 2) { remove_sub(h, next1, 1); remove_sub(h, next1, 2); }
        if (nest_how == 3) { remove_sub(h, next1, 1); set_sub(h, next1, 1, 0); }
        for (i = 0; i < 64; i++) memset(fill[i] = HeapAlloc(GetProcessHeap(), 0, sizeof(void *) * 4), 0xaa, sizeof(void *) * 4);
        return 33;
    }
    if (m == WM_APP) {
        mine++;
        if (nest_how >= 4) { remove_sub(h, outermost, 9); if (nest_how == 5 && mine < 5) set_sub(h, outermost, 9, 0); }
        else if (SendMessageW(h, WM_APP + 3, 0, 0) != 33) mine += 100;
    }
    return def_sub(h, m, w, l);
}
static void nest(int how)
{
    int r, again; HWND h = CreateWindowExW(0, L"LayerBase", L"nest", WS_CHILD, 0, 0, 100, 30, top, 0, 0, 0); WNDPROC first = now(h);
    nest_how = how; nest_tip = new_tip(top); mine = second = below = 0;
    if (how < 2) tool(nest_tip, h, TTM_ADDTOOLW); else if (how < 4) { set_sub(h, next1, 2, 0); set_sub(h, next1, 1, 0); }
    set_sub(h, outermost, 9, 0); r = (int)SendMessageW(h, WM_APP, 0, 0);
    printf("Nest/%d_%d\tmine %d next %d below %d answer %d", version, how, mine, second, below, r); fflush(stdout);
    mine = second = below = 0; again = (int)SendMessageW(h, WM_APP, 0, 0); remove_sub(h, outermost, 9);
    printf(" again %d %d %d %d class %d\n", mine, second, below, again, now(h) == first); fflush(stdout);
    DestroyWindow(h);
}

int main(void)
{
    static const char *controls[] = { "Edit", "Button", "Static", "ListBox" }; static const WCHAR *wide[] = { L"Edit", L"Button", L"Static" }; const char *made, *how; int i, k, v; WNDCLASSW c = {0}; SetSub five_set = 0; RemoveSub five_remove = 0; DefSub five_def = 0;
    c.lpfnWndProc = main_proc; c.lpszClassName = L"LayerMain"; RegisterClassW(&c); c.lpfnWndProc = base; c.lpszClassName = L"LayerBase"; RegisterClassW(&c);
    top = CreateWindowExA(0, "Static", "p", WS_OVERLAPPEDWINDOW, 0, 0, 300, 300, 0, 0, 0, 0);
    for (v = 5; v <= 6; v++) {
        if (!load(v)) { printf("没有第 %d 版\n", v); return 1; }
        if (v == 5) { five_set = set_sub; five_remove = remove_sub; five_def = def_sub; }
        for (k = 0; k < 2; k++) for (i = 0; i < 3; i++) mid(k, wide[i]);
        for (k = 0; k < 6; k++) die(k);
        for (k = 0; k < 7; k++) covered(k);
        leak();
        if (v == 5) for (i = 0; i < 4; i++) for (made = "AW"; *made; made++) for (how = "pa"; *how; how++) for (k = 0; k < 5; k++) lay(controls[i], *made, *how, k);
        for (made = "AW"; *made; made++) for (k = 0; k < 5; k++) big(*made, k);
    }
    /* 错了会崩的放最后。第 5 版的提示这时候建不出来了，只问摘自己的 */
    for (k = 0; k < 6; k++) nest(k);
    set_sub = five_set; remove_sub = five_remove; def_sub = five_def; version = 5; for (k = 2; k < 6; k++) nest(k);
    return 0;
}
