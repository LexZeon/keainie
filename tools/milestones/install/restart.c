// SPDX-License-Identifier: MIT
// 「重启以后再换」做到一半被杀、几个程序一起抢着当头一个：给 M10-install.sh 用（ADR 0321）。
//
//   restart.exe list <几组>   摆好文件、往单子里写好（一次写进登记项，和 MoveFileExW 一个个写出来的一样长法）
//   restart.exe check <几组>  看每一组是不是正好做了一遍，单子空没空
//   restart.exe               什么都不做，只为开一个程序
//   restart.exe mark <字> [退出码] 在 log.txt 里记一行：跑到了，文件换没换；字是「慢」开头的先睡一会儿，「很慢」开头的睡 5 秒
//   restart.exe open <0|1> [MB] 开着 held.txt 和一个窗口，记下问它走不走的消息，答不走（0）还是走；占着这么多内存，每一页都写过
//   restart.exe work <名字> <0|1> <想几秒> <存几秒> [名字 0|1] 开着一个窗口：问它走不走时想一会儿再答，叫它结束时存这么多秒的盘；
//                             后面还给了名字的，答完过一秒再开一个这样的 work。名字是「慢」开头的过 2 秒才有窗口，「走掉」开头的一问就走，「藏着」开头的窗口不显示
//   restart.exe edit <名字> <0|1> <0|1> [几秒] 开着一篇文档：改过没有（按过键就算改过），问它走不走时改过的问用户存不存，用户点「不存」（1）
//                             还是「取消」（0）；后面还给了几秒的，答应以后过这么久又开一扇窗口，里面写了字
//   restart.exe hang <名字>   开着一个窗口，再也不理人；名字同上
//   restart.exe watch         看门狗：一问它就不停地开 work，四个四个地开，走掉一个再开一个，到开不了为止
//   restart.exe leave [now]   登记换掉 held.txt、登录时该跑的几条，然后要重启（ExitWindowsEx），先不开特权要一回；now 是要完马上退出
//   restart.exe off           登记换掉 held.txt、登录时跑的一步，然后要关机，不重启
//   restart.exe boss [now]    在一个「关了就全结束」的作业里开 leave，等它退；now 是它一退就关掉作业
//   restart.exe step <0|1>    登录时跑的一步：开一个子进程、等它跑完，再登记换一回 held.txt、留下一步，又要重启；要完马上退（0）还是不退
//   restart.exe steps <0|1>   登记登录时跑 step
//   restart.exe shell         登记几条要靠外壳才开得了的：App Paths 里的名字、文档、脚本，还有一条谁都开不了的
//   restart.exe later         只登记登录时该跑的几条
//   restart.exe stage [once]  约好下回换文件，带 once 再登记续装；只退出，不要求关机
//   restart.exe slow          登记睡 5 秒的一步
//   restart.exe swap <新的>   登记拿新的换掉正跑着的自己
//   restart.exe far <新的> <几组> 同上，先删掉自己，中间夹着 list 那么多组，最后才换上新的
//   restart.exe place <新的> <名字> 登记把新的挪到一个还没有的名字上
//   restart.exe which         说自己是哪一版（编的时候给 EDITION）
//
// 一组七件，做两遍、少做一件、次序错了，样子都不一样：a、b 换名字（中间过一个 t），新的盖到 app 上，
// 旧的删掉以后另一个挪到它的名字上，最后删一个。
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#ifndef EDITION
#define EDITION "旧"
#endif
#define ROOT L"C:\\捏捏重启"
#define MANAGER L"SYSTEM\\CurrentControlSet\\Control\\Session Manager"
#define LIST L"PendingFileRenameOperations"

static void put(int at, const wchar_t *name, const char *text)
{
    wchar_t path[MAX_PATH];
    DWORD done;
    swprintf(path, MAX_PATH, ROOT L"\\%d %ls", at, name);
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, text, strlen(text), &done, NULL);
    CloseHandle(file);
}

static const char *text_of(int at, const wchar_t *name)
{
    static char text[20];
    wchar_t path[MAX_PATH];
    DWORD done = 0;
    swprintf(path, MAX_PATH, ROOT L"\\%d %ls", at, name);
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return "没有";
    ReadFile(file, text, sizeof text - 1, &done, NULL);
    text[done] = 0;
    CloseHandle(file);
    return text;
}

static const struct { const wchar_t *from, *to; BOOL replace; } steps[] = {
    { L"a", L"t" }, { L"b", L"a" }, { L"t", L"b" }, { L"新", L"app.exe", TRUE }, { L"旧", L"" }, { L"c", L"旧" }, { L"没用了", L"" },
};
static const struct { const wchar_t *name; const char *before, *after; } files[] = {
    { L"a", "1", "2" }, { L"b", "2", "1" }, { L"t", "没有", "没有" }, { L"新", "new", "没有" }, { L"app.exe", "old", "new" },
    { L"旧", "x", "c" }, { L"c", "c", "没有" }, { L"没用了", "x", "没有" }, { L"别动", "mine", "mine" },
};

static void note(const char *format, ...)
{
    char text[300];
    DWORD done;
    va_list list;
    va_start(list, format);
    int size = vsnprintf(text, sizeof text, format, list);
    va_end(list);
    HANDLE file = CreateFileW(ROOT L"\\log.txt", FILE_APPEND_DATA, 7, NULL, OPEN_ALWAYS, 0, NULL);
    WriteFile(file, text, size, &done, NULL);
    CloseHandle(file);
}

static const char *held_text(void)
{
    static char text[20];
    DWORD done = 0;
    HANDLE file = CreateFileW(ROOT L"\\held.txt", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(file, text, sizeof text - 1, &done, NULL);
    CloseHandle(file);
    return text;
}

static DWORD run_and_wait(const wchar_t *what, HANDLE job);
static void start_one(const wchar_t *what);
static BOOL leaves;
static const char *who = "";
static int thinks, saves;
static BOOL watches;
static BOOL edits, changed, discards, hangs;
static int another;
static wchar_t opens[100];

/// 存盘，半秒写一行，最后一行是 END
static void save(void)
{
    DWORD done;
    HANDLE file = CreateFileW(ROOT L"\\save.txt", GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    for (int i = 0; i < saves * 2; i++) Sleep(500), WriteFile(file, "line\n", 5, &done, NULL);
    WriteFile(file, "END\n", 4, &done, NULL);
    CloseHandle(file);
    note("%s存完\n", who);
}

// 几条线程错开着来：随便什么时候看，总有一个还没答完
static DWORD CALLBACK watch(void *turn)
{
    int times = 0;
    Sleep((DWORD)(ULONG_PTR)turn * 350);
    while (times < 200 && run_and_wait(L"work 走掉的 1 1 0", NULL) != (DWORD)-1) times++;
    return 0;
}

static LRESULT CALLBACK proc(HWND window, UINT message, WPARAM w, LPARAM l)
{
    if (message == WM_QUERYENDSESSION && edits) {
        note(changed ? "%s问存不存，用户点了%s\n" : "%s没改过，走\n", who, discards ? "不存" : "取消");
        if (another && !changed) SetTimer(window, 2, another * 1000, NULL);
        return !changed || discards;
    }
    if (message == WM_CHAR && edits) {
        if (!changed) note("%s又写了字\n", who);
        changed = TRUE;
    }
    if (message == WM_TIMER && w == 2) {
        KillTimer(window, 2);
        note("%s又开了一扇窗口\n", who);
        changed = TRUE;
        CreateWindowW(L"nienie-restart", L"捏捏又一篇", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    }
    // 先开一个帮手收拾、等它完，再答：这时已经在问了，它不能等问完才开得起来
    if (message == WM_QUERYENDSESSION) {
        DWORD helper = run_and_wait(L"which", NULL);
        Sleep(thinks * 1000);
        note("%s问走不走，%s%s\n", who, leaves ? "走" : "不走", helper ? "，帮手没跑成" : "");
        if (*opens) SetTimer(window, 1, 1000, NULL);
        for (int i = 0; watches && i < 4; i++) CreateThread(NULL, 0, watch, (void *)(ULONG_PTR)i, 0, NULL);
        if (!strncmp(who, "走掉", 6)) PostQuitMessage(0);
        return leaves;
    }
    if (message == WM_ENDSESSION) {
        note("%s说了%s\n", who, w ? "走" : "不走了");
        if (w && saves) save();
        return 0;
    }
    if (message == WM_TIMER && w == 1) {
        KillTimer(window, 1);
        start_one(opens);
    }
    return DefWindowProcW(window, message, w, l);
}

static void stay(void)
{
    WNDCLASSW class = { .lpfnWndProc = proc, .lpszClassName = L"nienie-restart" };
    MSG message;
    RegisterClassW(&class);
    DWORD style = WS_OVERLAPPEDWINDOW | (strncmp(who, "藏着", 6) ? WS_VISIBLE : 0);
    CreateWindowW(class.lpszClassName, L"捏捏重启", style, 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    note("%s开着\n", who); // 有了窗口才算开着：没有窗口的没有人问
    if (hangs) Sleep(INFINITE);
    SetTimer(NULL, 0, 25000, NULL); // 没人叫走，自己走
    while (GetMessageW(&message, NULL, 0, 0) && (message.message != WM_TIMER || message.hwnd)) TranslateMessage(&message), DispatchMessageW(&message);
}

/// 在登录时跑的键里写一条，跑的是自己
static void leave_step(HKEY root, REGSAM view, const wchar_t *key, const wchar_t *name, const wchar_t *what)
{
    wchar_t me[MAX_PATH], line[MAX_PATH + 100], path[100];
    HKEY open;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(path, 100, L"Software\\Microsoft\\Windows\\CurrentVersion\\%ls", key);
    int size = what[0] == L'=' ? swprintf(line, MAX_PATH + 100, L"%ls", what + 1) : swprintf(line, MAX_PATH + 100, L"\"%ls\" %ls", me, what);
    RegCreateKeyExW(root, path, 0, NULL, 0, KEY_WRITE | view, NULL, &open, NULL);
    RegSetValueExW(open, name, 0, REG_SZ, (BYTE *)line, (size + 1) * sizeof(wchar_t));
    RegCloseKey(open);
}

/// 登录时该跑的（文档「Run and RunOnce Registry Keys」）：两种位数的所有人的、用户自己的；Run 里的每次登录都跑，底座不跑
static void later(void)
{
    leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"b", L"mark \"慢 一\"");
    leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"!a", L"mark 二");
    leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, L"RunOnce", L"*c", L"mark 三");
    leave_step(HKEY_CURRENT_USER, 0, L"RunOnce", L"d", L"mark \"慢 用户\"");
    leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"Run", L"e", L"mark 每次");
    leave_step(HKEY_CURRENT_USER, 0, L"Run", L"f", L"mark 每次");
}

static void text_file(const wchar_t *path, const char *text)
{
    DWORD done;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, text, strlen(text), &done, NULL);
    CloseHandle(file);
}

static BOOL replace_held(const char *text)
{
    text_file(ROOT L"\\new.txt", text);
    return MoveFileExW(ROOT L"\\new.txt", ROOT L"\\held.txt", MOVEFILE_REPLACE_EXISTING | MOVEFILE_DELAY_UNTIL_REBOOT);
}

/// 开上特权要重启
static BOOL restart(UINT how)
{
    HANDLE token;
    TOKEN_PRIVILEGES all = { 1, { { .Attributes = SE_PRIVILEGE_ENABLED } } };
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &token);
    LookupPrivilegeValueW(NULL, SE_SHUTDOWN_NAME, &all.Privileges[0].Luid);
    AdjustTokenPrivileges(token, FALSE, &all, 0, NULL, NULL);
    SetLastError(0);
    return ExitWindowsEx(how, 0);
}

/// 开一个自己，等它跑完
static DWORD run_and_wait(const wchar_t *what, HANDLE job)
{
    wchar_t me[MAX_PATH], line[MAX_PATH + 100];
    STARTUPINFOW start = { sizeof start };
    PROCESS_INFORMATION process;
    DWORD code = -1;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(line, MAX_PATH + 100, L"\"%ls\" %ls", me, what);
    if (!CreateProcessW(me, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &start, &process)) return code;
    if (job && !AssignProcessToJobObject(job, process.hProcess)) note("进不了作业 %lu\n", GetLastError());
    ResumeThread(process.hThread);
    WaitForSingleObject(process.hProcess, INFINITE);
    GetExitCodeProcess(process.hProcess, &code);
    return code;
}

/// 开一个自己，不等它
static void start_one(const wchar_t *what)
{
    wchar_t me[MAX_PATH], line[MAX_PATH + 100];
    STARTUPINFOW start = { sizeof start };
    PROCESS_INFORMATION process;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(line, MAX_PATH + 100, L"\"%ls\" %ls", me, what);
    if (!CreateProcessW(me, line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &process)) note("开不了 %lu\n", GetLastError());
}

static void set_class(const wchar_t *key, const wchar_t *text)
{
    HKEY open;
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, key, 0, NULL, 0, KEY_WRITE, NULL, &open, NULL);
    RegSetValueExW(open, NULL, 0, REG_SZ, (BYTE *)text, (wcslen(text) + 1) * sizeof(wchar_t));
    RegCloseKey(open);
}

static int others(int argc, wchar_t **argv)
{
    CreateDirectoryW(ROOT, NULL);
    if (!wcscmp(argv[1], L"mark")) {
        char word[50];
        if (argv[2][0] == L'慢') Sleep(500);
        if (!wcsncmp(argv[2], L"很慢", 2)) Sleep(5000);
        WideCharToMultiByte(CP_UTF8, 0, argv[2], -1, word, sizeof word, NULL, NULL);
        note("%s：held.txt「%s」\n", word, held_text());
        return argc > 3 ? _wtoi(argv[3]) : 0;
    } else if (!wcscmp(argv[1], L"open")) {
        DWORD done;
        HANDLE file = CreateFileW(ROOT L"\\held.txt", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, NULL, CREATE_ALWAYS, 0, NULL);
        WriteFile(file, "old", 3, &done, NULL);
        leaves = _wtoi(argv[2]);
        size_t size = argc > 3 ? (size_t)_wtoi(argv[3]) << 20 : 0;
        volatile char *pages = size ? VirtualAlloc(NULL, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) : NULL;
        for (size_t at = 0; pages && at < size; at += 4096) pages[at] = (char)(at >> 12) | 1;
        stay();
    } else if (!wcscmp(argv[1], L"work") && argc > 5) {
        static char name[50];
        WideCharToMultiByte(CP_UTF8, 0, argv[2], -1, name, sizeof name, NULL, NULL);
        who = name;
        leaves = _wtoi(argv[3]);
        thinks = _wtoi(argv[4]);
        saves = _wtoi(argv[5]);
        if (argc > 7) swprintf(opens, 100, L"work %ls %ls 0 0", argv[6], argv[7]);
        if (argv[2][0] == L'慢') Sleep(2000);
        stay();
        if (strncmp(who, "走掉", 6)) note("%s自己走了\n", who);
    } else if (!wcscmp(argv[1], L"edit") && argc > 4) {
        static char name[50];
        WideCharToMultiByte(CP_UTF8, 0, argv[2], -1, name, sizeof name, NULL, NULL);
        who = name;
        edits = TRUE;
        changed = _wtoi(argv[3]);
        discards = _wtoi(argv[4]);
        another = argc > 5 ? _wtoi(argv[5]) : 0;
        stay();
    } else if (!wcscmp(argv[1], L"hang") && argc > 2) {
        static char name[50];
        WideCharToMultiByte(CP_UTF8, 0, argv[2], -1, name, sizeof name, NULL, NULL);
        who = name;
        hangs = TRUE;
        stay();
    } else if (!wcscmp(argv[1], L"watch")) {
        who = "看门狗";
        leaves = watches = TRUE;
        stay();
    } else if (!wcscmp(argv[1], L"stage")) {
        // 微软「MoveFileExW」「Run and RunOnce Registry Keys」和 ADR 0321。
        // 新旧都得留下给脚本核对，文件换好以后才能接着装。
        text_file(ROOT L"\\held.txt", "old");
        if (!replace_held("new")) return 1;
        // runonce.c 和 ADR 0321 第六条：机器键等它跑完，用户键和首开程序的先后没有保证。
        if (argc == 3 && !wcscmp(argv[2], L"once"))
            leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"NieNieResume", L"mark 续装");
    } else if (!wcscmp(argv[1], L"later")) {
        later();
    } else if (!wcscmp(argv[1], L"leave")) {
        note("登记换 held.txt：%d\n", replace_held("new"));
        later();
        SetLastError(0);
        BOOL answer = ExitWindowsEx(EWX_REBOOT, 0);
        note("没开特权要重启：%d %lu\n", answer, answer ? 0 : GetLastError());
        answer = restart(EWX_REBOOT);
        DWORD code = answer ? 0 : GetLastError();
        SetLastError(0);
        BOOL twice = ExitWindowsEx(EWX_REBOOT, 0);
        note("要重启：%d %lu，又要一回：%d %lu\n", answer, code, twice, twice ? 0 : GetLastError());
        if (argc > 2) return 0;
        Sleep(20000); // 没有窗口，不等它自己走
        note("还在\n");
    } else if (!wcscmp(argv[1], L"off")) {
        replace_held("new");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"one", L"mark 下回才跑");
        note("要关机：%d\n", restart(EWX_SHUTDOWN));
        Sleep(20000);
        note("还在\n");
    } else if (!wcscmp(argv[1], L"boss")) {
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limit = { { .LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE } };
        HANDLE job = CreateJobObjectW(NULL, NULL);
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limit, sizeof limit);
        run_and_wait(argc > 2 ? L"leave now" : L"leave", job);
        CloseHandle(job);
    } else if (!wcscmp(argv[1], L"steps")) {
        text_file(ROOT L"\\held.txt", "old");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"one", argv[2][0] == L'0' ? L"step 0" : L"step 1");
        replace_held("one");
    } else if (!wcscmp(argv[1], L"step")) {
        note("第一步：held.txt「%s」\n", held_text());
        note("孩子答 %lu\n", run_and_wait(L"mark 孩子 5", NULL));
        replace_held("two");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"two", L"mark \"慢 第二步\"");
        if (!restart(EWX_REBOOT)) note("要不了重启 %lu\n", GetLastError());
        if (argv[2][0] != L'0') Sleep(20000), note("还在\n");
    } else if (!wcscmp(argv[1], L"slow")) {
        text_file(ROOT L"\\held.txt", "old");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"one", L"mark 很慢的一步");
    } else if (!wcscmp(argv[1], L"shell")) {
        wchar_t me[MAX_PATH], line[MAX_PATH + 50];
        char script[1000];
        GetModuleFileNameW(NULL, me, MAX_PATH);
        text_file(ROOT L"\\held.txt", "old");
        set_class(L"Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\nieapp.exe", me);
        swprintf(line, MAX_PATH + 50, L"\"%ls\" mark 文档", me);
        set_class(L"Software\\Classes\\.nie", L"niefile");
        set_class(L"Software\\Classes\\niefile\\shell\\open\\command", line);
        text_file(ROOT L"\\two words.nie", "x");
        CopyFileW(me, L"C:\\nie.exe", FALSE);
        snprintf(script, sizeof script, "CreateObject(\"WScript.Shell\").Run \"C:\\nie.exe mark script\", 0, True\r\n");
        text_file(L"C:\\nie.vbs", script);
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"a", L"=nieapp.exe mark 登记过的名字");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"b", L"=" ROOT L"\\two words.nie");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"c", L"=C:\\nie.vbs");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"d", L"=C:\\nothing.exe /x");
        leave_step(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, L"RunOnce", L"e", L"mark 最后");
    } else {
        return -1;
    }
    return 0;
}

int wmain(int argc, wchar_t **argv)
{
    HKEY key;
    if (argc < 2) return 0;
    if (!wcscmp(argv[1], L"which")) return puts(EDITION) < 0;
    if (!wcscmp(argv[1], L"place")) return printf("%d\n", MoveFileExW(argv[2], argv[3], MOVEFILE_DELAY_UNTIL_REBOOT)) < 0;
    if (!wcscmp(argv[1], L"swap")) {
        wchar_t me[MAX_PATH];
        GetModuleFileNameW(NULL, me, MAX_PATH);
        return printf("%d\n", MoveFileExW(argv[2], me, MOVEFILE_REPLACE_EXISTING | MOVEFILE_DELAY_UNTIL_REBOOT)) < 0;
    }
    if (wcscmp(argv[1], L"list") && wcscmp(argv[1], L"check") && wcscmp(argv[1], L"far")) return others(argc, argv);
    if (argc < 3) return 0;
    BOOL itself = argc > 3 && !wcscmp(argv[1], L"far");
    int groups = _wtoi(argv[itself ? 3 : 2]), bad = 0;
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, MANAGER, 0, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY, &key);
    if (itself || !wcscmp(argv[1], L"list")) {
        wchar_t *list = calloc(groups * ARRAYSIZE(steps) * 100 + 4 * MAX_PATH, sizeof(wchar_t)), *at = list, me[MAX_PATH];
        CreateDirectoryW(ROOT, NULL);
        GetModuleFileNameW(NULL, me, MAX_PATH);
        if (itself) at += swprintf(at, MAX_PATH, L"\\??\\%ls", me) + 2;
        for (int i = 0; i < groups; i++) {
            for (size_t f = 0; f < ARRAYSIZE(files); f++) if (strcmp(files[f].before, "没有")) put(i, files[f].name, files[f].before);
            for (size_t s = 0; s < ARRAYSIZE(steps); s++) {
                at += swprintf(at, 100, L"\\??\\" ROOT L"\\%d %ls", i, steps[s].from) + 1;
                if (*steps[s].to) at += swprintf(at, 100, L"%ls\\??\\" ROOT L"\\%d %ls", steps[s].replace ? L"!" : L"", i, steps[s].to);
                at++;
            }
        }
        if (itself) {
            at += swprintf(at, MAX_PATH, L"\\??\\%ls", argv[2]) + 1;
            at += swprintf(at, MAX_PATH, L"\\??\\%ls", me) + 1;
        }
        LSTATUS code = RegSetValueExW(key, LIST, 0, REG_MULTI_SZ, (BYTE *)list, (at + 1 - list) * sizeof(wchar_t));
        printf("%ld\n", code);
        return code;
    }
    for (int i = 0; i < groups; i++) for (size_t f = 0; f < ARRAYSIZE(files); f++) {
        const char *now = text_of(i, files[f].name);
        if (strcmp(now, files[f].after) && ++bad <= 5) printf("%d %ls：「%s」，应当「%s」\n", i, files[f].name, now, files[f].after);
    }
    printf("不对的 %d 个，单子%s\n", bad, RegQueryValueExW(key, LIST, NULL, NULL, NULL, NULL) ? "空了" : "还在");
    return bad != 0;
}
