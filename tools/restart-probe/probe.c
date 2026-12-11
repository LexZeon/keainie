// SPDX-License-Identifier: MIT
// 重启探针：模仿 Steam 更新后的重启。不带参数运行时，用同一个程序启动一个新进程（参数 child），自己以退出码 42 结束；
// 新进程运行几秒后写一行 RESULT ok 并以退出码 0 结束。用来测 keainie run 能不能认出「同名新进程接手」并等它结束。
// 用法：restart-probe.exe [child [秒数=3]]
#include <windows.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child")) {
        int secs = argc > 2 ? atoi(argv[2]) : 3;
        printf("child pid=%lu running %d s\n", GetCurrentProcessId(), secs);
        fflush(stdout);
        Sleep(secs * 1000);
        printf("RESULT ok\n");
        return 0;
    }
    char self[MAX_PATH], cmd[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, sizeof(self));
    snprintf(cmd, sizeof(cmd), "\"%s\" child 3", self);
    STARTUPINFOA si;
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi;
    // 像 Steam 那样不等新进程，自己先退出
    if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("CreateProcess failed %lu\nRESULT bad\n", GetLastError());
        return 1;
    }
    printf("parent pid=%lu started child pid=%lu, exiting 42\n", GetCurrentProcessId(), pi.dwProcessId);
    fflush(stdout);
    return 42;
}
