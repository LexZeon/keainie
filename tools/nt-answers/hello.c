/* SPDX-License-Identifier: MIT
 * 底座第 ① 关要跑的最小 exe：打印一行字，退出码 0。只用 ntdll.dll 的两个函数，不用 C 运行时、不用 kernel32.dll。
 * 同一个文件先在真 Windows 上跑（.github/workflows/answers.yml），证明它自己没问题。只有 64 位。
 * 编译：answers.sh build-hello <输出.exe> */
#include <windows.h>

typedef struct { LONG_PTR Status; ULONG_PTR Information; } IOSB;
__declspec(dllimport) LONG NTAPI NtWriteFile(HANDLE, HANDLE, void *, void *, IOSB *, const void *, ULONG, LARGE_INTEGER *, ULONG *);
__declspec(dllimport) LONG NTAPI NtTerminateProcess(HANDLE, LONG);

void start(void)
{
    static const char line[] = "Hello from a Windows program\r\n";
    const BYTE *peb = (const BYTE *)__readgsqword(0x60), *parameters = *(const BYTE *const *)(peb + 0x20);
    HANDLE output = *(const HANDLE *)(parameters + 0x28); /* 标准输出在哪，见 start/standard_output */
    IOSB io = { 0, 0 };
    LONG status = NtWriteFile(output, NULL, NULL, NULL, &io, line, sizeof(line) - 1, NULL, NULL);

    if (!status && io.Information != sizeof(line) - 1) status = 1;
    NtTerminateProcess((HANDLE)(LONG_PTR)-1, status);
}
