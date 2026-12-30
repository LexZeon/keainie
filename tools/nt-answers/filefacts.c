/* SPDX-License-Identifier: MIT
 * 几样常走的文件调用真 Windows 怎么答：盖写时新旧属性怎么合（CreateFileW、NtCreateFile 文档）、名字的一段太长、
 * 稀疏文件（FSCTL_SET_SPARSE、FSCTL_SET_ZERO_DATA、FSCTL_QUERY_ALLOCATED_RANGES）、压缩状态、卷的几类、管道的几类、
 * GetOverlappedResult 遇到不是 0 的成功、FindFirstFileExW 带问号的条件、SetFileInformationByHandle 的读写优先级。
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

/* 每行一种做法、一种给的属性，列出每种旧属性答什么、变成什么 */
static void replaced(void)
{
    static const DWORD given[] = {0, 0x80, 1, 2, 4, 6, 0x20, 0x100, 0x2000, 0x22};
    static const DWORD old[] = {0x80, 0x20, 1, 2, 4, 6, 0x22, 0x100, 0x2000, 0x2122};
    WCHAR dos[MAX_PATH + 8] = L"\\??\\";
    DWORD len = GetCurrentDirectoryW(MAX_PATH - 8, dos + 4);
    if (!len || len >= MAX_PATH - 8) return;
    wcscat(dos, L"\\doc");
    for (ULONG how = 0; how <= 5; ++how) {
        if (how >= 1 && how <= 3) continue;
        for (unsigned g = 0; g < sizeof given / sizeof *given; ++g) {
            printf("Facts/replace_%lu_%lx\t", how, given[g]);
            for (unsigned o = 0; o < sizeof old / sizeof *old; ++o) {
                if (!make(L"doc", old[o])) { printf(" make=%lu", GetLastError()); continue; }
                UNICODE_STRING name;
                OBJECT_ATTRIBUTES oa;
                IO_STATUS_BLOCK io = {0};
                HANDLE h = NULL;
                RtlInitUnicodeString(&name, dos);
                InitializeObjectAttributes(&oa, &name, OBJ_CASE_INSENSITIVE, NULL, NULL);
                NTSTATUS s = NtCreateFile(&h, GENERIC_WRITE | SYNCHRONIZE, &oa, &io, NULL, given[g], 7, how,
                                          FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
                if (!s) CloseHandle(h);
                printf(" %lx=%lx,%lx", old[o], (ULONG)s, GetFileAttributesW(L"doc"));
                drop(L"doc");
            }
            puts("");
        }
    }
    for (int i = 0; i < 2; ++i) {
        if (!make(L"doc", i ? 6 : 0x20)) return;
        HANDLE h = opened(L"doc", GENERIC_WRITE, TRUNCATE_EXISTING, 0);
        printf("Facts/truncate_%d\te=%lu attr=%lx\n", i, ERR(h != BAD), GetFileAttributesW(L"doc"));
        if (h != BAD) CloseHandle(h);
        drop(L"doc");
    }
}

/* 一段 n 个字的名字。带扩展前缀，不受 MAX_PATH 管 */
static void lengths(void)
{
    static WCHAR path[1200], other[1200];
    static const int sizes[] = {255, 256, 300};
    WCHAR here[400];
    DWORD len = GetCurrentDirectoryW(400, here);
    if (!len || len >= 400 || !make(L"doc", 0x80)) return;
    swprintf(other, 1200, L"\\\\?\\%ls\\doc", here);
    for (int i = 0; i < 3; ++i) {
        swprintf(path, 1200, L"\\\\?\\%ls\\", here);
        size_t at = wcslen(path);
        wmemset(path + at, L'n', sizes[i]);
        path[at + sizes[i]] = 0;
        HANDLE h = opened(path, GENERIC_READ, OPEN_EXISTING, 0);
        printf("Facts/long_%d\topen=%lu", sizes[i], ERR(h != BAD));
        if (h != BAD) CloseHandle(h);
        printf(" attr=%lu", ERR(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES));
        printf(" delete=%lu", ERR(DeleteFileW(path)));
        printf(" rmdir=%lu", ERR(RemoveDirectoryW(path)));
        WIN32_FIND_DATAW data;
        h = FindFirstFileW(path, &data);
        printf(" find=%lu", ERR(h != BAD));
        if (h != BAD) FindClose(h);
        BOOL ok = CreateDirectoryW(path, NULL);
        printf(" mkdir=%lu", ERR(ok));
        if (ok) RemoveDirectoryW(path);
        h = opened(path, GENERIC_WRITE, CREATE_NEW, 0);
        printf(" create=%lu", ERR(h != BAD));
        if (h != BAD) { CloseHandle(h); DeleteFileW(path); }
        h = opened(path, GENERIC_WRITE, OPEN_ALWAYS, 0);
        printf(" always=%lu", ERR(h != BAD));
        if (h != BAD) { CloseHandle(h); DeleteFileW(path); }
        ok = CopyFileW(other, path, TRUE);
        printf(" copy=%lu", ERR(ok));
        if (ok) DeleteFileW(path);
        ok = CreateHardLinkW(path, other, NULL);
        printf(" link=%lu", ERR(ok));
        if (ok) DeleteFileW(path);
        ok = MoveFileExW(other, path, 0);
        printf(" move=%lu", ERR(ok));
        if (ok) MoveFileExW(path, other, 0);
        ok = MoveFileExW(path, other, MOVEFILE_REPLACE_EXISTING);
        printf(" from=%lu", ERR(ok));
        wcscat(path, L"\\x");
        h = opened(path, GENERIC_READ, OPEN_EXISTING, 0);
        printf(" under=%lu under_attr=%lu under_make=%lu\n", ERR(h != BAD),
               ERR(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES), ERR(CreateDirectoryW(path, NULL)));
        if (h != BAD) CloseHandle(h);
    }
    drop(L"doc");
}

typedef struct { IO_STATUS_BLOCK io; NTSTATUS s; } Done;
static Done control(HANDLE h, ULONG code, void *in, ULONG n, void *out, ULONG m)
{
    Done d;
    memset(&d, 0x55, sizeof d);
    d.s = NtFsControlFile(h, NULL, NULL, NULL, &d.io, code, in, n, out, m);
    return d;
}
#define SHOW(d) (ULONG)(d).s, (ULONG)(d).io.Status, (ULONG)(d).io.Information

static void ranges(const char *tag, HANDLE h, LONGLONG from, LONGLONG length, ULONG room)
{
    FILE_ALLOCATED_RANGE_BUFFER in, out[8];
    memset(out, 0, sizeof out);
    in.FileOffset.QuadPart = from;
    in.Length.QuadPart = length;
    Done d = control(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, out, room);
    printf("Facts/ranges_%s\t%08lx io=%08lx:%lx", tag, SHOW(d));
    if (!d.s || d.s == (NTSTATUS)0x80000005)
        for (ULONG i = 0; i < d.io.Information / sizeof *out && i < 8; ++i)
            printf(" %lld+%lld", out[i].FileOffset.QuadPart, out[i].Length.QuadPart);
    puts("");
}

static void zero(const char *tag, HANDLE h, LONGLONG from, LONGLONG to, ULONG n)
{
    FILE_ZERO_DATA_INFORMATION in;
    in.FileOffset.QuadPart = from;
    in.BeyondFinalZero.QuadPart = to;
    Done d = control(h, FSCTL_SET_ZERO_DATA, &in, n, NULL, 0);
    LARGE_INTEGER end = {0};
    GetFileSizeEx(h, &end);
    printf("Facts/zero_%s\t%08lx io=%08lx:%lx end=%lld\n", tag, SHOW(d), end.QuadPart);
}

static void sparse(void)
{
    static const struct { const char *tag; DWORD access; } ways[] = {
        {"write", GENERIC_WRITE}, {"read", GENERIC_READ}, {"attributes", FILE_WRITE_ATTRIBUTES | SYNCHRONIZE},
        {"data", FILE_WRITE_DATA | SYNCHRONIZE}, {"append", FILE_APPEND_DATA | SYNCHRONIZE}, {"sync", SYNCHRONIZE}
    };
    static BYTE block[65536];
    BYTE off = 0, on = 1;
    USHORT format = 0x5555;
    DWORD n;
    for (unsigned i = 0; i < sizeof ways / sizeof *ways; ++i) {
        if (!make(L"extent", 0x20)) return;
        HANDLE h = opened(L"extent", ways[i].access, OPEN_EXISTING, 0);
        Done d = control(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0);
        printf("Facts/sparse_%s\t%08lx io=%08lx:%lx attr=%lx\n", ways[i].tag, SHOW(d), GetFileAttributesW(L"extent"));
        FILE_ZERO_DATA_INFORMATION z = {{{0}}, {{0}}};
        d = control(h, FSCTL_SET_ZERO_DATA, &z, sizeof z, NULL, 0);
        printf("Facts/zero_as_%s\t%08lx io=%08lx:%lx\n", ways[i].tag, SHOW(d));
        FILE_ALLOCATED_RANGE_BUFFER in = {{{0}}, {{4096}}}, out[2];
        d = control(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, out, sizeof out);
        printf("Facts/ranges_as_%s\t%08lx io=%08lx:%lx\n", ways[i].tag, SHOW(d));
        CloseHandle(h);
        drop(L"extent");
    }
    if (!CreateDirectoryW(L"folder", NULL)) return;
    HANDLE h = opened(L"folder", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
    Done d = control(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0);
    printf("Facts/sparse_folder\t%08lx io=%08lx:%lx attr=%lx\n", SHOW(d), GetFileAttributesW(L"folder"));
    zero("folder", h, 0, 0, sizeof(FILE_ZERO_DATA_INFORMATION));
    ranges("folder", h, 0, 4096, 128);
    d = control(h, FSCTL_GET_COMPRESSION, NULL, 0, &format, sizeof format);
    printf("Facts/compression_folder\t%08lx io=%08lx:%lx format=%x\n", SHOW(d), format);
    CloseHandle(h);
    RemoveDirectoryW(L"folder");

    h = opened(L"extent", GENERIC_READ | GENERIC_WRITE, CREATE_NEW, 0);
    if (h == BAD) return;
    ranges("empty", h, 0, 4096, 128);
    memset(block, 'x', sizeof block);
    WriteFile(h, block, 5000, &n, NULL);
    ranges("plain", h, 0, 1 << 20, 128);
    ranges("plain_part", h, 100, 200, 128);
    ranges("plain_beyond", h, 8192, 200, 128);
    ranges("negative", h, -1, 200, 128);
    ranges("negative_length", h, 0, -1, 128);
    ranges("no_length", h, 0, 0, 128);
    ranges("room_0", h, 0, 4096, 0);
    ranges("room_15", h, 0, 4096, 15);
    ranges("room_16", h, 0, 4096, 16);
    zero("plain", h, 10, 20, sizeof(FILE_ZERO_DATA_INFORMATION));
    zero("beyond_end", h, 4000, 9000, sizeof(FILE_ZERO_DATA_INFORMATION));
    zero("backwards", h, 20, 10, sizeof(FILE_ZERO_DATA_INFORMATION));
    zero("negative", h, -1, 10, sizeof(FILE_ZERO_DATA_INFORMATION));
    zero("short", h, 0, 10, 15);
    LARGE_INTEGER at = {{0}};
    SetFilePointerEx(h, at, NULL, FILE_BEGIN);
    ReadFile(h, block, 5000, &n, NULL);
    printf("Facts/zeroed\tread=%lu %d%d%d%d %d%d\n", n, block[9] == 'x', block[10] == 0, block[19] == 0, block[20] == 'x',
           block[3999] == 'x', block[4000] == 0);
    d = control(h, FSCTL_SET_SPARSE, &off, 1, NULL, 0);
    printf("Facts/sparse_off_plain\t%08lx io=%08lx:%lx attr=%lx\n", SHOW(d), GetFileAttributesW(L"extent"));
    d = control(h, FSCTL_SET_SPARSE, &on, 1, NULL, 0);
    printf("Facts/sparse_on\t%08lx io=%08lx:%lx attr=%lx\n", SHOW(d), GetFileAttributesW(L"extent"));
    d = control(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0);
    printf("Facts/sparse_again\t%08lx io=%08lx:%lx attr=%lx\n", SHOW(d), GetFileAttributesW(L"extent"));
    at.QuadPart = 1 << 20;
    SetFilePointerEx(h, at, NULL, FILE_BEGIN);
    memset(block, 'y', sizeof block);
    WriteFile(h, block, sizeof block, &n, NULL);
    ranges("two", h, 0, 4 << 20, 128);
    ranges("two_room_16", h, 0, 4 << 20, 16);
    ranges("two_room_31", h, 0, 4 << 20, 31);
    ranges("hole", h, 1 << 19, 100, 128);
    ranges("across", h, 1000, 1 << 20, 128);
    ranges("over_end", h, (1 << 20) + 65536, 100, 128);
    FILE_STANDARD_INFO std;
    GetFileInformationByHandleEx(h, FileStandardInfo, &std, sizeof std);
    printf("Facts/sparse_sizes\tend=%lld small=%d\n", std.EndOfFile.QuadPart, std.AllocationSize.QuadPart < 1 << 19);
    zero("sparse", h, 0, 65536, sizeof(FILE_ZERO_DATA_INFORMATION));
    ranges("after_zero", h, 0, 4 << 20, 128);
    SetFileAttributesW(L"extent", FILE_ATTRIBUTE_HIDDEN);
    printf("Facts/sparse_set_attributes\tattr=%lx\n", GetFileAttributesW(L"extent"));
    d = control(h, FSCTL_GET_COMPRESSION, NULL, 0, &format, sizeof format);
    printf("Facts/compression\t%08lx io=%08lx:%lx format=%x\n", SHOW(d), format);
    d = control(h, FSCTL_GET_COMPRESSION, NULL, 0, &format, 1);
    printf("Facts/compression_short\t%08lx io=%08lx:%lx\n", SHOW(d));
    format = 0;
    d = control(h, FSCTL_SET_COMPRESSION, &format, sizeof format, NULL, 0);
    printf("Facts/compression_none\t%08lx io=%08lx:%lx\n", SHOW(d));
    d = control(h, FSCTL_SET_SPARSE, &off, 1, NULL, 0);
    printf("Facts/sparse_off\t%08lx io=%08lx:%lx attr=%lx\n", SHOW(d), GetFileAttributesW(L"extent"));
    CloseHandle(h);
    h = opened(L"extent", GENERIC_WRITE, CREATE_ALWAYS, FILE_ATTRIBUTE_HIDDEN);
    printf("Facts/sparse_replaced\te=%lu attr=%lx\n", ERR(h != BAD), GetFileAttributesW(L"extent"));
    if (h != BAD) CloseHandle(h);
    drop(L"extent");
    /* 异步打开的：等事件 */
    h = opened(L"extent", GENERIC_READ | GENERIC_WRITE, CREATE_NEW, FILE_FLAG_OVERLAPPED);
    OVERLAPPED ov = {0};
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    n = 77;
    BOOL ok = DeviceIoControl(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, &ov);
    DWORD e = ERR(ok);
    BOOL got = GetOverlappedResult(h, &ov, &n, TRUE);
    printf("Facts/sparse_overlapped\tok=%d e=%lu got=%d n=%lu event=%lu\n", ok || e == ERROR_IO_PENDING,
           e == ERROR_IO_PENDING ? 0 : e, got, n, WaitForSingleObject(ov.hEvent, 0));
    CloseHandle(ov.hEvent);
    CloseHandle(h);
    drop(L"extent");
}

/* 卷的第 6、8、11、12、14 类：只打不认得出机器的 */
static void volume(void)
{
    ULONG64 b[32];
    IO_STATUS_BLOCK io;
    if (!make(L"doc", 0x20)) return;
    HANDLE h = opened(L"doc", GENERIC_READ, OPEN_EXISTING, 0);
    memset(b, 0, sizeof b);
    NTSTATUS s = NtQueryVolumeInformationFile(h, &io, b, 48, (FS_INFORMATION_CLASS)6);
    printf("Facts/volume_6\t%08lx %llx %llx %llx %llx %llx %llx\n", (ULONG)s, b[0], b[1], b[2], b[3], b[4], b[5]);
    memset(b, 0, sizeof b);
    s = NtQueryVolumeInformationFile(h, &io, b, 64, (FS_INFORMATION_CLASS)8);
    printf("Facts/volume_8\t%08lx id=%d rest=%d\n", (ULONG)s, b[0] || b[1], b[2] || b[3] || b[4] || b[5] || b[6] || b[7]);
    memset(b, 0, sizeof b);
    s = NtQueryVolumeInformationFile(h, &io, b, 28, (FS_INFORMATION_CLASS)11);
    ULONG *w = (ULONG *)b;
    printf("Facts/volume_11\t%08lx %lx %lx %lx %lx flags=%lx %lx %lx\n", (ULONG)s, w[0], w[1], w[2], w[3], w[4], w[5], w[6]);
    memset(b, 0, sizeof b);
    s = NtQueryVolumeInformationFile(h, &io, b, 4, (FS_INFORMATION_CLASS)12);
    printf("Facts/volume_12\t%08lx %lx\n", (ULONG)s, w[0]);
    ULONG64 full[4];
    NtQueryVolumeInformationFile(h, &io, full, 32, (FS_INFORMATION_CLASS)7);
    memset(b, 0, sizeof b);
    s = NtQueryVolumeInformationFile(h, &io, b, 96, (FS_INFORMATION_CLASS)14);
    printf("Facts/volume_14\t%08lx total=%d free=%d unavailable=%d", (ULONG)s, b[0] == full[0], b[1] == full[2] || b[1], b[2] != 0);
    printf(" caller_total=%d caller_free=%d caller_unavailable=%d", b[3] == full[0], b[4] != 0, b[5] != 0);
    printf(" used=%d reserved=%d,%d,%d,%d units=%lx,%lx\n", b[6] != 0, b[7] != 0, b[8] != 0, b[9] != 0, b[10] != 0, w[22], w[23]);
    printf("Facts/volume_14_sums\tactual=%d\n", b[1] + b[2] + b[6] + b[7] == b[0]);
    CloseHandle(h);
    drop(L"doc");
}

static void pipe_end(const char *tag, HANDLE h)
{
    union { ULONG64 align; BYTE b[600]; ULONG w[150]; } u;
    IO_STATUS_BLOCK io;
    memset(&u, 0, sizeof u);
    NTSTATUS s = NtQueryInformationFile(h, &io, &u, 40, (FILE_INFORMATION_CLASS)4);
    printf("Facts/%s_basic\t%08lx times=%d%d%d%d attr=%lx\n", tag, (ULONG)s, *(LONG64 *)u.b != 0, *(LONG64 *)(u.b + 8) != 0,
           *(LONG64 *)(u.b + 16) != 0, *(LONG64 *)(u.b + 24) != 0, u.w[8]);
    memset(&u, 0, sizeof u);
    s = NtQueryInformationFile(h, &io, &u, 24, (FILE_INFORMATION_CLASS)5);
    printf("Facts/%s_standard\t%08lx alloc=%llx end=%llx links=%lx delete=%d folder=%d\n", tag, (ULONG)s,
           *(ULONG64 *)u.b, *(ULONG64 *)(u.b + 8), u.w[4], u.b[20], u.b[21]);
    memset(&u, 0, sizeof u);
    s = NtQueryInformationFile(h, &io, &u, 8, (FILE_INFORMATION_CLASS)6);
    printf("Facts/%s_internal\t%08lx set=%d\n", tag, (ULONG)s, *(ULONG64 *)u.b != 0);
    ULONG64 id = *(ULONG64 *)u.b;
    memset(&u, 0, sizeof u);
    s = NtQueryInformationFile(h, &io, &u, sizeof u, (FILE_INFORMATION_CLASS)18);
    printf("Facts/%s_all\t%08lx attr=%lx end=%llx links=%lx id=%d ea=%lx access=%lx at=%llx mode=%lx align=%lx name=%lx\n", tag,
           (ULONG)s, u.w[8], *(ULONG64 *)(u.b + 48), u.w[14], *(ULONG64 *)(u.b + 64) == id, u.w[18], u.w[19],
           *(ULONG64 *)(u.b + 80), u.w[22], u.w[23], u.w[24]);
    BY_HANDLE_FILE_INFORMATION by;
    memset(&by, 0, sizeof by);
    BOOL ok = GetFileInformationByHandle(h, &by);
    printf("Facts/%s_by_handle\te=%lu attr=%lx links=%lx\n", tag, ERR(ok), by.dwFileAttributes, by.nNumberOfLinks);
}

static void pipes(void)
{
    WCHAR name[80];
    swprintf(name, 80, L"\\\\.\\pipe\\keainie-facts-%lu", GetCurrentProcessId());
    HANDLE s = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, 0, 1, 4096, 8192, 0, NULL);
    if (s == BAD) return;
    pipe_end("pipe_alone", s);
    HANDLE c = opened(name, GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0);
    DWORD n;
    WriteFile(c, "abc", 3, &n, NULL);
    pipe_end("pipe_server", s);
    pipe_end("pipe_client", c);
    CloseHandle(c);
    CloseHandle(s);
    HANDLE r, w;
    if (!CreatePipe(&r, &w, NULL, 0)) return;
    pipe_end("pipe_read", r);
    pipe_end("pipe_write", w);
    CloseHandle(r);
    CloseHandle(w);
    HANDLE root = opened(L"\\\\.\\pipe\\", GENERIC_READ, OPEN_EXISTING, 0);
    if (root != BAD) { pipe_end("pipe_root", root); CloseHandle(root); }
}

static void overlapped(void)
{
    static const ULONG states[] = {0, 0x102, 0x10c, 0x104, 0x40000000, 0x40000003, 0x80000005, 0x80000006, 0xc0000011, 0xc0000120};
    for (unsigned i = 0; i < sizeof states / sizeof *states; ++i) {
        OVERLAPPED ov = {0};
        ov.Internal = states[i];
        ov.InternalHigh = 9;
        DWORD n = 77;
        SetLastError(1234);
        BOOL ok = GetOverlappedResult(GetCurrentProcess(), &ov, &n, FALSE);
        printf("Facts/overlapped_%lx\t%d e=%lu n=%lu", states[i], ok, GetLastError(), n);
        n = 77;
        SetLastError(1234);
        ok = GetOverlappedResultEx(GetCurrentProcess(), &ov, &n, 0, FALSE);
        printf(" ex=%d e=%lu n=%lu\n", ok, GetLastError(), n);
    }
}

/* 名字都是 8.3 写得下的，短名不会另外对上 */
static void masks(void)
{
    static const WCHAR *const names[] = {L"A", L"A.B", L"A.TXT", L"AB.TXT", L"A.BC", L"ABC", L"B.TX", L"BB.EXE"};
    static const WCHAR *const patterns[] = {L"*.?", L"*.??", L"*.???", L"*.t??", L"a*.?", L"*.?*", L"*?", L"?.*", L"??.*", L"*.*?",
                                            L"a*.*", L"*.", L"*..", L"a?", L"???", L"*b*.?", L"*.*.*", L"a.?", L"a.??", L"*.b?"};
    for (int i = 0; i < 8; ++i) if (!make(names[i], 0x20)) return;
    for (unsigned i = 0; i < sizeof patterns / sizeof *patterns; ++i) {
        WIN32_FIND_DATAW data;
        DWORD bits = 0;
        HANDLE h = FindFirstFileW(patterns[i], &data);
        if (h != BAD) {
            do for (int j = 0; j < 8; ++j) if (!lstrcmpiW(names[j], data.cFileName)) bits |= 1u << j;
            while (FindNextFileW(h, &data));
            FindClose(h);
        }
        printf("Facts/mask_%ls\t%lx\n", patterns[i], bits);
    }
    for (int i = 0; i < 8; ++i) drop(names[i]);
}

static void hints(void)
{
    ULONG64 room[2];
    IO_STATUS_BLOCK io;
    if (!make(L"doc", 0x20)) return;
    HANDLE h = opened(L"doc", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0);
    HANDLE r = opened(L"doc", GENERIC_READ, OPEN_EXISTING, 0);
    for (int v = -1; v <= 5; ++v) {
        memset(room, 0, sizeof room);
        *(int *)room = v;
        DWORD e = ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, room, 8));
        memset(room, 0xa5, sizeof room);
        NTSTATUS s = NtQueryInformationFile(h, &io, room, 8, (FILE_INFORMATION_CLASS)43);
        printf("Facts/hint_%d\tset=%lu query=%08lx value=%lx rest=%lx\n", v, e, (ULONG)s, ((ULONG *)room)[0], ((ULONG *)room)[1]);
    }
    *(int *)room = 1;
    printf("Facts/hint_size\t4=%lu 3=%lu 0=%lu\n", ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, room, 4)),
           ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, room, 3)), ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, room, 0)));
    printf("Facts/hint_read_only\t%lu\n", ERR(SetFileInformationByHandle(r, FileIoPriorityHintInfo, room, 8)));
    printf("Facts/hint_odd\t%lu %lu\n", ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, (BYTE *)room + 4, 8)),
           ERR(SetFileInformationByHandle(h, FileIoPriorityHintInfo, (BYTE *)room + 2, 8)));
    LARGE_INTEGER size;
    size.QuadPart = 1 << 20;
    DWORD e = ERR(SetFileInformationByHandle(h, FileAllocationInfo, &size, sizeof size));
    printf("Facts/allocation\t%lu end=%lu short=%lu read=%lu\n", e, GetFileSize(h, NULL),
           ERR(SetFileInformationByHandle(h, FileAllocationInfo, &size, 7)), ERR(SetFileInformationByHandle(r, FileAllocationInfo, &size, sizeof size)));
    CloseHandle(r);
    CloseHandle(h);
    drop(L"doc");
}

int main(void)
{
    WCHAR temp[MAX_PATH], dir[MAX_PATH], old[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 60) return 1;
    n = GetCurrentDirectoryW(MAX_PATH, old);
    if (!n || n >= MAX_PATH) return 1;
    if (swprintf(dir, MAX_PATH, L"%lsfacts-%lu-%lu", temp, GetCurrentProcessId(), GetTickCount()) < 0 ||
        !CreateDirectoryW(dir, NULL)) return 1;
    if (!SetCurrentDirectoryW(dir)) { RemoveDirectoryW(dir); return 1; }
    replaced();
    lengths();
    sparse();
    volume();
    pipes();
    overlapped();
    masks();
    hints();
    int clean = SetCurrentDirectoryW(old) && RemoveDirectoryW(dir);
    printf("Facts/clean\t%d\n", clean);
    return !clean;
}
