/* SPDX-License-Identifier: MIT
 * 文档「Creating a Pseudoconsole session」：接上伪控制台的孩子，三个标准句柄是什么？
 * 看父进程自己的：重定向着的（ci 里就是）、没有的（终端软件）、是控制台的；也看有没有明说。
 * 孩子把答案写进文件：C 是控制台，P 是管道，F 是文件，0 是没有，X 是号码在、东西不在；再看它的控制台多大、代码页。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static char kind(HANDLE h)
{
    DWORD mode;
    if (!h || h == INVALID_HANDLE_VALUE) return '0';
    if (GetConsoleMode(h, &mode)) return 'C';
    SetLastError(0);
    DWORD t = GetFileType(h);
    if (t == FILE_TYPE_PIPE) return 'P';
    if (t == FILE_TYPE_DISK) return 'F';
    if (t == FILE_TYPE_CHAR) return 'N';
    return 'X';
}

static int inside(const WCHAR *path)
{
    char line[200];
    CONSOLE_SCREEN_BUFFER_INFO b = {0};
    char in = kind(GetStdHandle(STD_INPUT_HANDLE)), out = kind(GetStdHandle(STD_OUTPUT_HANDLE)), err = kind(GetStdHandle(STD_ERROR_HANDLE));
    HANDLE con = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    GetConsoleScreenBufferInfo(con, &b);
    int n = snprintf(line, sizeof(line), "%c%c%c %dx%d %u %u %d", in, out, err, b.dwSize.X, b.dwSize.Y, GetConsoleCP(), GetConsoleOutputCP(),
                     GetConsoleWindow() != NULL);
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD done;
    WriteFile(f, line, n, &done, NULL);
    CloseHandle(f);
    return 0;
}

static DWORD WINAPI drain(void *pipe)
{
    char buf[4096];
    DWORD n;
    while (ReadFile(pipe, buf, sizeof(buf), &n, NULL)) {}
    return 0;
}

static void ask(const char *name, int say, int inherit)
{
    WCHAR dir[MAX_PATH], path[MAX_PATH], exe[MAX_PATH], cmd[3 * MAX_PATH];
    HANDLE in, send, recv, out, other = NULL, end = NULL;
    HPCON pc = NULL;
    STARTUPINFOEXW si = {.StartupInfo.cb = sizeof(si)};
    PROCESS_INFORMATION pi = {0};
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    SIZE_T len = 0;
    char got[200] = "没写";
    DWORD n = 0;
    GetTempPathW(MAX_PATH, dir);
    GetTempFileNameW(dir, L"pty", 0, path);
    CreatePipe(&in, &send, NULL, 0);
    CreatePipe(&recv, &out, NULL, 0);
    if (FAILED(CreatePseudoConsole((COORD){81, 26}, in, out, 0, &pc))) { printf("答 PtyStd/%s\t建不了\n", name); return; }
    HANDLE reader = CreateThread(NULL, 0, drain, recv, 0, NULL);
    InitializeProcThreadAttributeList(NULL, 1, 0, &len);
    si.lpAttributeList = malloc(len);
    InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &len);
    UpdateProcThreadAttribute(si.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, pc, sizeof(pc), NULL, NULL);
    if (say) si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    if (say == 2) { CreatePipe(&end, &other, &sa, 0); si.StartupInfo.hStdOutput = other; }
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(cmd, 3 * MAX_PATH, L"\"%ls\" \"%ls\"", exe, path);
    if (CreateProcessW(exe, cmd, NULL, NULL, inherit, EXTENDED_STARTUPINFO_PRESENT, NULL, NULL, &si.StartupInfo, &pi)) {
        if (WaitForSingleObject(pi.hProcess, 8000)) TerminateProcess(pi.hProcess, 9);
        HANDLE f = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (ReadFile(f, got, sizeof(got) - 1, &n, NULL) && n) got[n] = 0;
        CloseHandle(f);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    } else snprintf(got, sizeof(got), "开不了 %lu", GetLastError());
    printf("答 PtyStd/%s\t%s\n", name, got);
    CloseHandle(in);
    CloseHandle(out);
    ClosePseudoConsole(pc);
    WaitForSingleObject(reader, 5000);
    CloseHandle(send);
    CloseHandle(recv);
    if (other) { CloseHandle(other); CloseHandle(end); }
    DeleteFileW(path);
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 2) return inside(argv[1]);
    setbuf(stdout, NULL);
    HANDLE was[3];
    static const DWORD id[3] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE};
    HANDLE nul = CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL), r, w;
    CreatePipe(&r, &w, NULL, 0);
    for (int i = 0; i < 3; i++) was[i] = GetStdHandle(id[i]);
    static const char *const names[] = {"none", "pipe", "nul", "console"};
    for (int m = 0; m < 4; m++) {
        if (m == 3) {
            FreeConsole();
            AllocConsole();
        }
        char name[64];
        for (int say = 0; say < 3; say++) for (int inherit = 0; inherit < 2; inherit++) {
            HANDLE con_in = m == 3 ? CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL) : NULL;
            HANDLE con_out = m == 3 ? CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL) : NULL;
            for (int i = 0; i < 3; i++) SetStdHandle(id[i], m == 0 ? NULL : m == 1 ? (i ? w : r) : m == 2 ? nul : i ? con_out : con_in);
            snprintf(name, sizeof(name), "%s/%s/%s", names[m], say == 0 ? "quiet" : say == 1 ? "said0" : "saidpipe", inherit ? "inherit" : "not");
            ask(name, say, inherit);
        }
    }
    for (int i = 0; i < 3; i++) SetStdHandle(id[i], was[i]);
    puts("END");
    return 0;
}
