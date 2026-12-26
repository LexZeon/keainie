// SPDX-License-Identifier: MIT
// M11-shells.sh 用的有窗口的程序（GUI 子系统，其实一个窗口也不开）：
//   不带参数            在 C:\opened.txt 添一行：从哪个文件夹开始
//   <几个> <程序>       一起开几个，等它们都结束，在 C:\codes.txt 写每个的退出码，没开成的写 CreateProcess 的错误号
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static void add(const char *file, const char *line) {
    HANDLE out = CreateFileA(file, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_ALWAYS, 0, NULL);
    DWORD wrote;
    WriteFile(out, line, (DWORD)strlen(line), &wrote, NULL);
    CloseHandle(out);
}

int main(int count, char **arguments) {
    char text[1024];
    if (count < 3) {
        char here[MAX_PATH];
        GetCurrentDirectoryA(MAX_PATH, here);
        snprintf(text, sizeof text, "%s\n", here);
        add("C:\\opened.txt", text);
        return 0;
    }
    int many = atoi(arguments[1]);
    PROCESS_INFORMATION all[64];
    DWORD code[64];
    for (int i = 0; i < many && i < 64; i++) {
        STARTUPINFOA start = {.cb = sizeof start};
        snprintf(text, sizeof text, "\"%s\"", arguments[2]);
        all[i].hProcess = NULL;
        code[i] = CreateProcessA(arguments[2], text, NULL, NULL, FALSE, 0, NULL, NULL, &start, &all[i]) ? 0 : GetLastError();
    }
    for (int i = 0; i < many && i < 64; i++) {
        if (all[i].hProcess) {
            WaitForSingleObject(all[i].hProcess, INFINITE);
            GetExitCodeProcess(all[i].hProcess, &code[i]);
            snprintf(text, sizeof text, "exit %lu\n", code[i]);
        } else {
            snprintf(text, sizeof text, "error %lu\n", code[i]);
        }
        add("C:\\codes.txt", text);
    }
    return 0;
}
