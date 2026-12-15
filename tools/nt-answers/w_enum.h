/* SPDX-License-Identifier: MIT */
/* 系统自带的类、找窗口、列窗口（ADR 0286）：出错框、对话框用的 #32770、Static、Button 是系统登记的；
 * 程序常用 FindWindow 看自己是不是已经开着、EnumWindows 系列列窗口。
 * - Window/builtin_<名字>：GetClassInfoExW(NULL, 名字) 答什么：原子（字符串原子打 c000，整数原子打数）、样式、类和窗口的额外字节、
 *   光标是不是 IDC_ARROW、背景、图标、实例是 0 还是 user32。
 * - Window/find_*：两个隐藏的顶层窗口 A、B（B 后建）、A 下面两个子窗口 C1、C2（C2 后建）、C1 下面一个 G，一个消息窗口 M。
 * - Window/enum_*：EnumThreadWindows、EnumChildWindows 的次序（打名字），EnumWindows 里 A、B 谁先；GetWindow 的子窗口次序。 */

static const char *en_name(HWND w, HWND *list, const char *const *names, int n)
{
    int i;
    if (!w) return "0";
    for (i = 0; i < n; i++)
        if (list[i] == w) return names[i];
    return "?";
}

typedef struct {
    HWND *list;
    const char *const *names;
    int n;
    char at[400];
    size_t used;
    int count;
} en_walk;

static BOOL CALLBACK en_collect(HWND w, LPARAM l)
{
    en_walk *k = (en_walk *)l;
    const char *name = en_name(w, k->list, k->names, k->n);
    k->count++;
    if (name[0] != '?' && k->used < sizeof k->at)
        k->used += (size_t)snprintf(k->at + k->used, sizeof k->at - k->used, "%s%s", k->used ? "," : "", name);
    return TRUE;
}

static void probe_builtin_classes(void)
{
    static const WCHAR *const names[] = {L"Button", L"ComboBox", L"ComboLBox", L"#32770", L"Edit", L"ListBox", L"MDIClient",
                                         L"ScrollBar", L"Static", L"#32768", L"#32772", L"IME", L"Message", L"#32769"};
    HCURSOR arrow = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    HMODULE user = GetModuleHandleW(L"user32.dll");
    unsigned i;
    for (i = 0; i < sizeof names / sizeof names[0]; i++) {
        WNDCLASSEXW wc;
        ATOM atom;
        char name[40], range[16];
        memset(&wc, 0, sizeof wc);
        wc.cbSize = sizeof wc;
        SetLastError(0);
        atom = (ATOM)GetClassInfoExW(NULL, names[i], &wc);
        tx_name(name, sizeof name, names[i]);
        if (name[0] == '#') name[0] = 'n';
        if (atom >= 0xC000) snprintf(range, sizeof range, "c000");
        else snprintf(range, sizeof range, "%u", atom);
        printf("Window/builtin_%s\tok=%d err=%lu atom=%s style=%x cls=%d wnd=%d cursor=%s brush=%llx icon=%d small=%d instance=%s proc=%d\n",
               name, atom != 0, atom ? 0UL : GetLastError(), range, wc.style, wc.cbClsExtra, wc.cbWndExtra,
               !wc.hCursor ? "0" : wc.hCursor == arrow ? "arrow" : "other", (unsigned long long)(ULONG_PTR)wc.hbrBackground,
               wc.hIcon != NULL, wc.hIconSm != NULL, !wc.hInstance ? "0" : wc.hInstance == user ? "user32" : "other",
               wc.lpfnWndProc != NULL);
    }
}

static LRESULT CALLBACK en_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    return DefWindowProcW(w, m, wp, lp);
}

static void probe_enum(void)
{
    static const char *const names[] = {"A", "B", "C1", "C2", "G", "M"};
    HWND list[6];
    WNDCLASSEXW wc;
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND w;
    en_walk k;
    DWORD e;
    char order[200];
    size_t used;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = en_proc;
    wc.hInstance = self;
    wc.lpszClassName = L"KeainieFind";
    RegisterClassExW(&wc);
    list[0] = CreateWindowExW(0, L"KeainieFind", L"Find A", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, self, NULL);
    list[1] = CreateWindowExW(0, L"KeainieFind", L"Find B", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, self, NULL);
    list[2] = CreateWindowExW(0, L"KeainieFind", L"Find C1", WS_CHILD, 0, 0, 10, 10, list[0], (HMENU)1, self, NULL);
    list[3] = CreateWindowExW(0, L"KeainieFind", L"Find C2", WS_CHILD, 0, 0, 10, 10, list[0], (HMENU)2, self, NULL);
    list[4] = CreateWindowExW(0, L"KeainieFind", L"Find G", WS_CHILD, 0, 0, 5, 5, list[2], (HMENU)3, self, NULL);
    list[5] = CreateWindowExW(0, L"KeainieFind", L"Find M", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, self, NULL);

    /* FindWindow：类和标题、只给类、只给标题、没有的（错误码）、子窗口找不到、消息窗口找不到 */
    SetLastError(0xdead);
    w = FindWindowW(L"KeainieFind", L"Find A");
    printf("Window/find_top\tboth=%s", en_name(w, list, names, 6));
    printf(" class=%s", en_name(FindWindowW(L"KeainieFind", NULL), list, names, 6));
    printf(" title=%s", en_name(FindWindowW(NULL, L"Find B"), list, names, 6));
    printf(" child=%s", en_name(FindWindowW(NULL, L"Find C1"), list, names, 6));
    printf(" message=%s", en_name(FindWindowW(NULL, L"Find M"), list, names, 6));
    printf(" case=%s", en_name(FindWindowW(L"keainiefind", L"find a"), list, names, 6));
    SetLastError(0xdead);
    w = FindWindowW(L"KeainieFind", L"Nothing");
    e = GetLastError();
    printf(" none=%s:%lx", en_name(w, list, names, 6), e);
    SetLastError(0xdead);
    w = FindWindowW(L"KeainieNoClass", NULL);
    e = GetLastError();
    printf(" noclass=%s:%lx\n", en_name(w, list, names, 6), e);

    /* FindWindowEx：在 A 下面找、从 C1 往后找、找孙子、在 HWND_MESSAGE 下面找、顶层从 B 往后找 */
    printf("Window/find_ex\tfirst=%s", en_name(FindWindowExW(list[0], NULL, L"KeainieFind", NULL), list, names, 6));
    printf(" after=%s", en_name(FindWindowExW(list[0], list[2], L"KeainieFind", NULL), list, names, 6));
    printf(" after_last=%s", en_name(FindWindowExW(list[0], list[3], L"KeainieFind", NULL), list, names, 6));
    printf(" grandchild=%s", en_name(FindWindowExW(list[0], NULL, NULL, L"Find G"), list, names, 6));
    printf(" message=%s", en_name(FindWindowExW(HWND_MESSAGE, NULL, L"KeainieFind", NULL), list, names, 6));
    printf(" top_after_b=%s", en_name(FindWindowExW(NULL, list[1], L"KeainieFind", NULL), list, names, 6));
    printf(" top_after_a=%s\n", en_name(FindWindowExW(NULL, list[0], L"KeainieFind", NULL), list, names, 6));

    /* 子窗口的次序：GetWindow 从第一个往后、EnumChildWindows（连孙子） */
    used = 0;
    order[0] = 0;
    for (w = GetWindow(list[0], GW_CHILD); w && used < sizeof order; w = GetWindow(w, GW_HWNDNEXT))
        used += (size_t)snprintf(order + used, sizeof order - used, "%s%s", used ? "," : "", en_name(w, list, names, 6));
    memset(&k, 0, sizeof k);
    k.list = list, k.names = names, k.n = 6;
    SetLastError(0xdead);
    printf("Window/enum_child\tgetwindow=%s enum=%d:", order, EnumChildWindows(list[0], en_collect, (LPARAM)&k));
    printf("%s count=%d err=%lx", k.at, k.count, GetLastError());
    memset(&k, 0, sizeof k);
    k.list = list, k.names = names, k.n = 6;
    SetLastError(0xdead);
    printf(" leaf=%d:%d:%lx\n", EnumChildWindows(list[4], en_collect, (LPARAM)&k), k.count, GetLastError());

    /* 这条线程的顶层窗口；EnumWindows 里只打我们的（别的进程的不打） */
    memset(&k, 0, sizeof k);
    k.list = list, k.names = names, k.n = 6;
    printf("Window/enum_thread\tok=%d:", EnumThreadWindows(GetCurrentThreadId(), en_collect, (LPARAM)&k));
    printf("%s", k.at);
    memset(&k, 0, sizeof k);
    k.list = list, k.names = names, k.n = 6;
    printf(" windows=%d:", EnumWindows(en_collect, (LPARAM)&k));
    printf("%s", k.at);
    SetLastError(0xdead);
    printf(" bad_thread=%d:%lx\n", EnumThreadWindows(0x7ffffff0, en_collect, (LPARAM)&k), GetLastError());

    /* 第二版：GetWindow 的几种关系（子窗口之间、顶层窗口的子窗口、主人），桌面窗口，对话框基本单位 */
    {
        HWND desk = GetDesktopWindow();
        WCHAR cls[64];
        char name[64];
        RECT r;
        LONG units = GetDialogBaseUnits();
        HWND owned = CreateWindowExW(0, L"KeainieFind", L"Find O", WS_POPUP, 0, 0, 10, 10, list[1], NULL, self, NULL);
        printf("Window/get_window	first=%s last=%s next=%s prev=%s next_last=%s prev_first=%s child=%s child_leaf=%s owner=%s owner_child=%s",
               en_name(GetWindow(list[3], GW_HWNDFIRST), list, names, 6), en_name(GetWindow(list[2], GW_HWNDLAST), list, names, 6),
               en_name(GetWindow(list[2], GW_HWNDNEXT), list, names, 6), en_name(GetWindow(list[3], GW_HWNDPREV), list, names, 6),
               en_name(GetWindow(list[3], GW_HWNDNEXT), list, names, 6), en_name(GetWindow(list[2], GW_HWNDPREV), list, names, 6),
               en_name(GetWindow(list[0], GW_CHILD), list, names, 6), en_name(GetWindow(list[4], GW_CHILD), list, names, 6),
               owned && GetWindow(owned, GW_OWNER) == list[1] ? "B" : "?", en_name(GetWindow(list[2], GW_OWNER), list, names, 6));
        SetLastError(0xdead);
        printf(" bad=%s:%lx", en_name(GetWindow(list[0], 99), list, names, 6), GetLastError());
        printf(" top_next=%s message_next=%s\n", en_name(GetWindow(list[1], GW_HWNDNEXT), list, names, 6) /* 新建的 O 在 B 上面 */,
               en_name(GetWindow(list[5], GW_HWNDNEXT), list, names, 6));
        cls[0] = 0;
        GetClassNameW(desk, cls, 64);
        tx_name(name, sizeof name, cls);
        GetWindowRect(desk, &r);
        printf("Window/desktop_window	handle=%llx class=%s is=%d visible=%d style=%lx ex=%lx rect=%d,%d thread=%d parent=%llx ancestor_a=%d "
               "child_top=%d top_parent=%llx units=%d,%d\n",
               (unsigned long long)(ULONG_PTR)desk, name, IsWindow(desk), IsWindowVisible(desk),
               (unsigned long)GetWindowLongW(desk, GWL_STYLE), (unsigned long)GetWindowLongW(desk, GWL_EXSTYLE),
               (int)(r.right - r.left == GetSystemMetrics(SM_CXSCREEN)), (int)(r.bottom - r.top == GetSystemMetrics(SM_CYSCREEN)),
               GetWindowThreadProcessId(desk, NULL) == GetCurrentThreadId(), (unsigned long long)(ULONG_PTR)GetParent(desk),
               GetAncestor(list[0], GA_PARENT) == desk, GetWindow(desk, GW_CHILD) != NULL,
               (unsigned long long)(ULONG_PTR)GetParent(list[0]), LOWORD(units), HIWORD(units));
        if (owned) DestroyWindow(owned);
    }

    DestroyWindow(list[5]);
    DestroyWindow(list[1]);
    DestroyWindow(list[0]);
    UnregisterClassW(L"KeainieFind", self);
}
