/* SPDX-License-Identifier: MIT
 * [MS-FSCC] FileNormalizedNameInformation。fclasses.c 问过第 48 类的长度，补问名字、权限和改名。
 * 只在新建的临时目录做，不打临时路径。库：无。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <wchar.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
static Query query;
static const WCHAR original[] = L"Draft \x6587\x7a3f.txt";
static const WCHAR other[] = L"Second.txt";
static const WCHAR moved[] = L"Saved.txt";
static const WCHAR folder[] = L"Keainie-normalized";
static const WCHAR *suffix = L"\\Keainie-normalized\\";

/* 既查卷内路径，又只对照自己建的末两段。真机的临时目录可能用了短名。 */
static int check(const char *id, HANDLE file, const WCHAR *leaf)
{
    union { ULONGLONG align; struct { ULONG bytes; WCHAR name[1024]; } data; } out;
    IO_STATUS_BLOCK io;
    if (file == INVALID_HANDLE_VALUE) {
        printf("Norm/%s\topen=%lu\n", id, GetLastError());
        return 0;
    }
    memset(&out, 0xa5, sizeof out);
    memset(&io, 0xa5, sizeof io);
    NTSTATUS status = query(file, &io, &out, sizeof out.data, 48);
    size_t n = out.data.bytes / 2, a = wcslen(suffix), b = wcslen(leaf);
    int layout = !status && !io.Status && !(out.data.bytes % 2) && n < 1024 &&
                 io.Information == 4 + 2 * n && out.data.name[n] == 0xa5a5;
    int path = layout && n >= a + b && out.data.name[0] == L'\\' && out.data.name[1] != L'\\' &&
               !wmemchr(out.data.name, L':', n) && !wmemcmp(out.data.name + n - b - a, suffix, a) &&
               !wmemcmp(out.data.name + n - b, leaf, b);
    int cuts = 0;
    if (layout) {
        /* 覆盖每个奇偶边界，短缓冲只比真实写出的前缀和后面有没有多写。 */
        for (ULONG len = 0; len <= 4 + out.data.bytes + 1; ++len) {
            ULONGLONG part[258];
            IO_STATUS_BLOCK ios;
            memset(part, 0xa5, sizeof part);
            memset(&ios, 0xa5, sizeof ios);
            NTSTATUS got = query(file, &ios, part, len, 48);
            ULONG written = len < 8 ? 0 : len & ~1ul;
            ULONG expected = len < 8 ? 0xc0000004ul : len < 4 + out.data.bytes ? 0x80000005ul : 0;
            if ((ULONG)got != expected || (written && (ios.Status != got || ios.Information != written)) ||
                (!written && (ULONG)ios.Information != 0xa5a5a5a5ul) ||
                memcmp(part, &out, written) || ((BYTE *)part)[written] != 0xa5) ++cuts;
        }
    }
    printf("Norm/%s\t%08lx layout=%d path=%d cuts=%d\n", id, (ULONG)status, layout, path, cuts);
    return path && !cuts;
}

static HANDLE opened(const WCHAR *name, DWORD access, DWORD disposition)
{
    return CreateFileW(name, access, 7, NULL, disposition, FILE_ATTRIBUTE_NORMAL, NULL);
}

int main(void)
{
    WCHAR tmp[MAX_PATH];
    query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationFile");
    DWORD n = GetTempPathW(MAX_PATH, tmp);
    if (!query || !n || n >= MAX_PATH || !SetCurrentDirectoryW(tmp) || !CreateDirectoryW(folder, NULL)) return 2;
    if (!SetCurrentDirectoryW(folder)) { RemoveDirectoryW(folder); return 2; }
    HANDLE f = opened(original, GENERIC_READ | GENERIC_WRITE | DELETE, CREATE_NEW);
    int good = check("file", f, original);
    BOOL linked = FALSE, renamed = FALSE;
    if (f != INVALID_HANDLE_VALUE) {
        HANDLE g = opened(L"DRAFT \x6587\x7a3f.TXT", GENERIC_READ, OPEN_EXISTING);
        good &= check("case", g, original);
        if (g != INVALID_HANDLE_VALUE) CloseHandle(g);
        g = opened(original, 0, OPEN_EXISTING);
        check("minimal", g, original);
        if (g != INVALID_HANDLE_VALUE) CloseHandle(g);
        linked = CreateHardLinkW(other, original, NULL);
        if (linked) {
            g = opened(other, GENERIC_READ, OPEN_EXISTING);
            check("second", g, other);
            renamed = MoveFileW(original, moved);
            if (renamed) {
                check("renamed", f, moved);
                check("untouched", g, other);
            } else printf("Norm/move\te=%lu\n", GetLastError());
            if (g != INVALID_HANDLE_VALUE) CloseHandle(g);
        } else printf("Norm/link\te=%lu\n", GetLastError());
        CloseHandle(f);
    }
    int clean = 1;
    if (linked) clean &= DeleteFileW(other);
    if (f != INVALID_HANDLE_VALUE) clean &= DeleteFileW(renamed ? moved : original);
    clean &= SetCurrentDirectoryW(tmp) && RemoveDirectoryW(folder);
    printf("Norm/clean\t%d\n", clean);
    return !clean || !good;
}
