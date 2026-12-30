/* SPDX-License-Identifier: MIT
 * 文档 InternetSetCookieExW、InternetGetCookieExW、CreateUrlCacheEntryW、
 * CommitUrlCacheEntryW、ReadUrlCacheEntryStream。只在隔离的测试账户运行，链接 wininet。
 * 只处理自己生成的网址和测试值，不打印其他 Cookie。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <wininet.h>
#include <stdio.h>

static void cookies(const WCHAR *url, const char *tag, DWORD flags)
{
    WCHAR buf[1024] = {0};
    DWORD n = 1024;
    BOOL ok = InternetGetCookieExW(url, NULL, buf, &n, flags, NULL);
    printf("Cookie/%s\te=%lu plain=%d secure=%d hidden=%d\n", tag, ok ? 0 : GetLastError(),
           !!wcsstr(buf, L"plain=one"), !!wcsstr(buf, L"onlytls=two"), !!wcsstr(buf, L"hidden=three"));
}

static void cache(const WCHAR *url)
{
    WCHAR path[MAX_PATH];
    DWORD n = 0, size = 0;
    FILETIME zero = {0};
    HANDLE file, stream;
    INTERNET_CACHE_ENTRY_INFOW *info;
    char data[3] = {0};
    if (!CreateUrlCacheEntryW(url, 6, L"txt", path, 0)) {
        printf("Cache/create\t%lu\n", GetLastError());
        return;
    }
    file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) { printf("Cache/file\t%lu\n", GetLastError()); return; }
    BOOL ok = WriteFile(file, "abcdef", 6, &n, NULL);
    CloseHandle(file);
    if (!ok || n != 6 || !CommitUrlCacheEntryW(url, path, zero, zero, NORMAL_CACHE_ENTRY, NULL, 0, L"txt", NULL)) {
        printf("Cache/commit\t%lu\n", GetLastError());
        DeleteFileW(path);
        return;
    }
    ok = GetUrlCacheEntryInfoW(url, NULL, &size);
    printf("Cache/size\te=%lu enough=%d\n", ok ? 0 : GetLastError(), size >= sizeof(*info));
    if (size && (info = malloc(size))) {
        /* GetUrlCacheEntryInfoW：逐字节缩短，尾端对齐也不能写到给定范围外。 */
        int bad = 0;
        for (DWORD cap = 1; cap < size; cap++) {
            DWORD want = cap;
            memset(info, 0xa5, size);
            if (GetUrlCacheEntryInfoW(url, info, &want) || GetLastError() != ERROR_INSUFFICIENT_BUFFER ||
                want != size || ((BYTE *)info)[cap] != 0xa5) bad++;
        }
        printf("Cache/short\tbad=%d\n", bad);
        stream = RetrieveUrlCacheEntryStreamW(url, info, &size, TRUE, 0);
        if (stream) {
            n = 2;
            ok = ReadUrlCacheEntryStream(stream, 1, data, &n, 0);
            printf("Cache/read\tsize=%lu same=%d first=%d\n", info->dwSizeLow,
                   !wcscmp(url, info->lpszSourceUrlName), ok && n == 2 && !memcmp(data, "bc", 2));
            n = 2;
            ok = ReadUrlCacheEntryStream(stream, 1, data, &n, 0);
            printf("Cache/again\tabsolute=%d relative=%d unlock=%d\n", ok && n == 2 && !memcmp(data, "bc", 2),
                   ok && n == 2 && !memcmp(data, "ef", 2), UnlockUrlCacheEntryStream(stream, 0));
        } else printf("Cache/open\t%lu\n", GetLastError());
        free(info);
    }
    ok = DeleteUrlCacheEntryW(url);
    printf("Cache/delete\tok=%d found=%d\n", ok, GetUrlCacheEntryInfoW(url, NULL, &size));
}

int main(void)
{
    WCHAR http[128], https[128], path[64], value[100];
    swprintf(path, 64, L"/nt%lu-%llu/", GetCurrentProcessId(), GetTickCount64());
    swprintf(http, 128, L"http://127.0.0.1%lsfile.txt", path);
    swprintf(https, 128, L"https://127.0.0.1%lsfile.txt", path);
    swprintf(value, 100, L"one; Path=%ls", path);
    DWORD a = InternetSetCookieExW(http, L"plain", value, 0, 0);
    swprintf(value, 100, L"two; Secure; Path=%ls", path);
    DWORD b = InternetSetCookieExW(https, L"onlytls", value, 0, 0);
    swprintf(value, 100, L"three; HttpOnly; Path=%ls", path);
    DWORD c = InternetSetCookieExW(https, L"hidden", value, INTERNET_COOKIE_HTTPONLY, 0);
    printf("Cookie/set\t%lu,%lu,%lu\n", a, b, c);
    cookies(http, "http", 0);
    cookies(https, "https", 0);
    cookies(https, "all", INTERNET_COOKIE_HTTPONLY);
    cache(http);
    return 0;
}
