// SPDX-License-Identifier: MIT
// 登记项里的环境变量怎么变成一个新程序的环境（文档「Environment Variables」「CreateEnvironmentBlock」）：
// 机器的（HKLM\…\Session Manager\Environment）、用户的（HKCU\Environment）、这次登录的（HKCU\Volatile Environment）谁盖谁，
// 哪种内容里的 %名字% 展开、按什么次序，PATH 怎么接。写几个自己的变量，问 CreateEnvironmentBlock，再删掉。
// 库：-ladvapi32 -luserenv
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <userenv.h>
#include <wchar.h>

static const wchar_t *places[] = { L"SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment", L"Environment", L"Volatile Environment" };

typedef struct { int place; const wchar_t *name; DWORD kind; const wchar_t *text; } Value;
static const Value values[] = {
    { 0, L"NIE_SZ", REG_SZ, L"%SystemRoot%\\sz" },
    { 0, L"NIE_EXP", REG_EXPAND_SZ, L"%SystemRoot%\\exp" },
    { 0, L"NIE_A", REG_EXPAND_SZ, L"[%NIE_Z%][%NIE_PLAIN%]" },
    { 0, L"NIE_Z", REG_EXPAND_SZ, L"<%NIE_A%><%NIE_PLAIN%>" },
    { 0, L"NIE_PLAIN", REG_SZ, L"plain" },
    { 0, L"NIE_NONE", REG_EXPAND_SZ, L"%NIE_NO_SUCH%/%/%%" },
    { 0, L"NIE_HALF", REG_EXPAND_SZ, L"%NIE_NO_SUCH%SystemRoot%|%%SystemRoot%%|%SystemRoot" },
    { 0, L"NIE_PERSON", REG_EXPAND_SZ, L"%USERPROFILE%|%APPDATA%|%TEMP%|%USERNAME%" },
    { 0, L"NIE_EMPTY", REG_SZ, L"" },
    { 0, L"NIE_NUMBER", REG_DWORD, L"7" },
    { 0, L"NIE_MANY", REG_MULTI_SZ, L"many" },
    { 0, L"NIE_BOTH", REG_SZ, L"machine" },
    { 0, L"NIE_THREE", REG_SZ, L"machine" },
    { 0, L"NIE_GONE", REG_SZ, L"machine" },
    { 0, L"nie_case", REG_SZ, L"machine" },
    { 0, L"NIE_LIBPATH", REG_SZ, L"machine" },
    { 0, L"LIBPATH", REG_SZ, L"machine" },
    { 0, L"OS2LIBPATH", REG_SZ, L"machine" },
    { 0, L"LIB", REG_SZ, L"machine" },
    { 0, L"PSModulePath2", REG_SZ, L"machine" },
    { 1, L"NIE_BOTH", REG_EXPAND_SZ, L"user(%NIE_BOTH%)" },
    { 1, L"NIE_THREE", REG_SZ, L"user" },
    { 1, L"NIE_GONE", REG_SZ, L"" },
    { 1, L"NIE_CASE", REG_SZ, L"user" },
    { 1, L"NIE_GONE2", REG_EXPAND_SZ, L"" },
    { 0, L"NIE_GONE2", REG_SZ, L"machine" },
    { 1, L"NIE_USER", REG_EXPAND_SZ, L"%NIE_EXP%|%USERPROFILE%|%NIE_VOL%|%TEMP%" },
    { 1, L"NIE_USER_SZ", REG_SZ, L"%NIE_EXP%" },
    { 1, L"Path", REG_EXPAND_SZ, L"C:\\nie user;%NIE_EXP%" },
    { 1, L"LIBPATH", REG_SZ, L"user" },
    { 1, L"OS2LIBPATH", REG_SZ, L"user" },
    { 1, L"LIB", REG_SZ, L"user" },
    { 1, L"PSModulePath2", REG_SZ, L"user" },
    { 2, L"NIE_THREE", REG_SZ, L"volatile" },
    { 2, L"NIE_VOL", REG_EXPAND_SZ, L"%NIE_USER%+%NIE_PLAIN%" },
};
/// 名字里带 0 的，只有 NtSetValueKey（文档「ZwSetValueKey」）写得进去：到头一个 0 为止的字、整个名字几个字
static const struct { const wchar_t *name; int length; const wchar_t *text; } odd[] = {
    { L"nie_zero\0\0CD", 12, L"bad" }, { L"\0", 1, L"nie_alone" }, { L"\0nie_after", 10, L"after" } };
typedef NTSTATUS (NTAPI *SetValue)(HANDLE, UNICODE_STRING *, ULONG, ULONG, void *, ULONG);
typedef NTSTATUS (NTAPI *DeleteValue)(HANDLE, UNICODE_STRING *);
#define COUNT (int)(sizeof(values) / sizeof(*values))

static HKEY open_place(int place)
{
    HKEY key = NULL;
    RegOpenKeyExW(place ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, places[place], 0, KEY_ALL_ACCESS, &key);
    return key;
}

/// 用户名、用户文件夹、系统盘这些跟着机器走，换成名字
static void tidy(wchar_t *text)
{
    static const wchar_t *names[] = { L"LOCALAPPDATA", L"APPDATA", L"USERPROFILE", L"SystemRoot" };
    for (int i = 0; i < 4; i++) {
        wchar_t of[400], out[3000];
        DWORD n = GetEnvironmentVariableW(names[i], of, 400);
        if (!n || n >= 400) continue;
        for (wchar_t *at = text; *at;) {
            if (_wcsnicmp(at, of, n)) { at++; continue; }
            swprintf(out, 3000, L"{%ls}%ls", names[i], at + n);
            wcscpy(at, out);
            at += wcslen(names[i]) + 2;
        }
    }
}

static void show(const char *what, HANDLE token)
{
    wchar_t *block = NULL;
    printf("EV/%s %d\n", what, CreateEnvironmentBlock((void **)&block, token, FALSE));
    if (!block) return;
    for (wchar_t *at = block; *at; at += wcslen(at) + 1) {
        const wchar_t *after = wcschr(at + 1, L'=');
        if (!after) continue;
        int name = (int)(after - at);
        int mine = !_wcsnicmp(at, L"nie_", 4) || (name == 7 && !_wcsnicmp(at, L"LIBPATH", 7)) || (name == 10 && !_wcsnicmp(at, L"OS2LIBPATH", 10))
            || (name == 3 && !_wcsnicmp(at, L"LIB", 3)) || (name == 13 && !_wcsnicmp(at, L"PSModulePath2", 13));
        int path = name == 4 && !_wcsnicmp(at, L"Path", 4);
        if (!mine && !path) continue;
        static wchar_t text[9000];
        wcscpy(text, at);
        if (path) {
            // 机器那半跟着机器走，只看接在后面的
            wchar_t *tail = wcsstr(text, L"C:\\nie user");
            printf("EV/%s Path 接在后面=%d 前面是分号=%d", what, tail != NULL, tail && tail[-1] == L';');
            if (!tail) { printf("\n"); continue; }
            memmove(text, tail, (wcslen(tail) + 1) * sizeof(wchar_t));
        }
        tidy(text);
        char out[9000];
        WideCharToMultiByte(CP_UTF8, 0, text, -1, out, 9000, NULL, NULL);
        printf(path ? " %s\n" : "EV/one %s\n", out);
    }
    DestroyEnvironmentBlock(block);
}

int main(void)
{
    HANDLE token = NULL;
    BYTE old[8000];
    DWORD size = sizeof(old), kind = 0;
    SetConsoleOutputCP(CP_UTF8);
    HKEY user = open_place(1);
    LONG had = RegQueryValueExW(user, L"Path", NULL, &kind, old, &size);
    for (int i = 0; i < COUNT; i++) {
        HKEY key = open_place(values[i].place);
        DWORD number = 7;
        const wchar_t *text = values[i].text;
        LONG s = values[i].kind == REG_DWORD ? RegSetValueExW(key, values[i].name, 0, REG_DWORD, (BYTE *)&number, 4)
                                             : RegSetValueExW(key, values[i].name, 0, values[i].kind, (BYTE *)text, (DWORD)(wcslen(text) + 1) * 2);
        if (s) printf("EV/写不进 %d %ld\n", i, s);
        RegCloseKey(key);
    }
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    SetValue set = (SetValue)(void *)GetProcAddress(ntdll, "NtSetValueKey");
    DeleteValue drop = (DeleteValue)(void *)GetProcAddress(ntdll, "NtDeleteValueKey");
    for (int i = 0; i < 3; i++) {
        UNICODE_STRING name = { (USHORT)(odd[i].length * 2), (USHORT)(odd[i].length * 2), (wchar_t *)odd[i].name };
        NTSTATUS s = set(user, &name, 0, REG_SZ, (void *)odd[i].text, (ULONG)(wcslen(odd[i].text) + 1) * 2);
        if (s) printf("EV/带 0 的写不进 %d %lx\n", i, (unsigned long)s);
    }
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_IMPERSONATE, &token);
    show("user", token);
    show("machine", NULL);
    // 这样的登记项在的时候，照这份环境开一个程序开得了
    STARTUPINFOW start = { sizeof start };
    PROCESS_INFORMATION child = { 0 };
    wchar_t line[] = L"cmd.exe /c exit 7", *block = NULL;
    DWORD code = 0;
    CreateEnvironmentBlock((void **)&block, token, FALSE);
    BOOL good = CreateProcessW(NULL, line, NULL, NULL, FALSE, CREATE_UNICODE_ENVIRONMENT, block, NULL, &start, &child);
    if (good) WaitForSingleObject(child.hProcess, 30000), GetExitCodeProcess(child.hProcess, &code);
    printf("EV/child %d %lu\n", good, code);
    for (int i = 0; i < 3; i++) {
        UNICODE_STRING name = { (USHORT)(odd[i].length * 2), (USHORT)(odd[i].length * 2), (wchar_t *)odd[i].name };
        drop(user, &name);
    }
    for (int i = 0; i < COUNT; i++) {
        HKEY key = open_place(values[i].place);
        RegDeleteValueW(key, values[i].name);
        RegCloseKey(key);
    }
    if (!had) RegSetValueExW(user, L"Path", 0, kind, old, size);
    printf("EV/done\n");
    return 0;
}
