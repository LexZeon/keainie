// SPDX-License-Identifier: MIT
// RunOnce、Run 里登记的命令（文档「Run and RunOnce Registry Keys」）登录时怎么跑：先删值还是先跑、等不等上一个、名字前面的 ! 和 *、
// 命令怎么拆、哪几把键都看。CI 的机器登录不了第二回，拿系统自己干这件事的程序问，参数挑一种：
//   alternate 64 位的 runonce.exe /AlternateShellStartup（没有资源管理器当外壳时登录靠它，文档「Shell Launcher」）
//   once32、run32 32 位的 runonce.exe /RunOnce6432、/Run6432；shell 关掉资源管理器，让它当成刚登录再开
// 真 Windows 是 CI 上的 Windows Server 2025。
//   gcc -O1 -static -municode -o runonce.exe runonce.c -ladvapi32
// 自己当被登记的那个程序：mark <名字> <睡多少毫秒> <退出码>，往日志里写一行。没有参数的是出题的。
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <tlhelp32.h>
#include <stdio.h>
#include <wchar.h>

#define ROOT L"C:\\Users\\Public\\nienie-runonce"
#define LOG ROOT L"\\log.txt"
#define VERSION L"Software\\Microsoft\\Windows\\CurrentVersion\\"
#define ONCE VERSION L"RunOnce"
#define ALWAYS VERSION L"Run"

typedef struct { const wchar_t *mark; HKEY root; const wchar_t *key; REGSAM view; const wchar_t *name; } Entry;

static BOOL has(HKEY root, const wchar_t *key, REGSAM view, const wchar_t *name)
{
    HKEY open;
    BOOL found;
    if (RegOpenKeyExW(root, key, 0, KEY_READ | view, &open)) return FALSE;
    found = !RegQueryValueExW(open, name, NULL, NULL, NULL, NULL);
    RegCloseKey(open);
    return found;
}

static int mark(int argc, wchar_t **argv)
{
    // mark 名字 睡多久 退出码 哪个根(m/u) 视图(6/3) 哪把键(o/r) 值的名字
    wchar_t text[1200], cwd[300];
    STARTUPINFOW start;
    HANDLE file;
    DWORD written, begin = GetTickCount();
    BOOL there = -1;
    char out[3000];
    if (argc >= 9)
        there = has(argv[5][0] == 'm' ? HKEY_LOCAL_MACHINE : HKEY_CURRENT_USER, argv[7][0] == 'o' ? ONCE : ALWAYS,
                    argv[6][0] == '3' ? KEY_WOW64_32KEY : KEY_WOW64_64KEY, argv[8]);
    GetStartupInfoW(&start);
    GetCurrentDirectoryW(300, cwd);
    Sleep(argc > 3 ? _wtoi(argv[3]) : 0);
    _snwprintf(text, 1200, L"%ls\t%lu\t%lu\t%d\t%d\t%lu\t%u\t%ls\n", argv[2], begin, GetTickCount(), there, argc, start.dwFlags, start.wShowWindow, cwd);
    WideCharToMultiByte(CP_UTF8, 0, text, -1, out, sizeof out, NULL, NULL);
    file = CreateFileW(LOG, FILE_APPEND_DATA, 7, NULL, OPEN_ALWAYS, 0, NULL);
    WriteFile(file, out, strlen(out), &written, NULL);
    CloseHandle(file);
    return argc > 4 ? _wtoi(argv[4]) : 0;
}

static wchar_t me[MAX_PATH];

static void set(HKEY root, const wchar_t *key, REGSAM view, const wchar_t *name, DWORD type, const wchar_t *text)
{
    HKEY open;
    RegCreateKeyExW(root, key, 0, NULL, 0, KEY_ALL_ACCESS | view, NULL, &open, NULL);
    RegSetValueExW(open, name, 0, type, (const BYTE *)text, type == REG_DWORD ? 4 : (wcslen(text) + 1) * 2);
    RegCloseKey(open);
}
static void put(HKEY root, const wchar_t *key, REGSAM view, const wchar_t *mark, const wchar_t *name, int code)
{
    wchar_t text[600];
    _snwprintf(text, 600, L"\"%ls\" mark %ls 700 %d %c %c %c \"%ls\"", me, mark, code, root == HKEY_LOCAL_MACHINE ? 'm' : 'u',
               view == KEY_WOW64_32KEY ? '3' : '6', wcscmp(key, ONCE) ? 'r' : 'o', name);
    set(root, key, view, name, REG_SZ, text);
}

static char all[60000];
static DWORD lines;
static void read_log(void)
{
    DWORD size = 0;
    HANDLE file = CreateFileW(LOG, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file != INVALID_HANDLE_VALUE) { ReadFile(file, all, sizeof all - 1, &size, NULL); CloseHandle(file); }
    all[size] = 0;
    lines = 0;
    for (DWORD i = 0; i < size; i++) lines += all[i] == '\n';
}

/// 名字叫 `name` 的都结束
static void end_all(const wchar_t *name)
{
    PROCESSENTRY32W one = { sizeof one };
    HANDLE all_of_them = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    BOOL more;
    for (more = Process32FirstW(all_of_them, &one); more; more = Process32NextW(all_of_them, &one)) {
        HANDLE process;
        if (_wcsicmp(one.szExeFile, name) || !(process = OpenProcess(PROCESS_TERMINATE, FALSE, one.th32ProcessID))) continue;
        TerminateProcess(process, 1);
        CloseHandle(process);
    }
    CloseHandle(all_of_them);
}

int wmain(int argc, wchar_t **argv)
{
    static Entry entries[] = {
        { L"plain", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"nie plain" },
        { L"plain2", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"nie plain2" },
        { L"after", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"!nie after" },
        { L"safe", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"*nie safe" },
        { L"both", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"!*nie both" },
        { L"fails", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"nie fails" },
        { L"afterfails", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_64KEY, L"!nie afterfails" },
        { L"narrow", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_32KEY, L"nie narrow" },
        { L"narrow2", HKEY_LOCAL_MACHINE, ONCE, KEY_WOW64_32KEY, L"nie narrow2" },
        { L"user", HKEY_CURRENT_USER, ONCE, KEY_WOW64_64KEY, L"nie user" },
        { L"user2", HKEY_CURRENT_USER, ONCE, KEY_WOW64_64KEY, L"nie user2" },
        { L"userafter", HKEY_CURRENT_USER, ONCE, KEY_WOW64_64KEY, L"!nie userafter" },
        { L"always", HKEY_LOCAL_MACHINE, ALWAYS, KEY_WOW64_64KEY, L"nie always" },
        { L"always32", HKEY_LOCAL_MACHINE, ALWAYS, KEY_WOW64_32KEY, L"nie always32" },
        { L"useralways", HKEY_CURRENT_USER, ALWAYS, KEY_WOW64_64KEY, L"nie useralways" },
    };
    const int count = sizeof entries / sizeof *entries;
    wchar_t text[1500], command[200];
    const wchar_t *how = argc > 1 ? argv[1] : L"alternate";
    // 32 位的那个只看 32 位那一份：各种写法都放到它看的地方去
    const REGSAM view = wcscmp(how, L"once32") ? KEY_WOW64_64KEY : KEY_WOW64_32KEY;
    STARTUPINFOW start = { sizeof start };
    PROCESS_INFORMATION process;
    DWORD i, quiet, code = 0;
    FILE *batch;
    DWORD number = 7;

    GetModuleFileNameW(NULL, me, MAX_PATH);
    if (argc > 2 && !wcscmp(argv[1], L"mark")) return mark(argc, argv);

    setvbuf(stdout, NULL, _IONBF, 0);
    CreateDirectoryW(ROOT, NULL);
    DeleteFileW(LOG);
    CopyFileW(me, ROOT L"\\有 空格 mark.exe", FALSE);
    CopyFileW(me, ROOT L"\\me.exe", FALSE);
    batch = _wfopen(ROOT L"\\batch.cmd", L"wb");
    fprintf(batch, "@\"C:\\Users\\Public\\nienie-runonce\\me.exe\" mark batch-%%1\r\n");
    fclose(batch);
    wcscpy(me, ROOT L"\\me.exe");
    for (i = 0; i < 7; i++) entries[i].view = view;
    for (i = 0; i < count; i++)
        put(entries[i].root, entries[i].key, entries[i].view, entries[i].mark, entries[i].name,
            wcsstr(entries[i].mark, L"fails") ? 3 : 0);
    // 命令的各种写法
    #define M HKEY_LOCAL_MACHINE, ONCE, view
    set(M, L"nie1 missing", REG_SZ, L"C:\\nienie\\none.exe");
    set(M, L"!nie2 missing", REG_SZ, L"C:\\nienie\\none.exe");
    set(M, L"nie3 expand", REG_EXPAND_SZ, L"%PUBLIC%\\nienie-runonce\\me.exe mark expand");
    set(M, L"nie4 plainpercent", REG_SZ, L"%PUBLIC%\\nienie-runonce\\me.exe mark plainpercent");
    set(M, L"nie5 number", REG_DWORD, (const wchar_t *)&number);
    set(M, L"nie6 batch", REG_SZ, ROOT L"\\batch.cmd one");
    set(M, L"nie7 spaces", REG_SZ, ROOT L"\\有 空格 mark.exe mark spaces");
    set(M, L"nie8 empty", REG_SZ, L"");
    set(M, L"nie9 path", REG_SZ, L"cmd /c " ROOT L"\\me.exe mark path");
    set(M, L"", REG_SZ, ROOT L"\\me.exe mark default");
    wcscpy(text, ROOT L"\\me.exe mark long 0 0 ");
    for (i = 0; i < 300; i++) wcscat(text, L"x");
    set(M, L"nie10 long", REG_SZ, text);
    set(HKEY_LOCAL_MACHINE, ONCE L"\\Setup", view, L"nie11 sub", REG_SZ, ROOT L"\\me.exe mark sub");

    wcscpy(command, L"C:\\Windows\\System32\\runonce.exe /AlternateShellStartup");
    if (!wcscmp(how, L"once32")) wcscpy(command, L"C:\\Windows\\SysWOW64\\runonce.exe /RunOnce6432");
    if (!wcscmp(how, L"run32")) wcscpy(command, L"C:\\Windows\\SysWOW64\\runonce.exe /Run6432");
    if (!wcscmp(how, L"shell")) {
        wcscpy(command, L"C:\\Windows\\explorer.exe");
        end_all(L"explorer.exe");
        Sleep(1000);
        end_all(L"explorer.exe");
        RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo");
    }
    printf("%ls\n", how);
    if (!CreateProcessW(NULL, command, NULL, NULL, FALSE, 0, NULL, L"C:\\", &start, &process)) { printf("开不了 runonce %lu\n", GetLastError()); return 1; }
    // 二十秒没有新的就算完
    for (i = quiet = 0; quiet < 40 && i < 160; i++) {
        DWORD before = lines;
        Sleep(500);
        read_log();
        quiet = lines == before ? quiet + 1 : 0;
    }
    printf("info_runonce.exe 自己退没退 %lu\n", WaitForSingleObject(process.hProcess, 0));
    GetExitCodeProcess(process.hProcess, &code);
    printf("info_退出码 %lu\n", code);
    {
        // 每一个：跑没跑、跑的时候值还在不在、事后还在不在
        static struct { char name[40]; DWORD begin, end; int there, argc; DWORD flags, show; char cwd[300]; } ran[60];
        DWORD n = 0, j;
        char *at = all;
        while (*at && n < 60 && sscanf(at, "%39s %lu %lu %d %d %lu %lu %299[^\n]", ran[n].name, &ran[n].begin, &ran[n].end, &ran[n].there, &ran[n].argc, &ran[n].flags, &ran[n].show, ran[n].cwd) == 8) {
            printf("info_第 %lu 个 %s，从 %lu 到 %lu，窗口 %lx %lu，在 %s\n", n, ran[n].name, ran[n].begin - ran[0].begin, ran[n].end - ran[0].begin, ran[n].flags, ran[n].show, ran[n].cwd);
            n++;
            at = strchr(at, '\n') + 1;
        }
        for (i = 0; i < count; i++) {
            char name[40];
            DWORD overlaps = 0, found = 60;
            WideCharToMultiByte(CP_UTF8, 0, entries[i].mark, -1, name, 40, NULL, NULL);
            for (j = 0; j < n; j++) if (!strcmp(ran[j].name, name)) found = j;
            for (j = 0; j < n && found < n; j++)
                if (j != found && ran[j].begin + 20 < ran[found].end && ran[found].begin + 20 < ran[j].end) overlaps++;
            printf("%s：%s", name, found < n ? "跑了" : "没跑");
            if (found < n) printf("，跑的时候值%s，和别的%s", ran[found].there ? "在" : "不在", overlaps ? "一起跑" : "不重叠");
            printf("，事后值%s\n", has(entries[i].root, entries[i].key, entries[i].view, entries[i].name) ? "在" : "不在");
        }
        static const char *more[] = { "expand", "plainpercent", "batch-one", "spaces", "path", "default", "long", "sub" };
        for (i = 0; i < sizeof more / sizeof *more; i++) {
            BOOL found = FALSE;
            for (j = 0; j < n; j++) found |= !strcmp(ran[j].name, more[i]);
            printf("%s：%s\n", more[i], found ? "跑了" : "没跑");
        }
    }
    static const wchar_t *names[] = { L"nie1 missing", L"!nie2 missing", L"nie3 expand", L"nie4 plainpercent", L"nie5 number", L"nie6 batch", L"nie7 spaces", L"nie8 empty", L"nie9 path", L"", L"nie10 long" };
    for (i = 0; i < sizeof names / sizeof *names; i++) {
        char name[60];
        WideCharToMultiByte(CP_UTF8, 0, names[i], -1, name, 60, NULL, NULL);
        printf("「%s」事后值%s\n", name, has(M, names[i]) ? "在" : "不在");
    }
    // 收拾
    for (i = 0; i < count; i++) {
        HKEY open;
        if (!RegOpenKeyExW(entries[i].root, entries[i].key, 0, KEY_ALL_ACCESS | entries[i].view, &open)) { RegDeleteValueW(open, entries[i].name); RegCloseKey(open); }
    }
    for (i = 0; i < sizeof names / sizeof *names; i++) {
        HKEY open;
        if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, ONCE, 0, KEY_ALL_ACCESS | view, &open)) { RegDeleteValueW(open, names[i]); RegCloseKey(open); }
    }
    return 0;
}
