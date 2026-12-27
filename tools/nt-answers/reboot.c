// SPDX-License-Identifier: MIT
// 正用着的文件登记成「重启以后再换」（文档「MoveFileExW」的 MOVEFILE_DELAY_UNTIL_REBOOT）：各种参数答什么、单子上写成什么样，
// 要重启的几个函数没有特权时答什么。CI 的机器重启不了，重启以后的样子问不到。
// 真 Windows 是 CI 上的 Windows Server 2025，C: 是 NTFS。一行一种，开头把单子上原来的拿掉，结尾放回去。
//   gcc -O1 -static -municode -o reboot.exe reboot.c -ladvapi32 -luser32
#ifndef UNICODE
#define UNICODE
#define _UNICODE
#endif
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <wchar.h>

#define MANAGER L"SYSTEM\\CurrentControlSet\\Control\\Session Manager"
#define LIST L"PendingFileRenameOperations"
#define LIST2 L"PendingFileRenameOperations2"
#define ROOT L"C:\\Users\\Public\\nienie-reboot"
#define LATER MOVEFILE_DELAY_UNTIL_REBOOT

static HKEY manager;

static void say(const wchar_t *format, ...)
{
    static wchar_t text[9000];
    static char out[27000];
    va_list list;
    va_start(list, format);
    vswprintf(text, 9000, format, list);
    va_end(list);
    WideCharToMultiByte(CP_UTF8, 0, text, -1, out, sizeof out, NULL, NULL);
    fputs(out, stdout);
    fflush(stdout);
}

/// 上一张单子的名字前面多写的记号，和它连记号一共多长
static wchar_t marks[100];
static DWORD whole;

/// 单子现在的样子：空字符写成 |，太长的只说多长。名字最前面的「*1」「*2」（文档没写，找得到、找不到的）收进 marks，另印一行：
/// 底座借来的 kernelbase 不写，做单子的时候两种都认
static void show(const wchar_t *name)
{
    static wchar_t data[70000];
    DWORD size = sizeof data, type = 0, i;
    marks[0] = 0;
    whole = 0;
    LSTATUS code = RegQueryValueExW(manager, name, NULL, &type, (BYTE *)data, &size);
    if (code == ERROR_FILE_NOT_FOUND) { say(L" 没有单子"); return; }
    if (code) { say(L" 读单子 %ld", code); return; }
    whole = size;
    say(L" 第 %lu 类", type);
    if (size > 2000) { say(L" %lu 字节", size); return; }
    size /= 2;
    for (DWORD from = i = 0, count = 0; from <= size; from++) {
        if (from + 1 < size && data[from] == '*' && (data[from + 1] == '1' || data[from + 1] == '2')) { marks[count++] = data[++from]; marks[count] = 0; continue; }
        if (from == size) size = i, from = size + 1; else data[i++] = data[from];
    }
    for (i = 0; i < size; i++) if (!data[i]) data[i] = '|';
    data[size] = 0;
    say(L"「%ls」", data);
}
static void clear(void)
{
    RegDeleteValueW(manager, LIST);
    RegDeleteValueW(manager, LIST2);
}
static void put(const wchar_t *path)
{
    DWORD written;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) { say(L"（建不了 %ls：%lu）", path, GetLastError()); return; }
    WriteFile(file, "old", 3, &written, NULL);
    CloseHandle(file);
}
static BOOL there(const wchar_t *path) { return GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES; }

/// 叫一次，打出答什么、单子变成什么样
static void later(const wchar_t *what, const wchar_t *from, const wchar_t *to, DWORD flags)
{
    BOOL ok;
    clear();
    SetLastError(0xBEEF);
    ok = MoveFileExW(from, to, flags);
    say(L"%ls：%d %lu，", what, ok, ok ? 0 : GetLastError());
    show(LIST);
    say(L"\n");
    if (whole) say(L"%ls，记号「%ls」，%lu 字节\n", what, marks, whole);
}

int wmain(void)
{
    static BYTE kept[200000];
    static wchar_t big[60000];
    DWORD kept_size = sizeof kept, kept_type = 0;
    LSTATUS had;
    HANDLE held;
    TOKEN_PRIVILEGES off = { 1 };
    HANDLE token;
    size_t i;
    wchar_t text[400];

    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, MANAGER, 0, KEY_ALL_ACCESS, &manager)) { say(L"开不了键 %lu\n", GetLastError()); return 1; }
    had = RegQueryValueExW(manager, LIST, NULL, &kept_type, kept, &kept_size);
    CreateDirectoryW(ROOT, NULL);
    SetCurrentDirectoryW(ROOT);
    put(L"a.txt"); put(L"b.txt"); put(L"只读 é.txt");
    SetFileAttributesW(L"只读 é.txt", FILE_ATTRIBUTE_READONLY);
    CreateDirectoryW(L"空的", NULL);
    CreateDirectoryW(L"满的", NULL);
    put(L"满的\\里面.txt");

    later(L"删", ROOT L"\\a.txt", NULL, LATER);
    later(L"改名", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER);
    later(L"改名，准盖掉", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER | MOVEFILE_REPLACE_EXISTING);
    later(L"改名，目标已经有了，没说准盖掉", ROOT L"\\a.txt", ROOT L"\\b.txt", LATER);
    later(L"改名，目标已经有了，准盖掉", ROOT L"\\a.txt", ROOT L"\\b.txt", LATER | MOVEFILE_REPLACE_EXISTING);
    later(L"只写名字", L"a.txt", L"b.txt", LATER | MOVEFILE_REPLACE_EXISTING);
    later(L"斜杠、点点", L"C:/Users/Public/./nienie-reboot/满的/../a.txt", NULL, LATER);
    later(L"大小写照写的", L"c:\\USERS\\public\\NIENIE-reboot\\A.TXT", NULL, LATER);
    later(L"没有的", ROOT L"\\没有.txt", NULL, LATER);
    later(L"没有的改名", ROOT L"\\没有.txt", ROOT L"\\new.txt", LATER);
    later(L"没有的文件夹", ROOT L"\\没有\\a.txt", NULL, LATER);
    later(L"目标的文件夹没有", ROOT L"\\a.txt", ROOT L"\\没有\\a.txt", LATER);
    later(L"只读的", ROOT L"\\只读 é.txt", NULL, LATER);
    later(L"空文件夹", ROOT L"\\空的", NULL, LATER);
    later(L"满文件夹", ROOT L"\\满的", NULL, LATER);
    later(L"文件夹，带反斜杠结尾", ROOT L"\\空的\\", NULL, LATER);
    later(L"文件夹改名", ROOT L"\\满的", ROOT L"\\搬了", LATER);
    later(L"文件夹改名，准盖掉", ROOT L"\\满的", ROOT L"\\搬了", LATER | MOVEFILE_REPLACE_EXISTING);
    later(L"文件，带反斜杠结尾", ROOT L"\\a.txt\\", NULL, LATER);
    later(L"通配符", ROOT L"\\*.txt", NULL, LATER);
    later(L"长名字的写法", L"\\\\?\\" ROOT L"\\a.txt", L"\\\\?\\" ROOT L"\\new.txt", LATER);
    later(L"设备的写法", L"\\\\.\\" ROOT L"\\a.txt", NULL, LATER);
    later(L"别的盘", ROOT L"\\a.txt", L"Q:\\a.txt", LATER);
    later(L"别的盘上的", L"Q:\\a.txt", ROOT L"\\a.txt", LATER);
    later(L"网络上的目标", ROOT L"\\a.txt", L"\\\\nienie\\share\\a.txt", LATER);
    later(L"目标名字里有不许用的字", ROOT L"\\a.txt", ROOT L"\\a?.txt", LATER);
    later(L"目标是空串", ROOT L"\\a.txt", L"", LATER);
    later(L"来源是空串", L"", NULL, LATER);
    later(L"名字最后有空格和点", ROOT L"\\a.txt. .", NULL, LATER);
    later(L"带数据流的", ROOT L"\\a.txt:s", NULL, LATER);
    later(L"和自己一样", ROOT L"\\a.txt", ROOT L"\\a.txt", LATER);
    later(L"加 COPY_ALLOWED", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER | MOVEFILE_COPY_ALLOWED);
    later(L"删，加 COPY_ALLOWED", ROOT L"\\a.txt", NULL, LATER | MOVEFILE_COPY_ALLOWED);
    later(L"删，加 REPLACE_EXISTING", ROOT L"\\a.txt", NULL, LATER | MOVEFILE_REPLACE_EXISTING);
    later(L"加 WRITE_THROUGH", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER | MOVEFILE_WRITE_THROUGH);
    later(L"加 CREATE_HARDLINK", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER | MOVEFILE_CREATE_HARDLINK);
    later(L"加 FAIL_IF_NOT_TRACKABLE", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER | MOVEFILE_FAIL_IF_NOT_TRACKABLE);
    later(L"加没有的位 0x40", ROOT L"\\a.txt", ROOT L"\\new.txt", LATER | 0x40);

    held = CreateFileW(L"a.txt", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    later(L"有人独占着", ROOT L"\\a.txt", NULL, LATER);
    CloseHandle(held);
    held = CreateFileW(L"b.txt", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    later(L"目标有人独占着", ROOT L"\\a.txt", ROOT L"\\b.txt", LATER | MOVEFILE_REPLACE_EXISTING);
    CloseHandle(held);
    say(L"登记完文件都没动：%d %d %d\n", there(L"a.txt"), there(L"b.txt"), there(L"new.txt"));

    // 接在原来的后面，一样的不并
    clear();
    MoveFileExW(ROOT L"\\a.txt", NULL, LATER);
    MoveFileExW(ROOT L"\\a.txt", ROOT L"\\b.txt", LATER | MOVEFILE_REPLACE_EXISTING);
    MoveFileExW(ROOT L"\\a.txt", NULL, LATER);
    MoveFileExW(ROOT L"\\a.txt", NULL, LATER);
    say(L"接着登记四回，"); show(LIST); say(L"\n");
    // 32 位、64 位、W 和 A 的都进同一张
    clear();
    say(L"MoveFileExA：%d，", MoveFileExA("C:\\Users\\Public\\nienie-reboot\\a.txt", NULL, LATER)); show(LIST); say(L"\n");
    // 单子原来就不像样
#define BROKEN(what, type, data, size) do { \
        BOOL ok; \
        clear(); \
        RegSetValueExW(manager, LIST, 0, type, (const BYTE *)(data), size); \
        SetLastError(0xBEEF); \
        ok = MoveFileExW(ROOT L"\\a.txt", NULL, LATER); \
        say(L"%ls：%d %lu，", what, ok, ok ? 0 : GetLastError()); show(LIST); say(L"\n"); \
    } while (0)
    BROKEN(L"原来是空的", REG_MULTI_SZ, L"", 0);
    BROKEN(L"原来只有一个空字符", REG_MULTI_SZ, L"", 2);
    BROKEN(L"原来两个空字符", REG_MULTI_SZ, L"\0", 4);
    BROKEN(L"原来少最后一个空字符", REG_MULTI_SZ, L"\\??\\C:\\x\0", 20);
    BROKEN(L"原来只有一截，没有空字符", REG_MULTI_SZ, L"\\??\\C:\\x", 16);
    BROKEN(L"原来是一个字符串", REG_SZ, L"\\??\\C:\\x", 18);
    BROKEN(L"原来是二进制", REG_BINARY, "abcd", 4);
    // 很长的单子
    for (i = 0; i + 20 < 34000; i += 20) wcscpy(big + i, L"\\??\\C:\\nienie\\none"), big[i + 18] = 0, big[i + 19] = 0;
    BROKEN(L"原来就有 68 KB", REG_MULTI_SZ, big, (DWORD)(i * 2 + 2));
    say(L"第二张，"); show(LIST2); say(L"\n");

    // 系统文件夹：32 位程序说的 System32 写成哪个
    GetSystemDirectoryW(text, 300);
    wcscat(text, L"\\kernel32.dll");
    later(L"System32 里的", text, NULL, LATER);
    // 写进去以后读得到值，也列得到键的名字
    clear();

    // 没开特权的要重启、要注销（开了特权真会重启，只问没开的）
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token)) {
        LookupPrivilegeValueW(NULL, SE_SHUTDOWN_NAME, &off.Privileges[0].Luid);
        off.Privileges[0].Attributes = 0;
        AdjustTokenPrivileges(token, FALSE, &off, 0, NULL, NULL);
        CloseHandle(token);
    }
#define ASK(what, call) do { SetLastError(0); { long long r = (long long)(call); say(L"%ls：%lld %lu\n", what, r, GetLastError()); } } while (0)
    ASK(L"没特权 ExitWindowsEx 重启", ExitWindowsEx(EWX_REBOOT, 0));
    ASK(L"没特权 ExitWindowsEx 关机", ExitWindowsEx(EWX_SHUTDOWN, 0));
    ASK(L"没特权 ExitWindowsEx 断电", ExitWindowsEx(EWX_POWEROFF, 0));
    ASK(L"没特权 ExitWindowsEx 重启，强来", ExitWindowsEx(EWX_REBOOT | EWX_FORCE, 0));
    ASK(L"没特权 ExitWindowsEx 重启并开回来", ExitWindowsEx(EWX_REBOOT | EWX_RESTARTAPPS, 0)); // 别漏了 EWX_REBOOT：0 是注销，不要特权，真会注销
    ASK(L"没特权 InitiateSystemShutdownExW", InitiateSystemShutdownExW(NULL, NULL, 600, FALSE, TRUE, 0));
    ASK(L"没特权 InitiateShutdownW", InitiateShutdownW(NULL, NULL, 600, SHUTDOWN_RESTART, 0));
    ASK(L"没特权 AbortSystemShutdownW", AbortSystemShutdownW(NULL));

    if (!had) RegSetValueExW(manager, LIST, 0, kept_type, kept, kept_size);
    else clear();
    SetFileAttributesW(L"只读 é.txt", FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(L"只读 é.txt"); DeleteFileW(L"a.txt"); DeleteFileW(L"b.txt"); DeleteFileW(L"满的\\里面.txt");
    RemoveDirectoryW(L"满的"); RemoveDirectoryW(L"空的");
    SetCurrentDirectoryW(L"C:\\");
    RemoveDirectoryW(ROOT);
    return 0;
}
