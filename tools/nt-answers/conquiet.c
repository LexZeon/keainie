// SPDX-License-Identifier: MIT
/* CREATE_NO_WINDOW 的控制台：没有窗口，别的都在。文档「Process Creation Flags」「Creation of a Console」「AttachConsole」。
 * 问：一开始什么样、子孙是不是同一个、另开的和脱离的各看见什么、别的进程送键读得到吗、换屏幕缓冲、
 * 开它的那个走了或者被结束了以后还在不在。答卷走单独的管道，不靠被问的标准输出。
 * x86_64-w64-mingw32-gcc -O1 conquiet.c */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static HANDLE report, out, in;
static const char *who = "";

static void say(const char *format, ...)
{
    char line[600];
    DWORD n;
    va_list args;
    int at = snprintf(line, sizeof line, "%s\t", who);
    va_start(args, format);
    at += vsnprintf(line + at, sizeof line - at - 2, format, args);
    va_end(args);
    line[at++] = '\n';
    WriteFile(report, line, at, &n, NULL);
}

static HANDLE named(const char *name)
{
    SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
    return CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 3, &sa, OPEN_EXISTING, 0, NULL);
}

/* 开一个自己，做 role，给它一个能继承的句柄和一个数 */
static HANDLE start(const char *role, DWORD flags, HANDLE more, DWORD number, STARTUPINFOA *given)
{
    char me[MAX_PATH], line[MAX_PATH + 100];
    STARTUPINFOA si = { sizeof si };
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(NULL, me, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" %s %lu %lu %lu", me, role, (unsigned long)(ULONG_PTR)report,
             (unsigned long)(ULONG_PTR)more, number);
    if (!CreateProcessA(me, line, NULL, NULL, TRUE, flags, NULL, NULL, given ? given : &si, &pi)) {
        say("CreateProcess %s error %lu", role, GetLastError());
        return NULL;
    }
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

static void finish(HANDLE process)
{
    DWORD code = 99;
    if (!process) return;
    if (WaitForSingleObject(process, 15000)) say("still running after 15 s"), TerminateProcess(process, 1);
    GetExitCodeProcess(process, &code);
    if (code) say("exit code %lu", code);
    CloseHandle(process);
}

static void run(const char *role, DWORD flags, HANDLE more, DWORD number) { finish(start(role, flags, more, number, NULL)); }

static void row(HANDLE screen, SHORT y)
{
    char text[41] = "";
    DWORD n = 0;
    COORD at = { 0, y };
    SetLastError(0);
    BOOL ok = ReadConsoleOutputCharacterA(screen, text, 24, at, &n);
    text[n < 40 ? n : 40] = 0;
    while (n && text[n - 1] == ' ') text[--n] = 0;
    say("row %d: %d [%s]", y, ok, text);
}

static void title(void)
{
    char text[600] = "", me[MAX_PATH];
    SetLastError(0);
    DWORD n = GetConsoleTitleA(text, sizeof text);
    GetModuleFileNameA(NULL, me, MAX_PATH);
    say("title [%s]", n && !lstrcmpiA(text, me) ? "my path" : text);
}

static void list(void)
{
    DWORD ids[16] = { 0 }, me = 99, n = GetConsoleProcessList(ids, 16);
    for (DWORD i = 0; i < n && i < 16; i++) if (ids[i] == GetCurrentProcessId()) me = i;
    say("processes %lu, me at %lu", n, me);
}

static void pages(void) { say("pages in %u out %u", GetConsoleCP(), GetConsoleOutputCP()); }

static void gone(void)
{
    SetLastError(0);
    UINT page = GetConsoleCP();
    say("page %u error %lu", page, GetLastError());
}

static void print(const char *text)
{
    DWORD n = 0;
    BOOL ok = WriteConsoleA(out, text, (DWORD)strlen(text), &n, NULL);
    if (!ok || n != strlen(text)) say("WriteConsole %d %lu error %lu", ok, n, GetLastError());
}

static void look(void)
{
    CONSOLE_SCREEN_BUFFER_INFO i = { { 0 } };
    CONSOLE_CURSOR_INFO c = { 0 };
    CONSOLE_FONT_INFOEX f = { sizeof f };
    DWORD a = 0, b = 0, d = 99, n = 99;
    say("window %d", GetConsoleWindow() != NULL);
    title();
    pages();
    /* 实参先算哪个说不准，先问完再说 */
    BOOL ok = GetConsoleMode(in, &a) && GetConsoleMode(out, &b);
    say("modes %d %lx %lx", ok, a, b);
    ok = GetConsoleScreenBufferInfo(out, &i);
    say("info %d size %d x %d", ok, i.dwSize.X, i.dwSize.Y);
    say("view %d %d %d %d", i.srWindow.Left, i.srWindow.Top, i.srWindow.Right, i.srWindow.Bottom);
    say("largest %d x %d", i.dwMaximumWindowSize.X, i.dwMaximumWindowSize.Y);
    say("attributes %x cursor at %d %d", i.wAttributes, i.dwCursorPosition.X, i.dwCursorPosition.Y);
    ok = GetConsoleCursorInfo(out, &c);
    say("cursor %d %lu %d", ok, c.dwSize, c.bVisible);
    ok = GetCurrentConsoleFontEx(out, FALSE, &f);
    say("font %d %d x %d %ls", ok, f.dwFontSize.X, f.dwFontSize.Y, f.FaceName);
    ok = GetConsoleDisplayMode(&d);
    say("display mode %d %lu", ok, d);
    ok = GetNumberOfConsoleInputEvents(in, &n);
    say("events %d %lu", ok, n);
    list();
}

static void type(const char *text)
{
    INPUT_RECORD r[64];
    DWORD n = 0, done = 0;
    memset(r, 0, sizeof r);
    for (; *text; text++) for (int down = 1; down >= 0; down--) {
        r[n].EventType = KEY_EVENT;
        r[n].Event.KeyEvent.bKeyDown = down;
        r[n].Event.KeyEvent.wRepeatCount = 1;
        r[n].Event.KeyEvent.wVirtualKeyCode = *text == '\r' ? VK_RETURN : (WORD)(*text - 32);
        r[n++].Event.KeyEvent.uChar.AsciiChar = *text;
    }
    BOOL ok = WriteConsoleInputA(in, r, n, &done);
    say("typed %d %lu", ok, done);
}

static void root(void)
{
    static const int ends[3] = { STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE };
    DWORD mode = 0, n = 0;
    BOOL ok;
    HANDLE child, other;
    CHAR_INFO cells[6];
    COORD size = { 3, 2 }, zero = { 0, 0 };
    SMALL_RECT rect = { 0, 0, 2, 1 };
    for (int i = 0; i < 3; i++)
        say("standard %d type %lx mode %d", i, GetFileType(GetStdHandle(ends[i])), GetConsoleMode(GetStdHandle(ends[i]), &mode));
    look();
    say("wait for input %lx", WaitForSingleObject(in, 50));
    print("hello from root\r\n");
    row(out, 0);
    say("set title %d, pages %d %d", SetConsoleTitleA("root title"), SetConsoleCP(850), SetConsoleOutputCP(1252));
    run("kin", 0, NULL, 0);
    title();
    pages();
    row(out, 1);
    ok = GetConsoleMode(out, &mode);
    say("mode %d %lx", ok, mode);
    list();
    run("other", CREATE_NO_WINDOW, NULL, 0);
    run("lone", DETACHED_PROCESS, NULL, ATTACH_PARENT_PROCESS);
    run("lone", DETACHED_PROCESS, NULL, GetCurrentProcessId());
    row(out, 2);
    row(out, 3);
    memset(cells, 0, sizeof cells);
    ok = ReadConsoleOutputA(out, cells, size, zero, &rect);
    say("cells %d %c%c%c %c%c%c", ok, cells[0].Char.AsciiChar, cells[1].Char.AsciiChar,
        cells[2].Char.AsciiChar, cells[3].Char.AsciiChar, cells[4].Char.AsciiChar, cells[5].Char.AsciiChar);
    /* 先读着，过一会儿才有键 */
    child = start("reader", 0, NULL, 0, NULL);
    say("reader ends in 700 ms %d", WaitForSingleObject(child, 700) == 0);
    type("ok\r");
    finish(child);
    row(out, 4);
    /* 换一块屏幕缓冲：照名字开的是当下选中的 */
    other = CreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, 3, NULL, CONSOLE_TEXTMODE_BUFFER, NULL);
    say("buffer %d", other != INVALID_HANDLE_VALUE);
    say("write %d", WriteConsoleA(other, "second screen", 13, &n, NULL));
    say("activate %d", SetConsoleActiveScreenBuffer(other));
    run("glance", 0, NULL, 0);
    SetConsoleActiveScreenBuffer(out);
    CloseHandle(other);
    run("glance", 0, NULL, 0);
    /* 走掉以后，旧句柄、按名字开都不行 */
    say("free %d", FreeConsole());
    gone();
    SetLastError(0);
    ok = GetConsoleMode(out, &mode);
    say("old handle %d error %lu", ok, GetLastError());
    SetLastError(0);
    ok = named("CONOUT$") != INVALID_HANDLE_VALUE;
    say("by name %d error %lu", ok, GetLastError());
}

int main(int argc, char **argv)
{
    HANDLE more = NULL;
    DWORD number = 0;
    if (argc < 5) {
        HANDLE read, done, process;
        SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
        STARTUPINFOA si = { sizeof si };
        char text[4096];
        DWORD n;
        CreatePipe(&read, &report, &sa, 1 << 16);
        SetHandleInformation(read, HANDLE_FLAG_INHERIT, 0);
        run("root", CREATE_NO_WINDOW, NULL, 0);
        si.lpTitle = "given title";
        si.dwFlags = STARTF_USECOUNTCHARS | STARTF_USEFILLATTRIBUTE;
        si.dwXCountChars = 50, si.dwYCountChars = 40, si.dwFillAttribute = 0x1e;
        finish(start("sized", CREATE_NO_WINDOW, NULL, 0, &si));
        for (DWORD how = 0; how < 2; how++) {
            done = CreateEventA(&sa, TRUE, FALSE, NULL);
            process = start("maker", CREATE_NO_WINDOW, done, how, NULL);
            if (WaitForSingleObject(done, 20000)) say("heir never finished");
            CloseHandle(process);
            CloseHandle(done);
        }
        CloseHandle(report);
        while (ReadFile(read, text, sizeof text, &n, NULL) && n) fwrite(text, 1, n, stdout);
        return 0;
    }
    who = argv[1];
    report = (HANDLE)(ULONG_PTR)strtoul(argv[2], NULL, 10);
    more = (HANDLE)(ULONG_PTR)strtoul(argv[3], NULL, 10);
    number = strtoul(argv[4], NULL, 10);
    if (!strcmp(who, "lone")) {
        gone();
        SetLastError(0);
        BOOL ok = AttachConsole(number);
        say("attach %d", ok);
    }
    out = named("CONOUT$");
    in = named("CONIN$");
    if (!strcmp(who, "root")) root();
    else if (!strcmp(who, "sized")) look();
    else if (!strcmp(who, "kin")) {
        say("window %d", GetConsoleWindow() != NULL);
        title();
        pages();
        row(out, 0);
        list();
        print("kin was here\r\n");
        SetConsoleTitleA("kin title");
        SetConsoleMode(out, 7);
    } else if (!strcmp(who, "other")) {
        title();
        pages();
        row(out, 0);
        list();
    } else if (!strcmp(who, "lone")) {
        title();
        row(out, 0);
        list();
        print("lone came\r\n");
        say("free %d", FreeConsole());
    } else if (!strcmp(who, "reader")) {
        char text[40] = "";
        DWORD n = 0;
        BOOL ok = ReadConsoleA(in, text, 30, &n, NULL);
        while (n && (text[n - 1] == '\n' || text[n - 1] == '\r')) text[--n] = 0;
        say("read %d [%s]", ok, text);
    } else if (!strcmp(who, "glance")) row(out, 0);
    else if (!strcmp(who, "maker")) {
        HANDLE self;
        print("made it\r\n");
        SetConsoleTitleA("made title");
        SetConsoleOutputCP(1252);
        DuplicateHandle(GetCurrentProcess(), GetCurrentProcess(), GetCurrentProcess(), &self, 0, TRUE, DUPLICATE_SAME_ACCESS);
        /* 事件的号码在两边一样，自己的句柄另写进环境 */
        char text[30];
        snprintf(text, sizeof text, "%lu", (unsigned long)(ULONG_PTR)self);
        SetEnvironmentVariableA("MAKER", text);
        start("heir", 0, more, number, NULL);
        if (number) Sleep(20000);
    } else if (!strcmp(who, "heir")) {
        char text[30] = "";
        HANDLE maker;
        GetEnvironmentVariableA("MAKER", text, sizeof text);
        maker = (HANDLE)(ULONG_PTR)strtoul(text, NULL, 10);
        list();
        if (number) TerminateProcess(maker, 5);
        say("maker %s %lx", number ? "killed" : "left", WaitForSingleObject(maker, 10000));
        Sleep(300);
        title();
        pages();
        row(out, 0);
        list();
        print("still here\r\n");
        row(out, 1);
        SetEvent(more);
    }
    return 0;
}
