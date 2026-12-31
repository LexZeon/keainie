// SPDX-License-Identifier: MIT
/* bcp47langs 的 GetApplicationLanguages（WinUI 3 每段文字都先问它）和 GetUserLanguages、LanguageListAsMuiForm。
 * 参数照 WinUI 3 叫它的样子：(空, ';', 放 HSTRING 的地方)。 */
#include <windows.h>
#include <winstring.h>
#include <stdio.h>

static HRESULT (WINAPI *app)(HSTRING, WCHAR, HSTRING *);
static HRESULT (WINAPI *user)(WCHAR, HSTRING *);

static void say(const char *what, HRESULT hr, HSTRING h)
{
    UINT32 n = 0;
    const WCHAR *s = WindowsGetStringRawBuffer(h, &n);
    printf("%s %08lx %u \"", what, hr, n);
    for (UINT32 i = 0; i < n && i < 100; i++) printf(s[i] < 0x20 || s[i] > 0x7e ? "\\x%x" : "%c", s[i]);
    printf("\"%s\n", h == (HSTRING)(ULONG_PTR)0x77 ? " untouched" : "");
}

static void both(const char *what)
{
    static const WCHAR marks[] = { ';', ',', 0, ' ', 'a' };
    char line[64];
    printf("%s\n", what);
    for (int i = 0; i < 5; i++)
    {
        HSTRING h = NULL;
        HRESULT hr = app(NULL, marks[i], &h);
        sprintf(line, "  app %x", marks[i]); say(line, hr, h); WindowsDeleteString(h);
        h = NULL; hr = user(marks[i], &h);
        sprintf(line, "  user %x", marks[i]); say(line, hr, h); WindowsDeleteString(h);
    }
}

int main(void)
{
    static const WCHAR two[] = L"fr-FR\0de-DE\0";
    HMODULE m = LoadLibraryW(L"bcp47langs.dll");
    ULONG n = 0;
    HRESULT hr;
    HSTRING name = NULL, h = NULL;
    setvbuf(stdout, NULL, _IONBF, 0);
    app = (void *)GetProcAddress(m, "GetApplicationLanguages");
    user = (void *)GetProcAddress(m, "GetUserLanguages");
    printf("have %d %d\n", !!app, !!user);
    if (!app || !user) return 1;
    both("as it comes");
    SetProcessPreferredUILanguages(MUI_LANGUAGE_NAME, two, &n);
    printf("set for the process %lu\n", n);
    both("after the process");
    SetProcessPreferredUILanguages(MUI_LANGUAGE_NAME, NULL, &n);
    SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, two, &n);
    printf("set for the thread %lu\n", n);
    both("after the thread");
    SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, NULL, &n);
    WindowsCreateString(L"Contoso.App_1.0.0.0_x64__h91ms92gdsmmt", 38, &name);
    hr = app(name, ';', &h); say("a package that is not there", hr, h);
    WindowsDeleteString(name); name = NULL;
    WindowsCreateString(L"junk", 4, &name);
    h = NULL; hr = app(name, ';', &h); say("junk", hr, h);
    return 0;
}
