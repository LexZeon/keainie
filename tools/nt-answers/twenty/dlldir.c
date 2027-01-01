/* SPDX-License-Identifier: MIT
 * 文档「SetDllDirectory」「Dynamic-link library search order」：上级进程说过去哪找库，它起的子进程起动时、跑起来以后找不找那儿。抓包、插件类的程序把小工具放在
 * 子文件夹里、库放在上级，靠的就是这个。子进程是自己的一份拷贝，引入表里的 version.dll 改了名。库：-lversion */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static WCHAR home[MAX_PATH], libs[MAX_PATH], here[MAX_PATH], other[MAX_PATH], tool[MAX_PATH], now[MAX_PATH];

static void put_library(const WCHAR *folder, const WCHAR *name) { WCHAR from[MAX_PATH], to[MAX_PATH]; GetSystemDirectoryW(from, MAX_PATH); lstrcatW(from, L"\\version.dll"); swprintf(to, MAX_PATH, L"%ls\\%ls", folder, name); CopyFileW(from, to, FALSE); }
static void drop_library(const WCHAR *folder, const WCHAR *name) { WCHAR to[MAX_PATH]; swprintf(to, MAX_PATH, L"%ls\\%ls", folder, name); DeleteFileW(to); }
/* 把自己抄一份，引入表里的库名换掉 */
static int make_tool(void) {
    HANDLE f; DWORD n, size; BYTE *b; int found = 0; WCHAR me[MAX_PATH]; GetModuleFileNameW(NULL, me, MAX_PATH);
    f = CreateFileW(me, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); size = GetFileSize(f, NULL); b = HeapAlloc(GetProcessHeap(), 0, size); ReadFile(f, b, size, &n, NULL); CloseHandle(f);
    for (DWORD i = 0; i + 12 <= size; i++) if (!_strnicmp((char *)b + i, "version.dll", 12) && b[i + 11] == 0) { memcpy(b + i, "kkrsion", 7); found++; }
    f = CreateFileW(tool, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, b, size, &n, NULL); CloseHandle(f); return found;
}
static const char *where(HMODULE m) { WCHAR p[MAX_PATH] = {0}; if (!m) return "没有"; GetModuleFileNameW(m, p, MAX_PATH); return wcsstr(p, L"\\libs\\") ? "说过的夹" : wcsstr(p, L"\\here\\") ? "当前夹" : wcsstr(p, L"\\tools\\") ? "自己的夹" : wcsstr(p, L"\\other\\") ? "另一个夹" : "别处"; }
static void run(const char *what, const WCHAR *exe, const WCHAR *args) {
    STARTUPINFOW si = {sizeof si}; PROCESS_INFORMATION pi; WCHAR line[1000]; DWORD code = 0; printf("%s：", what); fflush(stdout); swprintf(line, 1000, L"\"%ls\" %ls", exe, args);
    if (!CreateProcessW(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("起不来 %lu\n", GetLastError()); return; }
    if (WaitForSingleObject(pi.hProcess, 20000)) TerminateProcess(pi.hProcess, 99); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("退出 %lx", code); printf("\n"); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}

int main(int argc, char **argv) {
    DWORD handle; setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "child")) {
        WCHAR said[MAX_PATH] = L"?"; DWORD n; SetLastError(7); n = GetDllDirectoryW(MAX_PATH, said);
        printf("起动时 %s，问得到%d 错%lu", where(GetModuleHandleW(L"kkrsion.dll")), n == (DWORD)lstrlenW(said) && wcsstr(said, L"\\libs") != NULL, n ? 0 : GetLastError()); printf("，再装 %s", where(LoadLibraryW(L"kklater.dll")));
        { WCHAR p[MAX_PATH]; printf("，找 %s", SearchPathW(NULL, L"kklater.dll", NULL, MAX_PATH, p, NULL) ? wcsstr(p, L"\\libs\\") ? "说过的夹" : wcsstr(p, L"\\here\\") ? "当前夹" : "别处" : "没有"); }
        if (argc > 2) { SetDllDirectoryW(NULL); printf("，说过不要以后 %s", where(LoadLibraryW(L"kkthird.dll"))); }
        fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
    }
    if (argc > 1 && !strcmp(argv[1], "parent")) { WCHAR me[MAX_PATH]; GetModuleFileNameW(NULL, me, MAX_PATH); printf("[中间] "); run("孙子", argc > 2 ? tool : me, L"child"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); }
    GetFileVersionInfoSizeW(L"kernel32.dll", &handle); SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
    GetCurrentDirectoryW(MAX_PATH, now); GetTempPathW(MAX_PATH, home); swprintf(home + lstrlenW(home), 60, L"kkdlldir%lu", GetCurrentProcessId()); CreateDirectoryW(home, NULL);
    swprintf(libs, MAX_PATH, L"%ls\\libs", home); swprintf(here, MAX_PATH, L"%ls\\here", home); swprintf(other, MAX_PATH, L"%ls\\other", home); swprintf(tool, MAX_PATH, L"%ls\\tools", home);
    CreateDirectoryW(libs, NULL); CreateDirectoryW(here, NULL); CreateDirectoryW(other, NULL); CreateDirectoryW(tool, NULL); lstrcatW(tool, L"\\tool.exe"); printf("改了名 %d\n", make_tool() > 0);
    static const WCHAR *const names[] = {L"kkrsion.dll", L"kklater.dll", L"kkthird.dll"};
    for (int i = 0; i < 3; i++) put_library(libs, names[i]);
    SetCurrentDirectoryW(here); run("没说过", tool, L"child");
    SetDllDirectoryW(libs); run("说过", tool, L"child"); run("说过又不要", tool, L"child x"); run("孙子也", tool, L"parent");
    { WCHAR env[MAX_PATH * 2]; SetDllDirectoryW(NULL); run("说过又收回", tool, L"child"); GetEnvironmentVariableW(L"PATH", env, 5); }
    for (int i = 0; i < 3; i++) put_library(here, names[i]);
    run("当前夹里有", tool, L"child"); SetDllDirectoryW(L""); run("说不找当前夹", tool, L"child"); SetDllDirectoryW(libs); run("两处都有", tool, L"child");
    { WCHAR own[MAX_PATH]; swprintf(own, MAX_PATH, L"%ls\\tools", home); for (int i = 0; i < 3; i++) put_library(own, names[i]); run("自己的夹也有", tool, L"child"); for (int i = 0; i < 3; i++) drop_library(own, names[i]); }
    for (int i = 0; i < 3; i++) drop_library(here, names[i]);
    SetDllDirectoryW(NULL); AddDllDirectory(libs); run("AddDllDirectory", tool, L"child"); SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS); run("只找规定的", tool, L"child"); SetDllDirectoryW(libs); run("两样都说", tool, L"child");
    SetCurrentDirectoryW(now); Sleep(200);
    for (int i = 0; i < 3; i++) drop_library(libs, names[i]); DeleteFileW(tool); { WCHAR own[MAX_PATH]; swprintf(own, MAX_PATH, L"%ls\\tools", home); RemoveDirectoryW(own); } RemoveDirectoryW(libs); RemoveDirectoryW(here); RemoveDirectoryW(other); RemoveDirectoryW(home);
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
