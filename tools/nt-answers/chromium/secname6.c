/* SPDX-License-Identifier: MIT
 * 库：-lntdll。能跑哪几种处理器的程序：系统说的（查系统信息 Ex 第 181 类、RtlWow64IsWowGuestMachineSupported）和真的去开一个
 * 32 位程序的结果对不对得上。32 位程序用系统自己的 SysWOW64\cmd.exe，没有的（底座）用旁边的 small32.exe。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
extern NTSTATUS NTAPI RtlWow64IsWowGuestMachineSupported(USHORT, BOOLEAN *);
extern NTSTATUS NTAPI NtQuerySystemInformationEx(ULONG, PVOID, ULONG, PVOID, ULONG, PULONG);
int main(void)
{
    static const USHORT ask[] = { 0x14c, 0x8664, 0xaa64, 0x1c4 }; int said = 0;
    for (int i = 0; i < 4; i++) { BOOLEAN b = 9; NTSTATUS s = RtlWow64IsWowGuestMachineSupported(ask[i], &b); printf("guest %x %08lX %d\n", ask[i], s, b); if (!i) said = b == 1; }
    static const ULONG room[] = { 0, 4, 8, 11, 12, 0x40 };
    for (int own = 0; own < 2; own++) for (int i = 0; i < 6; i++) {
        HANDLE p = own ? GetCurrentProcess() : 0; ULONG m[16] = { 0 }, need = 0x5555; NTSTATUS s = NtQuerySystemInformationEx(181, &p, 8, m, room[i], &need);
        printf("list %s_%lx %08lX need=%lx", own ? "own" : "none", room[i], s, need); if (!s) for (int k = 0; k < 4; k++) printf(" %lX", m[k]); printf("\n");
    }
    const char *exe = "C:\\Windows\\SysWOW64\\cmd.exe"; if (GetFileAttributesA(exe) == INVALID_FILE_ATTRIBUTES) exe = "small32.exe";
    char line[] = "x /c exit 7"; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DWORD code = 0xdead, e = 0; BOOL ok = CreateProcessA(exe, line, 0, 0, 0, 0, 0, 0, &si, &pi);
    if (ok) { WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &code); } else e = GetLastError();
    printf("run32 ok=%d err=%lu code=%lx consistent=%d\n", ok, e, code, ok == said); return 0;
}
