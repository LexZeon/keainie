/* SPDX-License-Identifier: MIT
 * 没有的盘符、指着文件夹的盘符、`\??\` 下面没有的名字各答什么；`..` 往上爬到哪为止；程序开着的时候别的进程加、撤盘符看不看得见。
 * 文档「GetDriveTypeW」「QueryDosDeviceW」「DefineDosDeviceW」「GetVolumeInformationW」「Naming Files, Paths, and Namespaces」。
 * 找一个没人用的盘符来问，打出来都写成 Q:。
 * 真 Windows 上加、撤盘符的是另一个进程（DefineDosDevice，和 subst 一样）；在底座上是 Mac 这边改环境的 dosdevices（drives.sh）：
 * 第一个参数写 mac 时，要改的时候在 C:\drives 里放一个 add 或 remove，等 Mac 这边改好了把它删掉。
 * 指着没有的盘的符号链接也由 Mac 那边放（link），指的是没给盘符的 Mac 文件夹。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef struct { USHORT Length, MaximumLength; PWSTR Buffer; } US;
typedef struct { ULONG Length; HANDLE Root; US *Name; ULONG Attributes; void *Sd, *Qos; } OA;
typedef LONG (WINAPI *open_fn)(HANDLE *, ACCESS_MASK, OA *, void *, ULONG, ULONG);
typedef LONG (WINAPI *attr_fn)(OA *, void *);
static open_fn nt_open; static attr_fn nt_attr;
static WCHAR letter;
static void say_text(const WCHAR *t, const WCHAR *folder)
{
    const WCHAR *f = folder ? wcsstr(t, folder) : NULL;
    for (; *t; t++) {
        if (t == f) { printf("<folder>"); t += lstrlenW(folder) - 1; continue; }
        if (*t == letter && t[1] == ':') { printf("Q"); continue; }
        printf("%c", *t < 128 ? (char)*t : '?');
    }
}
static WCHAR *with(const WCHAR *t) /* 把 Q: 换成真用的盘符 */
{
    static WCHAR b[4][600]; static int n; WCHAR *o = b[n++ % 4]; lstrcpyW(o, t);
    for (WCHAR *p = o; *p; p++) if (*p == 'Q' && p[1] == ':') *p = letter;
    return o;
}
static void nt(const char *id, const WCHAR *path)
{
    US u; OA o = {0}; HANDLE h = NULL; ULONG_PTR io[2] = {0}; char basic[64]; LONG a, b;
    path = with(path); u.Buffer = (PWSTR)path; u.Length = lstrlenW(path) * 2; u.MaximumLength = u.Length + 2;
    o.Length = sizeof o; o.Name = &u; o.Attributes = 0x40;
    a = nt_open(&h, 0x100080, &o, io, 7, 0x20); if (a >= 0) CloseHandle(h);
    b = nt_attr(&o, basic);
    printf("Drives/nt_%s\topen=%08lX attributes=%08lX\n", id, (unsigned long)a, (unsigned long)b);
}
static void win(const char *id, const WCHAR *path)
{
    HANDLE h; DWORD e, a, ae; path = with(path);
    SetLastError(0); h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); e = GetLastError();
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    SetLastError(0); a = GetFileAttributesW(path); ae = GetLastError();
    printf("Drives/win_%s\topen=%d err=%lu attributes=%s err=%lu\n", id, h != INVALID_HANDLE_VALUE, h != INVALID_HANDLE_VALUE ? 0 : e, a == ~0u ? "none" : a & 0x10 ? "folder" : "file", a == ~0u ? ae : 0);
}
static void about(const char *id, const WCHAR *folder)
{
    WCHAR root[8], bare[4], text[600], label[64], fs[64]; DWORD e, n, serial = 0, most = 0, flags = 0, cserial = 0; BOOL ok; ULARGE_INTEGER a, b, c;
    lstrcpyW(root, with(L"Q:\\")); lstrcpyW(bare, with(L"Q:"));
    printf("Drives/%s_type\t%u bare=%u mask=%d\n", id, GetDriveTypeW(root), GetDriveTypeW(bare), (int)(GetLogicalDrives() >> (letter - 'A')) & 1);
    SetLastError(0); n = QueryDosDeviceW(bare, text, 600); e = GetLastError();
    printf("Drives/%s_dos\tn=%d err=%lu to=", id, n != 0, n ? 0 : e); if (n) say_text(text, folder); printf("\n");
    SetLastError(0); label[0] = fs[0] = 0; ok = GetVolumeInformationW(root, label, 64, &serial, &most, &flags, fs, 64); e = GetLastError();
    GetVolumeInformationW(L"C:\\", NULL, 0, &cserial, NULL, NULL, NULL, 0);
    printf("Drives/%s_volume\tok=%d err=%lu label=%d most=%lu fs=%ls same_as_c=%d\n", id, ok, ok ? 0 : e, lstrlenW(label), most, fs, ok && serial == cserial);
    SetLastError(0); ok = GetDiskFreeSpaceExW(root, &a, &b, &c); e = GetLastError(); printf("Drives/%s_space\tok=%d err=%lu\n", id, ok, ok ? 0 : e);
    SetLastError(0); ok = SetCurrentDirectoryW(root); e = GetLastError(); printf("Drives/%s_cd\tok=%d err=%lu\n", id, ok, ok ? 0 : e);
    if (ok) { GetCurrentDirectoryW(600, text); printf("Drives/%s_cwd\t", id); say_text(text, folder); printf("\n"); SetCurrentDirectoryW(L"C:\\"); }
}
/* 请 Mac 那边做一件事，等它做好。不成答 1 */
static DWORD ask_mac(const char *what)
{
    char ask[64]; int i;
    snprintf(ask, sizeof ask, "C:\\drives\\%s", what); CreateDirectoryA("C:\\drives", NULL);
    CloseHandle(CreateFileA(ask, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    for (i = 0; i < 2000 && GetFileAttributesA(ask) != INVALID_FILE_ATTRIBUTES; i++) Sleep(5);
    return i == 2000;
}
int main(int argc, char **argv)
{
    HMODULE m = GetModuleHandleW(L"ntdll.dll"); WCHAR folder[MAX_PATH], full[600], path[MAX_PATH]; DWORD mask = GetLogicalDrives(), n; HANDLE h; int i;
    setvbuf(stdout, NULL, _IONBF, 0);
    nt_open = (open_fn)(void *)GetProcAddress(m, "NtOpenFile"); nt_attr = (attr_fn)(void *)GetProcAddress(m, "NtQueryAttributesFile");
    BOOL mac = argc > 1 && !strcmp(argv[1], "mac");
    if (argc > 2) { /* 孩子：照命令行里的盘符加、撤 */
        letter = (WCHAR)argv[2][0]; GetTempPathW(MAX_PATH, folder); lstrcatW(folder, L"keainie-drives");
        return !DefineDosDeviceW(argv[1][0] == '-' ? DDD_REMOVE_DEFINITION : 0, with(L"Q:"), argv[1][0] == '-' ? NULL : folder);
    }
    for (letter = 'Q'; mask >> (letter - 'A') & 1; letter--) {}
    GetTempPathW(MAX_PATH, folder); GetLongPathNameW(folder, folder, MAX_PATH); lstrcatW(folder, L"keainie-drives"); CreateDirectoryW(folder, NULL);
    lstrcpyW(path, folder); lstrcatW(path, L"\\a"); CreateDirectoryW(path, NULL);
    about("missing", folder);
    win("missing_root", L"Q:\\"); win("missing_file", L"Q:\\Users"); win("missing_long", L"\\\\?\\Q:\\Users"); win("missing_dot", L"\\\\.\\Q:\\Users");
    nt("missing_root", L"\\??\\Q:\\"); nt("missing_file", L"\\??\\Q:\\Users"); nt("missing_bare", L"\\??\\Q:");
    nt("no_such_name", L"\\??\\unix\\Users"); nt("no_such_name_root", L"\\??\\unix\\"); nt("no_such_name_bare", L"\\??\\unix"); nt("slash", L"\\??\\/Users");
    nt("slash_unix", L"\\??\\unix/Users"); nt("no_such_dos", L"\\DosDevices\\unix\\Users"); nt("no_such_volume", L"\\Device\\HarddiskVolume77\\Users");
    win("unix_long", L"\\\\?\\unix\\Users"); win("unix_dot", L"\\\\.\\unix\\Users"); win("unix_question", L"\\??\\unix\\Users"); win("unix_long_slash", L"\\\\?\\unix/Users");
    win("no_such_volume", L"\\\\?\\GLOBALROOT\\Device\\HarddiskVolume77\\Users"); win("no_such_global", L"\\\\?\\GLOBALROOT\\??\\unix\\Users");
    /* 往上爬 */
    n = GetFullPathNameW(L"C:\\Windows\\..\\..\\..\\..\\Users", 600, full, NULL); printf("Drives/climb_full\tn=%lu %ls\n", n, full);
    win("climb", L"C:\\Windows\\..\\..\\..\\..\\Users"); win("climb_long", L"\\\\?\\C:\\Windows\\..\\..\\Users"); nt("climb", L"\\??\\C:\\Windows\\..\\..\\Users");
    SetCurrentDirectoryW(L"C:\\Windows"); win("climb_relative", L"..\\..\\..\\..\\Users"); SetCurrentDirectoryW(L"C:\\");
    /* 符号链接指着没有的盘 */
    {
        WCHAR link[MAX_PATH], in[MAX_PATH]; int d;
        if (mac) ask_mac("link");
        for (d = 0; d < 2; d++) {
            BOOL made; char id[40];
            lstrcpyW(link, folder); lstrcatW(link, d ? L"\\ld" : L"\\lf"); lstrcpyW(in, link); lstrcatW(in, L"\\x");
            SetLastError(0); made = mac || CreateSymbolicLinkW(link, with(L"Q:\\there"), d | 2); printf("Drives/link%d_made\t%d err=%lu\n", d, made, made ? 0 : GetLastError());
            snprintf(id, sizeof id, "link%d", d); win(id, link); snprintf(id, sizeof id, "link%d_inside", d); win(id, in);
            SetLastError(0); h = CreateFileW(link, GENERIC_WRITE, 7, NULL, OPEN_ALWAYS, 0, NULL); printf("Drives/link%d_always\topen=%d err=%lu\n", d, h != INVALID_HANDLE_VALUE, h != INVALID_HANDLE_VALUE ? 0 : GetLastError()); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
            if (d) RemoveDirectoryW(link); else DeleteFileW(link);
        }
    }
    /* 另一个进程加上、撤掉，这个一直开着 */
    for (i = 0; i < 2; i++) {
        char line[700], me[MAX_PATH]; STARTUPINFOA si; PROCESS_INFORMATION pi; DWORD code = 99;
        memset(&si, 0, sizeof si); si.cb = sizeof si;
        if (mac) {
            code = ask_mac(i ? "remove" : "add"); goto changed;
        }
        GetModuleFileNameA(NULL, me, MAX_PATH); snprintf(line, sizeof line, "\"%s\" %s %c", me, i ? "-" : "+", (char)letter);
        if (CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { WaitForSingleObject(pi.hProcess, INFINITE); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
    changed:
        printf("Drives/%s\t%lu\n", i ? "removed_code" : "added_code", code);
        about(i ? "removed" : "added", folder);
        win(i ? "removed_inside" : "added_inside", L"Q:\\a"); win(i ? "removed_climb" : "added_climb", L"Q:\\..\\..\\a");
        if (!i) {
            h = CreateFileW(with(L"Q:\\a"), GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
            n = GetFinalPathNameByHandleW(h, full, 600, 0); printf("Drives/added_final\tn=%d ", n != 0); say_text(full, folder); printf("\n"); CloseHandle(h);
        }
    }
    RemoveDirectoryW(path); RemoveDirectoryW(folder);
    return 0;
}
