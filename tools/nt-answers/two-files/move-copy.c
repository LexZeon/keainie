// SPDX-License-Identifier: MIT
// 微软 CopyFileW、MoveFileWithProgressW、CopyProgressRoutine，真机 keep.c 第十七组。
// --local 在临时目录问复制到同名、硬链接和正常覆盖。另给两个不同卷的测试目录，问复制中换稿、取消和停止。
// 只动本次新建的两个子目录。在 Windows 命令提示符运行，编译参数 -municode -O1 -static。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static WCHAR src[MAX_PATH], dst[MAX_PATH], saved[MAX_PATH];
static unsigned char data[1048583], buf[sizeof(data) + 1];
static int attempted, moved, replaced;
static DWORD move_error;
static LONGLONG last;

static BOOL put(const WCHAR *path, const void *bytes, DWORD size)
{
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n;
    BOOL ok = WriteFile(h, bytes, size, &n, NULL) && n == size;
    return CloseHandle(h) && ok;
}

static const char *read_back(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? "-" : "open";
    DWORD n;
    BOOL ok = ReadFile(h, buf, sizeof(buf), &n, NULL);
    if (!CloseHandle(h) || !ok) return "read";
    if (n == 3 && !memcmp(buf, "new", 3)) return "new";
    if (n != sizeof(data) || memcmp(buf, data, n)) return "other";
    return GetFileAttributesW(path) & FILE_ATTRIBUTE_READONLY ? "ro" : "full";
}

static DWORD CALLBACK progress(LARGE_INTEGER total, LARGE_INTEGER done, LARGE_INTEGER stream,
                               LARGE_INTEGER part, DWORD number, DWORD reason, HANDLE in, HANDLE out, void *arg)
{
    (void)total; (void)stream; (void)part; (void)number; (void)in; (void)out;
    if (arg && reason == CALLBACK_CHUNK_FINISHED)
    {
        last = done.QuadPart;
        return *(const DWORD *)arg;
    }
    if (!arg && !attempted && reason == CALLBACK_CHUNK_FINISHED)
    {
        attempted = 1;
        moved = MoveFileW(src, saved);
        if (moved) replaced = put(src, "new", 3);
        else move_error = GetLastError();
    }
    return PROGRESS_CONTINUE;
}

static BOOL clear_file(const WCHAR *path)
{
    DWORD attrs = GetFileAttributesW(path);
    if (attrs == INVALID_FILE_ATTRIBUTES) return GetLastError() == ERROR_FILE_NOT_FOUND;
    if ((attrs & FILE_ATTRIBUTE_READONLY) && !SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL)) return FALSE;
    return DeleteFileW(path);
}

static BOOL one(const char *tag, int mode)
{
    if (!put(src, data, sizeof(data))) return FALSE;
    BOOL ok;
    DWORD action = mode == 6 ? PROGRESS_CANCEL : PROGRESS_STOP;
    last = 0;
    SetLastError(0);
    switch (mode)
    {
    case 0: ok = CopyFileW(src, src, FALSE); break;
    case 1:
        if (!CreateHardLinkW(dst, src, NULL)) return FALSE;
        ok = CopyFileW(src, dst, FALSE);
        break;
    case 2:
        if (!put(dst, "new", 3)) return FALSE;
        ok = CopyFileW(src, dst, FALSE);
        break;
    case 3: ok = MoveFileExW(src, dst, MOVEFILE_COPY_ALLOWED); break;
    case 4:
        if (!SetFileAttributesW(src, FILE_ATTRIBUTE_READONLY)) return FALSE;
        ok = MoveFileExW(src, dst, MOVEFILE_COPY_ALLOWED);
        break;
    case 5: ok = MoveFileWithProgressW(src, dst, progress, NULL, MOVEFILE_COPY_ALLOWED); break;
    default: ok = MoveFileWithProgressW(src, dst, progress, &action, MOVEFILE_COPY_ALLOWED); break;
    }
    DWORD error = ok ? 0 : GetLastError();
    const char *from = read_back(src), *to = read_back(dst), *old = read_back(saved);
    if (mode >= 6)
    {
        WIN32_FILE_ATTRIBUTE_DATA info;
        BOOL found = GetFileAttributesExW(dst, GetFileExInfoStandard, &info);
        printf("%s ok=%d err=%lu src=%s dst=%s last=%lld length=%lld\n",
               tag, ok, error, from, to, last, found ? (LONGLONG)info.nFileSizeLow : -1);
    }
    else
        printf("%s ok=%d err=%lu src=%s dst=%s saved=%s callback=%d moved=%d err=%lu replaced=%d\n",
               tag, ok, error, from, to, old, attempted, moved, move_error, replaced);
    return clear_file(dst) && clear_file(src) && clear_file(saved);
}

static BOOL prepare(WCHAR *dir, const WCHAR *parent)
{
    if (wcslen(parent) > MAX_PATH - 64 || parent[1] != L':' || parent[2] != L'\\') return FALSE;
    int n = swprintf(dir, MAX_PATH, L"%ls\\move-copy-%lu-%lu", parent, GetCurrentProcessId(), GetTickCount());
    return n > 0 && CreateDirectoryW(dir, NULL);
}

int wmain(int argc, WCHAR **argv)
{
    WCHAR temp[MAX_PATH], a[MAX_PATH], b[MAX_PATH];
    BOOL local = argc == 2 && !wcscmp(argv[1], L"--local");
    if (local)
    {
        DWORD n = GetTempPathW(MAX_PATH, temp);
        if (!n || n >= MAX_PATH) return 2;
    }
    else if (argc != 3 || !*argv[1] || !*argv[2] || !wcsnicmp(argv[1], argv[2], 1)) return 2;
    if (!prepare(a, local ? temp : argv[1])) return 3;
    if (!local && !prepare(b, argv[2])) { RemoveDirectoryW(a); return 4; }
    if (swprintf(src, MAX_PATH, L"%ls\\from.bin", a) < 0 ||
        swprintf(saved, MAX_PATH, L"%ls\\saved.bin", a) < 0 ||
        swprintf(dst, MAX_PATH, L"%ls\\to.bin", local ? a : b) < 0) return 5;
    for (unsigned i = 0; i < sizeof(data); ++i) data[i] = i % 251;
    BOOL ok = local ? one("self", 0) && one("alias", 1) && one("overwrite", 2)
                    : one("move", 3) && one("readonly", 4) && one("swap", 5) &&
                      one("cancel", 6) && one("stop", 7);
    if (!ok || !RemoveDirectoryW(a) || (!local && !RemoveDirectoryW(b))) return 6;
    return 0;
}
