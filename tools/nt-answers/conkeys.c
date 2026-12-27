// SPDX-License-Identifier: MIT
/* 文档「Console Handles」「SetConsoleMode」「ReadConsoleInput」「_getch」。
 * 不带参数时自己另开控制台问三遍；one 只在眼前的控制台问一遍，答案写标准错误。会清屏、清输入、改标题和光标。 */
#include <windows.h>
#include <stdio.h>
#include <conio.h>
#include <string.h>

#define ASK(expr) do { SetLastError(0); DWORD ret = (expr); DWORD err = GetLastError(); \
    fprintf(stderr, "%s\t%lu 错%lu\n", #expr, ret, err); } while (0)

static void screen(HANDLE out) {
    CONSOLE_SCREEN_BUFFER_INFO b = {0};
    CONSOLE_CURSOR_INFO c = {0};
    ASK(GetConsoleScreenBufferInfo(out, &b));
    ASK(GetConsoleCursorInfo(out, &c));
    fprintf(stderr, "大小%d×%d 窗口%d,%d-%d,%d 光标%d,%d 大小%lu 可见%d\n",
        b.dwSize.X, b.dwSize.Y, b.srWindow.Left, b.srWindow.Top, b.srWindow.Right,
        b.srWindow.Bottom, b.dwCursorPosition.X, b.dwCursorPosition.Y, c.dwSize, c.bVisible);
}

static void record(HANDLE in) {
    INPUT_RECORD e = {0};
    DWORD n = 0;
    ASK(ReadConsoleInputW(in, &e, 1, &n));
    fprintf(stderr, "记录%lu 类%u ", n, e.EventType);
    if (e.EventType == WINDOW_BUFFER_SIZE_EVENT)
        fprintf(stderr, "%d×%d\n", e.Event.WindowBufferSizeEvent.dwSize.X, e.Event.WindowBufferSizeEvent.dwSize.Y);
    else fprintf(stderr, "按下%d 键%u 字%u\n", e.Event.KeyEvent.bKeyDown,
                 e.Event.KeyEvent.wVirtualKeyCode, e.Event.KeyEvent.uChar.UnicodeChar);
}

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

/* 不带参数：标准句柄都被转走时（GitHub 的机器）自己另开控制台，三种重定向各跑一遍，答案收进文件再印。 */
static int all(void) {
    static const char *ways[][2] = {{"plain", ""}, {"out", " >ck-out.bin"}, {"both", " <nul >ck-both.bin"}};
    char self[MAX_PATH], line[2048], text[1024];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    delegate(0);
    for (int i = 0; i < 3; i++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        snprintf(line, sizeof line, "cmd.exe /d /s /c \"\"%s\" one 2>ck-err.txt%s\"", self, ways[i][1]);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_NEW_CONSOLE, NULL, NULL, &si, &pi)) {
            printf("%s/开不了\t%lu\n", ways[i][0], GetLastError());
            continue;
        }
        if (WaitForSingleObject(pi.hProcess, 30000)) TerminateProcess(pi.hProcess, 99);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("%s/退出\t%lu\n", ways[i][0], code);
        FILE *f = fopen("ck-err.txt", "r");
        for (int n = 0; f && fgets(text, sizeof text, f); n++) {
            text[strcspn(text, "\r\n")] = 0;
            if (!strncmp(text, "进程", strlen("进程"))) text[strlen("进程") + 1] = 0;
            if (strcmp(text, "END")) printf("%s/%02d/%s\n", ways[i][0], n, text);
        }
        if (f) fclose(f);
    }
    delegate(1);
    puts("END");
    return 0;
}

int main(int argc, char **argv) {
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD im = 0, om = 0, n = 0, ids[64];
    WCHAR title[1024] = {0}, got[1024] = {0};
    CONSOLE_CURSOR_INFO old = {0}, hide = {75, FALSE};
    COORD zero = {0,0}, pos = {4,2};
    INPUT_RECORD key = {0};
    if (argc == 1) return all();
    if (argc > 1 && !strcmp(argv[1], "empty")) return 0;
    if (argc > 1 && !strcmp(argv[1], "bytes")) {
        static const char raw[] = "\0\r\n\033[A\xff";
        return !WriteFile(out, raw, sizeof raw - 1, &n, NULL);
    }
    if (argc > 1 && !strcmp(argv[1], "keys")) {
        if (!GetConsoleMode(in, &im) || !SetConsoleMode(in, (im & ~6u) | 8)) return 2;
        SetConsoleTitleW(L"cw3");
        SetConsoleCursorPosition(out, pos);
        screen(out);
        fprintf(stderr, "等键\n");
        record(in);
        record(in);
        record(in);
        fprintf(stderr, "等字\n");
        int ch = _getch();
        fprintf(stderr, "字%d\n", ch);
        SetConsoleMode(in, im);
        return 0;
    }
    DWORD count = GetConsoleProcessList(ids, 64);
    fprintf(stderr, "进程%lu", count);
    for (DWORD i = 0; i < count && i < 64; ++i)
        fprintf(stderr, " %lu%s", ids[i], ids[i] == GetCurrentProcessId() ? "本" : "");
    fprintf(stderr, "\n");
    ASK(GetConsoleTitleW(title, 1024));
    ASK(SetConsoleTitleW(L"cw3"));
    ASK(GetConsoleTitleW(got, 1024));
    fprintf(stderr, "同标题%d\n", !wcscmp(got,L"cw3"));
    ASK(GetConsoleMode(out, &om));
    ASK(GetConsoleMode(in, &im));
    fprintf(stderr, "输入%lx 输出%lx\n", im, om);
    screen(out);
    GetConsoleCursorInfo(out, &old);
    ASK(SetConsoleCursorInfo(out, &hide));
    ASK(SetConsoleCursorPosition(out, pos));
    screen(out);
    ASK(SetConsoleMode(out, om & ~4u));
    ASK(WriteConsoleW(out, L"\033[2J", 4, &n, NULL));
    screen(out);
    ASK(SetConsoleMode(out, om | 5));
    ASK(WriteConsoleW(out, L"\033[2J\033[H", 7, &n, NULL));
    screen(out);
    ASK(FillConsoleOutputCharacterW(out, L' ', 10, zero, &n));
    ASK(FillConsoleOutputAttribute(out, 7, 10, zero, &n));
    ASK(SetConsoleMode(in, (im & ~6u) | 8));
    ASK(FlushConsoleInputBuffer(in));
    key.EventType = KEY_EVENT;
    key.Event.KeyEvent.bKeyDown = TRUE;
    key.Event.KeyEvent.wRepeatCount = 1;
    key.Event.KeyEvent.wVirtualKeyCode = 'A';
    key.Event.KeyEvent.uChar.UnicodeChar = 'a';
    ASK(WriteConsoleInputW(in, &key, 1, &n));
    ASK(GetNumberOfConsoleInputEvents(in, &n));
    if (n || !im) record(in);
    CONSOLE_SCREEN_BUFFER_INFO b;
    /* 文档「Console Handles」：另开 CONOUT$，标准输出被转走也能问输入侧的大小事件。 */
    HANDLE co = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE,
                            FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (GetConsoleScreenBufferInfo(co, &b) && b.dwSize.Y < 32767) {
        COORD more = {b.dwSize.X, b.dwSize.Y + 1};
        ASK(SetConsoleScreenBufferSize(co, more));
        if (GetNumberOfConsoleInputEvents(in, &n) && n) record(in);
        ASK(SetConsoleScreenBufferSize(co, b.dwSize));
    }
    if (co != INVALID_HANDLE_VALUE) CloseHandle(co);
    HANDLE ci = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE,
                            FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (ci != INVALID_HANDLE_VALUE) {
        FlushConsoleInputBuffer(ci);
        if (WriteConsoleInputW(ci, &key, 1, &n) && n) ASK(_getch());
        CloseHandle(ci);
    }
    if (old.dwSize) SetConsoleCursorInfo(out, &old);
    SetConsoleMode(in, im);
    SetConsoleMode(out, om);
    SetConsoleTitleW(title);
    fprintf(stderr,"END\n");
    return 0;
}
