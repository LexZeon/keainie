// SPDX-License-Identifier: MIT
// 据微软 MultiByteToWideChar、GetFullPathNameW、LoadLibraryW、GetProcAddress。
// 不打印本机路径。契约名能否打开、重开以及错误码只记录。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failed;
static void check(const char *name, int ok)
{
    printf("%s %d\n", name, !!ok);
    failed |= !ok;
}

static void library(unsigned i, const WCHAR *name)
{
    SetLastError(777);
    HMODULE a = LoadLibraryExW(name, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    DWORD e = a ? 0 : GetLastError();
    printf("load %u %d %lu\n", i, !!a, e);
    if (!a) return;
    HMODULE b = LoadLibraryExW(name, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    FARPROC p = GetProcAddress(a, "Sleep");
    FARPROC miss = GetProcAddress(a, "B126NoSuchExport");
    e = miss ? 0 : GetLastError();
    printf("again %u %d sleep=%d miss=%d,%lu\n", i, a == b, !!p, !!miss, e);
    check("unknown", !miss);
    if (b) FreeLibrary(b);
    if (p) check("kept", GetProcAddress(a, "Sleep") == p);
    FreeLibrary(a);
}

int main(void)
{
    const char in[] = "A\xf0\x9f\x98\x80";
    WCHAR out[5] = {0};
    check("count", MultiByteToWideChar(CP_UTF8, 0, in, -1, NULL, 0) == 4);
    check("bytes", MultiByteToWideChar(CP_UTF8, 0, in, 5, NULL, 0) == 3);
    int n = MultiByteToWideChar(CP_UTF8, 0, in, -1, out, 3);
    DWORD error = GetLastError();
    check("short", !n && error == ERROR_INSUFFICIENT_BUFFER);
    out[4] = 77;
    n = MultiByteToWideChar(CP_UTF8, 0, in, -1, out, 4);
    check("exact", n == 4 && out[0] == 65 && out[1] == 0xd83d && out[2] == 0xde00 &&
          !out[3] && out[4] == 77);
    n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, in, 4, out, 4);
    error = GetLastError();
    check("cut", !n && error == ERROR_NO_UNICODE_TRANSLATION);
    n = MultiByteToWideChar(CP_UTF8, 0, in, 4, out, 4);
    printf("replace %d %d\n", n, n == 2 && out[1] == 0xfffd);
    const WCHAR *relative = L".\\a\\..\\b126.txt";
    DWORD need = GetFullPathNameW(relative, 0, NULL, NULL);
    if (!need || need > 32768) return 2;
    WCHAR *s = calloc(need + 1, sizeof *s), *part = NULL;
    if (!s) return 2;
    s[need] = 77;
    check("path-short", GetFullPathNameW(relative, need - 1, s, NULL) == need);
    DWORD length = GetFullPathNameW(relative, need, s, &part);
    check("path", length == need - 1 && s[need] == 77 && !s[length] && part && !wcscmp(part, L"b126.txt"));
    free(s);
    library(0, L"kernel32.dll");
    library(1, L"api-ms-win-core-synch-l1-2-0.dll");
    library(2, L"api-ms-win-b126-absent-l1-1-0.dll");
    library(3, L"b126-absent.dll");
    return failed;
}
