/* SPDX-License-Identifier: MIT
 * 依据微软「Process Creation Flags」「SetStdHandle」「Console Handles」和 coninherit.c。
 * 父子都用 CREATE_NO_WINDOW。父进程换过标准输出后，子进程按旧号问，哪几只还认得控制台？
 * 用两层退出码带回答，不借答案里的任何一只句柄传结果。*/
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char exe[MAX_PATH];

static DWORD run(const char *args, BOOL inherit, BOOL told) {
    char line[2 * MAX_PATH];
    STARTUPINFOA si = {0};
    PROCESS_INFORMATION p;
    DWORD code = 0;
    si.cb = sizeof si;
    if (told) {
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    }
    int n = snprintf(line, sizeof line, "\"%s\" %s", exe, args);
    if (n < 0 || (size_t)n >= sizeof line) return 1;
    if (!CreateProcessA(exe, line, NULL, NULL, inherit, CREATE_NO_WINDOW, NULL, NULL, &si, &p)) return 2;
    if (WaitForSingleObject(p.hProcess, inherit ? 10000 : 20000) != WAIT_OBJECT_0 ||
        !GetExitCodeProcess(p.hProcess, &code)) code = 3;
    CloseHandle(p.hThread);
    CloseHandle(p.hProcess);
    return code;
}

static DWORD ask(HANDLE h) {
    DWORD mode, flags;
    CONSOLE_SCREEN_BUFFER_INFO b;
    DWORD bits = GetFileType(h) == FILE_TYPE_CHAR ? 1 : 0;
    if (GetHandleInformation(h, &flags) && (flags & HANDLE_FLAG_INHERIT)) bits |= 2;
    if (GetConsoleMode(h, &mode)) bits |= 4;
    if (GetConsoleScreenBufferInfo(h, &b)) bits |= 8;
    return bits;
}

static HANDLE copy_of(HANDLE h) {
    HANDLE copy = NULL, self = GetCurrentProcess();
    return DuplicateHandle(self, h, self, &copy, 0, TRUE, DUPLICATE_SAME_ACCESS) ? copy : NULL;
}

static DWORD parent(int changed, int told) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE before = copy_of(GetStdHandle(STD_OUTPUT_HANDLE));
    HANDLE named = CreateFileA("CONOUT$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                               &sa, OPEN_EXISTING, 0, NULL);
    if (!before || named == INVALID_HANDLE_VALUE) return 4;
    HANDLE another = copy_of(named);
    if (!another || (changed && !SetStdHandle(STD_OUTPUT_HANDLE, named))) return 5;
    HANDLE after = copy_of(GetStdHandle(STD_OUTPUT_HANDLE));
    if (!after) return 6;
    char args[128];
    snprintf(args, sizeof args, "ask %llx %llx %llx %llx", (unsigned long long)(ULONG_PTR)before,
             (unsigned long long)(ULONG_PTR)named, (unsigned long long)(ULONG_PTR)another,
             (unsigned long long)(ULONG_PTR)after);
    return run(args, TRUE, told);
}

int main(int argc, char **argv) {
    DWORD n = GetModuleFileNameA(NULL, exe, MAX_PATH);
    if (!n || n >= MAX_PATH) return 7;
    if (argc == 6 && !strcmp(argv[1], "ask")) {
        DWORD answer = 0x50000000 | ((DWORD)(GetConsoleWindow() != NULL) << 20);
        for (int i = 0; i < 4; ++i) answer |= ask((HANDLE)(ULONG_PTR)strtoull(argv[2+i], NULL, 16)) << (4*i);
        return (int)(answer | (ask(GetStdHandle(STD_OUTPUT_HANDLE)) << 16));
    }
    if (argc == 4 && !strcmp(argv[1], "parent")) return (int)parent(atoi(argv[2]), atoi(argv[3]));
    for (int changed = 0; changed < 2; ++changed) {
        for (int told = 0; told < 2; ++told) {
            char args[32];
            snprintf(args, sizeof args, "parent %d %d", changed, told);
            DWORD bits = run(args, FALSE, FALSE);
            if ((bits >> 24) != 0x50) {
                printf("failed %d %d %08lx\n", changed, told, bits);
                return 8;
            }
            printf("CH/%d/%d\t", changed, told);
            for (int i = 0; i < 6; ++i) printf("%lx%c", (bits >> (i*4)) & 15, i == 5 ? '\n' : ' ');
        }
    }
    puts("END");
    return 0;
}
