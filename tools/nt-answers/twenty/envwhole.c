// SPDX-License-Identifier: MIT
/* 文档「SetEnvironmentStrings」「GetEnvironmentStrings」：整份换掉环境变量时收哪些写法（whole）。cmd 的 endlocal 靠它，
 * 还要回到 setlocal 那时的文件夹：继承来的 =C: 是旧的时候也一样（back）。 */
#include <windows.h>
#include <stdio.h>
#include <wchar.h>
#include <string.h>
static void show(void) {
    WCHAR *all = GetEnvironmentStringsW(), *p = all;
    int n = 0;
    for (; *p && n < 12; p += wcslen(p) + 1, n++) printf(" [%ls]", p);
    printf(" 共%d\n", n);
    FreeEnvironmentStringsW(all);
}
static void put(const char *name, const WCHAR *what) {
    SetLastError(0);
    BOOL ok = SetEnvironmentStringsW((WCHAR *)what);
    printf("%s\t%d 错%lu", name, ok, GetLastError());
    show();
}
int whole(void) {
    WCHAR text[20] = L"old";
    put("两个", L"B=2\0A=1\0");
    put("隐藏的", L"=C:=C:\\x\0A=1\0");
    put("隐藏的带退出码", L"A=1\0=ExitCode=00000001\0=D:=D:\\\0");
    put("没有等号", L"A=3\0plain\0B=4\0");
    put("只有等号", L"=\0A=5\0");
    put("等号打头没第二个", L"=x\0A=6\0");
    put("空值", L"A=\0B=7\0");
    put("重名", L"a=1\0A=2\0");
    put("值里有等号", L"A=b=c\0");
    put("空的", L"\0");
    SetEnvironmentVariableW(L"Z", L"z");
    put("再来", L"Q=1\0");
    SetLastError(0);
    printf("取没了的 %lu 错%lu\n", GetEnvironmentVariableW(L"Z", text, 20), GetLastError());
    char *a = "N=1\0=E:=E:\\\0";
    SetLastError(0);
    BOOL ok = SetEnvironmentStringsA(a);
    printf("窄字\t%d 错%lu", ok, GetLastError()); show();
    return 0;
}
static int back(void) {
    WCHAR here[MAX_PATH], sub[MAX_PATH + 8], line[] = L"cmd /d /q /c back.cmd";
    char text[1024];
    DWORD n;
    GetTempPathW(MAX_PATH, here); wcscat(here, L"kbback"); CreateDirectoryW(here, NULL); SetCurrentDirectoryW(here);
    wcscpy(sub, here); wcscat(sub, L"\\in"); CreateDirectoryW(sub, NULL);
    const char *b = "@for %%i in (\"%cd%\") do @echo one %%~nxi\r\n@setlocal\r\n@cd in\r\n@for %%i in (\"%cd%\") do @echo two %%~nxi\r\n@endlocal\r\n"
        "@for %%i in (\"%cd%\") do @echo three %%~nxi\r\n@setlocal\r\n@set new=1\r\n@endlocal\r\n@echo [%new%]\r\n@cd in\r\n@setlocal\r\n@cd ..\r\n@rd in\r\n@endlocal\r\n"
        "@for %%i in (\"%cd%\") do @echo four %%~nxi\r\n";
    HANDLE f = CreateFileW(L"back.cmd", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, b, strlen(b), &n, NULL); CloseHandle(f);
    SetEnvironmentVariableW(L"=C:", L"C:\\Windows");
    for (int i = 0; i < 2; i++) {
        SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
        HANDLE r, w;
        STARTUPINFOW si = {sizeof si};
        PROCESS_INFORMATION pi;
        CreatePipe(&r, &w, &sa, 0); SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
        si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = si.hStdError = w;
        printf("%s\n", i ? "没有 =C:" : "旧的 =C:");
        if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return printf("开不了\n");
        CloseHandle(w);
        while (ReadFile(r, text, sizeof text - 1, &n, NULL) && n) { text[n] = 0; for (char *p = text; *p; p++) if (*p != '\r') putchar(*p); }
        CloseHandle(r);
        SetEnvironmentVariableW(L"=C:", NULL); CreateDirectoryW(sub, NULL);
    }
    RemoveDirectoryW(sub); DeleteFileW(L"back.cmd"); SetCurrentDirectoryW(L"C:\\"); RemoveDirectoryW(here);
    return 0;
}
int main(int argc, char **argv) { return argc > 1 && argv[1][0] == 'b' ? back() : whole(); }
