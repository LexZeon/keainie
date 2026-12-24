/* SPDX-License-Identifier: MIT
 * 不从 \??\ 写起的 NT 路径能不能打开文件：盘的设备路径（文档「QueryDosDevice」答的）、\DosDevices、\GLOBAL??、\SystemRoot、
 * \??\GLOBALROOT（文档「Naming Files, Paths, and Namespaces」提到的 NT 名字空间）。拿到映像文件名（设备路径）的程序就这么打开它 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 DP/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
NTSTATUS NTAPI NtOpenFile(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PIO_STATUS_BLOCK, ULONG, ULONG);
static FILE_ID_INFO want;
static void try(const char *id, const WCHAR *path, ULONG flags, ULONG options)
{
    UNICODE_STRING u; RtlInitUnicodeString(&u, path); OBJECT_ATTRIBUTES o; InitializeObjectAttributes(&o, &u, flags, NULL, NULL); IO_STATUS_BLOCK io; HANDLE f = NULL; FILE_ID_INFO x = { 0 };
    NTSTATUS s = NtOpenFile(&f, SYNCHRONIZE | FILE_READ_ATTRIBUTES, &o, &io, 7, options | 0x20); BOOL ok = !s && GetFileInformationByHandleEx(f, FileIdInfo, &x, sizeof(x)); say(id, "%08lx same=%d", s, ok ? !memcmp(&x, &want, sizeof(x)) : -1); if (!s) CloseHandle(f);
}
int main(void)
{
    WCHAR dev[200] = L"", p[600]; DWORD n = QueryDosDeviceW(L"C:", dev, 200); say("device", "%d volume=%d", n > 0, !wcsncmp(dev, L"\\Device\\HarddiskVolume", 22));
    HANDLE f = CreateFileW(L"C:\\Windows\\System32\\kernel32.dll", 0, 7, NULL, OPEN_EXISTING, 0, NULL); GetFileInformationByHandleEx(f, FileIdInfo, &want, sizeof(want)); CloseHandle(f);
#define K L"\\Windows\\System32\\kernel32.dll"
    try("dos", L"\\??\\C:" K, 0x40, 0); swprintf(p, 600, L"%ls" K, dev); try("volume", p, 0x40, 0); try("volume_case_sensitive", p, 0, 0);
    CharLowerW(p); try("volume_lower", p, 0x40, 0); try("volume_lower_sensitive", p, 0, 0);
    swprintf(p, 600, L"%ls\\Windows\\System32\\no-such.dll", dev); try("no_file", p, 0x40, 0); swprintf(p, 600, L"%ls\\no-such\\x.dll", dev); try("no_folder", p, 0x40, 0);
    swprintf(p, 600, L"%ls\\", dev); try("root", p, 0x40, 1); swprintf(p, 600, L"%ls\\Windows\\", dev); try("folder_slash", p, 0x40, 1); swprintf(p, 600, L"%ls\\Windows\\..\\Windows", dev); try("dots", p, 0x40, 1);
    try("volume_99", L"\\Device\\HarddiskVolume999" K, 0x40, 0); try("volume_99_alone", L"\\Device\\HarddiskVolume999", 0x40, 0); try("volume_no_number", L"\\Device\\HarddiskVolume" K, 0x40, 0); swprintf(p, 600, L"%lsx" K, dev); try("volume_number_x", p, 0x40, 0); try("volume_zero_first", L"\\Device\\HarddiskVolume01" K, 0x40, 0);
    try("no_device", L"\\Device\\NoSuchDevice\\x", 0x40, 0); try("no_device_alone", L"\\Device\\NoSuchDevice", 0x40, 0);
    try("dosdevices", L"\\DosDevices\\C:" K, 0x40, 0); try("global", L"\\GLOBAL??\\C:" K, 0x40, 0); try("systemroot", L"\\SystemRoot\\System32\\kernel32.dll", 0x40, 0);
    swprintf(p, 600, L"\\??\\GLOBALROOT%ls" K, dev); try("globalroot", p, 0x40, 0); swprintf(p, 600, L"\\??\\GLOBALROOT\\??\\C:" K); try("globalroot_dos", p, 0x40, 0);
    swprintf(p, 600, L"\\\\?\\GLOBALROOT%ls" K, dev); f = CreateFileW(p, 0, 7, NULL, OPEN_EXISTING, 0, NULL); FILE_ID_INFO x = { 0 }; if (f != INVALID_HANDLE_VALUE) GetFileInformationByHandleEx(f, FileIdInfo, &x, sizeof(x)); say("win32_globalroot", "%d same=%d", f != INVALID_HANDLE_VALUE, !memcmp(&x, &want, sizeof(x)));
    say("win32_attributes", "%d", GetFileAttributesW(p) != INVALID_FILE_ATTRIBUTES); return 0;
}
