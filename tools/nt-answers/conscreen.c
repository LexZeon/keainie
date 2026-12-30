// SPDX-License-Identifier: MIT
// 文档「Process Creation Flags」「STARTUPINFO」「Console Screen Buffers」。
// CREATE_NO_WINDOW 默认给多大的屏，指定尺寸和颜色有没有用？另开 CONOUT$ 能否看见两个标准输出端写的字？
// 回答从单独继承的管道交回，不能拿标准句柄当答题纸。
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

static int answer(HANDLE report) {
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE);
    HANDLE err = GetStdHandle(STD_ERROR_HANDLE);
    HANDLE named = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                               NULL, OPEN_EXISTING, 0, NULL);
    DWORD mi = 0, mo = 0, me = 0, a = 0, b = 0, n = 0;
    BOOL i = GetConsoleMode(in, &mi), o = GetConsoleMode(out, &mo), e = GetConsoleMode(err, &me);
    CONSOLE_SCREEN_BUFFER_INFO before = {0}, after = {0};
    BOOL first = GetConsoleScreenBufferInfo(out, &before);
    WCHAR text[2] = {0};
    WriteConsoleW(out, L"A", 1, &a, NULL);
    WriteConsoleW(err, L"B", 1, &b, NULL);
    BOOL last = GetConsoleScreenBufferInfo(named, &after);
    BOOL read = first && ReadConsoleOutputCharacterW(named, text, 2, before.dwCursorPosition, &n);
    char line[512];
    int len = snprintf(line, sizeof line,
        "window=%d mode=%d/%lx,%d/%lx,%d/%lx cp=%u,%u screen=%d/%dx%d view=%dx%d attr=%x "
        "pos=%d,%d write=%lu,%lu named=%d/%d,%d read=%d/%lu/%04x%04x\n",
        GetConsoleWindow() != NULL, i, mi, o, mo, e, me, GetConsoleCP(), GetConsoleOutputCP(),
        first, before.dwSize.X, before.dwSize.Y, before.srWindow.Right - before.srWindow.Left + 1,
        before.srWindow.Bottom - before.srWindow.Top + 1, before.wAttributes,
        before.dwCursorPosition.X, before.dwCursorPosition.Y, a, b, last, after.dwCursorPosition.X,
        after.dwCursorPosition.Y, read, n, text[0], text[1]);
    if (named != INVALID_HANDLE_VALUE) CloseHandle(named);
    DWORD sent = 0;
    return len > 0 && (size_t)len < sizeof line && WriteFile(report, line, (DWORD)len, &sent, NULL)
           && sent == (DWORD)len ? 0 : 2;
}

static int run(const WCHAR *exe, BOOL custom) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE r, w;
    if (!CreatePipe(&r, &w, &sa, 0)) return 3;
    STARTUPINFOW si = {0};
    si.cb = sizeof si;
    if (custom) {
        si.dwFlags = STARTF_USECOUNTCHARS | STARTF_USEFILLATTRIBUTE;
        si.dwXCountChars = 137;
        si.dwYCountChars = 53;
        si.dwFillAttribute = 0x2e;
    }
    PROCESS_INFORMATION p;
    WCHAR cmd[96];
    swprintf(cmd, 96, L"conscreen child %llx", (unsigned long long)(UINT_PTR)w);
    BOOL made = SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0)
             && CreateProcessW(exe, cmd, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &p);
    CloseHandle(w);
    int result = 4;
    if (made) {
        DWORD code, n;
        char line[512];
        if (WaitForSingleObject(p.hProcess, 10000) == WAIT_OBJECT_0 &&
            GetExitCodeProcess(p.hProcess, &code) && !code &&
            ReadFile(r, line, sizeof line, &n, NULL) && n && line[n - 1] == '\n') {
            printf("Hidden/%s\t%.*s", custom ? "custom" : "default", (int)n, line);
            result = 0;
        }
        CloseHandle(p.hThread);
        CloseHandle(p.hProcess);
    }
    CloseHandle(r);
    return result;
}

int main(int argc, char **argv) {
    if (argc == 3 && !strcmp(argv[1], "child"))
        return answer((HANDLE)(UINT_PTR)strtoull(argv[2], NULL, 16));
    WCHAR exe[32768];
    DWORD n = GetModuleFileNameW(NULL, exe, 32768);
    if (!n || n >= 32768) return 1;
    int first = run(exe, FALSE);
    int second = run(exe, TRUE);
    return first ? first : second;
}
