/* SPDX-License-Identifier: MIT
 * 依据 CreateFileW、File Streams、FindFirstFileExW、FSCTL_SET_SPARSE 和 SetFileInformationByHandle。
 * 短名是否启用、带点的通配、稀疏范围和流的寿命问真 Windows。只在自己新建的临时目录做。
 * 库：无。每行 Files/题名、制表符、答案。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winioctl.h>
#include <winternl.h>
#include <stdio.h>
#include <wchar.h>

#define BAD INVALID_HANDLE_VALUE
#define ERR(ok) ((ok) ? 0ul : GetLastError())
static HANDLE opened(const WCHAR *name, DWORD access, DWORD creation, DWORD attr)
{
    return CreateFileW(name, access, 7, NULL, creation, attr, NULL);
}
static DWORD attempt(const WCHAR *name, DWORD creation, DWORD attr)
{
    HANDLE h = opened(name, GENERIC_WRITE, creation, attr);
    if (h == BAD) return GetLastError();
    CloseHandle(h);
    return 0;
}
static BOOL put(const WCHAR *name, DWORD creation)
{
    HANDLE h = opened(name, GENERIC_WRITE, creation, 0);
    DWORD n = 0;
    if (h == BAD) return FALSE;
    BOOL ok = WriteFile(h, "abc", 3, &n, NULL);
    DWORD e = ok ? ERROR_WRITE_FAULT : GetLastError();
    CloseHandle(h);
    if (ok && n == 3) return TRUE;
    DeleteFileW(name);
    SetLastError(e);
    return FALSE;
}
static long size(const WCHAR *name)
{
    HANDLE h = opened(name, GENERIC_READ, OPEN_EXISTING, 0);
    if (h == BAD) return -(long)GetLastError();
    long bytes = GetFileSize(h, NULL);
    CloseHandle(h);
    return bytes;
}

static void attrs(void)
{
    DWORD given[] = {0, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, 6};
    for (DWORD a = 1; a <= 6; a++) for (int i = 0; i < 5; i++) {
        if (!put(L"doc", CREATE_NEW) || !SetFileAttributesW(L"doc", a)) { puts("Files/attrs\tsetup"); return; }
        DWORD e = attempt(L"doc", CREATE_ALWAYS, given[i]);
        printf("Files/attrs_%lx_%lx\te=%lu len=%ld attr=%lx\n", a, given[i], e, size(L"doc"), GetFileAttributesW(L"doc"));
        SetFileAttributesW(L"doc", FILE_ATTRIBUTE_NORMAL);
        DeleteFileW(L"doc");
    }
}

static void streams(void)
{
    if (!put(L"base", CREATE_NEW)) return;
    printf("Files/default\t%ld %ld\n", size(L"base::$DATA"), size(L"base::$data"));
    BOOL made = put(L"base:notes", CREATE_NEW);
    DWORD e = ERR(made);
    printf("Files/named\te=%lu base=%ld type=%ld\n", e, size(L"base"), size(L"base:NOTES:$DATA"));
    WIN32_FIND_STREAM_DATA data;
    HANDLE f = FindFirstStreamW(L"base", FindStreamInfoStandard, &data, 0);
    if (f == BAD) printf("Files/streams\te=%lu\n", GetLastError());
    else {
        printf("Files/streams\t");
        do { printf(" %ls=%lld", data.cStreamName, data.StreamSize.QuadPart); } while (FindNextStreamW(f, &data));
        printf(" end=%lu\n", GetLastError());
        FindClose(f);
    }
    DWORD moved = ERR(MoveFileW(L"base", L"BASE"));
    printf("Files/case\te=%lu base=%ld notes=%ld\n", moved, size(L"BASE"), size(L"BASE:notes"));
    if (made) {
        e = ERR(DeleteFileW(L"base:notes"));
        printf("Files/remove_stream\te=%lu base=%ld\n", e, size(L"base"));
    }
    DeleteFileW(moved ? L"base" : L"BASE");
}

static void sparse(void)
{
    HANDLE h = opened(L"extent", GENERIC_READ | GENERIC_WRITE, CREATE_NEW, 0);
    if (h == BAD) return;
    DWORD n = 0, e = ERR(DeviceIoControl(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL));
    printf("Files/sparse\te=%lu attr=%lx\n", e, GetFileAttributesW(L"extent"));
    if (!e && SetFilePointer(h, 262144, NULL, FILE_BEGIN) == 262144 && WriteFile(h, "x", 1, &n, NULL)) {
        FILE_ALLOCATED_RANGE_BUFFER in = {0}, out[8] = {0};
        in.Length.QuadPart = 262145;
        e = ERR(DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, out, sizeof out, &n, NULL));
        printf("Files/ranges\te=%lu n=%lu", e, n);
        if (!e) for (DWORD i = 0; i < n / sizeof out[0] && i < 8; i++)
            printf(" %lld+%lld", out[i].FileOffset.QuadPart, out[i].Length.QuadPart);
        printf("\n");
    }
    CloseHandle(h);
    DeleteFileW(L"extent");
}

static void masks(void)
{
    const WCHAR *names[] = {L"a", L"a.txt", L"ab.txt", L"a.b.txt", L"a.b", L".a", L"another long name.txt"};
    const WCHAR *patterns[] = {L"*.*", L"*.", L"a.*", L"a?.txt", L"a??.txt", L"*.txt", L"*.?", L"a*.", L"ANOTHE~?.TXT"};
    for (int i = 0; i < 7; i++) if (!put(names[i], CREATE_NEW)) printf("Files/setup_%d\te=%lu\n", i, GetLastError());
    WCHAR shortname[300];
    DWORD len = GetShortPathNameW(names[6], shortname, 300);
    printf("Files/short\t%ls\n", len && len < 300 ? shortname : L"-");
    for (int k = 0; k < 2; k++) for (int i = 0; i < 9; i++) {
        WIN32_FIND_DATAW data;
        HANDLE h = FindFirstFileExW(patterns[i], k ? FindExInfoBasic : FindExInfoStandard, &data, FindExSearchNameMatch, NULL, 0);
        DWORD bits = 0, alt = 0;
        if (h != BAD) do {
            for (int j = 0; j < 7; j++) if (!lstrcmpiW(names[j], data.cFileName)) {
                bits |= 1u << j;
                if (*data.cAlternateFileName) alt |= 1u << j;
            }
        } while (FindNextFileW(h, &data));
        DWORD end = GetLastError();
        printf("Files/mask_%d_%d\t%lx alt=%lx end=%lu\n", k, i, bits, alt, end);
        if (h != BAD) FindClose(h);
    }
    for (int i = 0; i < 7; i++) DeleteFileW(names[i]);
}

static void long_path(void)
{
    WCHAR path[1024] = L"\\\\?\\";
    DWORD len = GetCurrentDirectoryW(400, path + 4);
    if (!len || len >= 400 || path[5] != L':') return;
    int depth = 0;
    while (wcslen(path) < 340) {
        wcscat(path, L"\\abcdefghijklmnopqrstuvwxyz012345");
        if (!CreateDirectoryW(path, NULL)) {
            printf("Files/deep_dir\t%d e=%lu\n", depth, GetLastError());
            *wcsrchr(path, L'\\') = 0;
            break;
        }
        depth++;
    }
    if (wcslen(path) >= 340) {
        wcscat(path, L"\\file.txt");
        DWORD e = ERR(put(path, CREATE_NEW));
        printf("Files/deep\te=%lu extended=%ld plain=%ld\n", e, size(path), size(path + 4));
        if (!e) DeleteFileW(path);
        *wcsrchr(path, L'\\') = 0;
    }
    while (depth-- > 0) {
        RemoveDirectoryW(path);
        *wcsrchr(path, L'\\') = 0;
    }
}

/* fclasses.c 只问过目录类的 0～9 和 4096。再问短缓冲的分界、编号位置和两个编号是否相同。
 * 比对自己的文件号，不打真编号和目录名。 */
static void directory(void)
{
    typedef NTSTATUS (NTAPI *List)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, ULONG, ULONG, BOOLEAN, UNICODE_STRING *, BOOLEAN);
    List list = (List)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryDirectoryFile");
    HANDLE d = opened(L".", GENERIC_READ, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
    HANDLE f = opened(L"item", GENERIC_READ, CREATE_NEW, 0);
    BY_HANDLE_FILE_INFORMATION id;
    if (list && d != BAD && f != BAD && GetFileInformationByHandle(f, &id)) {
        ULONG classes[] = {29, 32, 33, 50, 78, 79, 80, 81};
        ULONGLONG expected = ((ULONGLONG)id.nFileIndexHigh << 32) | id.nFileIndexLow;
        UNICODE_STRING name = {8, 10, L"item"};
        for (int i = 0; i < 8; i++) {
            ULONGLONG buf[32];
            IO_STATUS_BLOCK io;
            NTSTATUS last = 0;
            printf("Files/list_%lu\t", classes[i]);
            for (ULONG n = 0; n <= sizeof buf; n++) {
                memset(buf, 0xa5, sizeof buf);
                io.Information = 0x5555;
                NTSTATUS s = list(d, NULL, NULL, NULL, &io, buf, n, classes[i], TRUE, &name, TRUE);
                if (!n || s != last) printf(" %lu:%08lx/%lx", n, (ULONG)s, (ULONG)io.Information);
                last = s;
                if (!s) {
                    printf(" id64=%d id72=%d id80=%d", buf[8] == expected, buf[9] == expected, buf[10] == expected);
                    break;
                }
            }
            printf("\n");
        }
    }
    if (d != BAD) CloseHandle(d);
    if (f != BAD) { CloseHandle(f); DeleteFileW(L"item"); }
}

static void settings(void)
{
    HANDLE h = opened(L"settings", GENERIC_READ | GENERIC_WRITE | DELETE, CREATE_NEW, 0);
    if (h == BAD) return;
    FILE_IO_PRIORITY_HINT_INFO hint = {IoPriorityHintLow};
    DWORD e = ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, &hint, sizeof hint));
    hint.PriorityHint = IoPriorityHintNormal;
    DWORD q = ERR(GetFileInformationByHandleEx(h, FileIoPriorityHintInfo, &hint, sizeof hint));
    printf("Files/priority\tset=%lu get=%lu hint=%d\n", e, q, (int)hint.PriorityHint);
    FILE_END_OF_FILE_INFO eof = {0};
    eof.EndOfFile.QuadPart = 64;
    e = ERR(SetFileInformationByHandle(h, FileEndOfFileInfo, &eof, sizeof eof));
    FILE_ALLOCATION_INFO alloc = {0};
    alloc.AllocationSize.QuadPart = 8;
    q = ERR(SetFileInformationByHandle(h, FileAllocationInfo, &alloc, sizeof alloc));
    printf("Files/allocation\teof=%lu set=%lu len=%lu\n", e, q, GetFileSize(h, NULL));
    CloseHandle(h);
    DeleteFileW(L"settings");
}

int main(void)
{
    WCHAR tmp[MAX_PATH], root[MAX_PATH + 48];
    DWORD n = GetTempPathW(MAX_PATH, tmp);
    if (!n || n >= MAX_PATH) return 1;
    swprintf(root, MAX_PATH + 48, L"%lsfilesedges-%lu", tmp, GetCurrentProcessId());
    if (!CreateDirectoryW(root, NULL) || !SetCurrentDirectoryW(root)) return 2;
    attrs();
    streams();
    sparse();
    masks();
    long_path();
    settings();
    directory();
    if (!SetCurrentDirectoryW(tmp)) return 3;
    printf("Files/clean\t%lu\n", ERR(RemoveDirectoryW(root)));
    return 0;
}
