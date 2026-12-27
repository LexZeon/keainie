// SPDX-License-Identifier: MIT
// RunOnce 里写的不是一个能直接开的程序（文档「Run and RunOnce Registry Keys」）：只在 App Paths 登记过的名字（文档「Application
// Registration」）、关联过的文档、脚本，带不带引号、后面有没有参数；值先删还是先跑、等不等它跑完、开不了的后来怎样。
// 直接能开的程序在 runonce.c 里问过了。跑的是 32 位程序写的那一份：真 Windows 上叫 32 位的 runonce.exe /RunOnce6432，
// 底座上没有它，叫自己干这件事的 wineboot.exe --runonce。真 Windows 是 CI 上的 Windows Server 2025。
//   gcc -O1 -static -municode -o runshell.exe runshell.c -ladvapi32
// 自己当被登记的那个程序：mark <名字>，在日志里写一行。没有参数的是出题的。
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

#define ROOT L"C:\\Users\\Public\\nienie-runshell"
#define ONCE L"Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce"
#define PATHS L"Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\nieapp.exe"

static const struct { const wchar_t *mark, *name, *line; } entries[] = {
    { L"app_path", L"n01", L"nieapp.exe mark app_path" },
    { L"app_path_bare", L"n02", L"nieapp mark app_path_bare" },
    { L"doc", L"n03", ROOT L"\\doc.nie" },
    { L"doc quoted", L"n04", L"\"" ROOT L"\\doc quoted.nie\"" },
    { L"doc spaces", L"n05", ROOT L"\\doc spaces.nie" },
    { L"doc_args", L"n06", L"\"" ROOT L"\\doc_args.nie\" one \"two three\"" },
    { L"doc_after", L"!n07", ROOT L"\\doc_after.nie" },
    { L"script", L"n08", ROOT L"\\script.vbs" },
    { L"script_args", L"n09", L"\"" ROOT L"\\script_args.vbs\" one" },
    { L"doc_missing", L"n10", ROOT L"\\doc_missing.nie" },
    { L"doc_missing_after", L"!n11", ROOT L"\\doc_missing_after.nie" },
    { L"program", L"n12", ROOT L"\\me.exe mark program" },
};
#define COUNT (int)(sizeof entries / sizeof *entries)

static void set(const wchar_t *key, const wchar_t *name, const wchar_t *text)
{
    HKEY open;
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, key, 0, NULL, 0, KEY_ALL_ACCESS | KEY_WOW64_32KEY, NULL, &open, NULL);
    RegSetValueExW(open, name, 0, REG_SZ, (const BYTE *)text, (wcslen(text) + 1) * sizeof(wchar_t));
    RegCloseKey(open);
}

static BOOL has(const wchar_t *name)
{
    HKEY open;
    BOOL found;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, ONCE, 0, KEY_READ | KEY_WOW64_32KEY, &open)) return FALSE;
    found = !RegQueryValueExW(open, name, NULL, NULL, NULL, NULL);
    RegCloseKey(open);
    return found;
}

static void text(const wchar_t *path, const char *what)
{
    DWORD done;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, what, strlen(what), &done, NULL);
    CloseHandle(file);
}

/* 一行：名字（文档的是文件名）、开始、完、跑的时候值在不在、后面的参数 */
static int mark(int argc, wchar_t **argv)
{
    wchar_t name[MAX_PATH], line[2000], *dot;
    const wchar_t *last = wcsrchr(argv[2], '\\');
    char out[4000];
    DWORD done, begin = GetTickCount();
    BOOL there = FALSE;
    HANDLE file;
    int at;

    wcscpy(name, last ? last + 1 : argv[2]);
    if ((dot = wcsrchr(name, '.'))) *dot = 0;
    for (int i = 0; i < COUNT; i++) if (!wcscmp(entries[i].mark, name)) there = has(entries[i].name);
    Sleep(400);
    at = swprintf(line, 1000, L"%ls\t%lu\t%lu\t%d\t", name, begin, GetTickCount(), there);
    for (int i = 3; i < argc; i++) at += swprintf(line + at, 300, L"[%ls]", argv[i]);
    wcscpy(line + at, L"\n");
    WideCharToMultiByte(CP_UTF8, 0, line, -1, out, sizeof out, NULL, NULL);
    file = CreateFileW(ROOT L"\\log.txt", FILE_APPEND_DATA, 7, NULL, OPEN_ALWAYS, 0, NULL);
    WriteFile(file, out, strlen(out), &done, NULL);
    CloseHandle(file);
    return 0;
}

int wmain(int argc, wchar_t **argv)
{
    static char log[20000];
    wchar_t me[MAX_PATH], command[200] = L"C:\\Windows\\SysWOW64\\runonce.exe /RunOnce6432";
    STARTUPINFOW start = { sizeof start };
    PROCESS_INFORMATION process;
    DWORD done = 0, begin, code;
    HANDLE file;

    if (argc > 2) return mark(argc, argv);
    GetModuleFileNameW(NULL, me, MAX_PATH);
    CreateDirectoryW(ROOT, NULL);
    CreateDirectoryW(ROOT L"\\ap", NULL);
    CopyFileW(me, ROOT L"\\me.exe", FALSE);
    CopyFileW(me, ROOT L"\\ap\\nieapp.exe", FALSE);
    DeleteFileW(ROOT L"\\log.txt");
    text(ROOT L"\\doc.nie", "x"); text(ROOT L"\\doc quoted.nie", "x"); text(ROOT L"\\doc spaces.nie", "x");
    text(ROOT L"\\doc_args.nie", "x"); text(ROOT L"\\doc_after.nie", "x");
    text(ROOT L"\\script.vbs", "CreateObject(\"WScript.Shell\").Run \"C:\\Users\\Public\\nienie-runshell\\me.exe mark script\", 0, True\r\n");
    text(ROOT L"\\script_args.vbs", "CreateObject(\"WScript.Shell\").Run \"C:\\Users\\Public\\nienie-runshell\\me.exe mark script_args \" & WScript.Arguments(0), 0, True\r\n");
    set(L"Software\\Classes\\.nie", NULL, L"niefile");
    set(L"Software\\Classes\\niefile\\shell\\open\\command", NULL, ROOT L"\\me.exe mark \"%1\" %*");
    set(PATHS, NULL, ROOT L"\\ap\\nieapp.exe");
    for (int i = 0; i < COUNT; i++) set(ONCE, entries[i].name, entries[i].line);

    if (GetFileAttributesW(L"C:\\Windows\\SysWOW64\\runonce.exe") == INVALID_FILE_ATTRIBUTES)
        wcscpy(command, L"C:\\Windows\\System32\\wineboot.exe --runonce");
    begin = GetTickCount();
    if (!CreateProcessW(NULL, command, NULL, NULL, FALSE, 0, NULL, L"C:\\", &start, &process)) return printf("start\te%lu\n", GetLastError()) < 0;
    code = WaitForSingleObject(process.hProcess, 45000);
    printf("ended\t%lu within=%d\n", code, GetTickCount() - begin < 30000);
    if (code) TerminateProcess(process.hProcess, 0);
    Sleep(1500);

    file = CreateFileW(ROOT L"\\log.txt", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(file, log, sizeof log - 1, &done, NULL);
    CloseHandle(file);
    log[file == INVALID_HANDLE_VALUE ? 0 : done] = 0;
    for (int i = 0; i < COUNT; i++) {
        char name[60], key[80], args[300] = "", *line, *other;
        unsigned long from = 0, to = 0, from2, to2;
        int there = 0, alone = 1, ran, size = 0;
        WideCharToMultiByte(CP_UTF8, 0, entries[i].mark, -1, name, sizeof name, NULL, NULL);
        sprintf(key, "%s\t", name);
        for (line = log; line && strncmp(line, key, strlen(key)); line = (line = strchr(line, '\n')) ? line + 1 : NULL) ;
        ran = line && *line && sscanf(line + strlen(key), "%lu\t%lu\t%d%n", &from, &to, &there, &size) == 3;
        if (ran) sscanf(line + strlen(key) + size + 1, "%299[^\n]", args);
        for (other = log; ran && other && *other; other = (other = strchr(other, '\n')) ? other + 1 : NULL)
            if (other != line && sscanf(strchr(other, '\t'), "\t%lu\t%lu", &from2, &to2) == 2 && from2 < to && from < to2) alone = 0;
        if (ran) printf("%s\tran there=%d alone=%d args=%s after=%d\n", name, there, alone, args, has(entries[i].name));
        else printf("%s\tnot after=%d\n", name, has(entries[i].name));
    }
    return 0;
}
