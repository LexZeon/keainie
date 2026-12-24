/* SPDX-License-Identifier: MIT
 * 剪贴板（里程碑 M9）。文档「Clipboard Operations」「Clipboard Formats」「OpenClipboard」「EmptyClipboard」「SetClipboardData」
 * 「GetClipboardData」「EnumClipboardFormats」「SetClipboardViewer」「AddClipboardFormatListener」「WM_RENDERFORMAT」
 * 「WM_RENDERALLFORMATS」「WM_DESTROYCLIPBOARD」。会先把剪贴板清空。window.c 在 probe_send() 以后调 probe_clipboard()。 */
static char cb_log[1024];
static HWND cb_one, cb_two;
static int cb_render;

static void cb_note(const char *format, ...)
{
    size_t at = strlen(cb_log);
    va_list args;
    va_start(args, format);
    if (at < sizeof(cb_log) - 64) vsnprintf(cb_log + at, sizeof(cb_log) - at, format, args);
    va_end(args);
}

static HGLOBAL cb_bytes(const void *data, SIZE_T size)
{
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, size);
    memcpy(GlobalLock(h), data, size);
    GlobalUnlock(h);
    return h;
}

/* WM_DRAWCLIPBOARD 的 wParam 文档说没用，真 Windows 放的是剪贴板的主人；WM_CLIPBOARDUPDATE 的是有几种格式 */
static const char *cb_what(WPARAM wp)
{
    if (!wp) return "0";
    if ((HWND)wp == cb_one) return "one";
    if ((HWND)wp == cb_two) return "two";
    return IsWindow((HWND)wp) ? "window" : "?";
}

static int cb_dying;

static LRESULT CALLBACK cb_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *who = w == cb_one ? "one" : w == cb_two ? "two" : "new";
    switch (m) {
    case WM_RENDERFORMAT:
        cb_note(" %s:render(%d,%d,open=%d)", who, wp < 0xc000 ? (int)wp : -1, lp != 0, GetOpenClipboardWindow() != NULL); /* 起名的号每回不一样 */
        if (cb_render) cb_note("=%d", SetClipboardData((UINT)wp, cb_bytes("later", 6)) != NULL);
        return 0;
    case WM_RENDERALLFORMATS:
        cb_note(" %s:render_all(%d,%d,open=%d)", who, wp != 0, lp != 0, GetOpenClipboardWindow() != NULL);
        if (cb_render && OpenClipboard(w)) {
            cb_note("=%d", SetClipboardData(CF_TEXT, cb_bytes("at the end", 11)) != NULL);
            CloseClipboard();
        }
        return 0;
    case WM_DESTROYCLIPBOARD: cb_note(" %s:destroy(%d,%d)", who, wp != 0, lp != 0); return 0;
    case WM_DRAWCLIPBOARD:
        cb_note(" %s:draw(%s,%d,sent=%d)", who, cb_what(wp), lp != 0, InSendMessage());
        return 0;
    case WM_CHANGECBCHAIN: cb_note(" %s:chain(%d,%d)", who, (HWND)wp == cb_two, lp != 0); return 0;
    case WM_CLIPBOARDUPDATE: cb_note(" %s:update(%d,%d,sent=%d)", who, (int)wp, lp != 0, InSendMessage()); return 0;
    case 0x90:
    case WM_DESTROY:
    case WM_NCDESTROY:
        if (cb_dying) cb_note(" %s:%x,owner=%d", who, m, GetClipboardOwner() == w);
        break;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void cb_pump(void)
{
    MSG msg;
    DWORD end = GetTickCount() + 120;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(5);
    }
}

/* 别的程序（剪贴板历史那种）可能正开着：多试几回 */
static int cb_open(HWND w)
{
    int i;
    for (i = 0; i < 100; i++) {
        if (OpenClipboard(w)) return 1;
        Sleep(10);
    }
    return 0;
}

static void cb_messages(const char *name)
{
    cb_pump();
    printf("Window/clip_%s\t%s\n", name, cb_log);
    cb_log[0] = 0;
}

static void cb_formats(void)
{
    char name[64];
    UINT f = 0;
    int n = 0;
    printf(" n=%d [", CountClipboardFormats());
    while ((f = EnumClipboardFormats(f)) && n++ < 24) {
        if (f >= 0xc000 && GetClipboardFormatNameA(f, name, sizeof(name))) printf(" %s", name);
        else printf(" %u", f);
    }
    printf(" ]e%lu", GetLastError());
}

static void cb_hex(const char *name, UINT format, int most)
{
    HANDLE h = GetClipboardData(format);
    const BYTE *p = h ? GlobalLock(h) : NULL;
    int i, n = p ? (int)GlobalSize(h) : 0;
    printf(" %s=%d:", name, n);
    for (i = 0; i < n && i < most; i++) printf("%02x", p[i]);
    if (p) GlobalUnlock(h);
}

static DWORD CALLBACK cb_other(void *arg)
{
    DWORD *out = arg;
    SetLastError(0xbeef);
    out[0] = OpenClipboard(NULL);
    out[1] = GetLastError();
    out[2] = GetOpenClipboardWindow() == cb_one;
    out[3] = IsClipboardFormatAvailable(CF_TEXT);
    out[4] = CloseClipboard();
    out[5] = GetLastError();
    out[6] = SetClipboardData(CF_TEXT, cb_bytes("t", 2)) != NULL;
    out[7] = GetLastError();
    out[8] = GetClipboardData(CF_TEXT) != NULL;
    out[9] = GetLastError();
    return 0;
}

static void probe_clipboard_more(void);

static void probe_clipboard(void)
{
    static const WCHAR words[] = {'a', 0x4e2d, 0x6587, 0xe9, 0};
    static const BYTE rows[] = {40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                                0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0};
    WNDCLASSW wc = {0};
    HANDLE set, got, again, thread, private;
    HWND was;
    DWORD seq, other[10];
    UINT html, want[3], count = 0, list[16];
    WCHAR name[32];
    BITMAP bm;
    HBITMAP picture;
    HDC dc;
    int i, a, b, c;

    wc.lpfnWndProc = cb_proc;
    wc.lpszClassName = L"probe clipboard";
    RegisterClassW(&wc);
    cb_one = CreateWindowW(L"probe clipboard", L"one", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_two = CreateWindowW(L"probe clipboard", L"two", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    html = RegisterClipboardFormatW(L"HTML Format");

    /* 没打开的时候 */
#define CB_TRY(what, call) (SetLastError(0xbeef), printf(" %s=%d", what, (int)(call)), printf(",e%lu", GetLastError()))
    printf("Window/clip_closed\t");
    CB_TRY("empty", EmptyClipboard());
    CB_TRY("close", CloseClipboard());
    CB_TRY("set", SetClipboardData(CF_TEXT, cb_bytes("x", 2)) != NULL);
    CB_TRY("get", GetClipboardData(CF_TEXT) != NULL);
    CB_TRY("enum", EnumClipboardFormats(0));
    CB_TRY("bad_window", OpenClipboard((HWND)0x1234));
    CB_TRY("holder", GetOpenClipboardWindow() != NULL);
    printf("\n");

    cb_open(cb_one);
    printf("Window/clip_open\t holder=%d", GetOpenClipboardWindow() == cb_one);
    CB_TRY("again", OpenClipboard(cb_one));
    CB_TRY("two", OpenClipboard(cb_two));
    CB_TRY("none", OpenClipboard(NULL));
    thread = CreateThread(NULL, 0, cb_other, other, 0, NULL);
    WaitForSingleObject(thread, 5000);
    CloseHandle(thread);
    printf(" thread=%lu,e%lu holder=%lu close=%lu,e%lu set=%lu,e%lu get=%lu,e%lu", other[0], other[1], other[2], other[4], other[5], other[6],
           other[7], other[8], other[9]);
    seq = GetClipboardSequenceNumber();
    CB_TRY("empty", EmptyClipboard());
    printf(" seq=%ld owner=%d", (long)(GetClipboardSequenceNumber() - seq), GetClipboardOwner() == cb_one);
    cb_formats();
    seq = GetClipboardSequenceNumber();
    CB_TRY("close", CloseClipboard());
    printf(" seq=%ld owner=%d holder=%d\n", (long)(GetClipboardSequenceNumber() - seq), GetClipboardOwner() == cb_one,
           GetOpenClipboardWindow() != NULL);
    cb_messages("open_messages");

    /* 字：放 Unicode 的，别的两种和语言自动有 */
    cb_open(cb_one);
    EmptyClipboard();
    seq = GetClipboardSequenceNumber();
    set = cb_bytes(words, sizeof(words));
    got = SetClipboardData(CF_UNICODETEXT, set);
    printf("Window/clip_unicode\t same=%d seq=%ld", got == set, (long)(GetClipboardSequenceNumber() - seq));
    cb_formats();
    printf(" early=%d,%d", IsClipboardFormatAvailable(CF_TEXT), GetClipboardData(CF_TEXT) != NULL);
    got = GetClipboardData(CF_UNICODETEXT);
    printf(" own=%d", got == set);
    seq = GetClipboardSequenceNumber();
    CloseClipboard();
    printf(" closed_seq=%ld |", (long)(GetClipboardSequenceNumber() - seq));
    cb_open(cb_two);
    cb_formats();
    got = GetClipboardData(CF_UNICODETEXT);
    again = GetClipboardData(CF_UNICODETEXT);
    printf(" again=%d", got == again);
    cb_hex("unicode", CF_UNICODETEXT, 16);
    cb_hex("text", CF_TEXT, 16);
    cb_hex("oem", CF_OEMTEXT, 16);
    cb_hex("locale", CF_LOCALE, 16);
    CB_TRY("absent", GetClipboardData(CF_DIB) != NULL);
    CB_TRY("absent_far", GetClipboardData(0xffff) != NULL);
    CloseClipboard();
    printf("\nWindow/clip_unicode_ask\t text=%d oem=%d locale=%d dib=%d html=%d zero=%d", IsClipboardFormatAvailable(CF_TEXT),
           IsClipboardFormatAvailable(CF_OEMTEXT), IsClipboardFormatAvailable(CF_LOCALE), IsClipboardFormatAvailable(CF_DIB),
           IsClipboardFormatAvailable(html), IsClipboardFormatAvailable(0));
    want[0] = CF_DIB, want[1] = CF_TEXT, want[2] = CF_UNICODETEXT;
    a = GetPriorityClipboardFormat(want, 3);
    b = GetPriorityClipboardFormat(want, 1);
    c = GetUpdatedClipboardFormats(list, 16, &count);
    printf(" priority=%d,%d updated=%d,%u:", a, b, c, count);
    for (i = 0; i < (int)count && i < 16; i++) printf(" %u", list[i]);
    CB_TRY("small", GetUpdatedClipboardFormats(list, 1, &count));
    printf(" n=%u\n", count);

    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, cb_bytes("caf\xe9", 5));
    printf("Window/clip_text\t");
    cb_formats();
    CloseClipboard();
    cb_open(NULL);
    cb_formats();
    cb_hex("unicode", CF_UNICODETEXT, 16);
    cb_hex("oem", CF_OEMTEXT, 16);
    cb_hex("locale", CF_LOCALE, 16);
    CloseClipboard();

    /* 起名的格式，次序照放的次序 */
    printf("\nWindow/clip_named\t range=%d same=%d", html >= 0xc000, RegisterClipboardFormatA("html format") == html);
    a = GetClipboardFormatNameW(html, name, 32);
    printf(" name=%d,%c", a, (char)name[0]);
    CB_TRY("name_short", GetClipboardFormatNameW(html, name, 5));
    CB_TRY("name_text", GetClipboardFormatNameW(CF_TEXT, name, 32));
    CB_TRY("name_none", GetClipboardFormatNameW(0xfff0, name, 32));
    CB_TRY("empty_name", RegisterClipboardFormatW(L""));
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(html, cb_bytes("<b>", 4));
    private = cb_bytes("own", 4);
    SetClipboardData(CF_PRIVATEFIRST, private);
    SetClipboardData(CF_UNICODETEXT, cb_bytes(words, sizeof(words)));
    set = cb_bytes("<i>", 4);
    SetClipboardData(html, set);
    cb_formats();
    printf(" replaced=%d private=%d", GetClipboardData(html) == set, GetClipboardData(CF_PRIVATEFIRST) == private);
    CloseClipboard();
    cb_open(cb_two);
    cb_formats();
    cb_hex("html", html, 8);
    CloseClipboard();
    printf("\n");
    cb_messages("named_messages");

    /* 换了主人 */
    cb_open(cb_two);
    EmptyClipboard();
    printf("Window/clip_owner\t two=%d", GetClipboardOwner() == cb_two);
    CloseClipboard();
    cb_open(NULL);
    a = GetClipboardOwner() == cb_two;
    EmptyClipboard();
    printf(" kept=%d none=%d", a, GetClipboardOwner() == NULL);
    CB_TRY("set", SetClipboardData(CF_TEXT, cb_bytes("y", 2)) != NULL);
    CB_TRY("later", SetClipboardData(CF_DIB, NULL) != NULL);
    cb_formats();
    CloseClipboard();
    printf("\n");
    cb_messages("owner_messages");

    /* 要的时候才给 */
    cb_open(cb_one);
    EmptyClipboard();
    seq = GetClipboardSequenceNumber();
    printf("Window/clip_later\t");
    CB_TRY("set", SetClipboardData(CF_TEXT, NULL) != NULL);
    printf(" seq=%ld", (long)(GetClipboardSequenceNumber() - seq));
    SetClipboardData(html, NULL);
    cb_formats();
    CloseClipboard();
    cb_open(cb_two);
    CB_TRY("not_given", GetClipboardData(html) != NULL);
    cb_note(" /");
    cb_render = 1;
    seq = GetClipboardSequenceNumber();
    cb_hex("unicode", CF_UNICODETEXT, 16);
    printf(" seq=%ld", (long)(GetClipboardSequenceNumber() - seq));
    cb_note(" /");
    cb_hex("text", CF_TEXT, 16);
    cb_formats();
    CloseClipboard();
    printf("\n");
    cb_messages("later_messages");

    /* 主人的窗口没了 */
    was = CreateWindowW(L"probe clipboard", L"new", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_open(was);
    EmptyClipboard();
    SetClipboardData(html, NULL);
    SetClipboardData(CF_TEXT, NULL);
    CloseClipboard();
    seq = GetClipboardSequenceNumber();
    DestroyWindow(was);
    printf("Window/clip_gone\t seq=%d owner=%d", GetClipboardSequenceNumber() != seq, GetClipboardOwner() != NULL);
    cb_open(cb_two);
    cb_formats();
    cb_hex("text", CF_TEXT, 16);
    CloseClipboard();
    printf("\n");
    cb_messages("gone_messages");
    cb_render = 0;

    /* 盯着剪贴板的 */
    printf("Window/clip_viewer\t none=%d", GetClipboardViewer() == NULL);
    was = SetClipboardViewer(cb_two);
    printf(" was=%d now=%d", was != NULL, GetClipboardViewer() == cb_two);
    CB_TRY("bad", SetClipboardViewer((HWND)0x1234) != NULL);
    printf("\n");
    cb_messages("viewer_first");
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, cb_bytes("z", 2));
    cb_note(" /");
    CloseClipboard();
    cb_note(" /");
    cb_open(cb_one);
    CloseClipboard();
    cb_messages("viewer_change");
    printf("Window/clip_viewer_chain\t");
    CB_TRY("not_first", ChangeClipboardChain(cb_one, NULL));
    CB_TRY("first", ChangeClipboardChain(cb_two, NULL));
    printf(" now=%d\n", GetClipboardViewer() != NULL);
    cb_messages("viewer_chain_messages");
    printf("Window/clip_listener\t");
    CB_TRY("add", AddClipboardFormatListener(cb_one));
    CB_TRY("twice", AddClipboardFormatListener(cb_one));
    CB_TRY("bad", AddClipboardFormatListener((HWND)0x1234));
    printf("\n");
    cb_messages("listener_first");
    cb_open(cb_two);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, cb_bytes("w", 2));
    SetClipboardData(html, cb_bytes("w", 2));
    CloseClipboard();
    cb_note(" /");
    cb_open(cb_two);
    CloseClipboard();
    cb_messages("listener_change");
    printf("Window/clip_listener_off\t");
    CB_TRY("remove", RemoveClipboardFormatListener(cb_one));
    CB_TRY("twice", RemoveClipboardFormatListener(cb_one));
    printf("\n");

    /* 图 */
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(CF_DIB, cb_bytes(rows, sizeof(rows)));
    CloseClipboard();
    cb_open(cb_one);
    printf("Window/clip_dib\t");
    cb_formats();
    got = GetClipboardData(CF_BITMAP);
    memset(&bm, 0, sizeof(bm));
    a = GetObjectW(got, sizeof(bm), &bm);
    dc = CreateCompatibleDC(NULL);
    SelectObject(dc, got);
    printf(" bitmap=%d,%ldx%ld bits=%d %06lx %06lx %06lx", a, bm.bmWidth, bm.bmHeight, bm.bmBits != NULL, GetPixel(dc, 0, 0), GetPixel(dc, 1, 0),
           GetPixel(dc, 0, 1));
    DeleteDC(dc);
    cb_hex("v5", CF_DIBV5, 56);
    CloseClipboard();
    printf("\n");
    dc = GetDC(NULL);
    picture = CreateCompatibleBitmap(dc, 3, 2);
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(CF_BITMAP, picture);
    CloseClipboard();
    cb_open(cb_one);
    printf("Window/clip_bitmap\t");
    cb_formats();
    printf(" own=%d", GetClipboardData(CF_BITMAP) == picture);
    cb_hex("dib", CF_DIB, 20);
    cb_hex("v5", CF_DIBV5, 20);
    EmptyClipboard();
    printf(" freed=%d\n", GetObjectW(picture, sizeof(bm), &bm) == 0);
    CloseClipboard();
    ReleaseDC(NULL, dc);
    cb_messages("dib_messages");

    /* 开着的时候窗口没了、线程没关就完了 */
    was = CreateWindowW(L"probe clipboard", L"new", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_open(was);
    DestroyWindow(was);
    printf("Window/clip_left_open\t holder=%d", GetOpenClipboardWindow() != NULL);
    CB_TRY("empty", EmptyClipboard());
    CB_TRY("open", OpenClipboard(cb_one));
    CB_TRY("close", CloseClipboard());
    printf("\n");
    DestroyWindow(cb_one);
    DestroyWindow(cb_two);
    probe_clipboard_more();
    UnregisterClassW(L"probe clipboard", NULL);
}

/* 别的程序：另开一个自己，做一件事就走（--clip-child <做什么> <父进程号>） */
static int clip_child(void)
{
    const WCHAR *line = wcsstr(GetCommandLineW(), L"--clip-child");
    static const WCHAR words[] = {0x5b50, 0x8fdb, 0x7a0b, 0};
    unsigned long parent = 0;
    WCHAR what = 0, name[64];
    WNDCLASSW wc = {0};
    HANDLE ready, done;
    DWORD start = GetTickCount();
    MSG msg;
    HWND w;

    if (line) what = line[13], parent = wcstoul(line + 15, NULL, 10);
    wsprintfW(name, L"keainie-clip-ready-%lu", parent);
    ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, name);
    wsprintfW(name, L"keainie-clip-done-%lu", parent);
    done = OpenEventW(SYNCHRONIZE, FALSE, name);
    wc.lpfnWndProc = cb_proc;
    wc.lpszClassName = L"probe clipboard child";
    RegisterClassW(&wc);
    w = CreateWindowW(L"probe clipboard child", L"new", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_render = 1;
    cb_open(what == 'h' ? NULL : w);
    if (what != 'h') {
        EmptyClipboard();
        if (what == 't') { /* 放两种就走，窗口也不销毁 */
            SetClipboardData(CF_UNICODETEXT, cb_bytes(words, sizeof(words)));
            SetClipboardData(RegisterClipboardFormatW(L"Keainie Probe Format"), cb_bytes("\1\0\2", 3));
        } else { /* s：一直在，要了才给；l：说好要了才给，没给就走 */
            SetClipboardData(CF_TEXT, NULL);
            SetClipboardData(CF_DIB, NULL);
            SetClipboardData(RegisterClipboardFormatW(L"Keainie Probe Format"), cb_bytes("\3", 1));
        }
        CloseClipboard();
    }
    if (ready) SetEvent(ready);
    while ((what == 's' || what == 'h') && done && WaitForSingleObject(done, 0) != WAIT_OBJECT_0 && GetTickCount() - start < 5000) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(5);
    }
    ExitProcess(strstr(cb_log, "destroy") ? 7 : 0); /* 主人被换掉时收到了 WM_DESTROYCLIPBOARD 没有 */
}

static HANDLE cb_ready, cb_done;

/* 等的时候收消息：别的程序清空剪贴板时给原来的主人发 WM_DESTROYCLIPBOARD、等它答 */
static int cb_wait(HANDLE what)
{
    MSG msg;
    int i;
    for (i = 0; i < 1200; i++) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        if (WaitForSingleObject(what, 5) == WAIT_OBJECT_0) return 1;
    }
    return 0;
}

static HANDLE cb_start(const char *what)
{
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 64], name[64];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    DWORD me = GetCurrentProcessId();
    wsprintfW(name, L"keainie-clip-ready-%lu", me);
    cb_ready = CreateEventW(NULL, FALSE, FALSE, name);
    wsprintfW(name, L"keainie-clip-done-%lu", me);
    cb_done = CreateEventW(NULL, TRUE, FALSE, name);
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(cmd, L"\"%s\" --clip-child %c %lu", self, what[0], me);
    if (!CreateProcessW(self, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread);
    printf(" ready=%d", cb_wait(cb_ready));
    return pi.hProcess;
}

static void cb_finish(HANDLE child)
{
    DWORD code = 99;
    SetEvent(cb_done);
    cb_wait(child);
    GetExitCodeProcess(child, &code);
    printf(" exit=%lu", code);
    CloseHandle(child);
    CloseHandle(cb_ready);
    CloseHandle(cb_done);
}

/* 只放一种，看列出来有哪几种；放的归剪贴板 */
static void cb_only(const char *name, UINT first, HANDLE one, UINT second, HANDLE other)
{
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(first, one);
    if (second) SetClipboardData(second, other);
    CloseClipboard();
    cb_open(cb_one);
    printf(" %s:", name);
    cb_formats();
    CloseClipboard();
}

static DWORD CALLBACK cb_other_same(void *arg)
{
    DWORD *out = arg;
    SetLastError(0xbeef);
    out[0] = OpenClipboard(cb_one);
    out[1] = GetLastError();
    return 0;
}

static DWORD CALLBACK cb_other_none(void *arg)
{
    DWORD *out = arg;
    SetLastError(0xbeef);
    out[0] = OpenClipboard(NULL);
    out[1] = GetLastError();
    out[2] = AddClipboardFormatListener(cb_one);
    out[3] = RemoveClipboardFormatListener(cb_one);
    return 0;
}

static void probe_clipboard_more(void)
{
    static const WCHAR words[] = {'a', 0x4e2d, 0x6587, 0xe9, 0};
    static const WCHAR typed[] = {'h', 0xe9, 0x4e2d, 0x6587, '!', 0};
    static const BYTE v5[128] = {124, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0, 4, 0, 0, 0};
    UINT ours = RegisterClipboardFormatW(L"Keainie Probe Format"), want[2];
    HANDLE child, thread, got, again;
    DWORD seq, other[4] = {0};
    LCID german = MAKELCID(MAKELANGID(LANG_GERMAN, SUBLANG_GERMAN), SORT_DEFAULT);
    METAFILEPICT *pict;
    HGLOBAL wmf;
    HWND gone, edit;
    WCHAR text[16];
    HDC dc;
    int a, c;

    cb_one = CreateWindowW(L"probe clipboard", L"one", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_two = CreateWindowW(L"probe clipboard", L"two", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);

    /* 不给窗口打开 */
    printf("Window/clip_open_none\t open=%d holder=%d", cb_open(NULL), GetOpenClipboardWindow() != NULL);
    CB_TRY("again", OpenClipboard(NULL));
    CB_TRY("one", OpenClipboard(cb_one));
    thread = CreateThread(NULL, 0, cb_other_none, other, 0, NULL);
    WaitForSingleObject(thread, 5000);
    CloseHandle(thread);
    printf(" thread=%lu,e%lu listener=%lu,%lu", other[0], other[1], other[2], other[3]);
    CB_TRY("close", CloseClipboard());
    CB_TRY("close_twice", CloseClipboard());
    /* 别的线程拿同一个窗口打开 */
    cb_open(cb_one);
    thread = CreateThread(NULL, 0, cb_other_same, other, 0, NULL);
    WaitForSingleObject(thread, 5000);
    CloseHandle(thread);
    printf(" same=%lu,e%lu", other[0], other[1]);
    CB_TRY("mine", CloseClipboard());
    printf("\n");

    /* 空的、怪的格式 */
    cb_open(cb_one);
    EmptyClipboard();
    want[0] = CF_TEXT, want[1] = CF_DIB;
    printf("Window/clip_odd\t empty=%d,%d", GetPriorityClipboardFormat(want, 2), CountClipboardFormats());
    CB_TRY("zero", SetClipboardData(0, cb_bytes("0", 2)) != NULL);
    CB_TRY("display", SetClipboardData(CF_OWNERDISPLAY, NULL) != NULL);
    CB_TRY("unnamed", SetClipboardData(0xfff0, cb_bytes("1", 2)) != NULL);
    CB_TRY("small", SetClipboardData(0x1ff, cb_bytes("2", 2)) != NULL);
    CB_TRY("far", SetClipboardData(0x12345, cb_bytes("3", 2)) != NULL);
    cb_formats();
    CB_TRY("next_absent", EnumClipboardFormats(CF_DIB));
    CB_TRY("next_far", EnumClipboardFormats(0x23456));
    printf(" has=%d,%d priority=%d,%d", IsClipboardFormatAvailable(0x12345), IsClipboardFormatAvailable(0x2345), GetPriorityClipboardFormat(want, 2),
           GetPriorityClipboardFormat(want, 0));
    CloseClipboard();
    printf("\n");
    cb_messages("odd_messages");

    /* 别的窗口不清空就放：主人还是谁；只清空、只放、什么都不做，序号各走几步 */
    AddClipboardFormatListener(cb_one);
    cb_open(cb_one);
    EmptyClipboard();
    CloseClipboard();
    cb_messages("only_empty");
    seq = GetClipboardSequenceNumber();
    cb_open(cb_two);
    printf("Window/clip_no_empty\t");
    CB_TRY("set", SetClipboardData(CF_TEXT, cb_bytes("s", 2)) != NULL);
    printf(" owner=%d,%d", GetClipboardOwner() == cb_one, GetClipboardOwner() == cb_two);
    CloseClipboard();
    printf(" seq=%ld", (long)(GetClipboardSequenceNumber() - seq));
    seq = GetClipboardSequenceNumber();
    cb_open(cb_two);
    CloseClipboard();
    printf(" nothing=%ld", (long)(GetClipboardSequenceNumber() - seq));
    cb_open(cb_two);
    EmptyClipboard();
    CloseClipboard();
    printf(" emptied=%ld", (long)(GetClipboardSequenceNumber() - seq));
    printf("\n");
    cb_messages("no_empty_messages");
    /* 主人是 one，two 接着放一种；盯着的是 two */
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, cb_bytes(words, sizeof(words)));
    CloseClipboard();
    cb_pump();
    cb_log[0] = 0;
    SetClipboardViewer(cb_two);
    cb_note(" /");
    seq = GetClipboardSequenceNumber();
    cb_open(cb_two);
    SetClipboardData(CF_TEXT, cb_bytes("s", 2));
    printf("Window/clip_add\t seq=%ld", (long)(GetClipboardSequenceNumber() - seq));
    cb_formats();
    CloseClipboard();
    printf(" seq=%ld", (long)(GetClipboardSequenceNumber() - seq));
    cb_open(cb_two);
    cb_formats();
    cb_hex("oem", CF_OEMTEXT, 8);
    cb_hex("unicode", CF_UNICODETEXT, 4);
    CloseClipboard();
    printf("\n");
    ChangeClipboardChain(cb_two, NULL);
    cb_messages("add_messages");
    RemoveClipboardFormatListener(cb_one);

    /* 只放一种，别的自动有的 */
    dc = GetDC(NULL);
    printf("Window/clip_automatic\t");
    cb_only("oem", CF_OEMTEXT, cb_bytes("\x82", 2), 0, NULL);
    cb_only("two_texts", CF_TEXT, cb_bytes("a", 2), CF_UNICODETEXT, cb_bytes(words, sizeof(words)));
    cb_only("locale", CF_LOCALE, cb_bytes(&german, 4), CF_TEXT, cb_bytes("a", 2));
    cb_only("v5", CF_DIBV5, cb_bytes(v5, sizeof(v5)), CF_TEXT, cb_bytes("a", 2));
    cb_only("enhanced", CF_ENHMETAFILE, CloseEnhMetaFile(CreateEnhMetaFileW(dc, NULL, NULL, NULL)), 0, NULL);
    wmf = GlobalAlloc(GMEM_MOVEABLE, sizeof(METAFILEPICT));
    pict = GlobalLock(wmf);
    pict->mm = MM_ANISOTROPIC, pict->xExt = 100, pict->yExt = 100, pict->hMF = CloseMetaFile(CreateMetaFileW(NULL));
    GlobalUnlock(wmf);
    cb_only("metafile", CF_METAFILEPICT, wmf, 0, NULL);
    cb_only("dib_and_enhanced", CF_ENHMETAFILE, CloseEnhMetaFile(CreateEnhMetaFileW(dc, NULL, NULL, NULL)), CF_DIB, cb_bytes(v5, sizeof(v5)));
    cb_only("enhanced_and_text", CF_ENHMETAFILE, CloseEnhMetaFile(CreateEnhMetaFileW(dc, NULL, NULL, NULL)), CF_TEXT, cb_bytes("a", 2));
    printf("\n");
    ReleaseDC(NULL, dc);

    /* 关了再开，拿到的还是不是同一个句柄；放的是固定内存、比字多的 */
    cb_open(cb_one);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, cb_bytes("abcdef", 4));
    got = GetClipboardData(CF_TEXT);
    CloseClipboard();
    cb_open(cb_two);
    again = GetClipboardData(CF_TEXT);
    printf("Window/clip_again\t set=%d", got == again);
    cb_hex("cut", CF_TEXT, 16);
    got = GetClipboardData(CF_UNICODETEXT);
    CloseClipboard();
    cb_open(cb_two);
    printf(" made=%d", got == GetClipboardData(CF_UNICODETEXT));
    CloseClipboard();
    printf("\n");
    cb_messages("again_messages");

    /* 主人没欠着什么就没了；盯着的窗口没了 */
    gone = CreateWindowW(L"probe clipboard", L"new", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_open(gone);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, cb_bytes("left", 5));
    CloseClipboard();
    SetClipboardViewer(gone);
    AddClipboardFormatListener(gone);
    cb_pump();
    cb_log[0] = 0;
    DestroyWindow(gone);
    printf("Window/clip_all_gone\t owner=%d viewer=%d", GetClipboardOwner() != NULL, GetClipboardViewer() != NULL);
    cb_open(cb_one);
    cb_formats();
    cb_hex("text", CF_TEXT, 8);
    EmptyClipboard();
    CloseClipboard();
    CB_TRY("remove", RemoveClipboardFormatListener(gone));
    printf("\n");
    cb_messages("all_gone_messages");

    /* 主人欠着没给就没了；清空那一刻自己动了没有 */
    gone = CreateWindowW(L"probe clipboard", L"new", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    cb_open(gone);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, NULL);
    SetClipboardData(CF_DIB, NULL);
    SetClipboardData(ours, cb_bytes("\3", 1));
    CloseClipboard();
    AddClipboardFormatListener(cb_one);
    cb_pump();
    cb_log[0] = 0;
    seq = GetClipboardSequenceNumber();
    cb_dying = 1;
    DestroyWindow(gone);
    cb_dying = 0;
    printf("Window/clip_owing\t seq=%ld", (long)(GetClipboardSequenceNumber() - seq));
    cb_open(cb_one);
    cb_formats();
    CB_TRY("text", GetClipboardData(CF_TEXT) != NULL);
    CB_TRY("bitmap", GetClipboardData(CF_BITMAP) != NULL);
    cb_hex("locale", CF_LOCALE, 4);
    CloseClipboard();
    printf("\n");
    cb_messages("owing_messages");
    RemoveClipboardFormatListener(cb_one);

    /* 编辑框的复制、粘贴 */
    edit = CreateWindowW(L"EDIT", typed, WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    SendMessageW(edit, EM_SETSEL, 1, 4);
    SendMessageW(edit, WM_COPY, 0, 0);
    SendMessageW(edit, EM_SETSEL, 0, 0);
    SendMessageW(edit, WM_PASTE, 0, 0);
    c = GetWindowTextW(edit, text, 16);
    printf("Window/clip_edit\t text=%d:", c);
    for (a = 0; a < c; a++) printf(" %04x", text[a]);
    cb_open(cb_one);
    cb_formats();
    CloseClipboard();
    DestroyWindow(edit);
    printf("\n");

    /* 别的程序放的 */
    cb_open(cb_one);
    EmptyClipboard();
    CloseClipboard();
    AddClipboardFormatListener(cb_two);
    cb_log[0] = 0;
    seq = GetClipboardSequenceNumber();
    printf("Window/clip_child_text\t");
    child = cb_start("text");
    if (child) cb_finish(child);
    printf(" seq=%d owner=%d", GetClipboardSequenceNumber() != seq, GetClipboardOwner() != NULL);
    cb_open(cb_one);
    cb_formats();
    cb_hex("unicode", CF_UNICODETEXT, 8);
    cb_hex("ours", ours, 8);
    got = GetClipboardData(ours);
    CloseClipboard();
    cb_open(cb_one);
    printf(" again=%d", got == GetClipboardData(ours));
    CloseClipboard();
    printf("\n");
    cb_messages("child_text_messages");
    /* 别的程序说好要了才给：它还在，问得到；它走了，没给的就没了 */
    printf("Window/clip_child_serve\t");
    child = cb_start("serve");
    cb_open(cb_one);
    cb_formats();
    cb_hex("text", CF_TEXT, 8);
    cb_hex("unicode", CF_UNICODETEXT, 16);
    EmptyClipboard();
    CloseClipboard();
    if (child) cb_finish(child);
    printf("\nWindow/clip_child_late\t");
    child = cb_start("late");
    if (child) cb_finish(child);
    cb_open(cb_one);
    cb_formats();
    cb_hex("text", CF_TEXT, 8);
    cb_hex("ours", ours, 8);
    CloseClipboard();
    /* 别的程序打开着，没关就走 */
    printf("\nWindow/clip_child_hold\t");
    child = cb_start("hold");
    CB_TRY("open", OpenClipboard(cb_one));
    CB_TRY("empty", EmptyClipboard());
    printf(" has=%d", IsClipboardFormatAvailable(ours));
    if (child) cb_finish(child);
    CB_TRY("after", cb_open(cb_one));
    EmptyClipboard();
    CloseClipboard();
    printf("\n");
    RemoveClipboardFormatListener(cb_two);
    DestroyWindow(cb_one);
    DestroyWindow(cb_two);
}

