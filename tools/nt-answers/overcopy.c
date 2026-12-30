/* SPDX-License-Identifier: MIT
 * 接 filefacts.c、mapresize.c：盖写装载着的 dll；TRUNCATE_EXISTING 带 FILE_FLAG_DELETE_ON_CLOSE 又没截成的；
 * CopyFileW 盖过各种属性的、拷出新文件的属性；改名的长度是单数的来回很多次；清零碰上别人的区间锁、映射；
 * 只写的句柄问优先级。只在自己新建的临时目录里做，不打路径、编号、时间。库：-lntdll */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winioctl.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <stddef.h>
#define BAD INVALID_HANDLE_VALUE
#define ERR(ok) ((ok) ? 0ul : GetLastError())
NTSTATUS NTAPI NtQueryInformationFile(HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, FILE_INFORMATION_CLASS);
NTSTATUS NTAPI NtSetInformationFile(HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, FILE_INFORMATION_CLASS);

static HANDLE opened(const WCHAR *name, DWORD access, DWORD creation, DWORD attr)
{ return CreateFileW(name, access, 7, NULL, creation, attr, NULL); }
static BOOL make(const WCHAR *name, const char *text, DWORD attr)
{
    HANDLE h = opened(name, GENERIC_WRITE, CREATE_NEW, 0); DWORD n = 0;
    if (h == BAD) return FALSE;
    BOOL ok = WriteFile(h, text, (DWORD)strlen(text), &n, NULL); CloseHandle(h);
    return ok && SetFileAttributesW(name, attr);
}
static void drop(const WCHAR *name) { SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL); DeleteFileW(name); }
static long size(const WCHAR *name)
{ WIN32_FILE_ATTRIBUTE_DATA d; return GetFileAttributesExW(name, GetFileExInfoStandard, &d) ? (long)d.nFileSizeLow : -1; }
static unsigned long over(const WCHAR *name, DWORD how)
{ HANDLE h = opened(name, GENERIC_WRITE, how, 0); unsigned long e = ERR(h != BAD); if (h != BAD) CloseHandle(h); return e; }

static void modules(void)
{
    static const struct { const char *tag; DWORD flags; } ways[] = {
        {"image", 0}, {"norefs", DONT_RESOLVE_DLL_REFERENCES}, {"data", LOAD_LIBRARY_AS_DATAFILE},
        {"resource", LOAD_LIBRARY_AS_IMAGE_RESOURCE}
    };
    WCHAR from[MAX_PATH];
    GetSystemDirectoryW(from, MAX_PATH); wcscat(from, L"\\version.dll");
    for (unsigned i = 0; i < sizeof ways / sizeof *ways; ++i) {
        unsigned long c = ERR(CopyFileW(from, L"mine.dll", FALSE));
        WCHAR here[MAX_PATH]; GetFullPathNameW(L"mine.dll", MAX_PATH, here, NULL);
        HMODULE m = LoadLibraryExW(here, NULL, ways[i].flags);
        printf("Over/module_%s\tcopy=%lu load=%d", ways[i].tag, c, m != NULL);
        printf(" always=%lu cut=%lu", over(L"mine.dll", CREATE_ALWAYS), over(L"mine.dll", TRUNCATE_EXISTING));
        printf(" copied=%lu whole=%d", ERR(CopyFileW(from, L"mine.dll", FALSE)), size(L"mine.dll") > 0);
        if (m) FreeLibrary(m);
        printf(" freed=%lu", over(L"mine.dll", CREATE_ALWAYS));
        printf(" size=%ld", size(L"mine.dll"));
        printf(" again=%lu\n", ERR(CopyFileW(from, L"mine.dll", FALSE)));
        drop(L"mine.dll");
    }
}
static void cut_and_delete(void)
{
    for (int mapped = 0; mapped < 2; ++mapped) {
        make(L"doc", "abc", 0x20);
        HANDLE f = opened(L"doc", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0), s = NULL;
        if (mapped) s = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL);
        SetLastError(1234);
        HANDLE h = opened(L"doc", GENERIC_WRITE, TRUNCATE_EXISTING, FILE_FLAG_DELETE_ON_CLOSE);
        printf("Over/cut_delete_%d\topen=%lu", mapped, ERR(h != BAD));
        if (h != BAD) CloseHandle(h);
        if (s) CloseHandle(s);
        CloseHandle(f);
        printf(" left=%ld", size(L"doc")); drop(L"doc");
        make(L"doc", "abc", 0x20);
        f = opened(L"doc", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0), s = NULL;
        if (mapped) s = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL);
        h = opened(L"doc", GENERIC_WRITE, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE);
        printf(" always=%lu", ERR(h != BAD));
        if (h != BAD) CloseHandle(h);
        if (s) CloseHandle(s);
        CloseHandle(f);
        printf(" left=%ld\n", size(L"doc")); drop(L"doc");
    }
}
static void copies(void)
{
    static const DWORD kinds[] = {0x80, 0x20, 1, 2, 4, 6, 0x100, 0x1000, 0x2000};
    for (unsigned i = 0; i < 9; ++i) {
        printf("Over/copy_%lx\t", kinds[i]);
        for (unsigned j = 0; j < 9; ++j) {
            make(L"from", "from!", kinds[i]); make(L"to", "to", kinds[j]);
            unsigned long e = ERR(CopyFileW(L"from", L"to", FALSE));
            printf(" %lx=%lu,%ld,%lx", kinds[j], e, size(L"to"), GetFileAttributesW(L"to"));
            drop(L"from"); drop(L"to");
        }
        puts("");
    }
    for (unsigned i = 0; i < 9; ++i) {
        make(L"from", "from!", kinds[i]);
        unsigned long e = ERR(CopyFileW(L"from", L"to", TRUE));
        printf("Over/fresh_%lx\t%lu,%ld,%lx\n", kinds[i], e, size(L"to"), GetFileAttributesW(L"to"));
        drop(L"from"); drop(L"to");
    }
}
/* 改名的长度是单数、各种长短，来回很多次，堆不能坏 */
static void halves(void)
{
    struct { BOOLEAN replace; HANDLE root; ULONG length; WCHAR name[64]; } info;
    long bad = 0, moved = 0;
    make(L"doc", "abc", 0x20);
    HANDLE h = opened(L"doc", DELETE | SYNCHRONIZE, OPEN_EXISTING, 0);
    for (int i = 0; i < 20000; ++i) {
        IO_STATUS_BLOCK io;
        memset(&info, 0, sizeof info); info.replace = TRUE; info.length = 1 + 2 * (i % 40);
        for (int k = 0; k < 64; ++k) info.name[k] = 0xfefe;
        if (NtSetInformationFile(h, &io, &info, sizeof info, 10) != (NTSTATUS)0xC000000D) ++bad;
        if (i % 7 == 0) { WCHAR b[300]; if (GetFinalPathNameByHandleW(h, b, 300, 0) == 0) ++moved; }
    }
    CloseHandle(h);
    printf("Over/halves\tbad=%ld moved=%ld left=%ld\n", bad, moved, size(L"doc")); drop(L"doc");
}
static char all[200000], seen[200000];
static long same(HANDLE h, long from, long to)
{
    DWORD n = 0; long wrong = 0;
    SetFilePointer(h, 0, NULL, FILE_BEGIN);
    if (!ReadFile(h, seen, sizeof seen, &n, NULL)) return -1;
    for (long i = 0; i < (long)n; ++i) wrong += seen[i] != (i >= from && i < to ? 0 : 'x');
    return wrong;
}
static void zeros(void)
{
    static const char *const cases[] = {"plain", "other_lock", "other_lock_beside", "own_lock", "shared_lock", "section", "view"};
    memset(all, 'x', sizeof all);
    for (int sparse = 0; sparse < 2; ++sparse) for (int c = 0; c < 7; ++c) {
        DWORD n = 0; FILE_ZERO_DATA_INFORMATION z; OVERLAPPED at = {0}; HANDLE s = NULL; char *view = NULL;
        HANDLE h = opened(L"doc", GENERIC_READ | GENERIC_WRITE, CREATE_NEW, 0);
        HANDLE other = opened(L"doc", GENERIC_READ | GENERIC_WRITE, OPEN_EXISTING, 0);
        WriteFile(h, all, sizeof all, &n, NULL);
        if (sparse) DeviceIoControl(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL);
        at.Offset = c == 2 ? 190000 : 100000;
        if (c == 1 || c == 2 || c == 4) LockFileEx(other, LOCKFILE_FAIL_IMMEDIATELY | (c == 4 ? 0 : LOCKFILE_EXCLUSIVE_LOCK), 0, 10, 0, &at);
        if (c == 3) LockFileEx(h, LOCKFILE_FAIL_IMMEDIATELY | LOCKFILE_EXCLUSIVE_LOCK, 0, 10, 0, &at);
        if (c >= 5) s = CreateFileMappingW(other, NULL, PAGE_READWRITE, 0, 0, NULL);
        if (c == 6) view = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, 0);
        if (view) view[150000] = 'x';
        SetFilePointer(h, 77, NULL, FILE_BEGIN);
        z.FileOffset.QuadPart = 5; z.BeyondFinalZero.QuadPart = 180001;
        unsigned long e = ERR(DeviceIoControl(h, FSCTL_SET_ZERO_DATA, &z, sizeof z, NULL, 0, &n, NULL));
        printf("Over/zero_%d_%s\te=%lu at=%lu", sparse, cases[c], e, SetFilePointer(h, 0, NULL, FILE_CURRENT));
        if (view) printf(" view=%d%d%d%d", view[4], view[5], view[150000], view[180001]);
        if (view) UnmapViewOfFile(view);
        if (s) CloseHandle(s);
        CloseHandle(other);
        if (c == 3) UnlockFileEx(h, 0, 10, 0, &at);
        printf(" wrong=%ld size=%ld\n", same(h, 5, e ? 5 : 180001), size(L"doc"));
        CloseHandle(h); drop(L"doc");
    }
}
/* 隐藏的、别人不让写的、映射着的、只读的凑在一起，先说哪样 */
static void orders(void)
{
    for (int c = 0; c < 8; ++c) {
        HANDLE s = NULL, held;
        make(L"doc", "abc", (c & 1 ? 2 : 0) | (c & 2 ? 0 : 0x20) | (c & 4 ? 1 : 0));
        held = CreateFileW(L"doc", GENERIC_READ, c & 2 ? FILE_SHARE_READ : 7, NULL, OPEN_EXISTING, 0, NULL);
        s = CreateFileMappingW(held, NULL, PAGE_READONLY, 0, 0, NULL);
        printf("Over/order_%s%s%s\talways=%lu cut=%lu", c & 1 ? "hidden_" : "", c & 2 ? "shared_" : "", c & 4 ? "readonly_mapped" : "mapped",
               over(L"doc", CREATE_ALWAYS), over(L"doc", TRUNCATE_EXISTING));
        CloseHandle(s);
        printf(" unmapped=%lu,%lu\n", over(L"doc", CREATE_ALWAYS), over(L"doc", TRUNCATE_EXISTING));
        CloseHandle(held); drop(L"doc");
    }
}
static void hints(void)
{
    static const DWORD access[] = {GENERIC_READ, GENERIC_WRITE, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_WRITE_DATA, DELETE};
    make(L"doc", "abc", 0x20);
    printf("Over/hints\t");
    for (unsigned i = 0; i < 6; ++i) {
        IO_STATUS_BLOCK io; ULONG value[2] = {0xa5a5a5a5, 0};
        HANDLE h = opened(L"doc", access[i], OPEN_EXISTING, 0);
        printf(" %lx=%08lx", access[i], (unsigned long)NtQueryInformationFile(h, &io, value, 4, 43));
        CloseHandle(h);
    }
    puts(""); drop(L"doc");
}
int main(void)
{
    WCHAR dir[MAX_PATH], name[MAX_PATH];
    setvbuf(stdout, NULL, _IONBF, 0);
    GetTempPathW(MAX_PATH, dir); wsprintfW(name, L"%sover-%lu", dir, GetCurrentProcessId());
    CreateDirectoryW(name, NULL); SetCurrentDirectoryW(name);
    modules(); cut_and_delete(); copies(); halves(); zeros(); orders(); hints();
    SetCurrentDirectoryW(dir); printf("Over/clean\t%d\n", RemoveDirectoryW(name));
    return 0;
}
