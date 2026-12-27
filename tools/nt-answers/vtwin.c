// SPDX-License-Identifier: MIT
/* 文档「Console Virtual Terminal Sequences」：坐标按看得见的那一屏（viewport）算。
 * 自己另开一个控制台窗口（九千行的缓冲），先写一百行滚下去，再一条一条喂转义，问窗口、光标、每行头一个字。
 * 每条都从同一个样子重新开始。不带参数跑，会临时改当前用户的控制台委派并还原。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

/* 新系统默认把控制台交给 Windows Terminal。和 conwin.c 一样，问的时候临时换回系统自己的控制台，问完还原。 */
static const char *delegates[] = {"DelegationConsole", "DelegationTerminal"};
static char before[2][64];
static DWORD had[2];
static void delegate(int back) {
    static const char own[] = "{B23D10C0-E52E-411E-9D5B-C09FDF709C7D}";
    HKEY h;
    if (RegCreateKeyExA(HKEY_CURRENT_USER, "Console\\%%Startup", 0, NULL, 0, KEY_READ | KEY_WRITE, NULL, &h, NULL)) return;
    for (int i = 0; i < 2; i++) {
        DWORD size = sizeof before[i], type;
        if (!back) {
            had[i] = !RegQueryValueExA(h, delegates[i], NULL, &type, (BYTE *)before[i], &size) && type == REG_SZ ? size : 0;
            RegSetValueExA(h, delegates[i], 0, REG_SZ, (const BYTE *)own, sizeof own);
        } else if (had[i]) RegSetValueExA(h, delegates[i], 0, REG_SZ, (const BYTE *)before[i], had[i]);
        else RegDeleteValueA(h, delegates[i]);
    }
    RegCloseKey(h);
}

static HANDLE in, out;
static FILE *to;

static void put(const WCHAR *s) {
    DWORD n;
    WriteConsoleW(out, s, (DWORD)wcslen(s), &n, NULL);
}

/* 每行头一个字，一样的并起来：「行-行字」 */
static void show(const char *name) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    INPUT_RECORD e;
    WCHAR row[8], old = 0;
    DWORD n;
    int from = 0, y, last;
    GetConsoleScreenBufferInfo(out, &b);
    fprintf(to, "%s\t缓冲%d×%d 窗口%d,%d-%d,%d 光标%d,%d 色%x |", name, b.dwSize.X, b.dwSize.Y, b.srWindow.Left, b.srWindow.Top,
            b.srWindow.Right, b.srWindow.Bottom, b.dwCursorPosition.X, b.dwCursorPosition.Y, b.wAttributes);
    last = min(b.dwSize.Y, 240);
    for (y = 0; y <= last; y++) {
        COORD at = {0, (SHORT)y};
        row[0] = 0;
        if (y < last) ReadConsoleOutputCharacterW(out, row, 1, at, &n);
        if (y && row[0] != old) {
            if (old > ' ') fprintf(to, " %d-%d%c", from, y - 1, (char)old);
            from = y;
        }
        old = row[0];
    }
    /* 程序问光标在哪的回信 */
    while (GetNumberOfConsoleInputEvents(in, &n) && n && ReadConsoleInputW(in, &e, 1, &n))
        if (e.EventType == KEY_EVENT && e.Event.KeyEvent.bKeyDown && e.Event.KeyEvent.uChar.UnicodeChar) {
            WCHAR c = e.Event.KeyEvent.uChar.UnicodeChar;
            fprintf(to, c < ' ' ? " <%02x>" : "%c", c);
        }
    fputc('\n', to);
}

static void fresh(int lines) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    SMALL_RECT w = {0, 0, 119, 29};
    COORD zero = {0, 0};
    DWORD n;
    put(L"\033[?1049l\033[!p\033[r");
    SetConsoleTextAttribute(out, 7);
    GetConsoleScreenBufferInfo(out, &b);
    FillConsoleOutputCharacterW(out, L' ', (DWORD)b.dwSize.X * b.dwSize.Y, zero, &n);
    FillConsoleOutputAttribute(out, 7, (DWORD)b.dwSize.X * b.dwSize.Y, zero, &n);
    SetConsoleCursorPosition(out, zero);
    SetConsoleWindowInfo(out, TRUE, &w);
    FlushConsoleInputBuffer(in);
    for (int i = 0; i < lines; i++) {
        WCHAR s[16];
        swprintf(s, 16, L"%c%03d%ls", L'a' + i / 10, i, i + 1 < lines ? L"\r\n" : L"");
        put(s);
    }
}

static const struct { const char *name; const WCHAR *say; } asks[] = {
    {"什么都不说", L""}, {"回家", L"\033[H"}, {"回家写字", L"\033[H#"}, {"五行七列", L"\033[5;7H#"}, {"九十九行", L"\033[99;5H#"},
    {"到第三行", L"\033[3d\r#"}, {"清屏", L"\033[2J"}, {"清屏写字", L"\033[2J#"}, {"清屏回家", L"\033[2J\033[H#"}, {"回家清屏", L"\033[H\033[2J#"},
    {"清两回", L"\033[2J\033[2J#"}, {"清历史", L"\033[3J"}, {"清屏清历史", L"\033[H\033[2J\033[3J#"}, {"回家清到底", L"\033[H\033[J#"},
    {"半当中清到底", L"\033[10;1H\033[J#"}, {"清到头", L"\033[10;5H\033[1J"}, {"上九十九", L"\033[99A\r#"}, {"下九十九", L"\033[5;1H\033[99B\r#"},
    {"上三下一", L"\033[3A\033[B\r#"}, {"上几行头", L"\033[99F#"}, {"下几行头", L"\033[H\033[99E#"}, {"顶上再往上", L"\033[H\033M#"},
    {"顶上再往上三回", L"\033[H\033M\033M\033M#"}, {"底下再往下", L"\r\n#\r\n#\r\n#"}, {"底下换行符", L"\033D\r#"}, {"滚上去两行", L"\033[2S"}, {"滚下来两行", L"\033[2T"},
    {"插三行", L"\033[5;1H\033[3L#"}, {"删三行", L"\033[5;1H\033[3M#"}, {"边距", L"\033[5;10r#"}, {"边距里换行", L"\033[5;10r\033[10;1H\n#\n\r#"},
    {"边距里往上", L"\033[5;10r\033[5;1H\033M#"}, {"边距从头", L"\033[1;10r\033[10;1H\n#\n\r#"}, {"边距到底", L"\033[5;30r\033[30;1H\n#\n\r#"},
    {"边距外换行", L"\033[5;10r\033[30;1H\n#\n\r#"}, {"原点", L"\033[5;10r\033[?6h\033[H#\033[99;1H#"}, {"边距滚", L"\033[5;10r\033[2S"}, {"边距收回", L"\033[5;10r\033[r#"},
    {"问光标", L"\033[6n"}, {"回家问光标", L"\033[3;4H\033[6n"}, {"底下问光标", L"\033[999;999H\033[6n"}, {"存取光标", L"\033[5;5H\0337\r\n\033[H\0338#"},
    {"存了又滚", L"\0337\r\n\r\n\r\n\0338\r#"}, {"存取光标二", L"\033[5;5H\033[s\033[H\033[u#"}, {"另一屏", L"\033[?1049h#"}, {"另一屏回家", L"\033[?1049h\033[H#\033[99;1H#"},
    {"另一屏滚", L"\033[?1049h\033[30;1H#\r\n#\r\n#"}, {"另一屏回来", L"\033[?1049h\033[H###\r\n#\033[?1049l#"}, {"另一屏清屏", L"\033[?1049h\033[H#\033[2J#\033[?1049l"},
    {"四十七", L"\033[?47h\033[H#\033[?47l"}, {"软复位", L"\033[5;10r\033[31m\033[!p#"}, {"硬复位", L"\033[31m\033c#"}, {"改大小", L"\033[8;40;100t"}, {"填满", L"\033#8"},
    {"长行", L"\033[30;119Habc"}, {"长行到底", L"\033[30;119Habcdef\033[30;119Hxyz"}, {"擦字插字", L"\033[30;1H\033[2P\033[1@#"},
};

static int one(void) {
    DWORD m;
    in = GetStdHandle(STD_INPUT_HANDLE);
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    if (!(to = fopen("vw-out.txt", "w"))) return 3;
    GetConsoleMode(out, &m);
    SetConsoleMode(out, m | 5);
    for (int lines = 100; lines >= 10; lines -= 90)
        for (unsigned i = 0; i < ARRAYSIZE(asks); i++) {
            char name[64];
            snprintf(name, sizeof name, "%d/%s", lines, asks[i].name);
            fresh(lines);
            put(asks[i].say);
            show(name);
        }
    /* 用户往回翻着看的时候 */
    static const WCHAR *back[] = {L"", L"#", L"\033[H#", L"\033[2J#", L"\033[6n", L"\r\n#"};
    for (unsigned i = 0; i < ARRAYSIZE(back); i++) {
        SMALL_RECT w = {0, 20, 119, 49};
        char name[64];
        fresh(100);
        SetConsoleWindowInfo(out, TRUE, &w);
        put(back[i]);
        snprintf(name, sizeof name, "翻回去/%u", i);
        show(name);
    }
    /* 程序自己把光标放到别处 */
    for (unsigned i = 0; i < ARRAYSIZE(back); i++) {
        COORD at = {3, 40};
        char name[64];
        fresh(100);
        SetConsoleCursorPosition(out, at);
        put(back[i]);
        snprintf(name, sizeof name, "放光标/%u", i);
        show(name);
    }
    fresh(100);
    system("cls");
    show("cls");
    /* 写到缓冲的最后一行还往下 */
    CONSOLE_SCREEN_BUFFER_INFO b;
    COORD small = {120, 60};
    fresh(10);
    SetConsoleScreenBufferSize(out, small);
    for (int i = 0; i < 90; i++) put(i % 2 ? L"\r\nx" : L"\r\ny");
    show("缓冲写满");
    put(L"\033[2J#");
    show("缓冲写满清屏");
    put(L"\033[H@");
    show("缓冲写满回家");
    GetConsoleScreenBufferInfo(out, &b);
    fclose(to);
    return 0;
}

int main(int argc, char **argv) {
    char self[MAX_PATH], line[1024];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 99;
    if (argc > 1 && !strcmp(argv[1], "one")) return one();
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" one", self);
    delegate(0);
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_NEW_CONSOLE, NULL, NULL, &si, &pi)) {
        if (WaitForSingleObject(pi.hProcess, 60000)) TerminateProcess(pi.hProcess, 98);
        GetExitCodeProcess(pi.hProcess, &code);
    }
    delegate(1);
    printf("退出\t%lu\n", code);
    FILE *f = fopen("vw-out.txt", "r");
    while (f && fgets(line, sizeof line, f)) fputs(line, stdout);
    if (f) fclose(f);
    puts("END");
    return 0;
}
