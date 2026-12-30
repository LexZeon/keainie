/* SPDX-License-Identifier: MIT
 * 微软 WriteConsoleW、WriteFile。沿用 powershell.c 的约定，重定向写 UTF-8。
 * 诊断用 FormatMessageW 的系统译文，和供脚本读取的 stdout 分开。 */
#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wchar.h>
#include <stdlib.h>

static inline BOOL same(const WCHAR *a, const WCHAR *b)
{
    return !_wcsicmp(a, b);
}

static inline BOOL bytes(HANDLE h, const void *data, DWORD size)
{
    const BYTE *p = data;
    while (size) {
        DWORD n;
        if (!WriteFile(h, p, size, &n, NULL) || !n) return FALSE;
        p += n;
        size -= n;
    }
    return TRUE;
}

static inline BOOL output(DWORD stream, const WCHAR *text)
{
    HANDLE h = GetStdHandle(stream);
    DWORD n, mode;
    BOOL console = GetConsoleMode(h, &mode);
    size_t left = wcslen(text);
    while (left) {
        DWORD count = left > 1024 ? 1024 : (DWORD)left;
        if (left > count && IS_HIGH_SURROGATE(text[count-1])) count--;
        if (console) {
            if (!WriteConsoleW(h, text, count, &n, NULL) || !n) return FALSE;
        } else {
            char buf[4096];
            int len = WideCharToMultiByte(CP_UTF8, 0, text, count, buf, sizeof(buf), NULL, NULL);
            if (!len || !bytes(h, buf, len)) return FALSE;
            n = count;
        }
        left -= n;
        text += n;
    }
    return TRUE;
}

static inline BOOL put(const WCHAR *s)
{
    return output(STD_OUTPUT_HANDLE, s);
}

static inline void report(DWORD error, const WCHAR *path)
{
    WCHAR msg[1024];
    if (path) {
        output(STD_ERROR_HANDLE, path);
        output(STD_ERROR_HANDLE, L" ");
    }
    if (!FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
                        NULL, error, 0, msg, ARRAYSIZE(msg), NULL))
        _snwprintf(msg, ARRAYSIZE(msg), L"0x%08lx\r\n", error);
    output(STD_ERROR_HANDLE, msg);
}

/* 十进制选项不接受负数、溢出和空串。 */
static inline BOOL number(const WCHAR *s, ULONGLONG max, ULONGLONG *value)
{
    ULONGLONG v = 0;
    if (!*s) return FALSE;
    for (; *s; s++) {
        unsigned d = *s - '0';
        if (d > 9 || d > max || v > (max - d) / 10) return FALSE;
        v = v * 10 + d;
    }
    *value = v;
    return TRUE;
}
