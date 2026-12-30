/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands「where」。默认先当前目录再 PATH，没写扩展名再试 PATHEXT。
 * /q 只答 0 或 1。/r 遍历目录，$变量: 和 路径: 只搜指定的位置。 */
#include "paths.h"

static BOOL quiet, quote, times, found, failed;
static WCHAR extensions[32768], places[32768];

static void show(const WCHAR *dir, WIN32_FIND_DATAW *data)
{
    if (data->dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) return;
    found = TRUE;
    if (quiet) return;
    WCHAR *path = join(dir, data->cFileName);
    if (!path) { failed = TRUE; return; }
    if (times) {
        FILETIME local;
        SYSTEMTIME t;
        WCHAR size[32], date[128], time[128];
        ULONGLONG n = ((ULONGLONG)data->nFileSizeHigh << 32) | data->nFileSizeLow;
        _snwprintf(size, ARRAYSIZE(size), L"%I64u ", n);
        /* 微软 FileTimeToLocalFileTime、GetDateFormatW 和 GetTimeFormatW。 */
        if (!FileTimeToLocalFileTime(&data->ftLastWriteTime, &local) ||
            !FileTimeToSystemTime(&local, &t) ||
            !GetDateFormatW(LOCALE_USER_DEFAULT, DATE_SHORTDATE, &t, NULL, date, ARRAYSIZE(date)) ||
            !GetTimeFormatW(LOCALE_USER_DEFAULT, TIME_NOSECONDS, &t, NULL, time, ARRAYSIZE(time)) ||
            !put(size) || !put(date) || !put(L" ") || !put(time) || !put(L" ")) failed = TRUE;
    }
    if ((quote && !put(L"\"")) || !put(path) || !put(quote ? L"\"\r\n" : L"\r\n")) failed = TRUE;
    free(path);
}

static void search(const WCHAR *dir, const WCHAR *pattern, const WCHAR *suffix, size_t len)
{
    WCHAR *name = join(dir, pattern);
    if (!name) { failed = TRUE; return; }
    if (len) {
        size_t n = wcslen(name);
        WCHAR *longer = realloc(name, (n+len+1) * sizeof(WCHAR));
        if (!longer) { free(name); failed = TRUE; return; }
        name = longer;
        wmemcpy(name+n, suffix, len);
        name[n+len] = 0;
    }
    WIN32_FIND_DATAW item;
    HANDLE h = FindFirstFileW(name, &item);
    free(name);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        show(dir, &item);
    } while (!(quiet && found) && FindNextFileW(h, &item));
    FindClose(h);
}

static void walk(const WCHAR *dir, const WCHAR *pattern, BOOL recurse, unsigned depth)
{
    if (depth > 256) { failed = TRUE; return; }
    search(dir, pattern, NULL, 0);
    if (!wcschr(pattern, '.') && !wcschr(pattern, '*')) {
        for (const WCHAR *p = extensions; *p && !(quiet && found); ) {
            size_t n = wcscspn(p, L";");
            if (n) search(dir, pattern, p, n);
            p += n;
            if (*p) p++;
        }
    }
    if (!recurse || (quiet && found)) return;
    WCHAR *mask = join(dir, L"*");
    if (!mask) { failed = TRUE; return; }
    WIN32_FIND_DATAW item;
    HANDLE h = FindFirstFileW(mask, &item);
    free(mask);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        if (!(item.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ||
            (item.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) || dots(item.cFileName)) continue;
        WCHAR *child = join(dir, item.cFileName);
        if (child) walk(child, pattern, TRUE, depth+1);
        else failed = TRUE;
        free(child);
    } while (!(quiet && found) && FindNextFileW(h, &item));
    FindClose(h);
}

static void locate(WCHAR *pattern, const WCHAR *root)
{
    WCHAR *colon = wcsrchr(pattern, ':');
    WCHAR *dirs = NULL;
    const WCHAR *env = NULL;
    if (colon && (colon != pattern+1 || (colon[1] != '\\' && colon[1] != '/'))) {
        if (root || !colon[1]) { failed = TRUE; return; }
        *colon = 0;
        if (*pattern == '$') env = pattern+1;
        else dirs = pattern;
        pattern = colon+1;
    } else if (!root) {
        WCHAR *part = pattern + wcslen(pattern);
        while (part > pattern && part[-1] != '\\' && part[-1] != '/') part--;
        if (part != pattern) {
            dirs = pattern;
            WCHAR *name = _wcsdup(part);
            *part = 0;
            WCHAR *dir = absolute(dirs);
            if (dir && name && *name) walk(dir, name, FALSE, 0);
            free(name);
            free(dir);
            return;
        }
        WCHAR *cwd = absolute(L".");
        if (cwd) walk(cwd, pattern, FALSE, 0);
        free(cwd);
        env = L"PATH";
    }
    if (wcspbrk(pattern, L"\\/")) { failed = TRUE; return; }
    if (root) {
        WCHAR *dir = absolute(root);
        if (dir) walk(dir, pattern, TRUE, 0);
        free(dir);
        return;
    }
    if (env) {
        DWORD n = GetEnvironmentVariableW(env, places, ARRAYSIZE(places));
        if (!n || n >= ARRAYSIZE(places)) return;
        dirs = places;
    }
    while (dirs && *dirs && !(quiet && found)) {
        WCHAR *next = wcschr(dirs, ';');
        if (next) *next++ = 0;
        size_t n = wcslen(dirs);
        if (n >= 2 && dirs[0] == '"' && dirs[n-1] == '"') { dirs[n-1] = 0; dirs++; }
        WCHAR *dir = *dirs ? absolute(dirs) : NULL;
        if (dir) walk(dir, pattern, FALSE, 0);
        free(dir);
        dirs = next;
    }
}

int wmain(int argc, WCHAR **argv)
{
    const WCHAR *root = NULL;
    int patterns = 0;
    for (int i = 1; i < argc; i++) {
        WCHAR *arg = argv[i];
        if (same(arg,L"/?")) return !put(L"where [/r <Dir>] [/q] [/f] [/t] [$<ENV>:|<Path>:]<Pattern> [...]\r\n");
        if (same(arg,L"/q")) quiet = TRUE;
        else if (same(arg,L"/f")) quote = TRUE;
        else if (same(arg,L"/t")) times = TRUE;
        else if (same(arg,L"/r") && !root && i+1 < argc) root = argv[++i];
        else if (*arg == '/' || !*arg) return 1;
        else argv[++patterns] = arg;
    }
    if (GetEnvironmentVariableW(L"PATHEXT", extensions, ARRAYSIZE(extensions)) >= ARRAYSIZE(extensions))
        extensions[0] = 0;
    for (int i = 1; i <= patterns && !(quiet && found); i++) locate(argv[i], root);
    if (!quiet && !found) report(patterns ? ERROR_FILE_NOT_FOUND : ERROR_INVALID_PARAMETER, NULL);
    return !found || failed;
}
