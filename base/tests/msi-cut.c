// SPDX-License-Identifier: LGPL-2.1-or-later
// 换新版换到一半，进程没了、盘满了，下一次装卸别的以后，要么全是旧的，要么全是新的。由 msi-cut.py 编、跑、杀。
// 六十个文件（有新旧都有的、只有一版有的，有三兆的）、一百八十个登记值、六个 ini 键、一个服务。
//   prep 做包、装旧版    up 换新版    fail 换新版，到最后一步失败，自己退回    next 卸一个没装过的（触发接着退）    user 用户自己改几样    look 只看
//   后面跟 f7 v12 这样的：用户改过的文件、登记值，别的照旧比，这几样要还是用户的
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef CAB
#define main original_msi_probe
#define tables msi_tables
#define steps msi_steps
#define package msi_package
#define put msi_put
#define run msi_run
#include "../../tools/milestones/install/msi.c"
#undef run
#undef put
#undef package
#undef tables
#undef steps
#undef main
#undef ROOT
#undef APP
#undef KEY
#define PACKED L"16384"
#else
#define PACKED L"8192"
#endif
#define ROOT L"C:\\Users\\Public\\nn-cut"
#define APP L"C:\\Program Files\\nn-cut"
#define KEY L"Software\\NNCut"
#define SERVICE L"NNCut"
#define GUID(n) L"{4E1E4E1E-0000-4D53-8000-0000000000" n L"}"
#ifndef FILES /* 逐个停点杀时加 -DFILES=10，步子少五倍 */
#define FILES 60
#endif
enum { VALUES = 3 };

static const wchar_t *const products[] = {NULL, GUID(L"A1"), GUID(L"A2"), GUID(L"A3")};
static BOOL users_file[FILES], users_value[FILES];

static BOOL has(int version, int i) { return version == 1 ? i % 5 != 4 : version == 2 ? i % 5 != 3 : i == 0; }
static int bytes(int i) { return i % 7 ? 100 + i * 1000 : 3000000; }

static void put(const wchar_t *path, const char *text, DWORD more)
{
    static char block[65536];
    DWORD done;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, text, (DWORD)strlen(text), &done, NULL);
    for (; more; more -= done) WriteFile(file, block, min(more, sizeof block), &done, NULL);
    CloseHandle(file);
}

static void run(MSIHANDLE db, const wchar_t *format, ...)
{
    wchar_t sql[800];
    MSIHANDLE view;
    va_list args;
    va_start(args, format);
    vswprintf(sql, ARRAYSIZE(sql), format, args);
    va_end(args);
    UINT code = MsiDatabaseOpenViewW(db, sql, &view);
    if (!code) {
        code = MsiViewExecute(view, 0);
        MsiCloseHandle(view);
    }
    if (code) {
        printf("sql %u %ls\n", code, sql);
        exit(3);
    }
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
    L"`IniFile` (`IniFile` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `DirProperty` CHAR(72), `Section` CHAR(96) NOT NULL LOCALIZABLE, `Key` CHAR(128) NOT NULL LOCALIZABLE, `Value` CHAR(255) NOT NULL LOCALIZABLE, `Action` SHORT NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `IniFile`)",
    L"`ServiceInstall` (`ServiceInstall` CHAR(72) NOT NULL, `Name` CHAR(255) NOT NULL, `DisplayName` CHAR(255) LOCALIZABLE, `ServiceType` LONG NOT NULL, `StartType` LONG NOT NULL, `ErrorControl` LONG NOT NULL, `LoadOrderGroup` CHAR(255), `Dependencies` CHAR(255), `StartName` CHAR(255), `Password` CHAR(255), `Arguments` CHAR(255), `Component_` CHAR(72) NOT NULL, `Description` CHAR(255) LOCALIZABLE PRIMARY KEY `ServiceInstall`)",
    L"`Upgrade` (`UpgradeCode` CHAR(38) NOT NULL, `VersionMin` CHAR(20), `VersionMax` CHAR(20), `Language` CHAR(255), `Attributes` LONG NOT NULL, `Remove` CHAR(255), `ActionProperty` CHAR(72) NOT NULL PRIMARY KEY `UpgradeCode`, `VersionMin`, `VersionMax`, `Language`, `Attributes`)",
    L"`CustomAction` (`Action` CHAR(72) NOT NULL, `Type` SHORT NOT NULL, `Source` CHAR(72), `Target` CHAR(255) PRIMARY KEY `Action`)",
    L"`InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
};
static const struct { const wchar_t *action; int at; } steps[] = {
    {L"FindRelatedProducts", 200}, {L"CostInitialize", 800}, {L"FileCost", 900}, {L"CostFinalize", 1000},
    {L"InstallValidate", 1400}, {L"InstallInitialize", 1500}, {L"RemoveExistingProducts", 1510},
    {L"ProcessComponents", 1600}, {L"UnpublishFeatures", 1800}, {L"RemoveRegistryValues", 2600},
    {L"RemoveIniValues", 3100}, {L"RemoveFiles", 3500}, {L"InstallFiles", 4000}, {L"WriteRegistryValues", 5000},
    {L"WriteIniValues", 5100}, {L"InstallServices", 5800}, {L"RegisterUser", 6000}, {L"RegisterProduct", 6100},
    {L"PublishFeatures", 6300}, {L"PublishProduct", 6400}, {L"InstallFinalize", 6600},
};

static void package(int v)
{
    wchar_t path[MAX_PATH], value[16];
    MSIHANDLE db, about;
    swprintf(path, MAX_PATH, ROOT L"\\p%d", v);
    CreateDirectoryW(path, NULL);
    wcscat(path, L"\\cut.msi");
    if (MsiOpenDatabaseW(path, (LPCWSTR)MSIDBOPEN_CREATE, &db)) exit(3);
    for (unsigned i = 0; i < ARRAYSIZE(tables); i++) run(db, L"CREATE TABLE %ls", tables[i]);
    swprintf(value, ARRAYSIZE(value), L"%d.0.0", v);
    const wchar_t *const properties[][2] = {
        {L"ProductCode", products[v]}, {L"UpgradeCode", v == 3 ? GUID(L"B3") : GUID(L"B1")}, {L"ProductName", L"NN cut"},
        {L"Manufacturer", L"NieNie"}, {L"ProductLanguage", L"1033"}, {L"ProductVersion", value}, {L"ALLUSERS", L"1"},
        {L"SecureCustomProperties", L"OLDONES"},
    };
    for (unsigned i = 0; i < ARRAYSIZE(properties); i++)
        run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('%ls', '%ls')", properties[i][0], properties[i][1]);
    run(db, L"INSERT INTO `Directory` (`Directory`, `DefaultDir`) VALUES ('TARGETDIR', 'SourceDir')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('ProgramFiles64Folder', 'TARGETDIR', '.')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('INSTALLDIR', 'ProgramFiles64Folder', '%ls:.')",
        v == 3 ? L"NNOTHER|nn-other" : L"nn-cut");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('ONLY', 'INSTALLDIR', 'only%d:.')", v);
#ifdef CAB
    run(db, L"INSERT INTO `Media` (`DiskId`, `LastSequence`, `Cabinet`) VALUES (1, 9999, 'data.cab')");
    open_cabinet(ROOT);
#else
    run(db, L"INSERT INTO `Media` (`DiskId`, `LastSequence`) VALUES (1, 9999)");
#endif
    run(db, L"INSERT INTO `Feature` (`Feature`, `Level`, `Attributes`) VALUES ('Main', 1, 0)");
    if (v == 2) {
        run(db, L"INSERT INTO `ServiceInstall` (`ServiceInstall`, `Name`, `ServiceType`, `StartType`, `ErrorControl`, `Component_`) VALUES ('s', '" SERVICE L"', 16, 3, 1, 'C0')");
        run(db, L"INSERT INTO `Upgrade` (`UpgradeCode`, `VersionMin`, `VersionMax`, `Attributes`, `ActionProperty`) VALUES ('" GUID(L"B1") L"', '1.0.0', '2.0.0', 256, 'OLDONES')");
    }
    for (int i = 0; i < FILES; i++) {
        if (!has(v, i)) continue;
        char text[64];
        sprintf(text, "version %d file %d.", v, i);
        swprintf(path, MAX_PATH, ROOT L"\\p%d\\f%d.txt", v, i);
        put(path, text, bytes(i));
#ifdef CAB
        char part[MAX_PATH], inside[16];
        sprintf(part, "C:\\Users\\Public\\nn-cut\\p%d\\f%d.txt", v, i);
        sprintf(inside, "f%d", i);
        if (!FCIAddFile(cabinet, part, inside, FALSE, next_cabinet, status, open_info, tcompTYPE_MSZIP)) exit(4);
        DeleteFileW(path);
#endif
        run(db, L"INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`) VALUES ('C%d', '{4E1E4E1E-%04d-4D53-800%d-000000000000}', '%ls', 256, 'f%d')",
            i, i, v == 3 ? 3 : 1, i % 5 >= 3 && v != 3 ? L"ONLY" : L"INSTALLDIR", i);
        run(db, L"INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('Main', 'C%d')", i);
        run(db, L"INSERT INTO `File` (`File`, `Component_`, `FileName`, `FileSize`, `Version`, `Attributes`, `Sequence`) VALUES ('f%d', 'C%d', 'f%d.txt', %d, '%d.0.0.0', " PACKED L", %d)",
            i, i, i, bytes(i) + (int)strlen(text), v, i + 1);
        if (v == 3) break;
        for (int k = 0; k < VALUES; k++)
            run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r%d_%d', 2, '" KEY L"\\k%d', 'v%d', 'version %d', 'C%d')", i, k, i, k, v, i);
        if (i % 10 == 0)
            run(db, L"INSERT INTO `IniFile` (`IniFile`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action`, `Component_`) VALUES ('i%d', 'set.ini', 'INSTALLDIR', 'S', 'K%d', 'version %d', 0, 'C%d')", i, i, v, i);
    }
#ifdef CAB
    swprintf(path, MAX_PATH, ROOT L"\\p%d\\data.cab", v);
    if (!FCIFlushCabinet(cabinet, FALSE, next_cabinet, status) || !FCIDestroy(cabinet) || !MoveFileW(ROOT L"\\data.cab", path)) exit(4);
#endif
    for (unsigned i = 0; i < ARRAYSIZE(steps); i++)
        run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('%ls', '', %d)", steps[i].action, steps[i].at);
    run(db, L"INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('Stop', 19, '', 'no')");
    run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('Stop', 'FAIL', 6500)");
    MsiGetSummaryInformationW(db, NULL, 20, &about);
    MsiSummaryInfoSetPropertyW(about, 2, VT_LPSTR, 0, NULL, L"Installation Database");
    MsiSummaryInfoSetPropertyW(about, 7, VT_LPSTR, 0, NULL, L"x64;1033");
    swprintf(path, MAX_PATH, L"{4E1E4E1E-0000-4D53-8000-0000000000F%d}", v);
    MsiSummaryInfoSetPropertyW(about, 9, VT_LPSTR, 0, NULL, path);
    MsiSummaryInfoSetPropertyW(about, 14, VT_I4, 500, NULL, NULL);
    MsiSummaryInfoSetPropertyW(about, 15, VT_I4, 0, NULL, NULL);
    MsiSummaryInfoPersist(about);
    MsiCloseHandle(about);
    if (MsiDatabaseCommit(db)) exit(3);
    MsiCloseHandle(db);
}

static BOOL place(int i, int version, wchar_t *path)
{
    if (i % 5 < 3) swprintf(path, MAX_PATH, APP L"\\f%d.txt", i);
    else swprintf(path, MAX_PATH, APP L"\\only%d\\f%d.txt", version, i);
    return GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES;
}

// 现在是第几版。0 是没有，9 是不像样（半截）
static int file_version(int i)
{
    wchar_t path[MAX_PATH];
    char text[64] = "", want[64];
    LARGE_INTEGER size;
    DWORD done;
    if (!place(i, 1, path) && !place(i, 2, path)) return 0;
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(file, text, sizeof text - 1, &done, NULL);
    GetFileSizeEx(file, &size);
    CloseHandle(file);
    for (int v = 1; v <= 2; v++) {
        sprintf(want, "version %d file %d.", v, i);
        if (!strncmp(text, want, strlen(want)) && size.QuadPart == bytes(i) + (int)strlen(want)) return v;
    }
    return 9;
}

static int text_version(const wchar_t *text) { return !*text ? 0 : !wcscmp(text, L"version 1") ? 1 : !wcscmp(text, L"version 2") ? 2 : 9; }

static int value_version(int i, int k)
{
    wchar_t key[60], name[8], text[40] = L"";
    DWORD size = sizeof text;
    swprintf(key, ARRAYSIZE(key), KEY L"\\k%d", i);
    swprintf(name, ARRAYSIZE(name), L"v%d", k);
    if (RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, text, &size)) return 0;
    return text_version(text);
}

static int ini_version(int i)
{
    wchar_t key[8], text[40];
    swprintf(key, ARRAYSIZE(key), L"K%d", i);
    GetPrivateProfileStringW(L"S", key, L"", text, ARRAYSIZE(text), APP L"\\set.ini");
    return text_version(text);
}

static BOOL has_service(void)
{
    SC_HANDLE manager = OpenSCManagerW(NULL, NULL, SC_MANAGER_CONNECT), service = OpenServiceW(manager, SERVICE, SERVICE_QUERY_STATUS);
    if (service) CloseServiceHandle(service);
    CloseServiceHandle(manager);
    return service != NULL;
}

static BOOL begins(const wchar_t *path, const char *want)
{
    char text[40] = "";
    DWORD done;
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    ReadFile(file, text, (DWORD)strlen(want), &done, NULL);
    CloseHandle(file);
    return !strcmp(text, want);
}

// 用户改过的那份还在不在：原处，或者换开放着的 .new
static BOOL still_users_file(int i)
{
    wchar_t path[MAX_PATH];
    char want[40];
    WIN32_FIND_DATAW item;
    BOOL found = FALSE;
    sprintf(want, "user keeps this %d.", i);
    for (int v = 1; v <= 2; v++) if (place(i, v, path) && begins(path, want)) return TRUE;
    HANDLE search = FindFirstFileW(L"C:\\Config.Msi\\*.new", &item);
    if (search == INVALID_HANDLE_VALUE) return FALSE;
    do {
        swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName);
        found = begins(path, want);
    } while (!found && FindNextFileW(search, &item));
    FindClose(search);
    return found;
}

static BOOL still_users_value(int i)
{
    wchar_t key[60], text[40] = L"";
    DWORD size = sizeof text;
    swprintf(key, ARRAYSIZE(key), KEY L"\\k%d", i);
    return !RegGetValueW(HKEY_LOCAL_MACHINE, key, L"v1", RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, text, &size) &&
           !wcscmp(text, L"user keeps this");
}

// 不截短、不换文件，像多数编辑器那样原地盖。改成了的说出来
static void user(void)
{
    wchar_t path[MAX_PATH], key[60];
    char text[40];
    DWORD done;
    HKEY opened;
    for (int i = 0; i < FILES; i++) {
        if (users_file[i] && (place(i, 1, path) || place(i, 2, path))) {
            HANDLE file = CreateFileW(path, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
            sprintf(text, "user keeps this %d.", i);
            if (WriteFile(file, text, (DWORD)strlen(text), &done, NULL)) printf("f%d ", i);
            CloseHandle(file);
        }
        swprintf(key, ARRAYSIZE(key), KEY L"\\k%d", i);
        if (users_value[i] && !RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, 0, KEY_SET_VALUE | KEY_WOW64_64KEY, &opened)) {
            if (!RegSetValueExW(opened, L"v1", 0, REG_SZ, (const BYTE *)L"user keeps this", 32)) printf("v%d ", i);
            RegCloseKey(opened);
        }
    }
    printf("\n");
}

static int count(const wchar_t *mask)
{
    WIN32_FIND_DATAW item;
    int n = 0;
    HANDLE search = FindFirstFileW(mask, &item);
    if (search == INVALID_HANDLE_VALUE) return 0;
    do n++; while (FindNextFileW(search, &item));
    FindClose(search);
    return n;
}

// 差得少的说出是哪几样，照旧版比
static void differ(int *wrong, int version, const char *what, int i, int k, int now, int want)
{
    static int said;
    if (now == want) return;
    if (version == 1 && ++said <= 4) printf(" %s %d.%d is %d", what, i, k, now);
    wrong[version]++;
}

static void look(void)
{
    int wrong[3] = {0}, lost = 0, half = 0;
    for (int v = 1; v <= 2; v++) {
        for (int i = 0; i < FILES; i++) {
            int want = has(v, i) ? v : 0;
            if (!users_file[i]) differ(wrong, v, "file", i, 0, file_version(i), want);
            for (int k = 0; k < VALUES; k++)
                if (!users_value[i] || k != 1) differ(wrong, v, "value", i, k, value_version(i, k), want);
            if (i % 10 == 0) differ(wrong, v, "ini", i, 0, ini_version(i), want);
        }
        for (int p = 1; p <= 2; p++) differ(wrong, v, "product", p, 0, MsiQueryProductStateW(products[p]) == INSTALLSTATE_DEFAULT, p == v);
        differ(wrong, v, "service", 0, 0, has_service(), v == 2);
    }
    printf("\n");
    for (int i = 0; i < FILES; i++) {
        lost += (users_file[i] && !still_users_file(i)) + (users_value[i] && !still_users_value(i));
        half += !users_file[i] && file_version(i) == 9;
    }
    printf("%s old=%d new=%d lost=%d half=%d rbf=%d rbs=%d aside=%d\n", !wrong[1] ? "OLD" : !wrong[2] ? "NEW" : "MIXED", wrong[1], wrong[2], lost, half,
           count(L"C:\\Config.Msi\\*.rbf"), count(L"C:\\Config.Msi\\*.rbs"), count(L"C:\\Config.Msi\\*.new"));
}

int main(int argc, char **argv)
{
    LARGE_INTEGER rate, before, after;
    const char *mode = argc > 1 ? argv[1] : "look";
    UINT code = 0;
    for (int i = 2; i < argc; i++) {
        int n = atoi(argv[i] + 1);
        if (n >= 0 && n < FILES) *(argv[i][0] == 'f' ? &users_file[n] : &users_value[n]) = TRUE;
    }
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    QueryPerformanceFrequency(&rate);
    if (!strcmp(mode, "user")) { user(); return 0; }
    if (!strcmp(mode, "prep")) {
        CreateDirectoryW(ROOT, NULL);
        for (int v = 1; v <= 3; v++) package(v);
    }
    printf("start\n");
    fflush(stdout);
    QueryPerformanceCounter(&before);
    if (!strcmp(mode, "prep")) code = MsiInstallProductW(ROOT L"\\p1\\cut.msi", L"");
    if (!strcmp(mode, "up")) code = MsiInstallProductW(ROOT L"\\p2\\cut.msi", L"");
    if (!strcmp(mode, "fail")) code = MsiInstallProductW(ROOT L"\\p2\\cut.msi", L"FAIL=1");
    if (!strcmp(mode, "next")) code = MsiConfigureProductW(products[3], INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT);
    QueryPerformanceCounter(&after);
    printf("%s %u, %lld ms\n", mode, code, (after.QuadPart - before.QuadPart) * 1000 / rate.QuadPart);
    look();
    return 0;
}
