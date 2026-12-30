/* SPDX-License-Identifier: MIT
 * 微软 GetFullPathNameW、FindFirstFileW。按需分配，目录树不跟进重解析点。 */
#pragma once
#include "common.h"

static inline WCHAR *absolute(const WCHAR *input)
{
    DWORD n = GetFullPathNameW(input, 0, NULL, NULL);
    WCHAR *p = n && n <= 32768 ? malloc(n * sizeof(WCHAR)) : NULL;
    if (!p) return NULL;
    DWORD len = GetFullPathNameW(input, n, p, NULL);
    if (len && len < n) {
        while (len > 3 && p[len-1] == '\\') p[--len] = 0;
        return p;
    }
    free(p);
    return NULL;
}

static inline WCHAR *join(const WCHAR *dir, const WCHAR *name)
{
    size_t a = wcslen(dir), b = wcslen(name);
    if (!a || a + b >= 32767) return NULL;
    WCHAR *path = malloc((a+b+2) * sizeof(WCHAR));
    if (!path) return NULL;
    wmemcpy(path, dir, a);
    if (dir[a-1] != '\\' && dir[a-1] != '/') path[a++] = '\\';
    wmemcpy(path+a, name, b+1);
    return path;
}

static inline BOOL dots(const WCHAR *s)
{
    return !wcscmp(s, L".") || !wcscmp(s, L"..");
}

/* 微软 Naming Files, Paths, and Namespaces。每段都校验，连带扩展名的设备名也拒绝。 */
static inline BOOL component(const WCHAR *s)
{
    size_t len = wcslen(s), n = wcscspn(s, L".");
    if (!len || s[len-1] == '.' || s[len-1] == ' ' || wcspbrk(s, L"\\/:*?\"<>|")) return FALSE;
    for (size_t i = 0; i < len; i++) if (s[i] < 32) return FALSE;
    while (n && s[n-1] == ' ') n--;
    if (n == 3 && (!_wcsnicmp(s,L"CON",3) || !_wcsnicmp(s,L"PRN",3) ||
                   !_wcsnicmp(s,L"AUX",3) || !_wcsnicmp(s,L"NUL",3))) return FALSE;
    if (n == 4 && (!_wcsnicmp(s,L"COM",3) || !_wcsnicmp(s,L"LPT",3)) &&
        wcschr(L"0123456789¹²³", s[3])) return FALSE;
    return !((n == 6 && !_wcsnicmp(s,L"CONIN$",6)) || (n == 7 && !_wcsnicmp(s,L"CONOUT$",7)));
}
