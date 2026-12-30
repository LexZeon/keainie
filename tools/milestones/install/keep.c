// SPDX-License-Identifier: MIT
// 安装包半路取消、半路不成、提交以后才取消、换新版、换文件夹装、修、卸的时候，用户原来就有的文件、ini、登记项动没动，旧版还在不在。
// 自己拿 msi.dll 做一个小产品的两版（文件不压，摆在包旁边），用公开的接口装（文档「MsiInstallProductW」「MsiSetExternalUIW」：
// 外面的界面答 IDCANCEL 就是取消），把装完以后盘上、登记项里的样子一行行打出来，和真 Windows 比。
// 什么时候取消不看快慢：看到「该写的都写下了」才答 IDCANCEL。
//   keep.exe [volume=另一个卷上的一个文件夹] [links=摆好了链接的文件夹] [只做哪几段的号…]
//   keep.exe fixed-off / fixed-on  分开跑原卷第十二段，合起来仍是 keep.exe 12
//   keep.exe transitive-off / transitive-on  第十二段的变体，另看文件、登记项和中途取消
//   keep.exe scopes  只做第十五段前两组的装和卸，不开故意失败的子进程（base/tests/installs.sh）
//   keep.exe dual / dual-user / dual-command / dual-fixed  第十五段换成双用途包或命令行选范围，另查 Root=-1
// 只在 C:\Program Files\捏捏留底、C:\Users\Public\nienie-keep、HKLM\Software\NieNieKeep 和 Software\Classes 里名字带 nieniekeep 的几把键里动，
// 都是自己建的。第十七段要另一个卷：没给就自己做一个 40 MB 的虚拟盘挂成 X:（只有 CI 上的真 Windows 这样）。
// 库：-lmsi -ladvapi32
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <stdarg.h>
#include <stdio.h>
#include <wchar.h>

#define APP L"C:\\Program Files\\捏捏留底"
#define ROOT L"C:\\Users\\Public\\nienie-keep"
#define OTHER ROOT L"\\别处"
#define KEY L"Software\\NieNieKeep"
#define FOLDERS L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\Folders"
#define CLASSES L"Software\\Classes\\"
#define CLASS L"{4E1E4E1E-0000-4D53-8000-000000000061}"
#define APPLICATION L"{4E1E4E1E-0000-4D53-8000-000000000062}"
#define PRODUCT_1 L"{4E1E4E1E-0000-4D53-8000-000000000031}"
#define PRODUCT_2 L"{4E1E4E1E-0000-4D53-8000-000000000032}"

static void line(const wchar_t *format, ...)
{
    wchar_t text[2000];
    char out[6000];
    va_list list;
    va_start(list, format);
    vswprintf(text, 2000, format, list);
    va_end(list);
    WideCharToMultiByte(CP_UTF8, 0, text, -1, out, sizeof out, NULL, NULL);
    puts(out);
    fflush(stdout);
}

// ---- 做包 ----

static void run(MSIHANDLE db, const wchar_t *format, ...)
{
    wchar_t sql[3000];
    MSIHANDLE view;
    UINT code;
    va_list list;
    va_start(list, format);
    vswprintf(sql, 3000, format, list);
    va_end(list);
    if (!(code = MsiDatabaseOpenViewW(db, sql, &view))) {
        code = MsiViewExecute(view, 0);
        MsiCloseHandle(view);
    }
    if (code) { line(L"做包时 %u：%ls", code, sql); exit(1); }
}

static void put(const wchar_t *path, const char *text)
{
    FILE *file = _wfopen(path, L"wb");
    FILETIME now;
    if (!file) { line(L"写不了 %ls", path); return; }
    fputs(text, file);
    fclose(file);
    // 建的时候和改的时候一样，算没被人改过（文档「Default File Versioning」），不然装的时候不盖
    HANDLE h = CreateFileW(path, FILE_WRITE_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
    GetSystemTimeAsFileTime(&now);
    SetFileTime(h, &now, NULL, &now);
    CloseHandle(h);
}

/// 改的时间往后挪一分钟：看着像装好以后被人改过
static void later(const wchar_t *path)
{
    FILETIME now;
    HANDLE h = CreateFileW(path, FILE_WRITE_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
    GetSystemTimeAsFileTime(&now);
    ULARGE_INTEGER moved = { .LowPart = now.dwLowDateTime, .HighPart = now.dwHighDateTime };
    moved.QuadPart += 600000000;
    now.dwLowDateTime = moved.LowPart;
    now.dwHighDateTime = moved.HighPart;
    SetFileTime(h, NULL, NULL, &now);
    CloseHandle(h);
}

static const wchar_t *const tables[] = {
    L"`Property` (`Property` CHAR(72) NOT NULL, `Value` LONGCHAR NOT NULL LOCALIZABLE PRIMARY KEY `Property`)",
    L"`Directory` (`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY `Directory`)",
    L"`Component` (`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72) PRIMARY KEY `Component`)",
    L"`Feature` (`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64) LOCALIZABLE, `Description` CHAR(255) LOCALIZABLE, `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL PRIMARY KEY `Feature`)",
    L"`FeatureComponents` (`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Feature_`, `Component_`)",
    L"`File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL PRIMARY KEY `File`)",
    L"`CreateFolder` (`Directory_` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Directory_`, `Component_`)",
    L"`Media` (`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64) LOCALIZABLE, `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72) PRIMARY KEY `DiskId`)",
    L"`Registry` (`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL LOCALIZABLE, `Name` CHAR(255) LOCALIZABLE, `Value` LONGCHAR LOCALIZABLE, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Registry`)",
    L"`IniFile` (`IniFile` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `DirProperty` CHAR(72), `Section` CHAR(96) NOT NULL LOCALIZABLE, `Key` CHAR(128) NOT NULL LOCALIZABLE, `Value` CHAR(255) NOT NULL LOCALIZABLE, `Action` SHORT NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `IniFile`)",
    L"`Class` (`CLSID` CHAR(38) NOT NULL, `Context` CHAR(32) NOT NULL, `Component_` CHAR(72) NOT NULL, `ProgId_Default` CHAR(255), `Description` CHAR(255) LOCALIZABLE, `AppId_` CHAR(38), `FileTypeMask` CHAR(255), `Icon_` CHAR(72), `IconIndex` SHORT, `DefInprocHandler` CHAR(32), `Argument` CHAR(255), `Feature_` CHAR(38) NOT NULL, `Attributes` SHORT PRIMARY KEY `CLSID`, `Context`, `Component_`)",
    L"`AppId` (`AppId` CHAR(38) NOT NULL, `RemoteServerName` CHAR(255), `LocalService` CHAR(255), `ServiceParameters` CHAR(255), `DllSurrogate` CHAR(255), `ActivateAtStorage` SHORT, `RunAsInteractiveUser` SHORT PRIMARY KEY `AppId`)",
    L"`ProgId` (`ProgId` CHAR(255) NOT NULL, `ProgId_Parent` CHAR(255), `Class_` CHAR(38), `Description` CHAR(255) LOCALIZABLE, `Icon_` CHAR(72), `IconIndex` SHORT PRIMARY KEY `ProgId`)",
    L"`Extension` (`Extension` CHAR(255) NOT NULL, `Component_` CHAR(72) NOT NULL, `ProgId_` CHAR(255), `MIME_` CHAR(64), `Feature_` CHAR(38) NOT NULL PRIMARY KEY `Extension`, `Component_`)",
    L"`Verb` (`Extension_` CHAR(255) NOT NULL, `Verb` CHAR(32) NOT NULL, `Sequence` SHORT, `Command` CHAR(255) LOCALIZABLE, `Argument` CHAR(255) LOCALIZABLE PRIMARY KEY `Extension_`, `Verb`)",
    L"`MIME` (`ContentType` CHAR(64) NOT NULL, `Extension_` CHAR(255) NOT NULL, `CLSID` CHAR(38) PRIMARY KEY `ContentType`)",
    L"`Upgrade` (`UpgradeCode` CHAR(38) NOT NULL, `VersionMin` CHAR(20), `VersionMax` CHAR(20), `Language` CHAR(255), `Attributes` SHORT NOT NULL, `Remove` CHAR(255), `ActionProperty` CHAR(72) NOT NULL PRIMARY KEY `UpgradeCode`, `VersionMin`, `VersionMax`, `Language`, `Attributes`)",
    L"`CustomAction` (`Action` CHAR(72) NOT NULL, `Type` SHORT NOT NULL, `Source` CHAR(72), `Target` CHAR(255) PRIMARY KEY `Action`)",
    L"`InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)",
};

static const struct { const wchar_t *action, *condition; int at; } steps[] = {
    { L"FindRelatedProducts", L"", 200 }, { L"CostInitialize", L"", 800 }, { L"FileCost", L"", 900 }, { L"CostFinalize", L"", 1000 },
    { L"InstallValidate", L"", 1400 }, { L"InstallInitialize", L"", 1500 }, { L"RemoveExistingProducts", L"", 1510 },
    { L"ProcessComponents", L"", 1600 }, { L"UnpublishFeatures", L"", 1800 }, { L"RemoveRegistryValues", L"", 2600 },
    { L"UnregisterClassInfo", L"", 2700 }, { L"UnregisterExtensionInfo", L"", 2800 }, { L"UnregisterProgIdInfo", L"", 2900 }, { L"UnregisterMIMEInfo", L"", 3000 },
    { L"RemoveIniValues", L"", 3100 }, { L"RemoveFiles", L"", 3500 }, { L"RemoveFolders", L"", 3600 }, { L"CreateFolders", L"", 3700 },
    { L"InstallFiles", L"", 4000 }, { L"RegisterClassInfo", L"", 4600 }, { L"RegisterExtensionInfo", L"", 4700 }, { L"RegisterProgIdInfo", L"", 4800 },
    { L"RegisterMIMEInfo", L"", 4900 }, { L"WriteRegistryValues", L"", 5000 }, { L"WriteIniValues", L"", 5100 }, { L"Break", L"FAIL = 1", 5200 },
    { L"RegisterUser", L"", 6000 }, { L"RegisterProduct", L"", 6100 }, { L"PublishFeatures", L"", 6300 }, { L"PublishProduct", L"", 6400 },
    { L"BreakLate", L"FAIL = 2", 6500 }, { L"InstallFinalize", L"", 6600 }, { L"After", L"", 6700 }, { L"BreakAfter", L"FAIL = 3", 6710 },
};

// 微软 ALLUSERS、MSIINSTALLPERUSER。每组和第十五段一样，先装给所有人，再装给自己。
static const struct scope_case {
    const char *mode;
    const wchar_t *all;
    BOOL user_default;
    const wchar_t *properties[2];
} scope_cases[] = {
    { "dual", L"2", FALSE, { L"", L"MSIINSTALLPERUSER=1" } },
    { "dual-user", L"2", TRUE, { L"MSIINSTALLPERUSER=\"\"", L"" } },
    { "dual-command", L"1", FALSE, { L"MSIINSTALLPERUSER=1", L"ALLUSERS=2 MSIINSTALLPERUSER=1" } },
    { "dual-fixed", L"2", TRUE, { L"ALLUSERS=1", L"ALLUSERS=\"\"" } },
};

/// 第 `version` 版：a.txt、b.txt、更深一层的 d.txt（文件名后面写版本），第二版多一个 new.txt；两份 ini、三个登记项值
static void package(int version, const struct scope_case *scope, BOOL transitive)
{
    wchar_t out[MAX_PATH], path[MAX_PATH];
    char text[100];
    MSIHANDLE db, about;
    swprintf(out, MAX_PATH, ROOT L"\\包%d", version);
    CreateDirectoryW(out, NULL);
    swprintf(out, MAX_PATH, ROOT L"\\包%d\\深", version);
    CreateDirectoryW(out, NULL);
    static const wchar_t *const files[] = { L"a.txt", L"b.txt", L"深\\d.txt", L"new.txt" };
    for (int i = 0; i < 2 + version; i++) {
        swprintf(path, MAX_PATH, ROOT L"\\包%d\\%ls", version, files[i]);
        sprintf(text, "package %d", version);
        put(path, text);
    }
    swprintf(out, MAX_PATH, ROOT L"\\包%d\\keep.msi", version);
    DeleteFileW(out);
    UINT code = MsiOpenDatabaseW(out, (LPCWSTR)MSIDBOPEN_CREATE, &db);
    if (code) { line(L"MsiOpenDatabase %u", code); exit(1); }
    FILE *idt = _wfopen(ROOT L"\\codepage.idt", L"wb");
    fputs("\r\n\r\n65001\t_ForceCodepage\r\n", idt);
    fclose(idt);
    MsiDatabaseImportW(db, ROOT, L"codepage.idt");
    for (int i = 0; i < (int)ARRAYSIZE(tables); i++) run(db, L"CREATE TABLE %ls", tables[i]);

    const wchar_t *product = version == 1 ? PRODUCT_1 : PRODUCT_2;
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('ProductCode', '%ls')", product);
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('UpgradeCode', '{4E1E4E1E-0000-4D53-8000-000000000030}')");
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('ProductName', '捏捏留底')");
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('Manufacturer', 'NieNie')");
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('ProductLanguage', '1033')");
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('ProductVersion', '%d.0.0')", version);
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('ALLUSERS', '%ls')", scope ? scope->all : L"1");
    if (scope && scope->user_default)
        run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('MSIINSTALLPERUSER', '1')");
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('ARPSYSTEMCOMPONENT', '1')");
    run(db, L"INSERT INTO `Property` (`Property`, `Value`) VALUES ('SecureCustomProperties', 'OLDER;FAIL')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `DefaultDir`) VALUES ('TARGETDIR', 'SourceDir')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('ProgramFiles64Folder', 'TARGETDIR', '.')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('INSTALLDIR', 'ProgramFiles64Folder', 'KEEP|捏捏留底:.')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('DEEP', 'INSTALLDIR', 'DEEP|深')");
    run(db, L"INSERT INTO `Directory` (`Directory`, `Directory_Parent`, `DefaultDir`) VALUES ('BLANK', 'INSTALLDIR', 'EMPTY|空')");
    run(db, L"INSERT INTO `Media` (`DiskId`, `LastSequence`) VALUES (1, 9)");
    run(db, L"INSERT INTO `Feature` (`Feature`, `Level`, `Attributes`) VALUES ('Main', 1, 0)");
    static const struct { const wchar_t *name, *folder, *file; } parts[] = {
        { L"A", L"INSTALLDIR", L"a.txt" }, { L"B", L"INSTALLDIR", L"b.txt" }, { L"D", L"DEEP", L"d.txt" }, { L"New", L"INSTALLDIR", L"new.txt" } };
    for (int i = 0; i < 2 + version; i++) {
        run(db, L"INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`) VALUES ('%ls', '{4E1E4E1E-0000-4D53-8000-00000000004%d}', '%ls', 256, '%ls')", parts[i].name, i, parts[i].folder, parts[i].file);
        run(db, L"INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('Main', '%ls')", parts[i].name);
        run(db, L"INSERT INTO `File` (`File`, `Component_`, `FileName`, `FileSize`, `Attributes`, `Sequence`) VALUES ('%ls', '%ls', '%ls', 9, 8192, %d)", parts[i].file, parts[i].name, parts[i].file, i + 1);
    }
    // 只有一个空文件夹的部件，命令行给 EMPTY=1 才装
    run(db, L"INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `Condition`) VALUES ('E', '{4E1E4E1E-0000-4D53-8000-000000000049}', 'BLANK', 256, 'EMPTY = 1')");
    run(db, L"INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('Main', 'E')");
    run(db, L"INSERT INTO `CreateFolder` (`Directory_`, `Component_`) VALUES ('BLANK', 'E')");
    if (transitive) {
        // 微软 Component Table。部件 B（文件、登记值）和 E（空目录）同用一个条件，256 之外再带 64。
        run(db, L"UPDATE `Component` SET `Attributes` = 320, `Condition` = 'EMPTY = 1' WHERE `Component` = 'B'");
        run(db, L"UPDATE `Component` SET `Attributes` = 320 WHERE `Component` = 'E'");
        run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('rb', 2, '" KEY L"', 'Switch', 'on', 'B')");
    }
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r1', 2, '" KEY L"', 'Mine', 'package %d', 'A')", version);
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r2', 2, '" KEY L"', 'Fresh', 'package %d', 'A')", version);
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('r3', 2, '" KEY L"\\Deep\\Deeper', 'Fresh', 'package %d', 'A')", version);
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Value`, `Component_`) VALUES ('r4', 2, '" KEY L"', 'package %d', 'A')", version); // 默认值
    // 一把没有值的键：文档「Registry Table」，名字写「*」、没有值的，装的时候建、卸的时候删
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Component_`) VALUES ('r5', 2, '" KEY L"\\Empty', '*', 'A')");
    // 关键的不是文件，是一个登记项的值（Attributes 带 4）
    run(db, L"INSERT INTO `Component` (`Component`, `ComponentId`, `Directory_`, `Attributes`, `KeyPath`) VALUES ('K', '{4E1E4E1E-0000-4D53-8000-000000000048}', 'INSTALLDIR', 260, 'k1')");
    run(db, L"INSERT INTO `FeatureComponents` (`Feature_`, `Component_`) VALUES ('Main', 'K')");
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('k1', 2, '" KEY L"\\ByValue', 'Fresh', 'package %d', 'K')", version);
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('k2', 2, '" KEY L"\\ByValue', 'Mine', 'package %d', 'K')", version);
    // 微软 Registry Table、Formatted。根 -1 看安装范围，属性替换另看 ALLUSERS 到底已清空还是变成了 1。
    if (scope)
        run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) VALUES ('scope', -1, '" CLASSES L"nieniekeep.key', 'Scope', 'all=[ALLUSERS]', 'A')");
    // Root 写 0 的，和文件类型、COM 类那几张表：都写进 Software\\Classes，给所有人装时是 HKLM 的，给自己装时是 HKCU 的（文档「Registry Table」）
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Value`, `Component_`) VALUES ('c1', 0, 'nieniekeep.key', 'package %d', 'A')", version);
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Value`, `Component_`) VALUES ('c2', 0, 'nieniekeep.key\\deep', 'package %d', 'A')", version);
    run(db, L"INSERT INTO `Class` (`CLSID`, `Context`, `Component_`, `ProgId_Default`, `Description`, `AppId_`, `Feature_`) VALUES ('" CLASS L"', 'InprocServer32', 'A', 'nieniekeep.doc', 'package %d', '" APPLICATION L"', 'Main')", version);
    run(db, L"INSERT INTO `AppId` (`AppId`, `ServiceParameters`) VALUES ('" APPLICATION L"', 'package %d')", version);
    run(db, L"INSERT INTO `ProgId` (`ProgId`, `Class_`, `Description`) VALUES ('nieniekeep.doc', '" CLASS L"', 'package %d')", version);
    run(db, L"INSERT INTO `Extension` (`Extension`, `Component_`, `ProgId_`, `MIME_`, `Feature_`) VALUES ('nieniekeep', 'A', 'nieniekeep.doc', 'application/x-nieniekeep', 'Main')");
    run(db, L"INSERT INTO `Verb` (`Extension_`, `Verb`, `Sequence`, `Command`) VALUES ('nieniekeep', 'open', 1, 'package %d')", version);
    run(db, L"INSERT INTO `MIME` (`ContentType`, `Extension_`) VALUES ('application/x-nieniekeep', 'nieniekeep')");
    run(db, L"INSERT INTO `IniFile` (`IniFile`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action`, `Component_`) VALUES ('i1', 'two.ini', 'INSTALLDIR', 'S', 'K', 'package %d', 0, 'A')", version);
    run(db, L"INSERT INTO `IniFile` (`IniFile`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action`, `Component_`) VALUES ('i2', 'solo.ini', 'INSTALLDIR', 'S', 'K', 'package %d', 0, 'A')", version);
    run(db, L"INSERT INTO `Upgrade` (`UpgradeCode`, `VersionMin`, `VersionMax`, `Attributes`, `ActionProperty`) VALUES ('{4E1E4E1E-0000-4D53-8000-000000000030}', '0.0.1', '%d.0.0', 256, 'OLDER')", version);
    // 34 是跑一个程序、参数写在 Target 里；加 1024 是排进去跑（文档「Custom Action Types」）；51 是给属性填字
    run(db, L"INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('Break', 3106, 'TARGETDIR', '[SystemFolder]cmd.exe /c exit 1')");
    run(db, L"INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('BreakLate', 3106, 'TARGETDIR', '[SystemFolder]cmd.exe /c exit 1')");
    run(db, L"INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('After', 51, 'AFTER', '1')");
    run(db, L"INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('BreakAfter', 34, 'TARGETDIR', '[SystemFolder]cmd.exe /c exit 1')");
    for (int i = 0; i < (int)ARRAYSIZE(steps); i++)
        run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('%ls', '%ls', %d)", steps[i].action, steps[i].condition, steps[i].at);

    MsiGetSummaryInformationW(db, NULL, 20, &about);
    // 这里都是英文字母：代码页写 65001 的话，真 Windows 把下面这些字都存成空的，包就打不开了（1620）
    MsiSummaryInfoSetPropertyW(about, 1, VT_I2, 1252, NULL, NULL);
    MsiSummaryInfoSetPropertyW(about, 2, VT_LPSTR, 0, NULL, L"Installation Database");
    MsiSummaryInfoSetPropertyW(about, 3, VT_LPSTR, 0, NULL, L"nienie keep");
    MsiSummaryInfoSetPropertyW(about, 4, VT_LPSTR, 0, NULL, L"NieNie");
    MsiSummaryInfoSetPropertyW(about, 7, VT_LPSTR, 0, NULL, L"x64;1033");
    MsiSummaryInfoSetPropertyW(about, 9, VT_LPSTR, 0, NULL, version == 1 ? L"{4E1E4E1E-0000-4D53-8000-000000000051}" : L"{4E1E4E1E-0000-4D53-8000-000000000052}");
    MsiSummaryInfoSetPropertyW(about, 14, VT_I4, 500, NULL, NULL);
    MsiSummaryInfoSetPropertyW(about, 15, VT_I4, 0, NULL, NULL); // 文件不压，照长名字摆在旁边
    MsiSummaryInfoSetPropertyW(about, 19, VT_I4, 2, NULL, NULL);
    MsiSummaryInfoPersist(about);
    MsiCloseHandle(about);
    code = MsiDatabaseCommit(db);
    if (code) line(L"MsiDatabaseCommit %u", code);
    MsiCloseHandle(db);
}

// ---- 看样子 ----

static BOOL there(const wchar_t *path) { return GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES; }

static void text_of(const wchar_t *path, wchar_t *out)
{
    char text[200] = "";
    FILE *file = _wfopen(path, L"rb");
    if (!file) { wcscpy(out, there(path) ? L"打不开" : L"没有"); return; }
    text[fread(text, 1, sizeof text - 1, file)] = 0;
    fclose(file);
    for (char *p = text; *p; p++) if (*p == '\r' || *p == '\n') *p = '/';
    swprintf(out, 300, L"「%hs」", text);
}

static void files_of(const wchar_t *folder, const wchar_t *what)
{
    static const wchar_t *const names[] = { L"a.txt", L"b.txt", L"深\\d.txt", L"new.txt", L"two.ini", L"solo.ini", L"user.txt" };
    wchar_t path[MAX_PATH], text[300];
    line(L"  %ls：%ls", what, there(folder) ? L"在" : L"没有");
    if (!there(folder)) return;
    for (int i = 0; i < (int)ARRAYSIZE(names); i++) {
        swprintf(path, MAX_PATH, L"%ls\\%ls", folder, names[i]);
        text_of(path, text);
        line(L"    %ls %ls", names[i], text);
    }
    swprintf(path, MAX_PATH, L"%ls\\*", folder);
    WIN32_FIND_DATAW data;
    int count = 0;
    HANDLE find = FindFirstFileW(path, &data);
    if (find != INVALID_HANDLE_VALUE) {
        do count += data.cFileName[0] != '.'; while (FindNextFileW(find, &data));
        FindClose(find);
    }
    line(L"    一共 %d 样", count);
}

static void value_of(const wchar_t *key, const wchar_t *name)
{
    wchar_t text[200] = L"";
    DWORD size = sizeof text;
    LSTATUS code = RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, text, &size);
    if (!name) name = L"默认值";
    if (code) line(L"  %ls 的 %ls：没有，错误 %ld", key, name, code);
    else line(L"  %ls 的 %ls：「%ls」", key, name, text);
}

static void state(const wchar_t *when)
{
    line(L"-- %ls", when);
    line(L"  第一版 %d，第二版 %d", MsiQueryProductStateW(PRODUCT_1), MsiQueryProductStateW(PRODUCT_2));
    files_of(APP, L"默认的文件夹");
    if (there(OTHER)) files_of(OTHER, L"别处");
    value_of(KEY, NULL);
    value_of(KEY, L"Mine");
    value_of(KEY, L"Fresh");
    value_of(KEY L"\\Deep\\Deeper", L"Fresh");
    value_of(KEY, L"User");
    HKEY key;
    LSTATUS code = RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEY L"\\Empty", 0, KEY_READ | KEY_WOW64_64KEY, &key);
    if (!code) RegCloseKey(key);
    line(L"  没有值的键 %ls：%ls", KEY L"\\Empty", code ? L"没有" : L"在");
}

/// 安装包写进 HKEY_CLASSES_ROOT 的几样，两边各看一遍：给所有人的在 HKLM，给自己的在 HKCU
static const struct { const wchar_t *key, *value; } kinds[] = {
    { CLASSES L"nieniekeep.key", NULL }, { CLASSES L"nieniekeep.key\\deep", NULL }, { CLASSES L"CLSID\\" CLASS, NULL }, { CLASSES L"AppID\\" APPLICATION, L"ServiceParameters" },
    { CLASSES L"nieniekeep.doc", NULL }, { CLASSES L"nieniekeep.doc\\shell\\open", NULL }, { CLASSES L".nieniekeep", NULL },
    { CLASSES L"MIME\\Database\\Content Type\\application/x-nieniekeep", L"Extension" } };
/// 上面那几把键里最上头的，收拾和先放好用户自己的都照它
static const wchar_t *const tops[] = { CLASSES L"nieniekeep.key", CLASSES L"CLSID\\" CLASS, CLASSES L"AppID\\" APPLICATION, CLASSES L"nieniekeep.doc",
                                       CLASSES L".nieniekeep", CLASSES L"MIME\\Database\\Content Type\\application/x-nieniekeep" };

static void classes(const wchar_t *when)
{
    line(L"-- %ls", when);
    for (int side = 0; side < 2; side++) for (int i = 0; i < (int)ARRAYSIZE(kinds); i++) {
        HKEY root = side ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, key;
        wchar_t text[200] = L"";
        DWORD size = sizeof text;
        const wchar_t *name = kinds[i].key + wcslen(CLASSES), *where = side ? L"HKCU" : L"HKLM";
        LSTATUS code = RegOpenKeyExW(root, kinds[i].key, 0, KEY_READ | KEY_WOW64_64KEY, &key);
        if (code) { line(L"  %ls %ls：没有这把键", where, name); continue; }
        RegCloseKey(key);
        code = RegGetValueW(root, kinds[i].key, kinds[i].value, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, text, &size);
        if (code) line(L"  %ls %ls：在，没有值", where, name);
        else line(L"  %ls %ls：「%ls」", where, name, text);
    }
}

// 与 classes 一样读 64 位视图。卸载前后两边都查，免得另一边残留也当成过了。
static void check_scope(int mine, BOOL installed)
{
    for (int side = 0; side < 2; side++) {
        wchar_t value[40] = L"";
        DWORD bytes = sizeof value;
        LSTATUS code = RegGetValueW(side ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, kinds[0].key, L"Scope",
                                    RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, value, &bytes);
        BOOL expected = installed && side == mine;
        if (expected ? code || wcscmp(value, mine ? L"all=" : L"all=1") : code != ERROR_FILE_NOT_FOUND)
            line(L"  Root=-1 %ls：%ld「%ls」", side ? L"HKCU" : L"HKLM", code, code ? L"" : value);
    }
}

// 微软 Installation Context、REINSTALLMODE。删掉范围标记，修复时不给原先的命令行，仍要写回原处。
static void repair_scope(int mine)
{
    HKEY key;
    LSTATUS code = RegOpenKeyExW(mine ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, kinds[0].key, 0,
                                 KEY_SET_VALUE | KEY_WOW64_64KEY, &key);
    if (!code) {
        code = RegDeleteValueW(key, L"Scope");
        RegCloseKey(key);
    }
    if (code) {
        line(L"  删范围标记：%ld", code);
        return;
    }
    UINT result = MsiConfigureProductExW(PRODUCT_1, 0, INSTALLSTATE_DEFAULT, L"REINSTALL=ALL REINSTALLMODE=mu");
    if (result) line(L"  修范围标记：%u", result);
    check_scope(mine, TRUE);
}

static void remove_classes(void)
{
    for (int side = 0; side < 2; side++) for (int i = 0; i < (int)ARRAYSIZE(tops); i++) {
        HKEY root = side ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, key;
        if (RegOpenKeyExW(root, tops[i], 0, KEY_ALL_ACCESS | KEY_WOW64_64KEY, &key)) continue;
        RegDeleteTreeW(key, NULL);
        RegCloseKey(key);
        RegDeleteKeyExW(root, tops[i], KEY_WOW64_64KEY, 0);
    }
}

/// 用户自己在 HKCU 里先有同名的键
static void own_classes(void)
{
    for (int i = 0; i < (int)ARRAYSIZE(kinds); i++) {
        HKEY key;
        if (RegCreateKeyExW(HKEY_CURRENT_USER, kinds[i].key, 0, NULL, 0, KEY_SET_VALUE | KEY_WOW64_64KEY, NULL, &key, NULL)) continue;
        RegSetValueExW(key, kinds[i].value, 0, REG_SZ, (const BYTE *)L"user own", 9 * sizeof(wchar_t));
        RegCloseKey(key);
    }
}

/// 一个文件的字，后面带「只读」「链接」
static void look(const wchar_t *what, const wchar_t *path)
{
    wchar_t text[300];
    DWORD attributes = GetFileAttributesW(path);
    text_of(path, text);
    if (attributes == INVALID_FILE_ATTRIBUTES) attributes = 0;
    line(L"  %ls：%ls%ls%ls", what, text, attributes & FILE_ATTRIBUTE_READONLY ? L" 只读" : L"", attributes & FILE_ATTRIBUTE_REPARSE_POINT ? L" 链接" : L"");
}

/// 收着旧文件的夹里还有几份
static int kept(const wchar_t *volume)
{
    wchar_t path[MAX_PATH];
    WIN32_FIND_DATAW data;
    int number = 0;
    swprintf(path, MAX_PATH, L"%ls\\Config.Msi\\*", volume);
    HANDLE find = FindFirstFileW(path, &data);
    if (find == INVALID_HANDLE_VALUE) return 0;
    do number += data.cFileName[0] != '.'; while (FindNextFileW(find, &data));
    FindClose(find);
    return number;
}

static const char *volume_given, *links_given;

/// 另一个卷上的一个文件夹
static const wchar_t *other_volume(void)
{
    static wchar_t given[MAX_PATH];
    static const char script[] = "create vdisk file=C:\\Users\\Public\\nienie-keep\\keep.vhd maximum=40 type=expandable\r\nselect vdisk file=C:\\Users\\Public\\nienie-keep\\keep.vhd\r\n"
                                 "attach vdisk\r\ncreate partition primary\r\nformat fs=ntfs quick\r\nassign letter=X\r\n";
    if (volume_given) {
        MultiByteToWideChar(CP_UTF8, 0, volume_given, -1, given, MAX_PATH);
        return given;
    }
    put(ROOT L"\\disk.txt", script);
    _wsystem(L"diskpart /s C:\\Users\\Public\\nienie-keep\\disk.txt > C:\\Users\\Public\\nienie-keep\\disk.out");
    return L"X:";
}

/// 安装包建的文件夹，Windows 记在这把键里，卸的时候照它收
static void listed(const wchar_t *folder)
{
    wchar_t text[100] = L"";
    DWORD type = 0, size = sizeof text;
    LSTATUS code = RegGetValueW(HKEY_LOCAL_MACHINE, FOLDERS, folder, RRF_RT_ANY | RRF_SUBKEY_WOW6464KEY, &type, text, &size);
    if (code) line(L"    记着 %ls：没有", folder);
    else line(L"    记着 %ls：种类 %lu %lu 字节「%ls」", folder, type, size, text);
}

static void folders(const wchar_t *when)
{
    line(L"  %ls：夹 %d，空 %d", when, there(APP), there(APP L"\\空"));
    listed(APP L"\\");
    listed(APP L"\\空\\");
    listed(APP L"\\深\\");
}

/// 带条件的那个部件，系统说它装没装、键里记着什么（两个号码照公开文档说的压缩写法反过来写）
static void part(const wchar_t *when)
{
    static const wchar_t KEY_PATH[] = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\Components\\"
                                      L"E1E4E1E4000035D40800000000000094";
    INSTALLSTATE state = 99;
    wchar_t text[300] = L"";
    DWORD type = 0, size = sizeof text;
    UINT code = MsiQueryComponentStateW(PRODUCT_1, NULL, MSIINSTALLCONTEXT_MACHINE, L"{4E1E4E1E-0000-4D53-8000-000000000049}", &state);
    line(L"  %ls：空 %d，问部件答 %u，状态 %d", when, there(APP L"\\空"), code, state);
    LSTATUS found = RegGetValueW(HKEY_LOCAL_MACHINE, KEY_PATH, L"E1E4E1E4000035D40800000000000013", RRF_RT_ANY | RRF_SUBKEY_WOW6464KEY, &type, text, &size);
    if (found) line(L"    没有记着它，错误 %ld", found);
    else line(L"    记着它：种类 %lu %lu 字节「%ls」", type, size, text);
}

// ---- 装 ----

/// 什么时候取消：看到什么样子
enum { NEVER, WROTE_1, WROTE_2, REMOVED, AFTER };
static int cancel_when, cancelled;

static int removing; // 看到几回「RemoveFiles」开始

static BOOL ini_says(const wchar_t *folder, const wchar_t *value)
{
    wchar_t path[MAX_PATH], text[100];
    // 整个读，不走 GetPrivateProfileString：它有自己的缓存
    swprintf(path, MAX_PATH, L"%ls\\solo.ini", folder);
    text_of(path, text);
    return wcsstr(text, value) != NULL;
}

static INT WINAPI handler(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    BOOL now = FALSE;
    if (type >> 24 == INSTALLMESSAGE_ACTIONSTART >> 24 && message && wcsstr(message, L": RemoveFiles.")) removing++;
    if (type >> 24 == INSTALLMESSAGE_ACTIONSTART >> 24 || type >> 24 == INSTALLMESSAGE_ACTIONDATA >> 24 || type >> 24 == INSTALLMESSAGE_PROGRESS >> 24) {
        if (cancel_when == WROTE_1) now = ini_says(APP, L"package 1");
        if (cancel_when == WROTE_2) now = ini_says(APP, L"package 2");
        if (cancel_when == REMOVED) now = !there(APP L"\\b.txt");
        if (cancel_when == AFTER && type >> 24 == INSTALLMESSAGE_ACTIONSTART >> 24 && message) now = wcsstr(message, L": After.") != NULL;
    }
    if (now && !cancelled) {
        cancelled = 1;
        return IDCANCEL;
    }
    return cancelled ? IDCANCEL : IDOK;
}

static void install(const wchar_t *what, int version, const wchar_t *properties, int when)
{
    wchar_t path[MAX_PATH];
    swprintf(path, MAX_PATH, ROOT L"\\包%d\\keep.msi", version);
    cancel_when = when;
    cancelled = 0;
    removing = 0;
    UINT code = MsiInstallProductW(path, properties);
    line(L"%ls：答 %u%ls", what, code, when == NEVER ? L"" : cancelled ? L"（取消过）" : L"（没等到取消的时候）");
}

static void uninstall(const wchar_t *what, int version, const wchar_t *more, int when)
{
    wchar_t properties[200];
    cancel_when = when;
    cancelled = 0;
    swprintf(properties, 200, L"REMOVE=ALL %ls", more);
    UINT code = MsiConfigureProductExW(version == 1 ? PRODUCT_1 : PRODUCT_2, 0, INSTALLSTATE_DEFAULT, properties);
    line(L"%ls：答 %u%ls", what, code, when == NEVER ? L"" : cancelled ? L"（取消过）" : L"（没等到取消的时候）");
}

static void remove_tree(const wchar_t *folder)
{
    wchar_t path[MAX_PATH];
    WIN32_FIND_DATAW data;
    swprintf(path, MAX_PATH, L"%ls\\*", folder);
    HANDLE find = FindFirstFileW(path, &data);
    if (find == INVALID_HANDLE_VALUE) return;
    do {
        if (!wcscmp(data.cFileName, L".") || !wcscmp(data.cFileName, L"..")) continue;
        swprintf(path, MAX_PATH, L"%ls\\%ls", folder, data.cFileName);
        if (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) remove_tree(path);
        else DeleteFileW(path);
    } while (FindNextFileW(find, &data));
    FindClose(find);
    RemoveDirectoryW(folder);
}

/// 「已装的程序」里写着多大
static DWORD size_told(void)
{
    DWORD size = 0, length = sizeof size;
    RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" PRODUCT_1, L"EstimatedSize", RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, NULL, &size, &length);
    return size;
}

static void set_value_in(const wchar_t *path, const wchar_t *name, const wchar_t *text)
{
    HKEY key;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, path, 0, NULL, 0, KEY_SET_VALUE | KEY_WOW64_64KEY, NULL, &key, NULL)) return;
    if (text) RegSetValueExW(key, name, 0, REG_SZ, (const BYTE *)text, (wcslen(text) + 1) * 2);
    else RegDeleteValueW(key, name);
    RegCloseKey(key);
}
static void set_value(const wchar_t *name, const wchar_t *text) { set_value_in(KEY, name, text); }

/// 另开一个自己，开着用户的 a.txt（只让别人读），开好了才回来
static PROCESS_INFORMATION hold(void)
{
    wchar_t me[MAX_PATH], command[MAX_PATH + 20];
    STARTUPINFOW start = { .cb = sizeof start };
    PROCESS_INFORMATION child = { 0 };
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, L"Local\\nienie-keep-holding");
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(command, MAX_PATH + 20, L"\"%ls\" hold", me);
    CreateProcessW(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &start, &child);
    WaitForSingleObject(ready, 20000);
    CloseHandle(ready);
    return child;
}

static int holding(void)
{
    CreateFileW(APP L"\\a.txt", GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    SetEvent(OpenEventW(EVENT_MODIFY_STATE, FALSE, L"Local\\nienie-keep-holding"));
    Sleep(50000);
    return 0;
}

/// 从头来：上一段剩下的都收掉。`mine` 是先放好用户自己的东西
static void begin(const wchar_t *what, BOOL mine)
{
    cancel_when = NEVER;
    cancelled = 0;
    if (MsiQueryProductStateW(PRODUCT_1) > 0) MsiConfigureProductExW(PRODUCT_1, 0, INSTALLSTATE_ABSENT, NULL);
    if (MsiQueryProductStateW(PRODUCT_2) > 0) MsiConfigureProductExW(PRODUCT_2, 0, INSTALLSTATE_ABSENT, NULL);
    remove_tree(APP);
    remove_tree(OTHER);
    HKEY key;
    if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEY, 0, KEY_ALL_ACCESS | KEY_WOW64_64KEY, &key)) {
        RegDeleteTreeW(key, NULL);
        RegCloseKey(key);
        RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    }
    remove_classes();
    line(L"%ls", what);
    if (!mine) return;
    CreateDirectoryW(APP, NULL);
    put(APP L"\\a.txt", "user a");
    put(APP L"\\b.txt", "user b");
    put(APP L"\\user.txt", "user");
    put(APP L"\\two.ini", "[S]\r\nK=user\r\nOther=user\r\n");
    put(APP L"\\solo.ini", "[S]\r\nK=user\r\n");
    set_value(NULL, L"user");
    set_value(L"Mine", L"user");
    set_value(L"User", L"user");
}

// 微软 Component Table、REINSTALL、REINSTALLMODE。普通部件 A 应当一直在，直到卸载。
static void switched(void)
{
    wchar_t a[300], b[300], value[32] = L"";
    DWORD size = sizeof value;
    text_of(APP L"\\a.txt", a);
    text_of(APP L"\\b.txt", b);
    LSTATUS code = RegGetValueW(HKEY_LOCAL_MACHINE, KEY, L"Switch", RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, value, &size);
    line(L"  a=%ls b=%ls 空=%d 值=%ld「%ls」", a, b, there(APP L"\\空"), code, value);
}

static int count;
static char **words;

static BOOL wanted(int number)
{
    char text[20];
    if (count < 2) return TRUE;
    sprintf(text, "%d", number);
    for (int i = 1; i < count; i++) if (!strcmp(words[i], text)) return TRUE;
    return FALSE;
}

/// 装完、重启以后各看一眼：盘上的、登记项、说好重启再换的还有几个字节（文档「MoveFileExW」写在哪把键的哪个值）
static int after(void)
{
    DWORD size = 0;
    state(L"现在");
    LSTATUS code = RegGetValueW(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\Session Manager", L"PendingFileRenameOperations", RRF_RT_ANY, NULL, NULL, &size);
    line(L"  重启再换的单子：%ls", code ? L"没有" : L"有");
    line(L"  收着旧文件的夹 %d", there(L"C:\\Config.Msi"));
    return 0;
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "hold")) return holding();
    for (; argc > 1 && strchr(argv[1], '='); argc--, argv++) {
        if (!strncmp(argv[1], "volume=", 7)) volume_given = argv[1] + 7;
        if (!strncmp(argv[1], "links=", 6)) links_given = argv[1] + 6;
    }
    if (argc > 1 && !strcmp(argv[1], "after")) return after();
    count = argc;
    words = argv;
    const struct scope_case *scope = NULL;
    for (size_t i = 0; argc == 2 && i < ARRAYSIZE(scope_cases); i++)
        if (!strcmp(argv[1], scope_cases[i].mode)) scope = &scope_cases[i];
    BOOL scopes = scope || (argc == 2 && !strcmp(argv[1], "scopes"));
    CreateDirectoryW(ROOT, NULL);
    BOOL start_off = argc == 2 && !strcmp(argv[1], "transitive-off");
    BOOL start_on = argc == 2 && !strcmp(argv[1], "transitive-on");
    package(1, scope, start_off || start_on);
    package(2, NULL, FALSE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    MsiSetExternalUIW(handler, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);

    // 只在底座上比（出题的机器重启不了）：装完就走，占着文件的那个还开着；等环境里一个程序都没有了，再拿 after 开一回
    if (argc > 1 && !strcmp(argv[1], "before")) {
        begin(L"重启以前，别的程序正开着用户的 a.txt", TRUE);
        hold();
        install(L"装", 1, L"MSIRESTARTMANAGERCONTROL=Disable REBOOT=ReallySuppress", NEVER);
        return after();
    }

    if (wanted(1)) {
        begin(L"一、夹里有用户自己的，新装到一半取消", TRUE);
        install(L"装", 1, L"", WROTE_1);
        state(L"取消以后");
    }
    if (wanted(2)) {
        begin(L"二、夹里有用户自己的，新装到一半不成", TRUE);
        install(L"装", 1, L"FAIL=1", NEVER);
        state(L"不成以后");
        begin(L"二、快装完了才不成，夹是安装包建的", FALSE);
        install(L"装", 1, L"FAIL=2", NEVER);
        state(L"不成以后");
    }
    if (wanted(3)) {
        begin(L"三、换新版，半路取消", FALSE);
        install(L"装第一版", 1, L"", NEVER);
        install(L"换第二版", 2, L"", WROTE_2);
        state(L"取消以后");
        uninstall(L"卸第一版", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(4)) {
        begin(L"四、换新版，半路不成", FALSE);
        install(L"装第一版", 1, L"", NEVER);
        put(APP L"\\b.txt", "user b");
        install(L"换第二版", 2, L"FAIL=1", NEVER);
        state(L"不成以后");
        install(L"再换", 2, L"", NEVER);
        state(L"换好以后");
        uninstall(L"卸第二版", 2, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(5)) {
        begin(L"五、提交以后才取消", TRUE);
        install(L"装", 1, L"", AFTER);
        state(L"取消以后");
        uninstall(L"卸", 1, L"", NEVER);
        state(L"卸完");
        begin(L"五、提交以后才不成", TRUE);
        install(L"装", 1, L"FAIL=3", NEVER);
        state(L"不成以后");
        uninstall(L"卸", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(6)) {
        begin(L"六、卸到一半取消", FALSE);
        install(L"装", 1, L"", NEVER);
        put(APP L"\\b.txt", "user b");
        uninstall(L"卸", 1, L"", REMOVED);
        state(L"取消以后");
        uninstall(L"再卸", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(7)) {
        begin(L"七、卸到一半不成", FALSE);
        install(L"装", 1, L"", NEVER);
        put(APP L"\\b.txt", "user b");
        uninstall(L"卸", 1, L"FAIL=1", NEVER);
        state(L"不成以后");
        uninstall(L"再卸", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(8)) {
        begin(L"八、装到别处，默认的文件夹里有用户自己的", TRUE);
        install(L"装", 1, L"INSTALLDIR=\"" OTHER L"\"", NEVER);
        state(L"装完");
        DeleteFileW(OTHER L"\\a.txt");
        DeleteFileW(OTHER L"\\深\\d.txt");
        install(L"修", 1, L"REINSTALL=ALL REINSTALLMODE=omus", NEVER);
        state(L"修完");
        uninstall(L"卸", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(9)) {
        begin(L"九、夹先就有、是空的", FALSE);
        CreateDirectoryW(APP, NULL);
        install(L"装", 1, L"", NEVER);
        uninstall(L"卸", 1, L"", NEVER);
        state(L"卸完");
        begin(L"九、夹连上一层都是安装包建的", FALSE);
        install(L"装", 1, L"INSTALLDIR=\"" OTHER L"\\上\\下\"", NEVER);
        line(L"  装完 %d %d %d", there(OTHER), there(OTHER L"\\上"), there(OTHER L"\\上\\下\\深"));
        uninstall(L"卸", 1, L"", NEVER);
        line(L"  卸完 %d %d %d", there(OTHER), there(OTHER L"\\上"), there(OTHER L"\\上\\下"));
        begin(L"九、上一层先就有", FALSE);
        CreateDirectoryW(OTHER, NULL);
        install(L"装", 1, L"INSTALLDIR=\"" OTHER L"\\上\\下\"", NEVER);
        uninstall(L"卸", 1, L"", NEVER);
        line(L"  卸完 %d %d %d", there(OTHER), there(OTHER L"\\上"), there(OTHER L"\\上\\下"));
    }
    if (wanted(10)) {
        begin(L"十、修到一半取消", FALSE);
        install(L"装", 1, L"", NEVER);
        put(APP L"\\b.txt", "user b");
        DeleteFileW(APP L"\\solo.ini");
        install(L"修", 1, L"REINSTALL=ALL REINSTALLMODE=amus", WROTE_1);
        state(L"取消以后");
        uninstall(L"卸", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(11)) {
        begin(L"十一、空文件夹是安装包建的", FALSE);
        install(L"装", 1, L"EMPTY=1", NEVER);
        folders(L"装完");
        uninstall(L"卸", 1, L"", NEVER);
        folders(L"卸完");
        begin(L"十一、空文件夹先就有", FALSE);
        CreateDirectoryW(APP, NULL);
        CreateDirectoryW(APP L"\\空", NULL);
        install(L"装", 1, L"EMPTY=1", NEVER);
        folders(L"装完");
        uninstall(L"卸", 1, L"", NEVER);
        folders(L"卸完");
        begin(L"十一、建了空文件夹以后不成", FALSE);
        install(L"装", 1, L"EMPTY=1 FAIL=1", NEVER);
        folders(L"不成以后");
    }
    if (start_off) {
        begin(L"起初条件不成立", FALSE);
        install(L"先不装", 1, L"", NEVER);
        switched();
        install(L"补装", 1, L"REINSTALL=ALL REINSTALLMODE=omus EMPTY=1", NEVER);
        switched();
        uninstall(L"卸", 1, L"", NEVER);
        switched();
    }
    if (start_on) {
        begin(L"起初条件成立", FALSE);
        install(L"装", 1, L"EMPTY=1", NEVER);
        switched();
        install(L"移除时取消", 1, L"REINSTALL=ALL REINSTALLMODE=omus", REMOVED);
        switched();
        install(L"移除", 1, L"REINSTALL=ALL REINSTALLMODE=omus", NEVER);
        switched();
        put(APP L"\\b.txt", "user b");
        set_value(L"Switch", L"user");
        install(L"仍不装", 1, L"REINSTALL=ALL REINSTALLMODE=omus", NEVER);
        switched();
        uninstall(L"卸", 1, L"", NEVER);
        switched();
    }
    if (wanted(12) || (argc == 2 && !strcmp(argv[1], "fixed-off"))) {
        begin(L"十二、条件不成立的部件", FALSE);
        install(L"装", 1, L"", NEVER);
        part(L"装完");
        install(L"修，条件还是不成立", 1, L"REINSTALL=ALL REINSTALLMODE=omus", NEVER);
        part(L"修完");
        install(L"修，条件成立了", 1, L"REINSTALL=ALL REINSTALLMODE=omus EMPTY=1", NEVER);
        part(L"修完");
        uninstall(L"卸", 1, L"", NEVER);
        part(L"卸完");
    }
    if (wanted(12) || (argc == 2 && !strcmp(argv[1], "fixed-on"))) {
        begin(L"十二、装的时候条件成立，后来不成立", FALSE);
        install(L"装", 1, L"EMPTY=1", NEVER);
        part(L"装完");
        install(L"修，条件不成立了", 1, L"REINSTALL=ALL REINSTALLMODE=omus", NEVER);
        part(L"修完");
        uninstall(L"卸", 1, L"", NEVER);
        part(L"卸完");
    }
    if (wanted(14)) {
        begin(L"十四、换新版的时候，卸旧版的消息给不给外面的界面", FALSE);
        install(L"装第一版", 1, L"", NEVER);
        install(L"换第二版", 2, L"", NEVER);
        // 新版自己的那一份走两遍（排次序、真做），真 Windows 真做那遍只报有事做的，所以数目不比
        line(L"  卸旧版的消息：%ls", removing > 2 ? L"看得到" : L"看不到");
        begin(L"十四、旧版正卸着就取消", FALSE);
        install(L"装第一版", 1, L"", NEVER);
        install(L"换第二版", 2, L"", REMOVED);
        state(L"取消以后");
    }
    // 别的程序正开着的文件搬不动也写不了：装得上的重开机以后再换，不成的一个字都不能动。
    // 不许重启管理器插手（文档「MSIRESTARTMANAGERCONTROL」）：它要去关占着文件的程序。
    // 也不许重开机（文档「REBOOT Property」）：不要界面的安装，要重开机时不问人就重开
    for (int fails = 0; wanted(13) && fails < 2; fails++) {
        begin(fails ? L"十三、别的程序正开着用户的文件，装到一半不成" : L"十三、别的程序正开着用户的文件", TRUE);
        PROCESS_INFORMATION holder = hold();
        install(L"装", 1, fails ? L"MSIRESTARTMANAGERCONTROL=Disable REBOOT=ReallySuppress FAIL=1" : L"MSIRESTARTMANAGERCONTROL=Disable REBOOT=ReallySuppress", NEVER);
        TerminateProcess(holder.hProcess, 0);
        WaitForSingleObject(holder.hProcess, 10000);
        state(fails ? L"不成以后" : L"装完");
        line(L"  收着旧文件的夹 %d", there(L"C:\\Config.Msi"));
    }
    int variants = scopes ? 1 : wanted(15) ? 2 : 0;
    for (int own = 0; own < variants; own++) for (int mine = 0; mine < 2; mine++) {
        wchar_t what[200], properties[100];
        swprintf(what, 200, L"十五、写进 HKEY_CLASSES_ROOT 的，%ls，%ls", mine ? L"给自己装" : L"给所有人装", own ? L"用户自己先有同名的" : L"原来没有");
        swprintf(properties, 100, L"%ls", scope ? scope->properties[mine] : mine ? L"ALLUSERS=\"\"" : L"");
        begin(what, FALSE);
        if (own) own_classes();
        install(L"装", 1, properties, NEVER);
        classes(L"装完");
        if (scope) {
            check_scope(mine, TRUE);
            repair_scope(mine);
        }
        uninstall(L"卸", 1, L"", NEVER);
        classes(L"卸完");
        if (scope) check_scope(mine, FALSE);
        remove_classes();
        if (scopes) continue;
        if (own) own_classes();
        wcscat(properties, L" FAIL=1");
        install(L"装到一半不成", 1, properties, NEVER);
        classes(L"不成以后");
    }
    for (int elsewhere = 0; wanted(16) && elsewhere < 2; elsewhere++) {
        const wchar_t *folder = elsewhere ? OTHER : APP;
        wchar_t path[MAX_PATH];
        begin(elsewhere ? L"十六、同一版又装一回，装在别处的" : L"十六、同一版又装一回", FALSE);
        install(L"装", 1, elsewhere ? L"INSTALLDIR=\"" OTHER L"\"" : L"", NEVER);
        // a.txt 改的时间比建的晚，b.txt 两个时间一样：前一种算被人改过（文档「Default File Versioning」）
        swprintf(path, MAX_PATH, L"%ls\\a.txt", folder);
        put(path, "user a");
        later(path);
        swprintf(path, MAX_PATH, L"%ls\\b.txt", folder);
        put(path, "user b");
        swprintf(path, MAX_PATH, L"%ls\\深\\d.txt", folder);
        DeleteFileW(path);
        swprintf(path, MAX_PATH, L"%ls\\solo.ini", folder);
        put(path, "[S]\r\nK=user\r\n");
        set_value(L"Mine", L"user");
        install(L"又装一回", 1, L"", NEVER);
        state(L"又装完");
        install(L"全部重装", 1, L"REINSTALL=ALL", NEVER);
        state(L"重装完");
        uninstall(L"卸", 1, L"", NEVER);
        state(L"卸完");
    }
    if (wanted(17)) {
        wchar_t folder[MAX_PATH], path[MAX_PATH], properties[MAX_PATH + 100];
        begin(L"十七、装到另一个卷，那里先有用户的 a.txt", FALSE);
        const wchar_t *volume = other_volume();
        swprintf(folder, MAX_PATH, L"%ls\\捏捏留底", volume);
        swprintf(path, MAX_PATH, L"%ls\\a.txt", folder);
        for (int locked = 0; locked < 2; locked++) {
            // 文档「MoveFileExW」的 MOVEFILE_COPY_ALLOWED：抄过去就算成了，原件删不删得掉不管
            CreateDirectoryW(folder, NULL);
            put(path, "move me");
            if (locked) SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY);
            SetLastError(0);
            BOOL moved = MoveFileExW(path, ROOT L"\\moved.txt", MOVEFILE_COPY_ALLOWED);
            line(L"  MoveFileEx %ls：答 %d，错误 %lu", locked ? L"只读的" : L"平常的", moved, moved ? 0 : GetLastError());
            look(L"原来那边", path);
            look(L"挪过来的", ROOT L"\\moved.txt");
            SetFileAttributesW(ROOT L"\\moved.txt", FILE_ATTRIBUTE_NORMAL);
            DeleteFileW(ROOT L"\\moved.txt");
        }
        for (int locked = 0; locked < 2; locked++) for (int fails = 0; fails < 2; fails++) {
            line(L"  --- %ls，%ls", locked ? L"只读的" : L"平常的", fails ? L"装到一半不成" : L"装得上");
            CreateDirectoryW(folder, NULL);
            put(path, "user a");
            if (locked) SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY);
            swprintf(properties, MAX_PATH + 100, L"INSTALLDIR=\"%ls\"%ls", folder, fails ? L" FAIL=1" : L"");
            install(L"装", 1, properties, NEVER);
            look(L"a.txt", path);
            line(L"  收着旧文件 %d 份", kept(L"C:") + kept(volume));
            if (!fails) {
                uninstall(L"卸", 1, L"", NEVER);
                look(L"a.txt", path);
                line(L"  收着旧文件 %d 份", kept(L"C:") + kept(volume));
            }
            SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
            remove_tree(folder);
        }
        // 有人开着、准读准写准删：照样换，旧的手里还读得到，要重开机（3010）；不成的话原样回来。同一个卷上也问一遍
        for (int same = 0; same < 2; same++) for (int locked = 0; locked < 2; locked++) for (int fails = 0; fails < 2; fails++) {
            char text[20] = "";
            DWORD read = 0;
            line(L"  --- %ls的，开着，%ls，%ls", same ? L"同一个卷上" : L"另一个卷上", locked ? L"只读的" : L"平常的", fails ? L"装到一半不成" : L"装得上");
            swprintf(folder, MAX_PATH, L"%ls\\捏捏留底", same ? ROOT : volume);
            swprintf(path, MAX_PATH, L"%ls\\a.txt", folder);
            CreateDirectoryW(folder, NULL);
            put(path, "user a");
            if (locked) SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY);
            HANDLE held = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
            swprintf(properties, MAX_PATH + 100, L"MSIRESTARTMANAGERCONTROL=Disable REBOOT=ReallySuppress INSTALLDIR=\"%ls\"%ls", folder, fails ? L" FAIL=1" : L"");
            install(L"装", 1, properties, NEVER);
            look(L"a.txt", path);
            ReadFile(held, text, sizeof text - 1, &read, NULL);
            line(L"  手里的「%hs」", text);
            CloseHandle(held);
            look(L"松手以后 a.txt", path);
            line(L"  收着旧文件 %d 份", kept(L"C:") + (same ? 0 : kept(volume)));
            if (!fails) {
                // 卸的时候开着包里的
                held = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
                uninstall(L"开着卸", 1, L"REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable", NEVER);
                CloseHandle(held);
                look(L"a.txt", path);
            }
            SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
            remove_tree(folder);
        }
    }
    for (int fails = 0; wanted(18) && fails < 2; fails++) {
        // 给了 links= 的，那里摆好了「成」「不成」两个夹，各有一个链接 solo.ini，指着「成的」「不成的」里同名的；没给就自己建
        wchar_t base[MAX_PATH] = ROOT, folder[MAX_PATH], real[MAX_PATH], path[MAX_PATH], properties[MAX_PATH + 100];
        begin(fails ? L"十八、用户的 ini 是链接，装到一半不成" : L"十八、用户的 ini 是链接", FALSE);
        if (links_given) MultiByteToWideChar(CP_UTF8, 0, links_given, -1, base, MAX_PATH);
        swprintf(folder, MAX_PATH, L"%ls\\%ls", base, fails ? L"不成" : L"成");
        swprintf(real, MAX_PATH, L"%ls的", folder);
        CreateDirectoryW(folder, NULL);
        CreateDirectoryW(real, NULL);
        swprintf(path, MAX_PATH, L"%ls\\solo.ini", folder);
        wcscat(real, L"\\solo.ini");
        put(real, "[S]\r\nK=user\r\nOther=user\r\n");
        if (!links_given && !CreateSymbolicLinkW(path, real, 0)) line(L"  建不了链接 %lu", GetLastError());
        swprintf(properties, MAX_PATH + 100, L"REBOOT=ReallySuppress INSTALLDIR=\"%ls\"%ls", folder, fails ? L" FAIL=1" : L"");
        install(L"装", 1, properties, NEVER);
        look(L"solo.ini", path);
        look(L"真的那份", real);
        line(L"  收着旧文件 %d 份", kept(L"C:"));
    }
    if (wanted(19)) {
        wchar_t text[300];
        begin(L"十九、同一版又装一回，关键的是登记项的部件", FALSE);
        install(L"装", 1, L"", NEVER);
        DWORD size = size_told();
        line(L"  写着的大小 %ls", size ? L"有" : L"没有");
        set_value_in(KEY L"\\ByValue", L"Mine", L"user");
        install(L"又装一回", 1, L"", NEVER);
        value_of(KEY L"\\ByValue", L"Fresh");
        value_of(KEY L"\\ByValue", L"Mine");
        line(L"  写着的大小 %ls", size_told() == size ? L"没变" : L"变了");
        set_value_in(KEY L"\\ByValue", L"Fresh", NULL);
        install(L"关键的那个值删了，再装一回", 1, L"", NEVER);
        value_of(KEY L"\\ByValue", L"Fresh");
        value_of(KEY L"\\ByValue", L"Mine");
        // 方式里带 a 的，用户改过的文件也写（文档「REINSTALLMODE Property」）
        put(APP L"\\a.txt", "user a");
        later(APP L"\\a.txt");
        install(L"全部重装，方式带 a", 1, L"REINSTALL=ALL REINSTALLMODE=amus", NEVER);
        text_of(APP L"\\a.txt", text);
        line(L"  a.txt %ls", text);
        uninstall(L"卸", 1, L"", NEVER);
        value_of(KEY L"\\ByValue", L"Fresh");
    }
    begin(L"收拾", FALSE);
    remove_tree(ROOT);
    line(L"答完");
    return 0;
}
