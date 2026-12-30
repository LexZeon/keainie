// SPDX-License-Identifier: MIT
// 微软 CopyFileExW、CopyProgressRoutine。问普通文件开始、每块写完、停止和取消时的进度与两头内容。
// 在空目录运行。每次只建一个子目录，若已存在就退出。不假定块大小。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum mode { complete, ansi, quiet, cancel_start, cancel_part, stop_part, stop_last, by_flag,
            quiet_flag, pre_cancel, pre_existing, no_overwrite, zero, nested, readonly_cancel, count };
static const char *const tags[] = { "copy", "ansi", "quiet", "cancel-start", "cancel-part", "stop-part",
    "stop-last", "flag", "quiet-flag", "pre", "pre-existing", "exists", "empty", "nested", "readonly" };
static unsigned char data[1048583], buf[sizeof(data) + 1];
static struct state {
    enum mode mode;
    BOOL cancel;
    unsigned starts, chunks, invalid, inner;
    LONGLONG size, last;
} s;

static BOOL put(const WCHAR *path, DWORD size)
{
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n;
    BOOL ok = WriteFile(h, data, size, &n, NULL) && n == size;
    return CloseHandle(h) && ok;
}

/* -1 是名字没了，-2 是没法读或正文不符。 */
static int contents(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? -1 : -2;
    DWORD n;
    BOOL ok = ReadFile(h, buf, sizeof(buf), &n, NULL);
    if (!CloseHandle(h) || !ok || n > sizeof(data) || memcmp(data, buf, n)) return -2;
    return (int)n;
}

static DWORD CALLBACK progress(LARGE_INTEGER total, LARGE_INTEGER done, LARGE_INTEGER stream,
                               LARGE_INTEGER part, DWORD number, DWORD reason, HANDLE in, HANDLE out, void *arg)
{
    LARGE_INTEGER size;
    if (arg != &s || total.QuadPart != s.size || stream.QuadPart != s.size || number != 1 ||
        done.QuadPart != part.QuadPart || done.QuadPart > s.size ||
        !GetFileSizeEx(in, &size) || size.QuadPart != s.size || GetFileType(out) != FILE_TYPE_DISK)
        ++s.invalid;
    if (reason == CALLBACK_STREAM_SWITCH)
    {
        if (s.starts++ || s.chunks || done.QuadPart) ++s.invalid;
        if (s.mode == cancel_start) return PROGRESS_CANCEL;
        if (s.mode == quiet) return PROGRESS_QUIET;
        if (s.mode == nested)
            s.inner = CopyFileA("from", "nested", TRUE) && contents(L"nested") == s.size;
    }
    else if (reason == CALLBACK_CHUNK_FINISHED)
    {
        if (!s.starts || done.QuadPart <= s.last) ++s.invalid;
        ++s.chunks;
        s.last = done.QuadPart;
        if (s.mode == cancel_part || s.mode == readonly_cancel) return PROGRESS_CANCEL;
        if (s.mode == stop_part || (s.mode == stop_last && s.last == s.size)) return PROGRESS_STOP;
        if (s.mode == by_flag || s.mode == quiet_flag) s.cancel = TRUE;
        if (s.mode == quiet_flag) return PROGRESS_QUIET;
    }
    else ++s.invalid;
    SetLastError(1234);
    return PROGRESS_CONTINUE;
}

static BOOL clear_file(const WCHAR *name)
{
    if (GetFileAttributesW(name) == INVALID_FILE_ATTRIBUTES) return GetLastError() == ERROR_FILE_NOT_FOUND;
    return SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL) && DeleteFileW(name);
}

#ifdef KEAINIE_TEST
/* 据微软 CopyProgressRoutine。只查底座回归，空文件回调次数、预取消保留旧稿等另取真机答卷。 */
static unsigned failed;
static BOOL check(BOOL ok, DWORD err, int from, int to)
{
    if (s.invalid || from != s.size) return FALSE;
    if (s.mode == no_overwrite) return !ok && err == ERROR_FILE_EXISTS && to == 3 && !s.starts;
    if (s.mode == pre_cancel || s.mode == pre_existing)
        return !ok && err == ERROR_REQUEST_ABORTED && !s.starts && to == (s.mode == pre_cancel ? -1 : 3);
    if (s.starts != 1) return FALSE;
    switch (s.mode)
    {
    case quiet: case zero: return ok && to == from && !s.chunks;
    case complete: case ansi: case nested:
        return ok && to == from && s.last == from && s.chunks && (s.mode != nested || s.inner);
    default: break;
    }
    if (ok || err != ERROR_REQUEST_ABORTED) return FALSE;
    if (s.mode == cancel_start) return !s.chunks && to == -1;
    if (s.mode == stop_last) return s.chunks && s.last == from && to == from;
    return s.chunks == 1 && s.last < from && to == (s.mode == stop_part ? s.last : -1);
}
#endif

static BOOL one(enum mode m)
{
    BOOL preset = m == pre_cancel || m == pre_existing;
    BOOL existing = m == pre_existing || m == no_overwrite;
    s = (struct state){ .mode = m, .cancel = preset, .size = m == zero ? 0 : sizeof(data) };
    if (!put(L"from", (DWORD)s.size) || (existing && !put(L"to", 3)) ||
        (m == readonly_cancel && !SetFileAttributesW(L"from", FILE_ATTRIBUTE_READONLY))) return FALSE;
    SetLastError(0);
    BOOL ok = m == ansi ? CopyFileExA("from", "to", progress, &s, NULL, 0) :
        CopyFileExW(L"from", L"to", preset ? NULL : progress, &s, &s.cancel,
                    m == no_overwrite ? COPY_FILE_FAIL_IF_EXISTS : 0);
    DWORD err = ok ? 0 : GetLastError();
    int from = contents(L"from"), to = contents(L"to");
    printf("%s ok=%d err=%lu from=%d to=%d starts=%u chunks=%u last=%lld bad=%u inner=%u\n",
           tags[m], ok, err, from, to, s.starts, s.chunks, s.last, s.invalid, s.inner);
#ifdef KEAINIE_TEST
    if (!check(ok, err, from, to)) ++failed;
#endif
    return clear_file(L"nested") && clear_file(L"from") && clear_file(L"to");
}

int main(void)
{
    if (!CreateDirectoryW(L"copy-progress", NULL) || !SetCurrentDirectoryW(L"copy-progress")) return 2;
    for (unsigned i = 0; i < sizeof(data); ++i) data[i] = i % 251;
    for (enum mode m = complete; m < count; ++m) if (!one(m)) return 3;
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"copy-progress")) return 4;
#ifdef KEAINIE_TEST
    printf("copy-progress failed=%u/%d\n", failed, count);
    if (failed) return 1;
#endif
    return 0;
}
