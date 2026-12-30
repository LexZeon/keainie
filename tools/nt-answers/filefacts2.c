/* SPDX-License-Identifier: MIT
 * 接 filefacts.c：CreateFileW 的 TRUNCATE_EXISTING 要什么权限、属性怎么变；盖写稀疏文件；写过以后的存档位；
 * 压缩后多大（GetCompressedFileSizeW、FILE_COMPRESSION_INFO）；管道的另外几类信息；目录和管道的读写优先级。
 * 只在自己新建的临时目录里做，不打路径、编号、时间。库：-lntdll */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winioctl.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#define BAD INVALID_HANDLE_VALUE
#define ERR(ok) ((ok) ? 0ul : GetLastError())

static HANDLE opened(const WCHAR *name, DWORD access, DWORD creation, DWORD attr)
{
    return CreateFileW(name, access, 7, NULL, creation, attr, NULL);
}
static BOOL make(const WCHAR *name, DWORD attr)
{
    HANDLE h = opened(name, GENERIC_WRITE, CREATE_NEW, 0);
    DWORD n = 0;
    if (h == BAD) return FALSE;
    BOOL ok = WriteFile(h, "abc", 3, &n, NULL);
    CloseHandle(h);
    return ok && SetFileAttributesW(name, attr);
}
static void drop(const WCHAR *name)
{
    SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(name);
}
static long size(const WCHAR *name)
{
    WIN32_FILE_ATTRIBUTE_DATA d;
    return GetFileAttributesExW(name, GetFileExInfoStandard, &d) ? (long)d.nFileSizeLow : -1;
}

static void truncated(void)
{
    static const struct { const char *tag; DWORD access; } ways[] = {
        {"none", 0}, {"read", GENERIC_READ}, {"write", GENERIC_WRITE}, {"both", GENERIC_READ | GENERIC_WRITE},
        {"data", FILE_WRITE_DATA}, {"append", FILE_APPEND_DATA}, {"attributes", FILE_WRITE_ATTRIBUTES}, {"delete", DELETE},
        {"all", GENERIC_ALL}
    };
    static const DWORD old[] = {0x80, 0x20, 1, 2, 4, 0x100, 0x2000}, given[] = {0, 0x80, 1, 2, 0x100};
    for (unsigned i = 0; i < sizeof ways / sizeof *ways; ++i) {
        if (!make(L"doc", 0x20)) return;
        SetLastError(1234);
        HANDLE h = opened(L"doc", ways[i].access, TRUNCATE_EXISTING, 0);
        printf("Facts/cut_%s\topen=%d e=%lu size=%ld\n", ways[i].tag, h != BAD, GetLastError(), size(L"doc"));
        if (h != BAD) CloseHandle(h);
        drop(L"doc");
    }
    for (unsigned g = 0; g < sizeof given / sizeof *given; ++g) {
        printf("Facts/cut_given_%lx\t", given[g]);
        for (unsigned o = 0; o < sizeof old / sizeof *old; ++o) {
            if (!make(L"doc", old[o])) return;
            HANDLE h = opened(L"doc", GENERIC_WRITE, TRUNCATE_EXISTING, given[g]);
            printf(" %lx=%lu,%ld,%lx", old[o], ERR(h != BAD), size(L"doc"), GetFileAttributesW(L"doc"));
            if (h != BAD) CloseHandle(h);
            drop(L"doc");
        }
        puts("");
    }
    HANDLE h = opened(L"none", GENERIC_WRITE, TRUNCATE_EXISTING, 0);
    printf("Facts/cut_missing\t%lu", ERR(h != BAD));
    CreateDirectoryW(L"folder", NULL);
    h = opened(L"folder", GENERIC_WRITE, TRUNCATE_EXISTING, 0);
    printf(" folder=%lu", ERR(h != BAD));
    h = opened(L"folder", GENERIC_WRITE, TRUNCATE_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
    printf(" folder_backup=%lu", ERR(h != BAD));
    if (h != BAD) CloseHandle(h);
    h = opened(L"NUL", GENERIC_WRITE, TRUNCATE_EXISTING, 0);
    printf(" nul=%lu\n", ERR(h != BAD));
    if (h != BAD) CloseHandle(h);
    /* 别人开着、不让写 */
    if (!make(L"doc", 0x20)) return;
    HANDLE held = CreateFileW(L"doc", GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    h = opened(L"doc", GENERIC_WRITE, TRUNCATE_EXISTING, 0);
    printf("Facts/cut_shared\t%lu size=%ld\n", ERR(h != BAD), size(L"doc"));
    CloseHandle(held);
    drop(L"doc");
    RemoveDirectoryW(L"folder");
}

static void archive(void)
{
    static const DWORD old[] = {0x80, 2, 0x100};
    for (unsigned o = 0; o < 3; ++o) {
        DWORD n, seen[7];
        FILETIME now;
        LARGE_INTEGER at = {{0}};
        for (int what = 0; what < 7; ++what) {
            if (!make(L"doc", old[o])) return;
            HANDLE h = opened(L"doc", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0);
            GetSystemTimeAsFileTime(&now);
            if (what == 1) WriteFile(h, "x", 1, &n, NULL);
            if (what == 2) SetEndOfFile(h);
            if (what == 3) SetFileTime(h, NULL, NULL, &now);
            if (what == 4) { at.QuadPart = 3; SetFilePointerEx(h, at, NULL, FILE_BEGIN); SetEndOfFile(h); }
            if (what == 5) FlushFileBuffers(h);
            CloseHandle(h);
            if (what == 6) { MoveFileW(L"doc", L"moved"); MoveFileW(L"moved", L"doc"); }
            seen[what] = GetFileAttributesW(L"doc");
            drop(L"doc");
        }
        printf("Facts/archive_%lx\topen=%lx write=%lx cut=%lx time=%lx same_end=%lx flush=%lx move=%lx\n", old[o],
               seen[0], seen[1], seen[2], seen[3], seen[4], seen[5], seen[6]);
    }
}

static NTSTATUS control(HANDLE h, ULONG code, void *in, ULONG n, void *out, ULONG m)
{
    IO_STATUS_BLOCK io;
    return NtFsControlFile(h, NULL, NULL, NULL, &io, code, in, n, out, m);
}

static void compressed(void)
{
    static BYTE block[65536];
    DWORD n, high;
    USHORT format;
    for (int kind = 0; kind < 3; ++kind) {
        HANDLE h = opened(L"doc", GENERIC_READ | GENERIC_WRITE, CREATE_NEW, 0);
        if (h == BAD) return;
        if (kind) control(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0);
        LARGE_INTEGER at;
        at.QuadPart = kind ? 1 << 20 : 0;
        SetFilePointerEx(h, at, NULL, FILE_BEGIN);
        WriteFile(h, block, kind == 2 ? 100 : sizeof block, &n, NULL);
        FILE_COMPRESSION_INFO info;
        FILE_STANDARD_INFO std;
        memset(&info, 0xa5, sizeof info);
        BOOL ok = GetFileInformationByHandleEx(h, FileCompressionInfo, &info, sizeof info);
        DWORD e = ERR(ok);
        GetFileInformationByHandleEx(h, FileStandardInfo, &std, sizeof std);
        SetLastError(1234);
        DWORD low = GetCompressedFileSizeW(L"doc", &high);
        printf("Facts/compressed_%d\te=%lu size=%lld format=%x shifts=%u,%u,%u end=%lld alloc=%lld by_name=%lu,%lu e=%lu\n", kind, e,
               info.CompressedFileSize.QuadPart, info.CompressionFormat, info.CompressionUnitShift, info.ChunkShift,
               info.ClusterShift, std.EndOfFile.QuadPart, std.AllocationSize.QuadPart, high, low, GetLastError());
        CloseHandle(h);
        if (kind == 1) {
            h = opened(L"doc", GENERIC_WRITE, CREATE_ALWAYS, 0);
            FILE_STANDARD_INFO now;
            GetFileInformationByHandleEx(h, FileStandardInfo, &now, sizeof now);
            printf("Facts/sparse_replaced_always\tattr=%lx size=%lld\n", GetFileAttributesW(L"doc"), now.EndOfFile.QuadPart);
            CloseHandle(h);
        }
        drop(L"doc");
    }
    SetLastError(1234);
    DWORD low = GetCompressedFileSizeW(L"none", &high);
    printf("Facts/compressed_missing\t%lx e=%lu", low, GetLastError());
    low = GetCompressedFileSizeW(L".", &high);
    printf(" folder=%lx,%lx e=%lu\n", low, high, GetLastError());
    if (!make(L"doc", 0x20)) return;
    HANDLE h = opened(L"doc", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0);
    HANDLE r = opened(L"doc", GENERIC_READ, OPEN_EXISTING, 0);
    for (USHORT want = 0; want < 5; ++want) {
        USHORT given = want;
        NTSTATUS s = control(h, FSCTL_SET_COMPRESSION, &given, 2, NULL, 0);
        format = 0x5555;
        control(h, FSCTL_GET_COMPRESSION, NULL, 0, &format, 2);
        printf("Facts/set_compression_%u\t%08lx now=%x attr=%lx\n", want, (ULONG)s, format, GetFileAttributesW(L"doc"));
    }
    format = 0;
    printf("Facts/set_compression_other\tshort=%08lx", (ULONG)control(h, FSCTL_SET_COMPRESSION, &format, 1, NULL, 0));
    printf(" none=%08lx", (ULONG)control(h, FSCTL_SET_COMPRESSION, NULL, 0, NULL, 0));
    printf(" read_only=%08lx\n", (ULONG)control(r, FSCTL_SET_COMPRESSION, &format, 2, NULL, 0));
    CloseHandle(r);
    CloseHandle(h);
    drop(L"doc");
}

static void classes(const char *tag, HANDLE h)
{
    static const struct { ULONG class, size; } kinds[] = {{7, 4}, {17, 4}, {34, 56}, {35, 8}, {43, 8}, {51, 1}, {54, 12}, {59, 24}, {68, 72}, {71, 4}};
    printf("Facts/more_%s\t", tag);
    for (unsigned i = 0; i < sizeof kinds / sizeof *kinds; ++i) {
        union { ULONG64 align; ULONG w[20]; } u;
        IO_STATUS_BLOCK io;
        memset(&u, 0, sizeof u);
        NTSTATUS s = NtQueryInformationFile(h, &io, &u, kinds[i].size, (FILE_INFORMATION_CLASS)kinds[i].class);
        printf(" %lu=%lx", kinds[i].class, (ULONG)s);
        if (s) continue;
        if (kinds[i].class == 34) printf(",alloc=%lx,end=%lx,attr=%lx", u.w[8], u.w[10], u.w[12]);
        else if (kinds[i].class == 68)
            printf(",id=%d,alloc=%lx,end=%lx,attr=%lx,tag=%lx,links=%lx,access=%lx", u.w[0] || u.w[1], u.w[10], u.w[12], u.w[14], u.w[15], u.w[16], u.w[17]);
        else if (kinds[i].class == 59) printf(",volume=%d,id=%d", u.w[0] || u.w[1], u.w[2] || u.w[3]);
        else printf(",%lx,%lx", u.w[0], u.w[1]);
    }
    int hint[2] = {1, 0};
    printf(" hint=%lu\n", ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, hint, 8)));
    ULONG64 b[16];
    IO_STATUS_BLOCK io;
    printf("Facts/volume_%s\t", tag);
    static const ULONG vol[][2] = {{1, 128}, {3, 24}, {4, 8}, {5, 32}, {6, 48}, {7, 32}, {8, 64}, {11, 28}, {12, 4}, {14, 96}};
    for (unsigned i = 0; i < 10; ++i) {
        memset(b, 0, sizeof b);
        printf(" %lu=%08lx", vol[i][0], (ULONG)NtQueryVolumeInformationFile(h, &io, b, vol[i][1], (FS_INFORMATION_CLASS)vol[i][0]));
    }
    puts("");
}

static void pipes(void)
{
    WCHAR name[80];
    swprintf(name, 80, L"\\\\.\\pipe\\keainie-facts2-%lu", GetCurrentProcessId());
    HANDLE s = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, 0, 1, 4096, 8192, 0, NULL);
    if (s == BAD) return;
    HANDLE c = opened(name, GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0), r, w;
    DWORD n;
    WriteFile(c, "abc", 3, &n, NULL);
    classes("server", s);
    classes("client", c);
    CloseHandle(c);
    CloseHandle(s);
    if (!CreatePipe(&r, &w, NULL, 0)) return;
    classes("read", r);
    classes("write", w);
    CloseHandle(r);
    CloseHandle(w);
    HANDLE root = opened(L"\\\\.\\pipe\\", GENERIC_READ, OPEN_EXISTING, 0);
    if (root != BAD) { classes("root", root); CloseHandle(root); }
    HANDLE nul = opened(L"NUL", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0);
    classes("nul", nul);
    CloseHandle(nul);
    HANDLE dir = opened(L".", GENERIC_READ, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
    classes("folder", dir);
    CloseHandle(dir);
}

/* 名字太长时列目录：不带通配、带通配、只有通配 */
static void finds(void)
{
    static WCHAR path[1200];
    WCHAR here[400];
    DWORD len = GetCurrentDirectoryW(400, here);
    if (!len || len >= 400) return;
    for (int n = 254; n <= 257; ++n) for (int star = 0; star < 2; ++star) {
        swprintf(path, 1200, L"\\\\?\\%ls\\", here);
        size_t at = wcslen(path);
        wmemset(path + at, L'n', n);
        path[at + n] = 0;
        if (star) path[at + n - 1] = L'*';
        WIN32_FIND_DATAW d;
        HANDLE h = FindFirstFileW(path, &d);
        printf("Facts/find_%d_%d\t%lu\n", n, star, ERR(h != BAD));
        if (h != BAD) FindClose(h);
    }
}

int main(void)
{
    WCHAR temp[MAX_PATH], dir[MAX_PATH], old[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 60) return 1;
    n = GetCurrentDirectoryW(MAX_PATH, old);
    if (!n || n >= MAX_PATH) return 1;
    if (swprintf(dir, MAX_PATH, L"%lsfacts2-%lu-%lu", temp, GetCurrentProcessId(), GetTickCount()) < 0 ||
        !CreateDirectoryW(dir, NULL)) return 1;
    if (!SetCurrentDirectoryW(dir)) { RemoveDirectoryW(dir); return 1; }
    truncated();
    archive();
    compressed();
    pipes();
    finds();
    int clean = SetCurrentDirectoryW(old) && RemoveDirectoryW(dir);
    printf("Facts/clean\t%d\n", clean);
    return !clean;
}
