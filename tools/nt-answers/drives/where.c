/* SPDX-License-Identifier: MIT
 * 程序看到自己开在哪：命令行、程序的路径、当前文件夹、从自己的句柄问回来的路径，再开一个自己当子进程（用相对路径），看孩子的。drives.sh 用 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv)
{
    WCHAR text[1200]; char b[2400]; HANDLE h; DWORD n; STARTUPINFOW si; PROCESS_INFORMATION pi; const char *who = argc > 1 && argv[1][0] ? "孩子" : "头一个";
    #define SAY(what) (WideCharToMultiByte(CP_UTF8, 0, text, -1, b, sizeof b, NULL, NULL), printf("%s\t%s\t%s\n", who, what, b))
    lstrcpynW(text, GetCommandLineW(), 1200); SAY("命令行");
    GetModuleFileNameW(NULL, text, 1200);
    h = CreateFileW(text, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); SAY("程序");
    n = GetFinalPathNameByHandleW(h, text, 1200, 0); if (!n) lstrcpyW(text, L"问不到"); SAY("句柄"); CloseHandle(h);
    GetCurrentDirectoryW(1200, text); SAY("文件夹");
    SetLastError(0); n = GetFinalPathNameByHandleW(GetStdHandle(STD_ERROR_HANDLE), text, 1200, 0); printf("%s\t错误输出\t%d %lu\n", who, n != 0, n ? 0 : GetLastError());
    if (argc > 1) return 0;
    memset(&si, 0, sizeof si); si.cb = sizeof si; WCHAR line[] = L".\\where.exe child"; fflush(stdout);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, L"D:\\in", &si, &pi)) { printf("开不了孩子 %lu\n", GetLastError()); return 1; }
    WaitForSingleObject(pi.hProcess, INFINITE);
    return 0;
}
