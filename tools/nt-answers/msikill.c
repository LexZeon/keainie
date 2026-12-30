// SPDX-License-Identifier: MIT
// 装到一半，安装器没了（被杀、断电），下一次用到安装器时，盘上和登记项里各是什么样。
// 微软「Rollback Installation」「Windows Installer Error Messages」的 1704（有一个没装完的，得先撤掉它）。
//   msikill <other|same|remove|edited|gone|away>  没了以后：装另一个产品、装同一个、卸同一个、
//   用户先改了装进来的那份再装另一个、删了它再装另一个、另存成一份新的再装另一个
// 自己做两个不压缩的小包。子进程去装，看到最后一个登记值写下了就停在界面回调里，父进程结束它和所有 msiexec.exe。
// 只动 C:\Program Files\nienie-kill、C:\Users\Public\nienie-kill 和 HKLM\Software\NieNieKill。会结束别人的 msiexec，只在一次性机器上跑。
// 库：-lmsi -ladvapi32
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <stdio.h>
#include <tlhelp32.h>
#include <wchar.h>

#define ROOT L"C:\\Users\\Public\\nienie-kill"
#define APP L"C:\\Program Files\\nienie-kill"
#define KEY L"Software\\NieNieKill"
#define READY L"Local\\nienie-kill-ready"

static void put(const wchar_t *path, const char *text)
{
    // 建的和改的时候一样，算没被人改过，装的时候才盖（文档「Default File Versioning」）
    FILETIME now;
    DWORD done;
    HANDLE h = CreateFileW(path, GENERIC_WRITE | FILE_WRITE_ATTRIBUTES, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, text, (DWORD)strlen(text), &done, NULL);
    GetSystemTimeAsFileTime(&now);
    SetFileTime(h, &now, NULL, &now);
    CloseHandle(h);
}

static void run(MSIHANDLE db, const wchar_t *sql)
{
    MSIHANDLE view;
    UINT code = MsiDatabaseOpenViewW(db, sql, &view);
    if (!code) {
        code = MsiViewExecute(view, 0);
        MsiCloseHandle(view);
    }
    if (code) { printf("sql %u %ls\n", code, sql); exit(3); }
}

static const wchar_t *const tables[] = {
    L"`Property` (`Property` CHAR(72) NOT NULL, `Value` LONGCHAR NOT NULL LOCALIZABLE PRIMARY KEY `Property`)",
    L"`Directory` (`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY `Directory`)",
    L"`Component` (`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72) PRIMARY KEY `Component`)",
    L"`Feature` (`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64) LOCALIZABLE, `Description` CHAR(255) LOCALIZABLE, `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL PRIMARY KEY `Feature`)",
    L"`FeatureComponents` (`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Feature_`, `Component_`)",
    L"`File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL PRIMARY KEY `File`)",
    L"`Media` (`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64) LOCALIZABLE, `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72) PRIMARY KEY `DiskId`)",
    L"`Registry` (`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL LOCALIZABLE, `Name` CHAR(255) LOCALIZABLE, `Value` LONGCHAR LOCALIZABLE, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Registry`)",
    L"`InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
};
static const struct { const wchar_t *action; int at; } steps[] = {
    { L"CostInitialize", 800 }, { L"FileCost", 900 }, { L"CostFinalize", 1000 }, { L"InstallValidate", 1400 }, { L"InstallInitialize", 1500 },
    { L"ProcessComponents", 1600 }, { L"UnpublishFeatures", 1800 }, { L"RemoveRegistryValues", 2600 }, { L"RemoveFiles", 3500 },
    { L"InstallFiles", 4000 }, { L"WriteRegistryValues", 5000 }, { L"RegisterUser", 6000 }, { L"RegisterProduct", 6100 },
    { L"PublishFeatures", 6300 }, { L"PublishProduct", 6400 }, { L"InstallFinalize", 6600 },
};

/// 第一个：a.txt（用户原来就有）、new.txt、改 Mine、添 Fresh。第二个：只有 other.txt
static void package(int which)
{
    wchar_t path[MAX_PATH], sql[600];
    MSIHANDLE db, about;
    swprintf(path, MAX_PATH, ROOT L"\\p%d", which);
    CreateDirectoryW(path, NULL);
    swprintf(path, MAX_PATH, ROOT L"\\p%d\\kill.msi", which);
    if (MsiOpenDatabaseW(path, (LPCWSTR)MSIDBOPEN_CREATE, &db)) exit(3);
    for (unsigned i = 0; i < ARRAYSIZE(tables); i++) {
        swprintf(sql, 600, L"CREATE TABLE %ls", tables[i]);
        run(db, sql);
    }
    const wchar_t *const props[][2] = {
        { L"ProductCode", which == 1 ? L"{4E1E4E1E-0000-4D53-8000-0000000000C1}" : L"{4E1E4E1E-0000-4D53-8000-0000000000C2}" },
        { L"UpgradeCode", which == 1 ? L"{4E1E4E1E-0000-4D53-8000-0000000000D1}" : L"{4E1E4E1E-0000-4D53-8000-0000000000D2}" },
        { L"ProductName", which == 1 ? L"NieNie kill 1" : L"NieNie kill 2" }, { L"Manufacturer", L"NieNie" },
        { L"ProductLanguage", L"1033" }, { L"ProductVersion", L"1.0.0" }, { L"ALLUSERS", L"1" }, { L"ARPSYSTEMCOMPONENT", L"1" } };
    for (unsigned i = 0; i < ARRAYSIZE(props); i++) {
        swprintf(sql, 600, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('%ls', '%ls')", props[i][0], props[i][1]);
        run(db, sql);
    }
    run(db, L"INSERT INTO `Directory` (`Directory`, `DefaultDir`) VALUES ('TARGETDIR', 'SourceDir')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('ProgramFiles64Folder', 'TARGETDIR', '.')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('INSTALLDIR', 'ProgramFiles64Folder', 'KILL|nienie-kill:.')");
    run(db, L"INSERT INTO `Media` (`DiskId`, `LastSequence`) VALUES (1, 9)");
    run(db, L"INSERT INTO `Feature` (`Feature`, `Level`, `Attributes`) VALUES ('Main', 1, 0)");
    const wchar_t *const names[] = { which == 1 ? L"a.txt" : L"other.txt", L"new.txt" };
    for (int i = 0; i < (which == 1 ? 2 : 1); i++) {
        swprintf(path, MAX_PATH, ROOT L"\\p%d\\%ls", which, names[i]);
        put(path, "package");
        swprintf(sql, 600, L"INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`) VALUES ('C%d', '{4E1E4E1E-0000-4D53-8000-0000000000%d%d}', 'INSTALLDIR', 256, '%ls')", i, which, i, names[i]);
        run(db, sql);
        swprintf(sql, 600, L"INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('Main', 'C%d')", i);
        run(db, sql);
        swprintf(sql, 600, L"INSERT INTO `File` (`File`, `Component_`, `FileName`, `FileSize`, `Attributes`, `Sequence`) VALUES ('%ls', 'C%d', '%ls', 7, 8192, %d)", names[i], i, names[i], i + 1);
        run(db, sql);
    }
    if (which == 1) {
        run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r1', 2, '" KEY L"', 'Mine', 'package', 'C0')");
        run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r2', 2, '" KEY L"', 'Zlast', 'package', 'C0')");
    }
    for (unsigned i = 0; i < ARRAYSIZE(steps); i++) {
        swprintf(sql, 600, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('%ls', '', %d)", steps[i].action, steps[i].at);
        run(db, sql);
    }
    MsiGetSummaryInformationW(db, NULL, 20, &about);
    MsiSummaryInfoSetPropertyW(about, 1, VT_I2, 1252, NULL, NULL);
    MsiSummaryInfoSetPropertyW(about, 2, VT_LPSTR, 0, NULL, L"Installation Database");
    MsiSummaryInfoSetPropertyW(about, 3, VT_LPSTR, 0, NULL, L"nienie kill");
    MsiSummaryInfoSetPropertyW(about, 4, VT_LPSTR, 0, NULL, L"NieNie");
    MsiSummaryInfoSetPropertyW(about, 7, VT_LPSTR, 0, NULL, L"x64;1033");
    MsiSummaryInfoSetPropertyW(about, 9, VT_LPSTR, 0, NULL, which == 1 ? L"{4E1E4E1E-0000-4D53-8000-0000000000E1}" : L"{4E1E4E1E-0000-4D53-8000-0000000000E2}");
    MsiSummaryInfoSetPropertyW(about, 14, VT_I4, 500, NULL, NULL);
    MsiSummaryInfoSetPropertyW(about, 15, VT_I4, 0, NULL, NULL);
    MsiSummaryInfoPersist(about);
    MsiCloseHandle(about);
    if (MsiDatabaseCommit(db)) exit(3);
    MsiCloseHandle(db);
}

static BOOL value(const wchar_t *name, wchar_t text[64])
{
    DWORD size = 64 * sizeof(wchar_t);
    text[0] = 0;
    return !RegGetValueW(HKEY_LOCAL_MACHINE, KEY, name, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, text, &size);
}

/// 最后一个值写下以后的头一次回调：说一声，再也不回来
static INT WINAPI stop_here(void *context, UINT type, LPCWSTR message)
{
    wchar_t text[64];
    (void)context; (void)type; (void)message;
    if (value(L"Zlast", text)) {
        HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, READY);
        SetEvent(ready);
        Sleep(INFINITE);
    }
    return IDOK;
}

static void show(const char *what, const wchar_t *path)
{
    char text[64] = "";
    DWORD size = 0;
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { printf(" %s=-", what); return; }
    ReadFile(h, text, sizeof text - 1, &size, NULL);
    CloseHandle(h);
    printf(" %s=[%s]", what, text);
}

static int count(const wchar_t *pattern)
{
    WIN32_FIND_DATAW data;
    int n = 0;
    HANDLE find = FindFirstFileW(pattern, &data);
    if (find == INVALID_HANDLE_VALUE) return 0;
    do n++; while (FindNextFileW(find, &data));
    FindClose(find);
    return n;
}

static void state(const char *when)
{
    wchar_t text[64];
    printf("%s:", when);
    show("a", APP L"\\a.txt");
    show("new", APP L"\\new.txt");
    show("other", APP L"\\other.txt");
    if (value(L"Mine", text)) printf(" Mine=[%ls]", text); else printf(" Mine=-");
    if (value(L"Zlast", text)) printf(" Zlast=[%ls]", text); else printf(" Zlast=-");
    printf(" p1=%d p2=%d", MsiQueryProductStateW(L"{4E1E4E1E-0000-4D53-8000-0000000000C1}"), MsiQueryProductStateW(L"{4E1E4E1E-0000-4D53-8000-0000000000C2}"));
    printf(" old=%d\n", count(L"C:\\Config.Msi\\*.rbf"));
    fflush(stdout);
}

/// 真 Windows 上动手的是 msiexec 服务，不是叫它的那个
static void end_installers(HANDLE child)
{
    TOKEN_PRIVILEGES debug = { 1, { { { 0, 0 }, SE_PRIVILEGE_ENABLED } } };
    PROCESSENTRY32W one = { .dwSize = sizeof one };
    HANDLE token, all;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &token)) {
        LookupPrivilegeValueW(NULL, L"SeDebugPrivilege", &debug.Privileges[0].Luid);
        AdjustTokenPrivileges(token, FALSE, &debug, 0, NULL, NULL);
        CloseHandle(token);
    }
    all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    for (BOOL more = Process32FirstW(all, &one); more; more = Process32NextW(all, &one)) {
        if (_wcsicmp(one.szExeFile, L"msiexec.exe")) continue;
        HANDLE h = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, FALSE, one.th32ProcessID);
        if (!h) { printf("cannot end msiexec %lu\n", GetLastError()); continue; }
        TerminateProcess(h, 1);
        WaitForSingleObject(h, 10000);
        CloseHandle(h);
    }
    CloseHandle(all);
    TerminateProcess(child, 1);
    WaitForSingleObject(child, 10000);
}

int main(int argc, char **argv)
{
    const char *mode = argc > 1 ? argv[1] : "other";
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    if (!strcmp(mode, "child")) {
        MsiSetExternalUIW(stop_here, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
        printf("not stopped %u\n", MsiInstallProductW(ROOT L"\\p1\\kill.msi", L"REBOOT=ReallySuppress"));
        return 1;
    }
    CreateDirectoryW(ROOT, NULL);
    CreateDirectoryW(APP, NULL);
    package(1);
    package(2);
    put(APP L"\\a.txt", "user");
    HKEY key;
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, KEY, 0, NULL, 0, KEY_ALL_ACCESS | KEY_WOW64_64KEY, NULL, &key, NULL);
    RegSetValueExW(key, L"Mine", 0, REG_SZ, (const BYTE *)L"user", 10);
    state("before");

    wchar_t self[MAX_PATH], command[MAX_PATH + 20];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(command, ARRAYSIZE(command), L"\"%ls\" child", self);
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, READY);
    STARTUPINFOW start = { .cb = sizeof start };
    PROCESS_INFORMATION child;
    if (!CreateProcessW(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &start, &child)) return 3;
    HANDLE both[] = { ready, child.hProcess };
    if (WaitForMultipleObjects(2, both, FALSE, 40000) != WAIT_OBJECT_0) printf("never got there\n");
    end_installers(child.hProcess);
    state("ended");

    if (!strcmp(mode, "edited")) {
        // 原地改，还是装进来的那一份
        DWORD done;
        HANDLE h = CreateFileW(APP L"\\a.txt", GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        WriteFile(h, "edited!", 7, &done, NULL);
        CloseHandle(h);
        RegSetValueExW(key, L"Mine", 0, REG_SZ, (const BYTE *)L"edited", 14);
    } else if (!strcmp(mode, "gone")) {
        DeleteFileW(APP L"\\a.txt");
        RegDeleteValueW(key, L"Mine");
    } else if (!strcmp(mode, "away")) {
        MoveFileW(APP L"\\a.txt", APP L"\\moved.txt");
        put(APP L"\\a.txt", "another");
    }
    UINT code;
    if (!strcmp(mode, "same")) code = MsiInstallProductW(ROOT L"\\p1\\kill.msi", L"REBOOT=ReallySuppress");
    else if (!strcmp(mode, "remove")) code = MsiConfigureProductW(L"{4E1E4E1E-0000-4D53-8000-0000000000C1}", INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT);
    else code = MsiInstallProductW(ROOT L"\\p2\\kill.msi", L"REBOOT=ReallySuppress");
    printf("%s: %u\n", mode, code);
    state("then");
    if (!strcmp(mode, "away")) { show("moved", APP L"\\moved.txt"); puts(""); }
    if (!strcmp(mode, "edited") || !strcmp(mode, "away")) printf("aside=%d\n", count(L"C:\\Config.Msi\\*.new"));

    // 收拾
    MsiConfigureProductW(L"{4E1E4E1E-0000-4D53-8000-0000000000C2}", INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT);
    MsiConfigureProductW(L"{4E1E4E1E-0000-4D53-8000-0000000000C1}", INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT);
    RegCloseKey(key);
    return 0;
}
