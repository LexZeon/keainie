// SPDX-License-Identifier: MIT
// 微软 UrlFixupW 的协议名纠错例子，既测原地也测另一个输出区。只处理字符串。-lshlwapi
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <shlwapi.h>
#include <stdio.h>

static void check(const char *label, const WCHAR *src, const WCHAR *expected)
{
    WCHAR tmp[128], out[128];
    lstrcpyW(tmp, src);
    HRESULT hr = UrlFixupW(src, out, 128);
    HRESULT same = UrlFixupW(tmp, tmp, 128);
    if (expected)
        printf("url/%s %d\n", label, hr == S_OK && same == S_OK &&
               !wcscmp(out, expected) && !wcscmp(tmp, expected));
    else printf("url/%s %d\n", label, hr == S_FALSE && same == S_FALSE);
}

int main(void)
{
    check("plain", L"http://example.test/", L"http://example.test/");
    check("missing", L"http:example.test", L"http://example.test");
    check("short", L"htp://example.test/a", L"http://example.test/a");
    check("extra", L"htttp://example.test", L"http://example.test");
    check("typo", L"htpp:example.test", L"http://example.test");
    check("secure", L"https://example.test/htp:", L"https://example.test/htp:");
    check("mail", L"mail:someone@example.test", L"mailto:someone@example.test");
    check("unknown", L"abc:def", NULL);
    check("none", L"someone@example.test", NULL);
    return 0;
}
