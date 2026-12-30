/* SPDX-License-Identifier: LGPL-2.1-or-later
 * ADR 0133、0215、0320，微软 GetEnvironmentStringsW、GetEnvironmentVariableW。
 * 管理器给的几项应该进程序，Mac 侧的开关和没选中的变量不进。只报题号，不打印环境。
 */
#include <windows.h>
#include <stdio.h>
#include <wchar.h>
#include <string.h>

/* GetEnvironmentVariableW 返回零分不出空值和没这项。逐条看，重复也不算过。 */
static int matches(const WCHAR *block, const WCHAR *name, const WCHAR *value)
{
    size_t n = wcslen(name);
    int found = 0;
    for (; *block; block += wcslen(block) + 1) {
        if (_wcsnicmp(block, name, n) || block[n] != L'=') continue;
        if (found || !value || wcscmp(block + n + 1, value)) return 0;
        found = 1;
    }
    return found == (value != NULL);
}

static int check(const char *mode)
{
    WCHAR *all = GetEnvironmentStringsW(), text[128];
    int inherited = !strcmp(mode, "inherited"), given = !strcmp(mode, "given"), empty = !strcmp(mode, "empty");
    int child = inherited || given || empty;
    int configured = !child && strcmp(mode, "off");
    const WCHAR *choice = configured ? L"\x4e2d\x6587=\n%TEMP%" : inherited ? L"inherited" : given ? L"given" : NULL;
    int result = 0;
    if (!all) return 1;
    if (!matches(all, L"KnChoice", choice)) result = 2;
    else if (!matches(all, L"KnEmpty", configured ? L"" : NULL)) result = 3;
    else if (choice && (GetEnvironmentVariableW(L"KNCHOICE", text, 128) != wcslen(choice) || wcscmp(text, choice))) result = 4;
    else if ((configured || child) && !matches(all, L"TEMP", given || empty ? NULL : L"C:\\custom")) result = 5;
    else if (!matches(all, L"KN_MAC_ONLY", NULL)) result = 6;
    else if (!matches(all, L"KEAINIE_BASE_LANG", NULL)) result = 7;
    else if (!matches(all, L"KEAINIE_BASE_HOME", NULL)) result = 8;
    else if (!matches(all, L"KEAINIE_BASE_ENV_V1", NULL)) result = 9;
    else if ((!child || inherited) && !matches(all, L"PROCESSOR_ARCHITECTURE", sizeof(void *) == 4 ? L"x86" : L"AMD64")) result = 10;
    FreeEnvironmentStringsW(all);
    return result;
}

/* 真机 q_env.h 的 env_child_null_same、env_child_given、env_child_empty。
 * 先改值、删空值，再分别继承、给另一份和给空块。只在沙盒外跑。
 */
static int family(void)
{
    WCHAR exe[MAX_PATH], lines[][32] = {L"configured.exe inherited", L"configured.exe given", L"configured.exe empty"};
    WCHAR block[] = L"KnChoice=given\0SystemRoot=C:\\Windows\0", empty[] = L"\0";
    WCHAR *blocks[] = {NULL, block, empty};
    DWORD n = GetModuleFileNameW(NULL, exe, MAX_PATH);
    if (!n || n >= MAX_PATH || !SetEnvironmentVariableW(L"KnChoice", L"inherited") ||
        !SetEnvironmentVariableW(L"KnEmpty", NULL)) return 11;
    for (int i = 0; i < 3; ++i) {
        STARTUPINFOW si = {0};
        PROCESS_INFORMATION pi;
        DWORD code = 13;
        si.cb = sizeof(si);
        if (!CreateProcessW(exe, lines[i], NULL, NULL, FALSE, CREATE_UNICODE_ENVIRONMENT,
                            blocks[i], NULL, &si, &pi)) return 12;
        if (WaitForSingleObject(pi.hProcess, 10000) == WAIT_OBJECT_0)
            GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        if (code) return 13 + i;
    }
    return 0;
}

int main(int argc, char **argv)
{
    int result;
    if (argc != 2) return 16;
    result = check(argv[1]);
    if (!result && !strcmp(argv[1], "family")) result = family();
    printf("configured %u %s %d\n", (unsigned)(8 * sizeof(void *)), argv[1], result);
    return result;
}
