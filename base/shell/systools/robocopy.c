/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands「robocopy」的本地复制、筛选、重试和返回码表。
 * 只在 Win32 文件命名空间工作，不转交宿主。没有实现的选项（特别是删除、改权限）
 * 在打开目标前报失败。/l 也走相同的比较，但绝不建目录和写文件。 */
#include "paths.h"
#include <shlwapi.h>

struct filters { const WCHAR **items; int count; };
static struct filters files, xf, xd;
static BOOL recursive, empty, list, no_files, no_dirs, no_summary, skip_links;
static BOOL xo, xn, xc, xx, xl, include_same, tweaked;
static DWORD retries = 1000000, pause_ms = 30000;
static ULONGLONG levels = 256, min_size, max_size = ~0ULL;
static unsigned copied, extra, errors;

static void fail(DWORD error, const WCHAR *path)
{
    errors++;
    report(error, path);
}

static BOOL options(int argc, WCHAR **argv)
{
    const WCHAR **items = calloc((size_t)argc * 3, sizeof(*items));
    if (!items) return FALSE;
    files.items = items;
    xf.items = items+argc;
    xd.items = items+2*argc;
    struct filters *patterns = &files;
    for (int i = 3; i < argc; i++) {
        const WCHAR *a = argv[i];
        if (*a != '/') {
            if (!patterns || !*a) return FALSE;
            patterns->items[patterns->count++] = a;
            continue;
        }
        patterns = NULL;
        ULONGLONG v;
        if (same(a,L"/s")) recursive = TRUE;
        else if (same(a,L"/e")) recursive = empty = TRUE;
        else if (same(a,L"/l")) list = TRUE;
        else if (same(a,L"/nfl")) no_files = TRUE;
        else if (same(a,L"/ndl")) no_dirs = TRUE;
        else if (same(a,L"/njs")) no_summary = TRUE;
        else if (same(a,L"/xj")) skip_links = TRUE;
        else if (same(a,L"/xo")) xo = TRUE;
        else if (same(a,L"/xn")) xn = TRUE;
        else if (same(a,L"/xc")) xc = TRUE;
        else if (same(a,L"/xx")) xx = TRUE;
        else if (same(a,L"/xl")) xl = TRUE;
        else if (same(a,L"/is")) include_same = TRUE;
        else if (same(a,L"/it")) tweaked = TRUE;
        else if (same(a,L"/xf") || same(a,L"/xd")) {
            if (i+1 == argc || argv[i+1][0] == '/') return FALSE;
            patterns = same(a,L"/xf") ? &xf : &xd;
        } else if (!_wcsnicmp(a,L"/r:",3) && number(a+3, MAXDWORD, &v)) retries = (DWORD)v;
        else if (!_wcsnicmp(a,L"/w:",3) && number(a+3, MAXDWORD/1000, &v)) pause_ms = (DWORD)v*1000;
        else if (!_wcsnicmp(a,L"/lev:",5) && number(a+5, 256, &v) && v) levels = v;
        else if (!_wcsnicmp(a,L"/min:",5) && number(a+5, ~0ULL, &v)) min_size = v;
        else if (!_wcsnicmp(a,L"/max:",5) && number(a+5, ~0ULL, &v)) max_size = v;
        else if (!same(a,L"/copy:dat") && !same(a,L"/dcopy:da") && !same(a,L"/np") &&
                 !same(a,L"/njh") && !same(a,L"/fp")) return FALSE;
    }
    return TRUE;
}

/* 微软 PathMatchSpecW。文件筛选既可给名字，也可给完整路径。 */
static BOOL matches(const struct filters *set, const WCHAR *path, const WCHAR *name)
{
    for (int i = 0; i < set->count; i++) {
        const WCHAR *pattern = set->items[i];
        if (PathMatchSpecW(wcschr(pattern, '\\') ? path : name, pattern)) return TRUE;
    }
    return FALSE;
}

static BOOL selected(const WCHAR *path, WIN32_FIND_DATAW *item)
{
    if (dots(item->cFileName)) return FALSE;
    if (item->dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
        return recursive && !matches(&xd, path, item->cFileName);
    ULONGLONG size = ((ULONGLONG)item->nFileSizeHigh << 32) | item->nFileSizeLow;
    return size >= min_size && size <= max_size && !matches(&xf, path, item->cFileName) &&
           (!files.count || matches(&files, path, item->cFileName));
}

/* 微软 CreateDirectoryW、GetFileAttributesW。逐级检查，目标已有重解析点时不往里写。
 * /s 到有文件才建上层，/e 空目录也建。 */
static BOOL prepare(WCHAR *dir, BOOL create)
{
    for (WCHAR *p = dir+3; ; p++) {
        if (*p && *p != '\\') continue;
        WCHAR saved = *p;
        *p = 0;
        DWORD attr = GetFileAttributesW(dir);
        if (attr == INVALID_FILE_ATTRIBUTES) {
            DWORD err = GetLastError();
            if (err != ERROR_PATH_NOT_FOUND && err != ERROR_FILE_NOT_FOUND) {
                fail(err, dir);
                *p = saved;
                return FALSE;
            }
            if (!create || list) { *p = saved; return TRUE; }
            if (!CreateDirectoryW(dir, NULL)) {
                fail(GetLastError(), dir);
                *p = saved;
                return FALSE;
            }
        } else if (!(attr & FILE_ATTRIBUTE_DIRECTORY) || (attr & FILE_ATTRIBUTE_REPARSE_POINT)) {
            fail(ERROR_DIRECTORY, dir);
            *p = saved;
            return FALSE;
        }
        *p = saved;
        if (!saved) break;
    }
    return TRUE;
}

static BOOL absent(void)
{
    DWORD e = GetLastError();
    return e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND;
}

static void extras(const WCHAR *src, const WCHAR *dst)
{
    WCHAR *mask = join(dst, L"*");
    if (!mask) { fail(ERROR_FILENAME_EXCED_RANGE, dst); return; }
    WIN32_FIND_DATAW item;
    HANDLE h = FindFirstFileW(mask, &item);
    DWORD err = GetLastError();
    free(mask);
    if (h == INVALID_HANDLE_VALUE) {
        if (err != ERROR_FILE_NOT_FOUND && err != ERROR_PATH_NOT_FOUND) fail(err, dst);
        return;
    }
    do {
        WCHAR *path = join(src, item.cFileName);
        if (!path) { fail(ERROR_FILENAME_EXCED_RANGE, src); continue; }
        if (selected(path, &item) && GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) {
            if (absent()) extra++;
            else fail(GetLastError(), path);
        }
        free(path);
    } while (FindNextFileW(h, &item));
    if (GetLastError() != ERROR_NO_MORE_FILES) fail(GetLastError(), dst);
    FindClose(h);
}

/* 微软 CompareFileTime、CopyFileW。相同时刻还要比长度；/it 和 /is 分开处理。 */
static void one_file(WCHAR *dir, const WCHAR *from, const WCHAR *to, WIN32_FIND_DATAW *data)
{
    WIN32_FILE_ATTRIBUTE_DATA old;
    if (GetFileAttributesExW(to, GetFileExInfoStandard, &old)) {
        if (old.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) {
            fail(ERROR_ACCESS_DENIED, to);
            return;
        }
        LONG cmp = CompareFileTime(&data->ftLastWriteTime, &old.ftLastWriteTime);
        if ((cmp < 0 && xo) || (cmp > 0 && xn)) return;
        if (!cmp) {
            if (old.nFileSizeHigh != data->nFileSizeHigh || old.nFileSizeLow != data->nFileSizeLow) {
                if (xc) return;
            } else if (old.dwFileAttributes == data->dwFileAttributes ? !include_same : !tweaked) return;
        }
    } else if (!absent()) { fail(GetLastError(), to); return; }
    else if (xl) return;
    if (!no_files) { put(from); put(L"\r\n"); }
    if (list) return;
    if (!prepare(dir, TRUE)) return;
    for (DWORD attempt = 0; ; attempt++) {
        if (CopyFileW(from, to, FALSE)) { copied++; return; }
        DWORD err = GetLastError();
        /* 只重试临时占用，参数错、磁盘满等立即失败。 */
        if (attempt == retries || (err != ERROR_SHARING_VIOLATION && err != ERROR_LOCK_VIOLATION)) {
            fail(err, to);
            return;
        }
        Sleep(pause_ms);
    }
}

/* 微软 robocopy /dcopy:DA 和 SetFileAttributesW。新建目录在子项复制完后才设属性，
 * 以免只读属性影响后续复制。/s 跳过的空目录、/l 模拟、目标原有目录都不改。 */
static void directory_attributes(const WCHAR *src, const WCHAR *dst)
{
    DWORD mask = FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM |
                 FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
    DWORD to = GetFileAttributesW(dst);
    if (to == INVALID_FILE_ATTRIBUTES) {
        if (!absent()) fail(GetLastError(), dst);
        return;
    }
    if (!(to & FILE_ATTRIBUTE_DIRECTORY) || (to & FILE_ATTRIBUTE_REPARSE_POINT)) {
        fail(ERROR_DIRECTORY, dst);
        return;
    }
    DWORD from = GetFileAttributesW(src);
    if (from == INVALID_FILE_ATTRIBUTES) { fail(GetLastError(), src); return; }
    if (!((from ^ to) & mask)) return;
    if (!SetFileAttributesW(dst, (from & mask) ? from & mask : FILE_ATTRIBUTE_NORMAL))
        fail(GetLastError(), dst);
}

static void tree(const WCHAR *src, WCHAR *dst, unsigned depth)
{
    if (depth > 256) { fail(ERROR_FILENAME_EXCED_RANGE, src); return; }
    BOOL missing = GetFileAttributesW(dst) == INVALID_FILE_ATTRIBUTES && absent();
    if (xl && missing) return;
    if (!prepare(dst, empty || depth == 1)) return;
    if (!no_dirs) { put(src); put(L"\\\r\n"); }
    if (!xx) extras(src, dst);
    WCHAR *mask = join(src, L"*");
    if (!mask) { fail(ERROR_FILENAME_EXCED_RANGE, src); return; }
    WIN32_FIND_DATAW data;
    HANDLE h = FindFirstFileW(mask, &data);
    DWORD err = GetLastError();
    free(mask);
    if (h == INVALID_HANDLE_VALUE) {
        if (err != ERROR_FILE_NOT_FOUND) fail(err, src);
        else if (missing && !list) directory_attributes(src, dst);
        return;
    }
    do {
        if (dots(data.cFileName)) continue;
        WCHAR *from = join(src, data.cFileName), *to = join(dst, data.cFileName);
        if (!from || !to) fail(ERROR_FILENAME_EXCED_RANGE, src);
        else if (selected(from, &data)) {
            if (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) {
                if (!skip_links) fail(ERROR_NOT_SUPPORTED, from);
            } else if (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
                if (depth < levels) tree(from, to, depth+1);
                else if (depth == 256) fail(ERROR_FILENAME_EXCED_RANGE, from);
            } else one_file(dst, from, to, &data);
        }
        free(from);
        free(to);
    } while (FindNextFileW(h, &data));
    if (GetLastError() != ERROR_NO_MORE_FILES) fail(GetLastError(), src);
    FindClose(h);
    if (missing && !list) directory_attributes(src, dst);
}

static BOOL nested(const WCHAR *parent, const WCHAR *child)
{
    size_t n = wcslen(parent);
    return !_wcsnicmp(parent, child, n) && (!child[n] || child[n] == '\\' || parent[n-1] == '\\');
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 2 && same(argv[1], L"/?")) {
        put(L"robocopy <src> <dst> [*.* ...] [/s|/e] [/lev:n] [/xf ...] [/xd ...] [/l]\r\n"
            L"[/xo] [/xn] [/xc] [/xx] [/xl] [/is] [/it] [/xj] [/min:n] [/max:n] [/r:n] [/w:n]\r\n"
            L"[/nfl] [/ndl] [/njh] [/njs] [/np] [/fp] [/copy:DAT] [/dcopy:DA]\r\n");
        return 0;
    }
    if (argc < 3 || !options(argc, argv)) { report(ERROR_INVALID_PARAMETER, NULL); return 8; }
    WCHAR *src = absolute(argv[1]), *dst = absolute(argv[2]);
    if (!src || !dst || src[1] != ':' || dst[1] != ':' || src[2] != '\\' || dst[2] != '\\' ||
        nested(src, dst) || nested(dst, src)) fail(ERROR_INVALID_PARAMETER, NULL);
    else {
        DWORD attrs = GetFileAttributesW(src);
        if (attrs == INVALID_FILE_ATTRIBUTES) fail(GetLastError(), src);
        else if (!(attrs & FILE_ATTRIBUTE_DIRECTORY) || (attrs & FILE_ATTRIBUTE_REPARSE_POINT))
            fail(ERROR_DIRECTORY, src);
        else tree(src, dst, 1);
    }
    if (!no_summary) {
        WCHAR summary[80];
        _snwprintf(summary, ARRAYSIZE(summary), L"%u +%u !%u\r\n", copied, extra, errors);
        put(summary);
    }
    free(src);
    free(dst);
    free(files.items);
    return errors ? 8 : (copied ? 1 : 0) | (extra ? 2 : 0);
}
