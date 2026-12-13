/* SPDX-License-Identifier: MIT
 * 问真 Windows：程序启动时，命令行、环境变量、标准输入输出放在哪、什么样（题目在 start.h）。
 * 先把自己复制到固定的文件夹，再用固定的参数开一个子进程，所以每台机器的答案都一样。
 * 编译：answers.sh build-start <输出.exe> */
#include <windows.h>
#include <stdio.h>
#include <stdarg.h>
#define CODE(s) ((unsigned long)(ULONG)(s))

static FILE *out;
static void say(const char *question, const char *format, ...)
{
    va_list args; va_start(args, format);
    fprintf(out, "%s\t", question); vfprintf(out, format, args); fputc('\n', out);
    va_end(args);
}
#include "start.h"

#define HOME L"C:\\keainie-start"
#define COMMAND L"start.exe child \"two words\""
#define ENVIRONMENT L"b=two\0A=1\0SystemRoot=C:\\Windows\0" /* 故意不按字母排 */

static int WINAPI can_read(const void *at, ULONG_PTR len)
{
    static char copy[0x10000]; SIZE_T n;
    return at && len <= sizeof(copy) && ReadProcessMemory(GetCurrentProcess(), at, copy, len, &n) && n == len;
}

int wmain(int argc, WCHAR **argv)
{
    static struct start_facts f;
    STARTUPINFOW si; PROCESS_INFORMATION pi; SECURITY_ATTRIBUTES inherit = { sizeof(inherit), NULL, TRUE }; WCHAR me[MAX_PATH], line[] = COMMAND, env[] = ENVIRONMENT;
    HANDLE h[3]; DWORD code = 1; int i, c;

    if (argc == 3 && !wcscmp(argv[1], L"child")) {
        if (!(out = fopen("out.tsv", "w"))) return 2;
        f.input = GetStdHandle(STD_INPUT_HANDLE); f.output = GetStdHandle(STD_OUTPUT_HANDLE); f.error = GetStdHandle(STD_ERROR_HANDLE);
        f.directory = HOME L"\\"; f.image = HOME L"\\start.exe"; f.command = COMMAND; f.environment = ENVIRONMENT;
        f.image_base = GetModuleHandleW(NULL); f.can_read = can_read;
        look_at_start((const BYTE *)__readgsqword(0x60), &f);
        return fclose(out) != 0;
    }
    GetModuleFileNameW(NULL, me, MAX_PATH);
    CreateDirectoryW(HOME, NULL);
    if (!CopyFileW(me, HOME L"\\start.exe", FALSE)) return 3;
    for (i = 0; i < 3; i++) h[i] = CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, 3, &inherit, OPEN_EXISTING, 0, NULL);
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si); si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = h[0]; si.hStdOutput = h[1]; si.hStdError = h[2];
    if (!CreateProcessW(HOME L"\\start.exe", line, NULL, NULL, TRUE, CREATE_UNICODE_ENVIRONMENT, env, HOME, &si, &pi)) return 4;
    WaitForSingleObject(pi.hProcess, 30000); GetExitCodeProcess(pi.hProcess, &code);
    if (code || !(out = fopen("C:\\keainie-start\\out.tsv", "r"))) return 5;
    while ((c = fgetc(out)) != EOF) putchar(c);
    return 0;
}
