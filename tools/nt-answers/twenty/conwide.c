/* 文档「ReadConsoleOutputCharacter」「ReadConsoleOutputAttribute」「SetConsoleHistoryInfo」：
   占两格的字读出来是几个、从它的后半格起读写是什么；历史设定收哪些值。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HANDLE in, out;

static void show(const WCHAR *s, DWORD n) {
    for (DWORD i = 0; i < n; i++) {
        if (s[i] >= 32 && s[i] < 127) putchar(s[i]);
        else printf("{%x}", s[i]);
    }
}

static void row(const char *what) {
    WCHAR text[24];
    WORD attrs[24];
    CHAR_INFO cells[12];
    CHAR narrow[24];
    COORD at = {0, 0}, size = {12, 1};
    SMALL_RECT box = {0, 0, 11, 0};
    DWORD n = 77;
    BOOL ok;
    printf("-- %s\n", what);
    for (SHORT from = 0; from < 4; from++)
        for (DWORD want = 1; want < 12; want += from ? 4 : 3) {
            at.X = from; n = 77;
            for (int i = 0; i < 24; i++) text[i] = 0xaaaa;
            SetLastError(0);
            ok = ReadConsoleOutputCharacterW(out, text, want, at, &n);
            printf("从%d要%lu\t%d 得%lu ", from, want, ok, n); show(text, want); printf("\n");
        }
    at.X = 0; n = 77; memset(attrs, 0, sizeof attrs);
    ok = ReadConsoleOutputAttribute(out, attrs, 12, at, &n);
    printf("属性 %d 得%lu", ok, n); for (int i = 0; i < 12; i++) printf(" %x", attrs[i]); printf("\n");
    memset(cells, 0, sizeof cells);
    ok = ReadConsoleOutputW(out, cells, size, at, &box);
    printf("方块 %d", ok); for (int i = 0; i < 12; i++) { printf(" "); show(&cells[i].Char.UnicodeChar, 1); printf("/%x", cells[i].Attributes); } printf("\n");
    memset(narrow, 0, sizeof narrow); n = 77;
    ok = ReadConsoleOutputCharacterA(out, narrow, 12, at, &n);
    printf("窄字 %d 得%lu", ok, n); for (int i = 0; i < 12; i++) printf(" %02x", (BYTE)narrow[i]); printf("\n");
}

static void clear(void) {
    DWORD n;
    COORD home = {0, 0};
    FillConsoleOutputCharacterW(out, ' ', 400, home, &n);
    FillConsoleOutputAttribute(out, 7, 400, home, &n);
    SetConsoleCursorPosition(out, home);
}

static void put(const WCHAR *s) {
    DWORD n;
    WriteConsoleW(out, s, lstrlenW(s), &n, NULL);
}

static void set(DWORD size, UINT lines, UINT buffers, DWORD flags) {
    CONSOLE_HISTORY_INFO h = {size, lines, buffers, flags};
    SetLastError(0);
    BOOL ok = SetConsoleHistoryInfo(&h);
    DWORD err = ok ? 0 : GetLastError();
    printf("设 %lu %u %u %lx\t%d 错%lu", size, lines, buffers, flags, ok, err);
    memset(&h, 0, sizeof h); h.cbSize = sizeof h;
    ok = GetConsoleHistoryInfo(&h);
    /* dwFlags 读回来每次都不一样（2025 一回是 2e，一回低位是 1），不记 */
    printf(" 现在 %d %u %u\n", ok, h.HistoryBufferSize, h.NumberOfHistoryBuffers);
}

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "wide";
    DWORD n;
    COORD at = {0, 0};
    FreeConsole(); AllocConsole();
    in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, 3, 0, NULL);
    out = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, 3, 0, NULL);
    if (!strcmp(what, "wide")) {
        SetConsoleOutputCP(65001);
        clear(); put(L"a\x4e2d\x6587" L"b"); row("写控制台");
        at.X = 2; WriteConsoleOutputCharacterW(out, L"Z", 1, at, &n); row("盖后半格");
        clear(); put(L"a\x4e2d\x6587" L"b");
        at.X = 1; WriteConsoleOutputCharacterW(out, L"Z", 1, at, &n); row("盖前半格");
        clear(); at.X = 1;
        printf("直接写 %d ", WriteConsoleOutputCharacterW(out, L"\x4e2d\x6587q", 3, at, &n)); printf("得%lu\n", n); row("直接写");
        clear();
        printf("填 %d ", FillConsoleOutputCharacterW(out, 0x4e2d, 3, at, &n)); printf("得%lu\n", n); row("填宽字");
        clear(); put(L"\xd83d\xde00x\xff71\xe9"); row("表情");
        CONSOLE_SCREEN_BUFFER_INFO i; GetConsoleScreenBufferInfo(out, &i); printf("光标 %d\n", i.dwCursorPosition.X);
        clear();
        CHAR_INFO two[3] = {{{0x4e2d}, 0x107}, {{0x4e2d}, 0x207}, {{'k'}, 7}};
        COORD size = {3, 1}, zero = {0, 0}; SMALL_RECT box = {1, 0, 3, 0};
        printf("方块写 %d\n", WriteConsoleOutputW(out, two, size, zero, &box)); row("方块写");
        clear();
        two[0].Attributes = two[1].Attributes = 7; box = (SMALL_RECT){1, 0, 3, 0};
        printf("方块写 %d\n", WriteConsoleOutputW(out, two, size, zero, &box)); row("方块写不带标记");
    } else if (!strcmp(what, "paint")) {
        WORD some[4] = {0x17, 0x127, 0x237, 0x8347};
        clear(); put(L"a\x4e2d\x6587" L"b");
        printf("上色 %d ", FillConsoleOutputAttribute(out, 0x17, 4, at, &n)); printf("得%lu\n", n); row("整片上色");
        clear(); put(L"a\x4e2d\x6587" L"b"); at.X = 2;
        printf("上色 %d ", FillConsoleOutputAttribute(out, 0x17, 2, at, &n)); printf("得%lu\n", n); row("从后半格上色");
        clear(); put(L"a\x4e2d\x6587" L"b"); at.X = 1;
        printf("上色 %d ", FillConsoleOutputAttribute(out, 0x317, 1, at, &n)); printf("得%lu\n", n); row("颜色里带标记");
        clear(); put(L"a\x4e2d\x6587" L"b"); at.X = 0;
        printf("写色 %d ", WriteConsoleOutputAttribute(out, some, 4, at, &n)); printf("得%lu\n", n); row("一格一格写色");
        SetConsoleTextAttribute(out, 0x1e); at.X = 0;
        clear(); put(L"a\x4e2d\x6587" L"b"); SetConsoleTextAttribute(out, 7);
        at.X = 1; WriteConsoleOutputCharacterW(out, L"\x6587", 1, at, &n); row("盖宽字留颜色");
        SMALL_RECT from = {0, 0, 5, 0}; COORD to = {1, 0}; CHAR_INFO blank = {{' '}, 7};
        printf("挪 %d\n", ScrollConsoleScreenBufferW(out, &from, NULL, to, &blank)); row("挪一格");
        clear(); put(L"a\x4e2d\x6587" L"b"); from.Left = 2; to.X = 7;
        printf("挪 %d\n", ScrollConsoleScreenBufferW(out, &from, NULL, to, &blank)); row("从后半格挪");
    } else if (!strcmp(what, "modes")) {
        static const DWORD all[] = {0x400, 0x800, 0x10000, 0x407, 0x3ff, 0x6, 0x4, 0x5, 0x80000007, 0x7};
        static const DWORD outs[] = {0x7, 0x20, 0x100, 0x1f, 0x80000003, 0x0, 0x4, 0x3};
        DWORD now;
        for (int k = 0; k < (int)ARRAYSIZE(all); k++) {
            SetLastError(0); BOOL ok = SetConsoleMode(in, all[k]); DWORD err = ok ? 0 : GetLastError();
            GetConsoleMode(in, &now); printf("读 %lx %d 错%lu 现在%lx\n", all[k], ok, err, now);
        }
        for (int k = 0; k < (int)ARRAYSIZE(outs); k++) {
            SetLastError(0); BOOL ok = SetConsoleMode(out, outs[k]); DWORD err = ok ? 0 : GetLastError();
            GetConsoleMode(out, &now); printf("写 %lx %d 错%lu 现在%lx\n", outs[k], ok, err, now);
        }
    } else if (!strcmp(what, "history")) {
        set(sizeof(CONSOLE_HISTORY_INFO), 50, 4, 0);
        set(sizeof(CONSOLE_HISTORY_INFO), 0, 4, 0);
        set(sizeof(CONSOLE_HISTORY_INFO), 1, 0, 0);
        set(sizeof(CONSOLE_HISTORY_INFO), 999, 999, 1);
        set(sizeof(CONSOLE_HISTORY_INFO), 1000, 5, 2);
        set(sizeof(CONSOLE_HISTORY_INFO), 70000, 70000, 3);
        set(sizeof(CONSOLE_HISTORY_INFO), 0x7fffffff, 1, 0);
        set(sizeof(CONSOLE_HISTORY_INFO), 0xffffffff, 1, 0);
        set(0, 30, 3, 0); set(12, 30, 3, 0); set(20, 30, 3, 0);
        set(sizeof(CONSOLE_HISTORY_INFO), 50, 4, 0);
        CONSOLE_HISTORY_INFO h = {12, 9, 9, 9};
        SetLastError(0); BOOL ok = GetConsoleHistoryInfo(&h); DWORD err = ok ? 0 : GetLastError();
        printf("大小不对 %d 错%lu %u %u %lx\n", ok, err, h.HistoryBufferSize, h.NumberOfHistoryBuffers, h.dwFlags);
        FreeConsole(); h.cbSize = sizeof h;
        SetLastError(0); ok = GetConsoleHistoryInfo(&h); err = ok ? 0 : GetLastError(); printf("没有控制台 取 %d 错%lu\n", ok, err);
        SetLastError(0); ok = SetConsoleHistoryInfo(&h); err = ok ? 0 : GetLastError(); printf("没有控制台 设 %d 错%lu\n", ok, err);
    }
    fflush(stdout);
    return 0;
}
