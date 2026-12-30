/* SPDX-License-Identifier: MIT
 * 文档「Process Creation Flags」「GetStdHandle」「SetStdHandle」「FreeConsole」。
 * coninherit.c 的无窗口一行再问：父进程换掉标准输出以后，是跟原件还是跟现在的句柄走？
 * 单独的管道收答卷，不靠被问的标准输出。两种位数都用 -municode 编。
 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

static HANDLE number(const wchar_t *s) { return (HANDLE)(UINT_PTR)wcstoull(s, NULL, 10); }

static int run(HANDLE report, int mode, HANDLE old, HANDLE more)
{
    wchar_t exe[1024], line[1200];
    DWORD length = GetModuleFileNameW(NULL, exe, 1024), code = 99;
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    si.cb = sizeof si;
    if (!length || length >= 1024) return 1;
    if (mode == 1) {
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = NULL;
        si.hStdOutput = si.hStdError = report;
    }
    if (swprintf(line, 1200, L"\"%ls\" %d %llu %llu %llu", exe, mode,
                 (unsigned long long)(UINT_PTR)report, (unsigned long long)(UINT_PTR)old,
                 (unsigned long long)(UINT_PTR)more) < 0) return 2;
    if (!CreateProcessW(exe, line, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) return 3;
    CloseHandle(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 20000) == WAIT_OBJECT_0) GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    return (int)code;
}

static int ask(int mode, HANDLE report, HANDLE old, HANDLE more)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
    HANDLE named = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, &sa, OPEN_EXISTING, 0, NULL);
    CONSOLE_SCREEN_BUFFER_INFO info = {0};
    DWORD m = 0, n = 0, got = 0, ids[8], sent;
    WCHAR c = 0;
    char line[512];
    BOOL window = GetConsoleWindow() != NULL;
    DWORD clients = GetConsoleProcessList(ids, 8);
    DWORD type = GetFileType(out);
    BOOL standard = GetConsoleMode(out, &m);
    BOOL screen = GetConsoleScreenBufferInfo(named, &info);
    BOOL write = WriteConsoleW(named, L"X", 1, &n, NULL);
    BOOL read = ReadConsoleOutputCharacterW(named, &c, 1, info.dwCursorPosition, &got);
    BOOL a = mode >= 2 && GetConsoleMode(old, &m);
    BOOL b = mode >= 2 && GetConsoleMode(more, &m);
    int next = 0;
    if (!mode) {
        HANDLE copy, me = GetCurrentProcess();
        if (!DuplicateHandle(me, out, me, &copy, 0, TRUE, DUPLICATE_SAME_ACCESS)) return 4;
        next = run(report, 2, copy, named);
        if (!next && (!SetStdHandle(STD_OUTPUT_HANDLE, named) || !SetStdHandle(STD_ERROR_HANDLE, named))) next = 5;
        if (!next) next = run(report, 3, copy, named);
        CloseHandle(copy);
    }
    BOOL freed = FreeConsole();
    BOOL stale = GetConsoleMode(named, &m);
    CloseHandle(named);
    int size = snprintf(line, sizeof line, "HC/%d hwnd=%d clients=%lu std=%lu/%d screen=%d/%dx%d "
                        "write=%d/%lu read=%d/%lu/%u old=%d more=%d free=%d stale=%d\n",
                        mode, window, clients, type, standard, screen, info.dwSize.X, info.dwSize.Y,
                        write, n, read, got, (unsigned)c, a, b, freed, stale);
    if (size <= 0 || size >= (int)sizeof line || !WriteFile(report, line, (DWORD)size, &sent, NULL)
        || sent != (DWORD)size) return 6;
    return next;
}

int wmain(int argc, wchar_t **argv)
{
    if (argc == 5) return ask(_wtoi(argv[1]), number(argv[2]), number(argv[3]), number(argv[4]));
    HANDLE r, w;
    DWORD n;
    char data[2048];
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    if (!CreatePipe(&r, &w, &sa, 4096) || !SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0)) return 7;
    int code = run(w, 0, NULL, NULL);
    if (!code) code = run(w, 1, NULL, NULL);
    CloseHandle(w);
    while (ReadFile(r, data, sizeof data, &n, NULL) && n) fwrite(data, 1, n, stdout);
    CloseHandle(r);
    if (!code) puts("END");
    return code;
}
