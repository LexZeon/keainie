/* SPDX-License-Identifier: MIT
 * 对象名字空间里的设备（\Device\Null 那些）当别的东西打开：真 Windows 答什么。Cygwin、MSYS2 的运行时拿 NtOpenSymbolicLinkObject
 * 问设备在不在（公开源码 winsup/cygwin/devices.in 的 exists_ntdev），答「没有这个名字」就当 /dev/null 不存在。 */
#include <stdio.h>
#include <windows.h>
#include <winternl.h>
typedef NTSTATUS(NTAPI *Open)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
int main(void) {
    static const wchar_t *names[] = { L"\\Device", L"\\Device\\Null", L"\\device\\null", L"\\Device\\Null\\", L"\\Device\\Null\\x", L"\\Device\\NamedPipe",
        L"\\Device\\NamedPipe\\", L"\\Device\\NamedPipe\\x", L"\\Device\\Nonesuch", L"\\Device\\Nonesuch\\x", L"\\Device\\Afd", L"\\Device\\Afd\\x", L"\\Device\\ConDrv",
        L"\\Device\\ConDrv\\Console", L"\\Device\\KsecDD", L"\\Device\\Mup", L"\\Device\\Mailslot", L"\\Device\\Nsi", L"\\Device\\CNG", L"\\Device\\HarddiskVolume1", L"\\Device\\HarddiskVolume1\\x",
        L"\\Device\\Serial0", L"\\Device\\Floppy0", L"\\Device\\CdRom0", L"\\Device\\Harddisk0", L"\\Device\\Harddisk0\\DR0", L"\\Device\\Harddisk0\\Partition0", L"\\Device\\PhysicalMemory", L"\\Device\\Beep",
        L"\\??\\NUL", L"\\??\\nul\\x", L"\\??\\PIPE", L"\\??\\PIPE\\x", L"\\??\\COM1", L"\\??\\C:", L"\\??\\C:\\x", L"\\??\\C:\\Windows" };
    static const char *kinds[] = { "NtOpenSymbolicLinkObject", "NtOpenDirectoryObject", "NtOpenEvent", "NtOpenSection" };
    setvbuf(stdout, 0, _IONBF, 0);
    for (int k = 0; k < 4; k++) {
        Open open = (Open)(void *)GetProcAddress(GetModuleHandleA("ntdll"), kinds[k]);
        for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
            UNICODE_STRING n; RtlInitUnicodeString(&n, names[i]);
            OBJECT_ATTRIBUTES a; InitializeObjectAttributes(&a, &n, OBJ_CASE_INSENSITIVE, 0, 0);
            HANDLE h = 0; NTSTATUS s = open(&h, 1, &a);
            /* 机器上有没有这几样看机器 */
            int machine = !!wcsstr(names[i], L"0") || !!wcsstr(names[i], L"Volume") || !!wcsstr(names[i], L"COM1");
            printf("%s%s %ls %08lx\n", machine ? "info_" : "", kinds[k] + 6, names[i], (unsigned long)s);
            if (h) NtClose(h);
        }
    }
    return 0;
}
