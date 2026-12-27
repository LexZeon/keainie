/* SPDX-License-Identifier: MIT
 * 标准输入、输出、错误的三个句柄能不能继承（文档「GetHandleInformation」的 HANDLE_FLAG_INHERIT）：自己的，和几种开法开出的子进程里的；
 * 传给孙进程的号码变不变。shell 把句柄号码记在自己的内存里，fork、exec 以后照旧的号码写。 */
#include <stdio.h>
#include <windows.h>
static char line[4096]; static HANDLE out;
static void look(const char *who) {
    static const DWORD which[] = { STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE };
    int n = sprintf(line, "%s", who);
    for (int i = 0; i < 3; i++) {
        HANDLE h = GetStdHandle(which[i]); DWORD flags = 0xbad; BOOL ok = GetHandleInformation(h, &flags);
        if (h == 0 || h == INVALID_HANDLE_VALUE) n += sprintf(line + n, " 没有"); else n += sprintf(line + n, " %d/%lx", ok, flags);
    }
    DWORD w; n += sprintf(line + n, "\n"); WriteFile(out, line, n, &w, 0);
}
static void run(const char *who, DWORD flags, BOOL inherit, int use) {
    char me[MAX_PATH], cmd[MAX_PATH + 128]; GetModuleFileNameA(0, me, MAX_PATH);
    sprintf(cmd, "\"%s\" %s %llu", me, who, (unsigned long long)(ULONG_PTR)out);
    STARTUPINFOA si = { .cb = sizeof si }; PROCESS_INFORMATION pi;
    if (use) { si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = GetStdHandle(STD_INPUT_HANDLE); si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE); si.hStdError = GetStdHandle(STD_ERROR_HANDLE); }
    if (!CreateProcessA(0, cmd, 0, 0, inherit, flags, 0, 0, &si, &pi)) { printf("%s 开不了 %lu\n", who, GetLastError()); return; }
    WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    SetFilePointer(out, 0, 0, FILE_END);
}
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 2) { out = (HANDLE)(ULONG_PTR)strtoull(argv[2], 0, 10); if (GetFileType(out) != FILE_TYPE_DISK) out = CreateFileA("stdinherit.txt", FILE_APPEND_DATA, 7, 0, OPEN_ALWAYS, 0, 0); look(argv[1]); return 0; }
    SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE }; DeleteFileA("stdinherit.txt");
    out = CreateFileA("stdinherit.txt", GENERIC_READ | FILE_APPEND_DATA, 7, &sa, CREATE_ALWAYS, 0, 0);
    look("自己"); run("继承", 0, TRUE, 0); run("继承又说了标准句柄", 0, TRUE, 1); run("不继承", 0, FALSE, 0);
    run("新控制台", CREATE_NEW_CONSOLE, FALSE, 0); run("新控制台又继承", CREATE_NEW_CONSOLE, TRUE, 0); run("看不见的控制台", CREATE_NO_WINDOW, FALSE, 0);
    char all[8192]; DWORD n = 0; SetFilePointer(out, 0, 0, FILE_BEGIN); ReadFile(out, all, sizeof all - 1, &n, 0); all[n] = 0; printf("%s", all);
    CloseHandle(out); DeleteFileA("stdinherit.txt"); return 0;
}
