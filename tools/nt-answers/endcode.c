/* SPDX-License-Identifier: MIT */
/*
 * 没有窗口的程序不是自己走的，退出码是几（ADR 0320 第 4 条照着它定）。界面程序开一个没有窗口的工具，见它答 0 就当做成了，去删原件。
 * 怎么停：close 是关掉它的控制台（CTRL_CLOSE_EVENT），break 是 CTRL_BREAK_EVENT，rm、rm_force 是重启管理器，带不带强制。注销没法在 CI 上试。
 * 什么程序：console 有控制台、hidden 是 CREATE_NO_WINDOW、detached 没有控制台，都不接这些事件；batch 是 cmd /c 跑一个两行的批处理，第二行写一个文件。
 * 一行：怎么停、什么程序、退出码（batch 的再加第二行跑没跑）、重启管理器或者 GetLastError 答什么。00000103 是 10 秒以后还在；
 * 00000005 是没停掉、它自己睡满 30 秒走的（重启管理器停有自己的控制台窗口的，等满了 30 秒）；break batch 停在「终止批处理操作吗(Y/N)?」上。
 *
 * 编：x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -static endcode.c -lrstrtmgr
 */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <restartmanager.h>
#include <stdio.h>
#include <string.h>

typedef HRESULT(WINAPI *create_console)(COORD, HANDLE, HANDLE, DWORD, void **);
typedef void(WINAPI *close_console)(void *);

static DWORD WINAPI drain(void *pipe)
{
    char bytes[512];
    DWORD n;
    while (ReadFile(pipe, bytes, sizeof bytes, &n, NULL) && n) { }
    return 0;
}

static DWORD rm(DWORD pid, HANDLE process, BOOL force)
{
    WCHAR key[CCH_RM_SESSION_KEY + 1] = { 0 };
    RM_UNIQUE_PROCESS one = { .dwProcessId = pid };
    FILETIME a, b, c;
    DWORD session, error;
    GetProcessTimes(process, &one.ProcessStartTime, &a, &b, &c);
    if ((error = RmStartSession(&session, 0, key))) return error;
    if (!(error = RmRegisterResources(session, 0, NULL, 1, &one, 0, NULL))) error = RmShutdown(session, force ? RmForceShutdown : 0, NULL);
    RmEndSession(session);
    return error;
}

static void try(const char *how, const char *kind)
{
    HMODULE kernel = GetModuleHandleA("kernel32.dll");
    create_console create = (create_console)(void *)GetProcAddress(kernel, "CreatePseudoConsole");
    close_console close = (close_console)(void *)GetProcAddress(kernel, "ClosePseudoConsole");
    BOOL batch = !strcmp(kind, "batch"), closes = !strcmp(how, "close");
    DWORD flags = !strcmp(kind, "hidden") ? CREATE_NO_WINDOW : !strcmp(kind, "detached") ? DETACHED_PROCESS : closes ? 0 : CREATE_NEW_CONSOLE;
    char self[MAX_PATH], line[2 * MAX_PATH], room[4096];
    HANDLE in, in_end, out, out_end;
    void *console = NULL;
    SIZE_T size = sizeof room;
    DWORD code = 0, answer = 0;
    PROCESS_INFORMATION p;
    STARTUPINFOEXA s;
    memset(&s, 0, sizeof s);
    s.StartupInfo.cb = sizeof s.StartupInfo;
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line, sizeof line, "\"%s\" sleep", self);
    if (batch) {
        FILE *f = fopen("two.bat", "w");
        fprintf(f, "@\"%s\" sleep\r\n@echo second> second.txt\r\n", self);
        fclose(f);
        DeleteFileA("second.txt");
        strcpy(line, "cmd.exe /c two.bat");
    }
    if (closes) {
        COORD wide = { 80, 25 };
        if (!create || !CreatePipe(&in_end, &in, NULL, 0) || !CreatePipe(&out, &out_end, NULL, 0) || create(wide, in_end, out_end, 0, &console)) {
            printf("%s %s no_console\n", how, kind);
            return;
        }
        CreateThread(NULL, 0, drain, out, 0, NULL);
        s.StartupInfo.cb = sizeof s;
        s.lpAttributeList = (void *)room;
        InitializeProcThreadAttributeList(s.lpAttributeList, 1, 0, &size);
        UpdateProcThreadAttribute(s.lpAttributeList, 0, 0x20016 /* PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE */, console, sizeof console, NULL, NULL);
        flags |= EXTENDED_STARTUPINFO_PRESENT;
    }
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, flags | (strcmp(how, "break") ? 0 : CREATE_NEW_PROCESS_GROUP), NULL, NULL, &s.StartupInfo, &p)) {
        printf("%s %s no_process %lu\n", how, kind, GetLastError());
        return;
    }
    Sleep(2000);
    if (closes) close(console);
    else if (!strcmp(how, "break")) {
        /* 只送得到同一个控制台里的：先接到它的上面 */
        FreeConsole();
        answer = AttachConsole(p.dwProcessId) && SetConsoleCtrlHandler(NULL, TRUE) && GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, p.dwProcessId) ? 0 : GetLastError();
    } else answer = rm(p.dwProcessId, p.hProcess, !strcmp(how, "rm_force"));
    if (WaitForSingleObject(p.hProcess, 10000)) code = STILL_ACTIVE, TerminateProcess(p.hProcess, 9);
    else GetExitCodeProcess(p.hProcess, &code);
    Sleep(500);
    printf("%s %s %08lX %lu%s\n", how, kind, code, answer, !batch ? "" : GetFileAttributesA("second.txt") == INVALID_FILE_ATTRIBUTES ? " stopped" : " went_on");
    fflush(stdout);
}

int main(int argc, char **argv)
{
    static const char *const kinds[] = { "console", "hidden", "detached", "batch" };
    int i;
    if (argc < 2) return 2;
    if (!strcmp(argv[1], "sleep")) { Sleep(30000); return 5; }
    /* 关掉控制台，没有控制台的不用问；重启管理器一个个停，批处理的里外两个分不出先后 */
    for (i = 0; i < 4; i++) if (!strcmp(argv[1], "break") || (strcmp(argv[1], "close") ? i != 3 : i == 0 || i == 3)) try(argv[1], kinds[i]);
    return 0;
}
