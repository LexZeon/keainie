/* SPDX-License-Identifier: MIT
 * what a program started without a console finds in its standard handles */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <io.h>
#include <fcntl.h>
#include <process.h>
#include <windows.h>

static void show(FILE *to)
{
    static const DWORD ids[] = { STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE }; int i;
    for (i = 0; i < 3; i++)
    {
        HANDLE h = GetStdHandle(ids[i]); DWORD mode = 0, n; BOOL ok; intptr_t fd;
        fprintf(to, "  std %d: %s", i, !h ? "null" : h == INVALID_HANDLE_VALUE ? "invalid" : "a handle");
        SetLastError(0); n = GetFileType(h); fprintf(to, ", type %lu", n); if (!n) fprintf(to, " error %lu", GetLastError());
        SetLastError(0); ok = GetConsoleMode(h, &mode); fprintf(to, ", console mode %d", ok); if (!ok) fprintf(to, " error %lu", GetLastError());
        fd = _get_osfhandle(i); fprintf(to, ", fd %s, type %lu\n", fd == -1 ? "-1" : fd == -2 ? "-2" : (HANDLE)fd == h ? "the same" : "another", fd < 0 ? 0 : GetFileType((HANDLE)fd));
    }
    fprintf(to, "  window %d, code page %u, ", GetConsoleWindow() != 0, GetConsoleOutputCP());
    { HANDLE c = CreateFileA("CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, 0, OPEN_EXISTING, 0, 0); if (c == INVALID_HANDLE_VALUE) fprintf(to, "CONOUT$ error %lu\n", GetLastError()); else { fprintf(to, "CONOUT$ opens\n"); CloseHandle(c); } }
}
static void spawn_nul(int mode, const char *self, const char *file) { int r; close(0); open("nul", O_RDONLY); close(1); open("nul", O_WRONLY); close(2); open("nul", O_WRONLY); r = _spawnl(mode, self, self, "child", file, NULL); (void)r; }

int main(int argc, char **argv)
{
    char self[MAX_PATH], file[MAX_PATH], line[400], command[900]; int i; static const char *ways[] = { "detach-nul", "detach", "create-detached", "create-detached-inherit", "create-nowindow", "create-nowindow-inherit", "create-detached-std" };
    GetModuleFileNameA(0, self, MAX_PATH);
    if (argc > 2 && !strcmp(argv[1], "child")) { FILE *f = fopen(argv[2], "w"); if (f) { show(f); fprintf(f, "end\n"); fclose(f); } return 0; }
    if (argc > 3 && !strcmp(argv[1], "middle"))
    {
        int way = atoi(argv[2]); STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
        if (way == 0) { spawn_nul(_P_DETACH, self, argv[3]); return 0; }
        if (way == 1) { _spawnl(_P_DETACH, self, self, "child", argv[3], NULL); return 0; }
        sprintf(command, "\"%s\" child %s", self, argv[3]);
        if (way == 6) { si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = 0; si.hStdOutput = 0; si.hStdError = 0; }
        if (CreateProcessA(0, command, 0, 0, way == 3 || way == 5 || way == 6, way == 4 || way == 5 ? CREATE_NO_WINDOW : DETACHED_PROCESS, 0, 0, &si, &pi)) WaitForSingleObject(pi.hProcess, 10000);
        return 0;
    }
    for (i = 0; i < 7; i++)
    {
        STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; FILE *f; int wait, done = 0;
        GetTempPathA(MAX_PATH, file); sprintf(file + strlen(file), "detach%d.txt", i); remove(file);
        sprintf(command, "\"%s\" middle %d %s", self, i, file);
        CreateProcessA(0, command, 0, 0, TRUE, 0, 0, 0, &si, &pi); WaitForSingleObject(pi.hProcess, 15000);
        printf("%s\n", ways[i]);
        for (wait = 0; wait < 50 && !done; wait++) { Sleep(100); if ((f = fopen(file, "r"))) { while (fgets(line, 400, f)) done |= !strncmp(line, "end", 3); fclose(f); } }
        if ((f = fopen(file, "r"))) { while (fgets(line, 400, f)) if (strncmp(line, "end", 3)) printf("%s", line); fclose(f); } else printf("  nothing\n");
        remove(file); fflush(stdout);
    }
    return 0;
}
