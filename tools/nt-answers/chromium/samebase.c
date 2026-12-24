/* SPDX-License-Identifier: MIT
 * 系统的 dll 在每个进程里是不是都在同一个地址（文档没有明说；Chromium 的沙箱、CreateRemoteThread 的老用法都靠它）。
 * 开 6 个子进程，各说自己的 ntdll、kernel32、kernelbase、user32、自己的 exe 在哪，父进程数一样不一样。
 * 每行一个答案：SB/<题>\t<答案>。
 * 库： */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static const char *names[] = {"ntdll.dll", "kernel32.dll", "kernelbase.dll", "user32.dll", NULL};
static void mine(ULONG64 *out) { LoadLibraryA("user32.dll"); for (int i = 0; i < 5; i++) out[i] = (ULONG64)GetModuleHandleA(names[i]); }
int main(int argc, char **argv)
{
    ULONG64 me[5], its[5]; int same[5] = {0}, k, i, n = 0; char self[MAX_PATH], line[400];
    mine(me);
    if (argc > 1 && !strcmp(argv[1], "child")) { HANDLE pipe = (HANDLE)(ULONG_PTR)strtoull(argv[2], 0, 16); DWORD d; WriteFile(pipe, me, sizeof me, &d, 0); return 0; }
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (k = 0; k < 6; k++) {
        SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE}; HANDLE r, w; STARTUPINFOA s = {sizeof s}; PROCESS_INFORMATION p; DWORD d = 0; char *extra = NULL;
        CreatePipe(&r, &w, &sa, 0);
        /* 环境变量一次比一次大：启动时放的东西多少不一样 */
        if (k & 1) { extra = malloc(20000 * k); memset(extra, 'x', 20000 * k); extra[0] = 'A'; extra[1] = '='; extra[20000 * k - 1] = 0; if (20000 * k < 32000) SetEnvironmentVariableA("BIG", extra); }
        sprintf(line, "\"%s\" child %llx", self, (ULONG64)w);
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { printf("SB/create_%d\te%lu\n", k, GetLastError()); continue; }
        CloseHandle(w);
        if (ReadFile(r, its, sizeof its, &d, 0) && d == sizeof its) { n++; for (i = 0; i < 5; i++) same[i] += its[i] == me[i]; }
        WaitForSingleObject(p.hProcess, 20000); CloseHandle(r);
    }
    for (i = 0; i < 5; i++) printf("SB/%s\t%d of %d\n", names[i] ? names[i] : "exe", same[i], n);
    printf("SB/above_4gb\t%d\n", me[0] >> 32 != 0);
    return 0;
}
