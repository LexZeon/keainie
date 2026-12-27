// SPDX-License-Identifier: MIT
// 文档「ShellExecuteExW」「SHELLEXECUTEINFOW」：缺文件和缺目录，看 hInstApp 和 GetLastError 是否一致。
// x86_64-w64-mingw32-gcc -O1 -static shellmissing.c -o shellmissing.exe -lshell32
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>

static void ask(const char *name, const WCHAR *file) {
    SHELLEXECUTEINFOW s = {sizeof s};
    s.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    s.lpFile = file;
    s.nShow = SW_HIDE;
    SetLastError(0x5555);
    BOOL ok = ShellExecuteExW(&s);
    DWORD error = GetLastError();
    printf("答 Shell/%s\t%d %lu %lu\n", name, !!ok, (DWORD)(ULONG_PTR)s.hInstApp, error);
    if (s.hProcess) CloseHandle(s.hProcess);
}
int main(void) {
    WCHAR dir[MAX_PATH], file[MAX_PATH];
    if (GetTempPathW(MAX_PATH, dir) && GetTempFileNameW(dir, L"kcx", 0, file)) {
        DeleteFileW(file);
        if (wcslen(file) + 20 < MAX_PATH) {
            wcscat(file, L".exe");
            ask("缺文件", file);
            // Wine 的 shell32/shlexec.c 在找备用关联前查这个变量。只改这道题自己的环境，对照一次。
            SetEnvironmentVariableW(L"NOCROSSOVERFALLBACK", L"1");
            ask("有变量", file);
            SetEnvironmentVariableW(L"NOCROSSOVERFALLBACK", file);
            ask("排除当前文件", file);
            SetEnvironmentVariableW(L"NOCROSSOVERFALLBACK", NULL);
            wcscat(file, L"\\missing.exe");
            ask("缺目录", file);
        }
    }
    puts("END");
}
