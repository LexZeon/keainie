// SPDX-License-Identifier: MIT
/* 看不见的控制台：开它的那个被自己的父进程结束以后，接着它的子孙还活着吗、控制台还在吗。
 * 文档「Creation of a Console」「TerminateProcess」。x86_64-w64-mingw32-gcc -O1 conkill.c */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
static HANDLE report; static const char *who = "driver";
static void say(const char *format, ...) { char line[600]; DWORD n; va_list args; int at = snprintf(line, sizeof line, "%s\t", who); va_start(args, format); at += vsnprintf(line + at, sizeof line - at - 2, format, args); va_end(args); line[at++] = '\n'; WriteFile(report, line, at, &n, NULL); }
static HANDLE start(const char *role, DWORD flags, HANDLE ready, HANDLE done, DWORD how) { char me[MAX_PATH], line[MAX_PATH + 100]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; GetModuleFileNameA(NULL, me, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" %s %lu %lu %lu %lu", me, role, (unsigned long)(ULONG_PTR)report, (unsigned long)(ULONG_PTR)ready, (unsigned long)(ULONG_PTR)done, how);
    if (!CreateProcessA(me, line, NULL, NULL, TRUE, flags, NULL, NULL, &si, &pi)) { say("CreateProcess %lu", GetLastError()); return NULL; } CloseHandle(pi.hThread); return pi.hProcess; }
static BOOL WINAPI heard(DWORD event) { say("control event %lu", event); return FALSE; }
int main(int argc, char **argv)
{
    HANDLE ready, done, out; DWORD how, n, code; char text[4096];
    if (argc < 6) {
        HANDLE read, mid; SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
        CreatePipe(&read, &report, &sa, 1 << 16); SetHandleInformation(read, HANDLE_FLAG_INHERIT, 0);
        for (how = 0; how < 2; how++) {
            ready = CreateEventA(&sa, TRUE, FALSE, NULL); done = CreateEventA(&sa, TRUE, FALSE, NULL);
            mid = start("mid", CREATE_NO_WINDOW, ready, done, how);
            say("leaf ready %lx", WaitForSingleObject(ready, 20000));
            if (!how) { say("terminate %d", TerminateProcess(mid, 7)); }
            say("mid ended %lx", WaitForSingleObject(mid, 20000)); GetExitCodeProcess(mid, &code); say("mid code %lu", code);
            say("leaf done %lx", WaitForSingleObject(done, 8000)); CloseHandle(mid);
        }
        CloseHandle(report); while (ReadFile(read, text, sizeof text, &n, NULL) && n) fwrite(text, 1, n, stdout);
        return 0;
    }
    who = argv[1]; report = (HANDLE)(ULONG_PTR)strtoul(argv[2], 0, 10); ready = (HANDLE)(ULONG_PTR)strtoul(argv[3], 0, 10); done = (HANDLE)(ULONG_PTR)strtoul(argv[4], 0, 10); how = strtoul(argv[5], 0, 10);
    out = CreateFileA("CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    if (!strcmp(who, "mid")) {
        SetConsoleTitleA("mid title"); WriteConsoleA(out, "from mid\r\n", 10, &n, NULL); start("leaf", 0, ready, done, how);
        if (how) { WaitForSingleObject(ready, 20000); return 3; } Sleep(30000); return 1;
    }
    SetConsoleCtrlHandler(heard, TRUE); SetEvent(ready); Sleep(2500);
    say("alive"); COORD at = { 0, 0 }; text[0] = 0; ReadConsoleOutputCharacterA(out, text, 8, at, &n); text[8] = 0; say("row [%s]", text); GetConsoleTitleA(text, 600); say("title [%s]", text);
    say("write %d", WriteConsoleA(out, "from leaf\r\n", 11, &n, NULL)); SetEvent(done); return 0;
}
