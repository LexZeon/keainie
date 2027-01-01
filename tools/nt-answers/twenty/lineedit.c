// SPDX-License-Identifier: MIT
/* 在控制台里打一行字时能怎么改：移动、插入、删除、翻历史、F 键、折行、补全用的唤醒键、别名。
 * 文档「ReadConsole」「High-Level Console Input and Output Functions」「CONSOLE_READCONSOLE_CONTROL」「Console Aliases」、doskey 的帮助。
 * 自己开一个不显示的控制台，一个线程在 ReadConsoleW 里等，另一个往输入里送键，每按一个特殊键记下屏幕、光标在哪、光标多高。
 * 弹出的小框只记有没有框，不记里面的字。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static HANDLE in, out, start_read, done_read;
static WCHAR got[4096];
static DWORD got_n, got_ok, got_err, room = 1000;
static CONSOLE_READCONSOLE_CONTROL control, *use_control;
static int quiet;

static DWORD CALLBACK reader(void *arg) {
    (void)arg;
    for (;;) {
        WaitForSingleObject(start_read, INFINITE);
        SetLastError(0);
        got_n = 0xdead;
        got_ok = ReadConsoleW(in, got, room, &got_n, use_control);
        got_err = GetLastError();
        SetEvent(done_read);
    }
    return 0;
}

static void show(const WCHAR *s, int n) {
    for (int i = 0; i < n; i++) {
        if (s[i] == '\r') printf("\\r");
        else if (s[i] == '\n') printf("\\n");
        else if (s[i] < 32 || s[i] > 126) printf("{%x}", s[i]);
        else putchar(s[i]);
    }
}

static void screen(void) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    CONSOLE_CURSOR_INFO c = {0};
    WCHAR row[256];
    DWORD n;
    int last = 0, box = 0;
    GetConsoleScreenBufferInfo(out, &b);
    GetConsoleCursorInfo(out, &c);
    static WCHAR all[64][256];
    static int len[64];
    for (int y = 0; y < b.dwSize.Y && y < 64; y++) {
        COORD at = {0, y};
        len[y] = 0;
        if (!ReadConsoleOutputCharacterW(out, row, b.dwSize.X < 256 ? b.dwSize.X : 255, at, &n)) continue;
        while (n && (row[n - 1] == ' ' || !row[n - 1])) n--;
        for (DWORD i = 0; i < n; i++) if (row[i] >= 0x2500 && row[i] < 0x2580) box = 1;
        memcpy(all[y], row, n * 2);
        if ((len[y] = n)) last = y;
    }
    if (box) printf("[框]");
    else for (int y = 0; y <= last; y++) { if (y) printf(" / "); show(all[y], len[y]); }
    printf(" @%d,%d 高%lu%s", b.dwCursorPosition.X, b.dwCursorPosition.Y, c.dwSize, c.bVisible ? "" : " 藏");
}

static const struct { const char *name; WORD vk; WCHAR ch; DWORD state; } keys[] = {
    {"left", VK_LEFT, 0, ENHANCED_KEY}, {"right", VK_RIGHT, 0, ENHANCED_KEY}, {"up", VK_UP, 0, ENHANCED_KEY}, {"down", VK_DOWN, 0, ENHANCED_KEY},
    {"home", VK_HOME, 0, ENHANCED_KEY}, {"end", VK_END, 0, ENHANCED_KEY}, {"ins", VK_INSERT, 0, ENHANCED_KEY}, {"del", VK_DELETE, 0, ENHANCED_KEY},
    {"pgup", VK_PRIOR, 0, ENHANCED_KEY}, {"pgdn", VK_NEXT, 0, ENHANCED_KEY}, {"bs", VK_BACK, 8, 0}, {"esc", VK_ESCAPE, 27, 0},
    {"tab", VK_TAB, 9, 0}, {"enter", VK_RETURN, 13, 0}, {"lf", VK_RETURN, 10, LEFT_CTRL_PRESSED},
    {"cleft", VK_LEFT, 0, ENHANCED_KEY | LEFT_CTRL_PRESSED}, {"cright", VK_RIGHT, 0, ENHANCED_KEY | LEFT_CTRL_PRESSED},
    {"chome", VK_HOME, 0, ENHANCED_KEY | LEFT_CTRL_PRESSED}, {"cend", VK_END, 0, ENHANCED_KEY | LEFT_CTRL_PRESSED},
    {"cbs", VK_BACK, 127, LEFT_CTRL_PRESSED}, {"cdel", VK_DELETE, 0, ENHANCED_KEY | LEFT_CTRL_PRESSED},
    {"sleft", VK_LEFT, 0, ENHANCED_KEY | SHIFT_PRESSED}, {"sbs", VK_BACK, 8, SHIFT_PRESSED}, {"sesc", VK_ESCAPE, 27, SHIFT_PRESSED},
    {"stab", VK_TAB, 9, SHIFT_PRESSED}, {"senter", VK_RETURN, 13, SHIFT_PRESSED},
    {"f1", VK_F1, 0, 0}, {"f2", VK_F2, 0, 0}, {"f3", VK_F3, 0, 0}, {"f4", VK_F4, 0, 0}, {"f5", VK_F5, 0, 0}, {"f6", VK_F6, 0, 0},
    {"f7", VK_F7, 0, 0}, {"f8", VK_F8, 0, 0}, {"f9", VK_F9, 0, 0}, {"af7", VK_F7, 0, LEFT_ALT_PRESSED}, {"f10", VK_F10, 0, 0},
    {"ca", 'A', 1, LEFT_CTRL_PRESSED}, {"cb", 'B', 2, LEFT_CTRL_PRESSED}, {"cf", 'F', 6, LEFT_CTRL_PRESSED}, {"cg", 'G', 7, LEFT_CTRL_PRESSED},
    {"ch", 'H', 8, LEFT_CTRL_PRESSED}, {"cm", 'M', 13, LEFT_CTRL_PRESSED}, {"cv", 'V', 22, LEFT_CTRL_PRESSED}, {"cz", 'Z', 26, LEFT_CTRL_PRESSED},
    {"cx", 'X', 24, LEFT_CTRL_PRESSED}, {"cd", 'D', 4, LEFT_CTRL_PRESSED}, {"cu", 'U', 21, LEFT_CTRL_PRESSED}, {"cw", 'W', 23, LEFT_CTRL_PRESSED},
    {"alta", 'A', 'a', LEFT_ALT_PRESSED}, {"nul", '2', 0, LEFT_CTRL_PRESSED},
};

static void press(WORD vk, WCHAR ch, DWORD state) {
    INPUT_RECORD e[2] = {{0}};
    DWORD n;
    for (int i = 0; i < 2; i++) {
        e[i].EventType = KEY_EVENT;
        e[i].Event.KeyEvent.bKeyDown = !i;
        e[i].Event.KeyEvent.wRepeatCount = 1;
        e[i].Event.KeyEvent.wVirtualKeyCode = vk;
        e[i].Event.KeyEvent.wVirtualScanCode = MapVirtualKeyW(vk, 0);
        e[i].Event.KeyEvent.uChar.UnicodeChar = ch;
        e[i].Event.KeyEvent.dwControlKeyState = state;
    }
    WriteConsoleInputW(in, e, 2, &n);
}

static void clear(void) {
    COORD zero = {0, 0};
    DWORD n;
    CONSOLE_SCREEN_BUFFER_INFO b;
    GetConsoleScreenBufferInfo(out, &b);
    FillConsoleOutputCharacterW(out, ' ', b.dwSize.X * b.dwSize.Y, zero, &n);
    SetConsoleCursorPosition(out, zero);
}

static int finished(DWORD wait) { return WaitForSingleObject(done_read, wait) == 0; }

/* 读一行：打出提示符，照 what 送键。<名字> 是特殊键，别的是字。keep：不清屏接着来 */
static void line(const WCHAR *what, int keep) {
    DWORD n;
    int over = 0;
    if (!keep) clear();
    printf("## ");
    show(what, wcslen(what));
    printf("\n");
    WriteConsoleW(out, L"P>", 2, &n, NULL);
    ResetEvent(done_read);
    SetEvent(start_read);
    Sleep(30);
    for (const WCHAR *p = what; *p && !over;) {
        if (*p == '<') {
            char name[16] = {0};
            int i = 0, k;
            for (p++; *p != '>'; p++) name[i++] = (char)*p;
            p++;
            for (k = 0; k < (int)ARRAYSIZE(keys) && strcmp(keys[k].name, name); k++) ;
            if (k == ARRAYSIZE(keys)) { printf("没有 %s\n", name); return; }
            press(keys[k].vk, keys[k].ch, keys[k].state);
            over = finished(25);
            if (!quiet || over) { printf("%s\t", name); screen(); printf("\n"); }
        } else {
            SHORT vk = VkKeyScanW(*p);
            press(vk == -1 ? 0 : LOBYTE(vk), *p, vk != -1 && HIBYTE(vk) & 1 ? SHIFT_PRESSED : 0);
            p++;
            if (!*p || *p == '<') {
                over = finished(25);
                printf("字\t");
                screen();
                printf("\n");
            }
        }
    }
    if (!over && !finished(200)) {
        press(VK_RETURN, 13, 0);
        if (!finished(1000)) { printf("读不完\n"); press(VK_ESCAPE, 27, 0); press(VK_RETURN, 13, 0); finished(1000); }
        printf("补回车\t");
        screen();
        printf("\n");
    }
    printf("读到 %lu 错%lu %lu个 ", got_ok, got_err, got_n);
    if (got_ok && got_n <= room) show(got, got_n);
    if (use_control) printf(" 键%lx", control.dwControlKeyState);
    printf("\n");
    /* 一次拿不完的接着拿 */
    DWORD now = 0, more = 0;
    GetConsoleMode(in, &now);
    while (got_ok && got_n && got_n <= room && got[got_n - 1] != '\n' && (now & 1 || got[got_n - 1] != '\r') && now & 2 && !use_control) {
        ResetEvent(done_read);
        SetEvent(start_read);
        if (!finished(200)) { printf("还在等\n"); press(VK_RETURN, 13, 0); finished(1000); }
        printf("接着 %lu %lu个 ", got_ok, got_n);
        if (got_ok && got_n <= room) show(got, got_n);
        printf("\n");
        if (++more > 20) break;
    }
}

static void mode(DWORD m) {
    DWORD now = 0;
    SetLastError(0);
    int ok = SetConsoleMode(in, m);
    DWORD err = GetLastError();
    GetConsoleMode(in, &now);
    printf("-- 模式 %lx 答%d 错%lu 现在%lx\n", m, ok, err, now);
}

/* n 个数字，后面接着 rest */
static const WCHAR *digits(int n, const WCHAR *rest) {
    static WCHAR text[700];
    for (int i = 0; i < n; i++) text[i] = '0' + i % 10;
    wcscpy(text + n, rest);
    return text;
}

static void history(const char *when) {
    CONSOLE_HISTORY_INFO h = {sizeof h};
    SetLastError(0);
    int ok = GetConsoleHistoryInfo(&h);
    printf("-- 历史设定 %s %d 错%lu 条%u 份%u 标%lx\n", when, ok, GetLastError(), h.HistoryBufferSize, h.NumberOfHistoryBuffers, h.dwFlags & 1);
}

static int inside(const char *what) {
    in = CreateFileA("CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    out = CreateFileA("CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    start_read = CreateEventA(NULL, 0, 0, NULL);
    done_read = CreateEventA(NULL, 1, 0, NULL);
    if (in == INVALID_HANDLE_VALUE || out == INVALID_HANDLE_VALUE) { printf("没有控制台 %lu\n", GetLastError()); return 1; }
    CloseHandle(CreateThread(NULL, 0, reader, NULL, 0, NULL));
    CONSOLE_SCREEN_BUFFER_INFO i;
    GetConsoleScreenBufferInfo(out, &i);
    printf("-- 宽 %d\n", i.dwSize.X);
    const int wide = i.dwSize.X - 2; /* 提示符以后还剩几格 */
    DWORD m = 0;
    GetConsoleMode(in, &m);
    printf("-- 开头的模式 %lx\n", m);
    if (!strcmp(what, "move")) {
        line(L"abc<left><left>X<left><right><right><right><right><right>Y", 0);
        line(L"abc<home>X<home><home><left><end>Y<end><right>", 0);
        line(L"one two  three.four (five)<cleft><cleft><cleft><cleft><cleft><cleft><cleft><cright><cright><cright><cright><cright><cright>Z", 0);
        line(L"  lead a\\b\\c d-e=f,g;h/i\"j k\"<cleft><cleft><cleft><cleft><cleft><cleft><cleft><cleft><cleft><cleft>", 0);
        line(L"  lead a\\b d-e=f,g<home><cright><cright><cright><cright><cright><cright><cright>", 0);
        line(L"abcdef<left><left><enter>", 0);
        line(L"abc<sleft>X<f10><nul>", 0);
        line(L"<left><right><home><end><cleft><cright><del><bs><up><down>ok", 0);
    } else if (!strcmp(what, "cut")) {
        line(L"abcdef<left><left><del><del><del><bs><bs>X", 0);
        line(L"abcdef<home><del><bs><del>", 0);
        line(L"abcdef<left><left><esc>new<esc><esc>x", 0);
        line(L"abcdef<left><left><chome>1", 0);
        line(L"abcdef<left><left><cend>2", 0);
        line(L"abc def ghi<left><cbs>3<cbs><cbs>", 0);
        line(L"abc def ghi<cleft><cleft><cdel>4<cdel>", 0);
        line(L"abc<sbs><sesc>x<ch>y<cm>", 0);
        line(L"abc<cw>d<cu>e<ca>f<cd>g<ca>h<cx>i<cg>j", 0);
        line(L"ab<cw><left><left>x<del><bs>", 0);
    } else if (!strcmp(what, "over")) {
        line(L"abcdef<home>12<ins>34<ins>56", 0);
        line(L"abcdef<home>XY<ins>", 0);
        line(L"abcdef<home>XY", 0);
        mode(0x1c7); line(L"abcdef<home>XY<ins>ZW", 0);
        mode(0x1e7); line(L"abcdef<home>XY<ins>ZW", 0);
        mode(0x7); line(L"abcdef<home>XY", 0);
        mode(0x27); line(L"abcdef<home>XY", 0);
        mode(0x87); line(L"abcdef<home>XY<end>Z<left><left>QRS", 0);
        mode(0xa7); line(L"abcdef<home>XY", 0);
    } else if (!strcmp(what, "past")) {
        history("开头");
        line(L"first one", 0); line(L"second", 0); line(L"third 3", 0);
        line(L"<up><up><up><up><down><down><down><down>", 0);
        line(L"<up><up><enter>", 0);
        line(L"<down><up><up>", 0);
        line(L"<pgup><pgdn><up>!", 0);
        line(L"half<up><down><esc><up>", 0);
        line(L"third 3", 0); line(L"third 3", 0);
        line(L"<up><up><up><up><up>", 0);
        line(L"  ", 0); line(L"<enter>", 0); line(L"<up><up>", 0);
        line(L"<down><down>", 0);
    } else if (!strcmp(what, "copy")) {
        line(L"template line", 0);
        line(L"<f1><f1><f1>XX<f1><f3><f3>", 0);
        line(L"te<f3>", 0); line(L"<f5><f5>", 0); line(L"xyz<f5><f3>", 0);
        line(L"ab<f6>c", 0); line(L"<right><right><right><end>", 0);
        line(L"<f3><home><f1><f3>", 0);
        line(L"tango", 0); line(L"temple", 0); line(L"other", 0);
        line(L"te<f8><f8><f8><f8>", 0);
        line(L"te<f8><esc><f8>", 0);
        line(L"zz<f8>", 0); line(L"<f8><f8>", 0); line(L"T<f8>", 0);
        line(L"<ins><f1><f1>a<f3>", 0);
    } else if (!strcmp(what, "boxes")) {
        line(L"first one", 0); line(L"second", 0); line(L"third 3", 0);
        line(L"<f7><esc>a", 0);
        line(L"<f7><up><enter>", 0);
        line(L"<f7><up><up><right>x", 0);
        line(L"<f7><home><left>y", 0);
        line(L"<f2>c<left>!", 0);
        line(L"<f2><esc>q", 0);
        line(L"<f3><home><f4>d<end>", 0);
        line(L"<f9>1<enter>", 0);
        line(L"<f9><esc>z", 0);
        line(L"<f7><f9>0<enter>", 0);
        line(L"<af7>", 0);
        line(L"<up><f7>", 0);
    } else if (!strcmp(what, "wrap")) {
        line(digits(wide - 1, L"<left>A<right>"), 0);
        line(digits(wide, L"<left><right>"), 0);
        line(digits(wide - 1, L"<ins><home>XY<end>Z"), 0);
        line(digits(wide + 3, L"<left><left><left><left><home><end><bs><bs><bs><bs>"), 0);
        line(digits(wide + 3, L"<home>X<del><del><del><del><del>"), 0);
        line(digits(wide * 2 + 5, L"<home><cend>z"), 0);
        line(digits(wide + 3, L"<esc>x"), 0);
        line(digits(wide + 3, L"<left><left><left><left><left><enter>"), 0);
        line(L"short", 0);
        line(L"<up><up><down>", 0);
        line(digits(wide - 1, L"\x4e2d<left>a<left><left><del>"), 0);
        line(digits(wide - 1, L"<ca><left><bs>"), 0);
        line(digits(wide - 3, L"<tab>b<left><left>"), 0);
        COORD low = {0, i.dwSize.Y - 1};
        DWORD n;
        clear(); SetConsoleCursorPosition(out, low);
        WriteConsoleW(out, L"P>", 2, &n, NULL);
        ResetEvent(done_read); SetEvent(start_read); Sleep(30);
        for (int k = 0; k < wide + 30; k++) press('A', 'a' + k % 26, 0);
        Sleep(60);
        for (int k = 0; k < 3; k++) {
            GetConsoleScreenBufferInfo(out, &i);
            WCHAR two[8] = {0};
            COORD at = {0, i.dwSize.Y - 2};
            ReadConsoleOutputCharacterW(out, two, 4, at, &n);
            printf("底行 %d,%d 上一行 ", i.dwCursorPosition.X, i.dwSize.Y - i.dwCursorPosition.Y); show(two, 4); printf("\n");
            press(k ? 'B' : VK_HOME, k ? 'b' : 0, k ? 0 : ENHANCED_KEY); Sleep(30);
        }
        press(VK_RETURN, 13, 0); finished(1000);
        printf("读到 %lu个\n", got_n);
    } else if (!strcmp(what, "odd")) {
        line(L"a<tab>b<left><left><left>c<right><bs>", 0);
        line(L"\x4e2d\x6587" L"a<left><left>x<left><left><del><end><bs><bs>", 0);
        line(L"<ca><left>z<del><bs>", 0);
        line(L"q<alta><cz>", 0);
        line(L"012345678901234567890123456789012345\x4e2d\x6587<left><left><left>x", 0);
        line(L"a<lf>b", 0);
        line(L"a<senter>b", 0);
        mode(0x3); line(L"abc<left>X<up>", 0);
        mode(0x6); line(L"abc<left>X<bs><cb><esc>y<cm>", 0);
        mode(0x2); line(L"ab<bs>c", 0);
        mode(0x0); line(L"x", 0); line(L"<left>y", 0); line(L"<bs>", 0); line(L"<esc>", 0); line(L"<enter>", 0);
        mode(0x1); line(L"x", 0); line(L"<bs>", 0); line(L"<enter>", 0);
    } else if (!strcmp(what, "room")) {
        room = 5; line(L"abcdefghij<left>X", 0); line(L"ab", 0); line(L"abc", 0); line(L"<up>", 0);
        room = 1; line(L"abc", 0);
        room = 300;
        static WCHAR big[700];
        for (int i = 0; i < 600; i++) big[i] = 'a' + i % 26;
        big[290] = 0; line(big, 0); big[290] = 'a' + 290 % 26; big[310] = 0; line(big, 0);
        room = 100; line(big, 0);
    } else if (!strcmp(what, "more")) {
        line(L"copy this over here", 0);
        line(L"<f2>v<f2>h<f2>h<f2>z", 0);
        line(L"copy this over here", 0);
        line(L"<f3><home><f4>t<f4>t<f4>z", 0);
        line(L"alpha", 0); line(L"beta", 0); line(L"gamma", 0);
        line(L"<f7><down><down><right>", 0);
        line(L"<f7><pgup><right>", 0);
        line(L"<f7><end><right>", 0);
        line(L"ab<f7><up><esc><left>c", 0);
        line(L"ab<f7><up><right>", 0);
        line(L"<f9>2<enter>", 0); line(L"<f9>99<enter>", 0); line(L"<f9>1<bs>2<enter>", 0);
        line(L"ab<f9>1<enter>", 0);
        line(L"<f7><f9>1<enter>", 0);
        line(L"<f1><f5><f1>", 0);
        line(L"<f8><up><up>", 0);
        line(L"<up><f8><down>", 0);
        line(L"al<f8><home><f8>", 0);
        line(L"a\tb c<cleft><cleft><home><cright>", 0);
        line(L"<f5><f5><f3>", 0);
        line(L"<af7>", 0); line(L"<f7><f5><f8><f3>", 0);
        line(L"\x4e2d\x6587" L"a<ins><home>b<right>c", 0);
    } else if (!strcmp(what, "bits")) {
        static const DWORD all[] = {0x7, 0x20, 0x40, 0x80, 0xa0, 0xc0, 0x87, 0x7, 0x1, 0x27, 0x7, 0x47, 0x7, 0xe7, 0x7, 0x107, 0x4, 0x207, 0x1f7};
        for (int k = 0; k < (int)ARRAYSIZE(all); k++) mode(all[k]);
        mode(0x87); line(L"abc<home>X", 0);
        mode(0x7); line(L"abc<home>X", 0);
        mode(0xa7); line(L"abc<home>X", 0);
        mode(0x7); line(L"abc<home>X", 0);
        mode(0x0); line(L"<esc>", 0); line(L"<f1>a", 0); line(L"<esc>b", 0); line(L"<cz>", 0); line(L"<tab>", 0); line(L"<lf>", 0);
        mode(0x200); line(L"<esc>", 0);
        mode(0x3); line(L"<esc>a<home>b", 0);
    } else if (!strcmp(what, "wake")) {
        control.nLength = sizeof control; use_control = &control;
        control.dwCtrlWakeupMask = 1 << 9;
        line(L"dir fo<tab>", 0);
        line(L"dir fo<left><left><tab>", 0);
        line(L"dir fo<stab>", 0);
        wcscpy(got, L"dir foo"); control.nInitialChars = 7;
        clear(); WriteConsoleW(out, L"P>dir foo", 9, &m, NULL); printf("-- 接着 7 个\n");
        ResetEvent(done_read); SetEvent(start_read); Sleep(50);
        press(VK_LEFT, 0, ENHANCED_KEY); Sleep(30); screen(); printf("\n");
        press('X', 'x', 0); Sleep(30); screen(); printf("\n");
        press(VK_HOME, 0, ENHANCED_KEY); Sleep(30); screen(); printf("\n");
        press(VK_DELETE, 0, ENHANCED_KEY); Sleep(30); screen(); printf("\n");
        press(VK_RETURN, 13, 0); finished(1000); printf("读到 %lu %lu个 ", got_ok, got_n); show(got, got_n); printf(" 键%lx\n", control.dwControlKeyState);
        control.nInitialChars = 0;
        control.dwCtrlWakeupMask = 1 << 13; line(L"ab<enter>", 0);
        control.dwCtrlWakeupMask = 1 << 8 | 1 << 27; line(L"abc<bs>", 0); line(L"abc<esc>", 0);
        control.dwCtrlWakeupMask = 1 << 4 | 1 << 6; line(L"abc<cd>", 0); line(L"a<cf>", 0); line(L"a<ca>b", 0);
        control.dwCtrlWakeupMask = 0; line(L"abc<tab>d", 0);
        use_control = NULL;
        line(L"<up><up>", 0);
    } else if (!strcmp(what, "alias")) {
        WCHAR self[] = L"lineedit.exe", path[MAX_PATH], *name, text[300];
        GetModuleFileNameW(NULL, path, MAX_PATH);
        name = wcsrchr(path, '\\') + 1;
        (void)self;
        printf("加 %d\n", AddConsoleAliasW(L"hi", L"echo hello $1 and $2", name));
        printf("加 %d\n", AddConsoleAliasW(L"all", L"[$*] $$ $G $L $B $g", name));
        printf("加 %d\n", AddConsoleAliasW(L"two", L"one $T two $t three $9", name));
        printf("加 %d\n", AddConsoleAliasW(L"sp ace", L"never", name));
        printf("加 %d\n", AddConsoleAliasW(L"other", L"not mine", L"cmd.exe"));
        line(L"hi", 0); line(L"hi a b c", 0); line(L"HI  a   b", 0); line(L" hi a", 0); line(L"hi/a b", 0); line(L"xhi a", 0);
        line(L"all  x  y z ", 0); line(L"all", 0); line(L"two", 0); line(L"two a b c d e f g h i j", 0); line(L"sp ace", 0); line(L"other", 0);
        line(L"<up><up>", 0);
        memset(text, 0, sizeof text);
        SetLastError(0); printf("取 %lu ", GetConsoleAliasW(L"HI", text, sizeof text, name)); show(text, wcslen(text)); printf(" 错%lu\n", GetLastError());
        SetLastError(0); printf("取没有的 %lu 错%lu\n", GetConsoleAliasW(L"none", text, sizeof text, name), GetLastError());
        SetLastError(0); printf("取太小 %lu 错%lu\n", GetConsoleAliasW(L"hi", text, 6, name), GetLastError());
        printf("长 %lu 名长 %lu\n", (DWORD)(GetConsoleAliasesLengthW(name) > 0), (DWORD)(GetConsoleAliasExesLengthW() > 0));
        printf("改 %d\n", AddConsoleAliasW(L"hi", L"changed", name)); line(L"hi", 0);
        printf("删 %d\n", AddConsoleAliasW(L"hi", NULL, name)); line(L"hi a", 0);
        printf("再删 %d 错%lu\n", AddConsoleAliasW(L"hi", NULL, name), GetLastError());
        memset(text, 0, sizeof text);
        printf("全 %lu ", GetConsoleAliasesW(text, sizeof text, name)); show(text, 110); printf("\n");
    } else if (!strcmp(what, "many")) {
        WCHAR one[20];
        quiet = 1;
        history("开头");
        CONSOLE_HISTORY_INFO h = {sizeof h, 4, 2, 0};
        printf("设 %d\n", SetConsoleHistoryInfo(&h)); history("以后");
        for (int i = 0; i < 6; i++) { swprintf(one, 20, L"n%d", i); line(one, 0); }
        quiet = 0;
        line(L"<up><up><up><up><up><pgup><pgdn>", 0);
        h.dwFlags = 1; h.HistoryBufferSize = 10; printf("设 %d\n", SetConsoleHistoryInfo(&h)); history("不留重复");
        line(L"n3", 0); line(L"n5", 0); line(L"n3", 0);
        line(L"<up><up><up><up><up>", 0);
        h.cbSize = 3; SetLastError(0); printf("设 %d 错%lu\n", SetConsoleHistoryInfo(&h), GetLastError());
        FlushConsoleInputBuffer(in);
    }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 2) return inside(argv[2]);
    char self[MAX_PATH], text[400];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION l = {0};
    HANDLE job = CreateJobObjectA(NULL, NULL);
    l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(job, JobObjectExtendedLimitInformation, &l, sizeof l);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(text, sizeof text, "\"%s\" in %s", self, argc > 1 ? argv[1] : "move");
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = si.hStdError = GetStdHandle(STD_OUTPUT_HANDLE);
    SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (!CreateProcessA(self, text, NULL, NULL, TRUE, CREATE_NO_WINDOW | CREATE_SUSPENDED, NULL, NULL, &si, &pi)) return printf("开不了 %lu\n", GetLastError());
    AssignProcessToJobObject(job, pi.hProcess);
    ResumeThread(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 60000)) { TerminateProcess(pi.hProcess, 1); printf("太久\n"); }
    return 0;
}
