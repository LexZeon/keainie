// SPDX-License-Identifier: MIT
/* 没有控制台的进程（开发环境、服务、计划任务里开的命令行程序）问控制台，各答什么。x86_64-w64-mingw32-gcc -O1 conless.c */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define P(what, x) do { SetLastError(0); long long r = (long long)(x); DWORD e = GetLastError(); printf("  %-34s %s error %lu\n", what, r ? "nonzero" : "0", e); } while (0)
int main(int c, char **v) {
    if (c > 1 && strcmp(v[1], "x")) {
        WCHAR t[100]; DWORD m; CONSOLE_SCREEN_BUFFER_INFO i; HANDLE h; printf("%s\n", v[1]);
        P("GetConsoleWindow", GetConsoleWindow()); P("GetConsoleTitleW", GetConsoleTitleW(t, 100)); P("SetConsoleTitleW", SetConsoleTitleW(L"x")); P("SetConsoleTitleA", SetConsoleTitleA("x")); P("GetConsoleCP", GetConsoleCP()); P("GetConsoleOutputCP", GetConsoleOutputCP()); P("SetConsoleOutputCP", SetConsoleOutputCP(65001)); P("SetConsoleCtrlHandler", SetConsoleCtrlHandler(0, TRUE));
        h = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); printf("  CONOUT$ %s error %lu\n", h == INVALID_HANDLE_VALUE ? "invalid" : "ok", h == INVALID_HANDLE_VALUE ? GetLastError() : 0); h = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); printf("  CONIN$ %s error %lu\n", h == INVALID_HANDLE_VALUE ? "invalid" : "ok", h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
        h = GetStdHandle(STD_OUTPUT_HANDLE); P("GetConsoleMode(pipe)", GetConsoleMode(h, &m)); P("GetConsoleScreenBufferInfo(pipe)", GetConsoleScreenBufferInfo(h, &i)); P("GetNumberOfConsoleInputEvents", GetNumberOfConsoleInputEvents(GetStdHandle(STD_INPUT_HANDLE), &m)); DWORD l[4]; P("GetConsoleProcessList", GetConsoleProcessList(l, 4)); P("GetConsoleDisplayMode", GetConsoleDisplayMode(&m)); CONSOLE_FONT_INFOEX f = { sizeof f }; P("GetCurrentConsoleFontEx", GetCurrentConsoleFontEx(h, 0, &f)); P("FreeConsole", FreeConsole()); P("AttachConsole(parent)", AttachConsole(ATTACH_PARENT_PROCESS)); fflush(stdout); return 0; }
    char me[MAX_PATH], cl[MAX_PATH + 30]; GetModuleFileNameA(0, me, MAX_PATH); const char *nm[] = { "detached", "no-window" }; DWORD fl[] = { DETACHED_PROCESS, CREATE_NO_WINDOW };
    for (int k = 0; k < 2; k++) { HANDLE r, w, n; SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE }; CreatePipe(&r, &w, &sa, 0); SetHandleInformation(r, 1, 0); n = CreateFileA("NUL", GENERIC_READ, 3, &sa, OPEN_EXISTING, 0, 0);
    snprintf(cl, sizeof cl, "\"%s\" %s", me, nm[k]); STARTUPINFOA si = { sizeof si }; si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = n; si.hStdOutput = si.hStdError = w; PROCESS_INFORMATION pi; CreateProcessA(me, cl, 0, 0, TRUE, fl[k], 0, 0, &si, &pi); CloseHandle(w); char b[4000]; DWORD g; while (ReadFile(r, b, sizeof b, &g, 0) && g) fwrite(b, 1, g, stdout); }
    char d[MAX_PATH]; GetSystemDirectoryA(d, MAX_PATH); const char *q[] = { "mi.dll", "wmidcom.dll", "miutils.dll", "wsmsvc.dll", "wbemprox.dll", "wbemcomn.dll" }; for (int i = 0; i < 6; i++) { char p[MAX_PATH]; snprintf(p, MAX_PATH, "%s\\%s", d, q[i]); HMODULE h = LoadLibraryA(q[i]); printf("%s file %d load %d\n", q[i], GetFileAttributesA(p) != INVALID_FILE_ATTRIBUTES, !!h); if (h && !i) { printf("  MI_Application_InitializeV1 %d mi_clientFT_V1 %d\n", !!GetProcAddress(h, "MI_Application_InitializeV1"), !!GetProcAddress(h, "mi_clientFT_V1")); } }
    return 0;
}
