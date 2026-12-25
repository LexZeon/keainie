// SPDX-License-Identifier: MIT
// 拿公开的 msi.dll 接口做一个自己的 .msi（文档「Windows Installer Database」「MsiOpenDatabaseW」「MsiDatabaseOpenViewW」），cab 用 cabinet.dll 的 FCI 压。
//   msi.exe at:<文件夹>    文件夹里放着 payload\、demo32.exe、demo64.exe（和 setup.nsi 一样），出 demo.msi
// 文件夹里还有 step64.dll、step32.dll（step.c 编的）时，再出一个小产品的三版：steps-1.msi 到 steps-3.msi，带写成 dll 的自定义动作，新的会换掉旧的，第三版有自己的对话框。
// 包里各种表各来一样：文件、登记项（两边）、快捷方式、文件类型、环境变量、ini、空文件夹、卸的时候多删几个、装的时候跑程序，和一套自己的对话框。
// 库：-lmsi -lcabinet -lole32
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <fci.h>
#include <fcntl.h>
#include <io.h>
#include <msi.h>
#include <msiquery.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <wchar.h>

static MSIHANDLE db;

static void check(const wchar_t *what, UINT code)
{
    if (!code) return;
    char out[3000];
    WideCharToMultiByte(CP_UTF8, 0, what, -1, out, 3000, NULL, NULL);
    printf("%s：%u\n", out, code);
    exit(1);
}

// ---- 表：名字、每一列「列名 种类」，带 * 的是主键 ----

typedef struct { const wchar_t *name, *columns; } Table;
static const Table tables[] = {
    { L"Property", L"Property* CHAR(72) NOT NULL, Value LONGCHAR NOT NULL LOCALIZABLE" },
    { L"Directory", L"Directory* CHAR(72) NOT NULL, Directory_Parent CHAR(72), DefaultDir CHAR(255) NOT NULL LOCALIZABLE" },
    { L"Component", L"Component* CHAR(72) NOT NULL, ComponentId CHAR(38), Directory_ CHAR(72) NOT NULL, Attributes SHORT NOT NULL, Condition CHAR(255), KeyPath CHAR(72)" },
    { L"Feature", L"Feature* CHAR(38) NOT NULL, Feature_Parent CHAR(38), Title CHAR(64) LOCALIZABLE, Description CHAR(255) LOCALIZABLE, Display SHORT, Level SHORT NOT NULL, Directory_ CHAR(72), Attributes SHORT NOT NULL" },
    { L"FeatureComponents", L"Feature_* CHAR(38) NOT NULL, Component_* CHAR(72) NOT NULL" },
    { L"File", L"File* CHAR(72) NOT NULL, Component_ CHAR(72) NOT NULL, FileName CHAR(255) NOT NULL LOCALIZABLE, FileSize LONG NOT NULL, Version CHAR(72), Language CHAR(20), Attributes SHORT, Sequence SHORT NOT NULL" },
    { L"Media", L"DiskId* SHORT NOT NULL, LastSequence SHORT NOT NULL, DiskPrompt CHAR(64) LOCALIZABLE, Cabinet CHAR(255), VolumeLabel CHAR(32), Source CHAR(72)" },
    { L"CreateFolder", L"Directory_* CHAR(72) NOT NULL, Component_* CHAR(72) NOT NULL" },
    { L"RemoveFile", L"FileKey* CHAR(72) NOT NULL, Component_ CHAR(72) NOT NULL, FileName CHAR(255) LOCALIZABLE, DirProperty CHAR(72) NOT NULL, InstallMode SHORT NOT NULL" },
    { L"Registry", L"Registry* CHAR(72) NOT NULL, Root SHORT NOT NULL, Key CHAR(255) NOT NULL LOCALIZABLE, Name CHAR(255) LOCALIZABLE, Value LONGCHAR LOCALIZABLE, Component_ CHAR(72) NOT NULL" },
    { L"Shortcut", L"Shortcut* CHAR(72) NOT NULL, Directory_ CHAR(72) NOT NULL, Name CHAR(128) NOT NULL LOCALIZABLE, Component_ CHAR(72) NOT NULL, Target CHAR(72) NOT NULL, Arguments CHAR(255), Description CHAR(255) LOCALIZABLE, Hotkey SHORT, Icon_ CHAR(72), IconIndex SHORT, ShowCmd SHORT, WkDir CHAR(72)" },
    { L"ProgId", L"ProgId* CHAR(255) NOT NULL, ProgId_Parent CHAR(255), Class_ CHAR(38), Description CHAR(255) LOCALIZABLE, Icon_ CHAR(72), IconIndex SHORT" },
    { L"Extension", L"Extension* CHAR(255) NOT NULL, Component_* CHAR(72) NOT NULL, ProgId_ CHAR(255), MIME_ CHAR(64), Feature_ CHAR(38) NOT NULL" },
    { L"Verb", L"Extension_* CHAR(255) NOT NULL, Verb* CHAR(32) NOT NULL, Sequence SHORT, Command CHAR(255) LOCALIZABLE, Argument CHAR(255) LOCALIZABLE" },
    { L"Environment", L"Environment* CHAR(72) NOT NULL, Name CHAR(255) NOT NULL LOCALIZABLE, Value CHAR(255) LOCALIZABLE, Component_ CHAR(72) NOT NULL" },
    { L"IniFile", L"IniFile* CHAR(72) NOT NULL, FileName CHAR(255) NOT NULL LOCALIZABLE, DirProperty CHAR(72), Section CHAR(96) NOT NULL LOCALIZABLE, Key CHAR(128) NOT NULL LOCALIZABLE, Value CHAR(255) NOT NULL LOCALIZABLE, Action SHORT NOT NULL, Component_ CHAR(72) NOT NULL" },
    { L"LaunchCondition", L"Condition* CHAR(255) NOT NULL, Description CHAR(255) NOT NULL LOCALIZABLE" },
    { L"AppSearch", L"Property* CHAR(72) NOT NULL, Signature_* CHAR(72) NOT NULL" },
    { L"RegLocator", L"Signature_* CHAR(72) NOT NULL, Root SHORT NOT NULL, Key CHAR(255) NOT NULL, Name CHAR(255), Type SHORT" },
    { L"Signature", L"Signature* CHAR(72) NOT NULL, FileName CHAR(255) NOT NULL, MinVersion CHAR(20), MaxVersion CHAR(20), MinSize LONG, MaxSize LONG, MinDate LONG, MaxDate LONG, Languages CHAR(255)" },
    { L"CustomAction", L"Action* CHAR(72) NOT NULL, Type SHORT NOT NULL, Source CHAR(72), Target CHAR(255)" },
    { L"InstallExecuteSequence", L"Action* CHAR(72) NOT NULL, Condition CHAR(255), Sequence SHORT" },
    { L"InstallUISequence", L"Action* CHAR(72) NOT NULL, Condition CHAR(255), Sequence SHORT" },
    { L"Dialog", L"Dialog* CHAR(72) NOT NULL, HCentering SHORT NOT NULL, VCentering SHORT NOT NULL, Width SHORT NOT NULL, Height SHORT NOT NULL, Attributes LONG, Title CHAR(128) LOCALIZABLE, Control_First CHAR(50) NOT NULL, Control_Default CHAR(50), Control_Cancel CHAR(50)" },
    { L"Control", L"Dialog_* CHAR(72) NOT NULL, Control* CHAR(50) NOT NULL, Type CHAR(20) NOT NULL, X SHORT NOT NULL, Y SHORT NOT NULL, Width SHORT NOT NULL, Height SHORT NOT NULL, Attributes LONG, Property CHAR(50), Text LONGCHAR LOCALIZABLE, Control_Next CHAR(50), Help CHAR(50) LOCALIZABLE" },
    { L"ControlEvent", L"Dialog_* CHAR(72) NOT NULL, Control_* CHAR(50) NOT NULL, Event* CHAR(50) NOT NULL, Argument* CHAR(255) NOT NULL, Condition* CHAR(255), Ordering SHORT" },
    { L"ControlCondition", L"Dialog_* CHAR(72) NOT NULL, Control_* CHAR(50) NOT NULL, Action* CHAR(50) NOT NULL, Condition* CHAR(255) NOT NULL" },
    { L"EventMapping", L"Dialog_* CHAR(72) NOT NULL, Control_* CHAR(50) NOT NULL, Event* CHAR(50) NOT NULL, Attribute CHAR(50) NOT NULL" },
    { L"TextStyle", L"TextStyle* CHAR(72) NOT NULL, FaceName CHAR(32) NOT NULL, Size SHORT NOT NULL, Color LONG, StyleBits SHORT" },
    { L"CheckBox", L"Property* CHAR(72) NOT NULL, Value CHAR(64)" },
    { L"UIText", L"Key* CHAR(72) NOT NULL, Text CHAR(255) LOCALIZABLE" },
};
/// 小产品的包另外要的
static const Table more[] = {
    { L"Binary", L"Name* CHAR(72) NOT NULL, Data OBJECT NOT NULL" },
    { L"Upgrade", L"UpgradeCode* CHAR(38) NOT NULL, VersionMin* CHAR(20), VersionMax* CHAR(20), Language* CHAR(255), Attributes* LONG NOT NULL, Remove CHAR(255), ActionProperty CHAR(72) NOT NULL" },
};

static void execute(const wchar_t *sql, MSIHANDLE record)
{
    MSIHANDLE view;
    check(sql, MsiDatabaseOpenViewW(db, sql, &view));
    check(sql, MsiViewExecute(view, record));
    MsiViewClose(view);
    MsiCloseHandle(view);
}

/// 照列的说法建表；`insert` 时出 INSERT 那句，答每列是不是数
static void statement(const Table *table, wchar_t *sql, int insert, int *numbers)
{
    wchar_t columns[2000], keys[500] = L"", marks[200] = L"", *next = NULL;
    int count = 0;
    wcscpy(columns, table->columns);
    swprintf(sql, 4000, insert ? L"INSERT INTO `%ls` (" : L"CREATE TABLE `%ls` (", table->name);
    for (wchar_t *column = wcstok(columns, L",", &next); column; column = wcstok(NULL, L",", &next), count++) {
        while (*column == ' ') column++;
        wchar_t *kind = wcschr(column, ' ');
        *kind++ = 0;
        wchar_t *star = wcschr(column, '*');
        if (star) {
            *star = 0;
            wsprintfW(keys + wcslen(keys), L"%s`%s`", *keys ? L", " : L"", column);
        }
        numbers[count] = !wcsncmp(kind, L"SHORT", 5) || (!wcsncmp(kind, L"LONG", 4) && wcsncmp(kind, L"LONGCHAR", 8));
        if (insert) {
            wsprintfW(sql + wcslen(sql), L"%s`%s`", count ? L", " : L"", column);
            wcscat(marks, count ? L", ?" : L"?");
        } else
            wsprintfW(sql + wcslen(sql), L"%s`%s` %s", count ? L", " : L"", column, kind);
    }
    if (insert) wsprintfW(sql + wcslen(sql), L") VALUES (%s)", marks);
    else wsprintfW(sql + wcslen(sql), L" PRIMARY KEY %s)", keys);
    numbers[count] = -1;
}

/// 添一行：每一格都用字写，数的那些换成数，NULL 是空着
static void row(const wchar_t *name, ...)
{
    const Table *table = wcscmp(name, L"Upgrade") ? tables : &more[1];
    wchar_t sql[4000];
    int numbers[40];
    while (wcscmp(table->name, name)) table++;
    statement(table, sql, 1, numbers);
    MSIHANDLE record = MsiCreateRecord(20);
    va_list list;
    va_start(list, name);
    for (int i = 0; numbers[i] >= 0; i++) {
        const wchar_t *value = va_arg(list, const wchar_t *);
        if (!value) continue;
        if (numbers[i]) MsiRecordSetInteger(record, i + 1, _wtoi(value));
        else MsiRecordSetStringW(record, i + 1, value);
    }
    va_end(list);
    execute(sql, record);
    MsiCloseHandle(record);
}

static const wchar_t *number(int n)
{
    static wchar_t text[8][16];
    static int at;
    at = (at + 1) % 8;
    swprintf(text[at], 16, L"%d", n);
    return text[at];
}

// ---- 压 cab（文档「FCICreate」：读写文件都由调用的人给）----

static FNFCIFILEPLACED(placed) { (void)pccab; (void)pszFile; (void)cbFile; (void)fContinuation; (void)pv; return 0; }
static FNFCIALLOC(take) { return malloc(cb); }
static FNFCIFREE(give) { free(memory); }
static FNFCIOPEN(open_file)
{
    int file = _open(pszFile, oflag, pmode);
    if (file < 0) *err = errno;
    (void)pv;
    return file;
}
static FNFCIREAD(read_file) { (void)err; (void)pv; return _read((int)hf, memory, cb); }
static FNFCIWRITE(write_file) { (void)err; (void)pv; return _write((int)hf, memory, cb); }
static FNFCICLOSE(close_file) { (void)err; (void)pv; return _close((int)hf); }
static FNFCISEEK(seek_file) { (void)err; (void)pv; return _lseek((int)hf, dist, seektype); }
static FNFCIDELETE(delete_file) { (void)err; (void)pv; return remove(pszFile); }
static FNFCIGETTEMPFILE(temporary_file)
{
    static int count;
    (void)pv;
    char folder[MAX_PATH];
    GetTempPathA(MAX_PATH, folder);
    _snprintf(pszTempName, cbTempName, "%sfci%lu-%d.tmp", folder, GetCurrentProcessId(), count++);
    return TRUE;
}
static FNFCIGETNEXTCABINET(next_cabinet) { (void)pccab; (void)cbPrevCab; (void)pv; return FALSE; }
static FNFCISTATUS(status) { (void)typeStatus; (void)cb1; (void)cb2; (void)pv; return 0; }
static FNFCIGETOPENINFO(open_info)
{
    struct _stat about;
    (void)pv;
    int file = _open(pszName, _O_RDONLY | _O_BINARY);
    _fstat(file, &about);
    // cab 里记的是当地时间；写世界时，在哪台机器上做都一样，装出来的当地时间也一样
    FILETIME t;
    ULARGE_INTEGER n;
    n.QuadPart = ((ULONGLONG)about.st_mtime + 11644473600ull) * 10000000ull;
    t.dwLowDateTime = n.LowPart;
    t.dwHighDateTime = n.HighPart;
    FileTimeToDosDateTime(&t, pdate, ptime);
    *pattribs = _A_ARCH;
    *err = 0;
    return file;
}

static HFCI cabinet;
static ERF trouble;
static int sequence;
static char cab_path[MAX_PATH];

static void open_cabinet(const wchar_t *folder)
{
    CCAB about = { 0 };
    about.cb = about.cbFolderThresh = 0x7FFFFFFF;
    strcpy(about.szCab, "data.cab");
    WideCharToMultiByte(CP_ACP, 0, folder, -1, about.szCabPath, sizeof about.szCabPath, NULL, NULL);
    strcat(about.szCabPath, "\\");
    sprintf(cab_path, "%sdata.cab", about.szCabPath);
    cabinet = FCICreate(&trouble, placed, take, give, open_file, read_file, write_file, close_file, seek_file, delete_file, temporary_file, &about, NULL);
    check(L"FCICreate", !cabinet);
}

/// 盘上的一个文件装到哪个部件：长名字前面给一个短的（文档「Filename」列：短名|长名）
static void file(const wchar_t *path, const wchar_t *key, const wchar_t *component, const wchar_t *name)
{
    WIN32_FILE_ATTRIBUTE_DATA about;
    wchar_t both[400], copy[MAX_PATH];
    char narrow[MAX_PATH], inside[80];
    GetFileAttributesExW(path, GetFileExInfoStandard, &about);
    swprintf(both, 400, L"F%07d.DAT|%ls", ++sequence, name);
    row(L"File", key, component, both, number((int)about.nFileSizeLow), NULL, NULL, L"512", number(sequence));
    // FCI 只认窄字符的路径：抄一份到短名字的
    GetTempPathW(MAX_PATH, copy);
    wcscat(copy, L"nienie-one.tmp");
    CopyFileW(path, copy, FALSE);
    SetFileAttributesW(copy, FILE_ATTRIBUTE_NORMAL);
    WideCharToMultiByte(CP_ACP, 0, copy, -1, narrow, MAX_PATH, NULL, NULL);
    WideCharToMultiByte(CP_ACP, 0, key, -1, inside, 80, NULL, NULL);
    check(key, !FCIAddFile(cabinet, narrow, inside, FALSE, next_cabinet, status, open_info, tcompTYPE_MSZIP));
    DeleteFileW(copy);
}

static int components;

/// 一个部件：GUID 照次序编，每回做出来的都一样
static void component(const wchar_t *name, const wchar_t *folder, int attributes, const wchar_t *key)
{
    wchar_t id[50];
    swprintf(id, 50, L"{4E1E4E1E-0000-4D53-8000-0000000001%02X}", ++components);
    row(L"Component", name, id, folder, number(attributes), NULL, key);
    row(L"FeatureComponents", L"Main", name);
}

/// 一个文件夹里的都装上：每个文件夹一个部件，空的也建
static void folder(const wchar_t *path, const wchar_t *id)
{
    WIN32_FIND_DATAW all[200];
    wchar_t pattern[MAX_PATH], key[80], name[80], inner[MAX_PATH], both[400];
    int count = 0, first = 1;
    static int folders;
    swprintf(pattern, MAX_PATH, L"%ls\\*", path);
    HANDLE find = FindFirstFileW(pattern, &all[0]);
    do
        if (wcscmp(all[count].cFileName, L".") && wcscmp(all[count].cFileName, L"..")) count++;
    while (count < 199 && FindNextFileW(find, &all[count]));
    FindClose(find);
    // 次序跟着盘走的话两边做出来不一样
    for (int i = 0; i < count; i++)
        for (int j = i + 1; j < count; j++)
            if (wcscmp(all[j].cFileName, all[i].cFileName) < 0) { WIN32_FIND_DATAW t = all[i]; all[i] = all[j]; all[j] = t; }
    swprintf(name, 80, L"C_%ls", id);
    for (int i = 0; i < count; i++) {
        if (all[i].dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
        swprintf(key, 80, L"f%d", sequence + 1);
        if (first) component(name, id, 256, key);
        first = 0;
        swprintf(inner, MAX_PATH, L"%ls\\%ls", path, all[i].cFileName);
        file(inner, key, name, all[i].cFileName);
    }
    if (first) {
        component(name, id, 256, NULL);
        row(L"CreateFolder", id, name);
    }
    for (int i = 0; i < count; i++) {
        if (!(all[i].dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) continue;
        swprintf(key, 80, L"D%d", ++folders);
        swprintf(both, 400, L"D%07d|%ls", folders, all[i].cFileName);
        row(L"Directory", key, id, both);
        swprintf(inner, MAX_PATH, L"%ls\\%ls", path, all[i].cFileName);
        folder(inner, key);
    }
}

// ---- 对话框 ----

static void dialog(const wchar_t *name, const wchar_t *attributes, const wchar_t *first, const wchar_t *cancel)
{
    row(L"Dialog", name, L"50", L"50", L"320", L"200", attributes, L"[ProductName] 安装", first, first, cancel);
}

static void control(const wchar_t *dialog, const wchar_t *name, const wchar_t *kind, int x, int y, int w, int h, int attributes, const wchar_t *property, const wchar_t *text, const wchar_t *next)
{
    row(L"Control", dialog, name, kind, number(x), number(y), number(w), number(h), number(attributes), property, text, next, NULL);
}

static void dialogs(void)
{
    // 属性：看得见 1、模态 2（文档「Dialog Style Bits」）；控件：看得见 1、按得动 2（文档「Control Attributes」）
    row(L"TextStyle", L"Plain", L"Tahoma", L"8", NULL, NULL);
    row(L"TextStyle", L"Big", L"Tahoma", L"12", NULL, L"1");
    row(L"Property", L"DefaultUIFont", L"Plain");
    dialog(L"WelcomeDlg", L"3", L"Next", L"Cancel");
    control(L"WelcomeDlg", L"Title", L"Text", 15, 15, 290, 25, 3, NULL, L"{\\Big}欢迎安装 [ProductName]", NULL);
    control(L"WelcomeDlg", L"About", L"Text", 15, 50, 290, 60, 3, NULL, L"这个包是自己做的，只拿来验安装程序。", NULL);
    control(L"WelcomeDlg", L"Line", L"Line", 0, 160, 320, 0, 1, NULL, NULL, NULL);
    control(L"WelcomeDlg", L"Next", L"PushButton", 190, 172, 56, 17, 3, NULL, L"下一步(&N)", L"Cancel");
    control(L"WelcomeDlg", L"Cancel", L"PushButton", 252, 172, 56, 17, 3, NULL, L"取消", L"Next");
    row(L"ControlEvent", L"WelcomeDlg", L"Next", L"NewDialog", L"FolderDlg", L"1", L"1");
    row(L"ControlEvent", L"WelcomeDlg", L"Cancel", L"EndDialog", L"Exit", L"1", L"1");

    dialog(L"FolderDlg", L"3", L"Install", L"Cancel");
    control(L"FolderDlg", L"Title", L"Text", 15, 15, 290, 25, 3, NULL, L"{\\Big}装到哪", NULL);
    control(L"FolderDlg", L"Folder", L"PathEdit", 15, 60, 290, 18, 3, L"INSTALLDIR", NULL, L"Install");
    control(L"FolderDlg", L"Line", L"Line", 0, 160, 320, 0, 1, NULL, NULL, NULL);
    control(L"FolderDlg", L"Install", L"PushButton", 190, 172, 56, 17, 3, NULL, L"安装(&I)", L"Cancel");
    control(L"FolderDlg", L"Cancel", L"PushButton", 252, 172, 56, 17, 3, NULL, L"取消", L"Folder");
    row(L"ControlEvent", L"FolderDlg", L"Install", L"SetTargetPath", L"INSTALLDIR", L"1", L"1");
    row(L"ControlEvent", L"FolderDlg", L"Install", L"EndDialog", L"Return", L"1", L"2");
    row(L"ControlEvent", L"FolderDlg", L"Cancel", L"EndDialog", L"Exit", L"1", L"1");

    dialog(L"MaintenanceDlg", L"3", L"Repair", L"Cancel");
    control(L"MaintenanceDlg", L"Title", L"Text", 15, 15, 290, 25, 3, NULL, L"{\\Big}已经装着了", NULL);
    control(L"MaintenanceDlg", L"Repair", L"PushButton", 15, 60, 90, 20, 3, NULL, L"修复(&R)", L"Remove");
    control(L"MaintenanceDlg", L"Remove", L"PushButton", 15, 90, 90, 20, 3, NULL, L"卸载(&U)", L"Cancel");
    control(L"MaintenanceDlg", L"Cancel", L"PushButton", 252, 172, 56, 17, 3, NULL, L"取消", L"Repair");
    row(L"ControlEvent", L"MaintenanceDlg", L"Repair", L"ReinstallMode", L"omus", L"1", L"1");
    row(L"ControlEvent", L"MaintenanceDlg", L"Repair", L"Reinstall", L"ALL", L"1", L"2");
    row(L"ControlEvent", L"MaintenanceDlg", L"Repair", L"EndDialog", L"Return", L"1", L"3");
    row(L"ControlEvent", L"MaintenanceDlg", L"Remove", L"Remove", L"ALL", L"1", L"1");
    row(L"ControlEvent", L"MaintenanceDlg", L"Remove", L"EndDialog", L"Return", L"1", L"2");
    row(L"ControlEvent", L"MaintenanceDlg", L"Cancel", L"EndDialog", L"Exit", L"1", L"1");

    dialog(L"ProgressDlg", L"1", L"Cancel", L"Cancel");
    control(L"ProgressDlg", L"Title", L"Text", 15, 15, 290, 25, 3, NULL, L"{\\Big}正在做", NULL);
    control(L"ProgressDlg", L"Action", L"Text", 15, 60, 290, 15, 3, NULL, NULL, NULL);
    control(L"ProgressDlg", L"Bar", L"ProgressBar", 15, 80, 290, 12, 65537, NULL, NULL, NULL);
    control(L"ProgressDlg", L"Cancel", L"PushButton", 252, 172, 56, 17, 3, NULL, L"取消", NULL);
    row(L"EventMapping", L"ProgressDlg", L"Bar", L"SetProgress", L"Progress");
    row(L"EventMapping", L"ProgressDlg", L"Action", L"ActionText", L"Text");
    row(L"ControlEvent", L"ProgressDlg", L"Cancel", L"EndDialog", L"Exit", L"1", L"1");

    dialog(L"ExitDlg", L"3", L"Finish", L"Finish");
    control(L"ExitDlg", L"Title", L"Text", 15, 15, 290, 25, 3, NULL, L"{\\Big}好了", NULL);
    control(L"ExitDlg", L"Run", L"CheckBox", 15, 60, 290, 17, 2, L"RUNIT", L"运行 [ProductName](&R)", L"Finish");
    control(L"ExitDlg", L"Finish", L"PushButton", 252, 172, 56, 17, 3, NULL, L"完成(&F)", L"Run");
    row(L"CheckBox", L"RUNIT", L"1");
    row(L"Property", L"RUNIT", L"1");
    row(L"ControlCondition", L"ExitDlg", L"Run", L"Show", L"NOT Installed");
    row(L"ControlEvent", L"ExitDlg", L"Finish", L"DoAction", L"RunNow", L"RUNIT = 1 AND NOT Installed", L"1");
    row(L"ControlEvent", L"ExitDlg", L"Finish", L"EndDialog", L"Return", L"1", L"2");

    const wchar_t *ends[][2] = { { L"FatalDlg", L"出错了，没装上" }, { L"StopDlg", L"取消了" } };
    for (int i = 0; i < 2; i++) {
        wchar_t title[100];
        swprintf(title, 100, L"{\\Big}%ls", ends[i][1]);
        dialog(ends[i][0], L"3", L"Finish", L"Finish");
        control(ends[i][0], L"Title", L"Text", 15, 15, 290, 25, 3, NULL, title, NULL);
        control(ends[i][0], L"Finish", L"PushButton", 252, 172, 56, 17, 3, NULL, L"完成(&F)", NULL);
        row(L"ControlEvent", ends[i][0], L"Finish", L"EndDialog", L"Exit", L"1", L"1");
    }
    dialog(L"ErrorDlg", L"65539", L"O", L"O"); // 出错的那种（文档「ErrorDialog Property」）：按钮的名字是定死的
    control(L"ErrorDlg", L"ErrorText", L"Text", 15, 15, 290, 100, 3, NULL, NULL, NULL);
    static const wchar_t *answers[][3] = { { L"O", L"确定", L"ErrorOk" }, { L"Y", L"是", L"ErrorYes" }, { L"N", L"否", L"ErrorNo" }, { L"C", L"取消", L"ErrorCancel" }, { L"A", L"中止", L"ErrorAbort" }, { L"R", L"重试", L"ErrorRetry" }, { L"I", L"忽略", L"ErrorIgnore" } };
    for (int i = 0; i < 7; i++) {
        control(L"ErrorDlg", answers[i][0], L"PushButton", 100, 172, 56, 17, 3, NULL, answers[i][1], NULL);
        row(L"ControlEvent", L"ErrorDlg", answers[i][0], L"EndDialog", answers[i][2], L"1", L"1");
    }
    row(L"Property", L"ErrorDialog", L"ErrorDlg");
}

static void sequences(void)
{
    static const wchar_t *execute[][3] = {
        { L"AppSearch", NULL, L"50" }, { L"LaunchConditions", NULL, L"100" }, { L"ValidateProductID", NULL, L"700" }, { L"CostInitialize", NULL, L"800" },
        { L"FileCost", NULL, L"900" }, { L"CostFinalize", NULL, L"1000" }, { L"InstallValidate", NULL, L"1400" }, { L"InstallInitialize", NULL, L"1500" },
        { L"ProcessComponents", NULL, L"1600" }, { L"UnpublishFeatures", NULL, L"1800" }, { L"RemoveRegistryValues", NULL, L"2600" },
        { L"UnregisterExtensionInfo", NULL, L"2700" }, { L"UnregisterProgIdInfo", NULL, L"2800" }, { L"RemoveIniValues", NULL, L"2900" }, { L"RemoveShortcuts", NULL, L"3200" },
        { L"RemoveEnvironmentStrings", NULL, L"3300" }, { L"RemoveFiles", NULL, L"3500" }, { L"RemoveFolders", NULL, L"3600" }, { L"CreateFolders", NULL, L"3700" },
        { L"InstallFiles", NULL, L"4000" }, { L"RunReport", L"NOT REMOVE", L"4100" }, { L"CreateShortcuts", NULL, L"4500" }, { L"RegisterExtensionInfo", NULL, L"4700" },
        { L"RegisterProgIdInfo", NULL, L"4800" }, { L"WriteRegistryValues", NULL, L"5000" }, { L"WriteIniValues", NULL, L"5100" }, { L"WriteEnvironmentStrings", NULL, L"5200" },
        { L"RegisterUser", NULL, L"6000" }, { L"RegisterProduct", NULL, L"6100" }, { L"PublishFeatures", NULL, L"6300" }, { L"PublishProduct", NULL, L"6400" }, { L"InstallFinalize", NULL, L"6600" } };
    static const wchar_t *shown[][3] = {
        { L"FatalDlg", NULL, L"-3" }, { L"StopDlg", NULL, L"-2" }, { L"ExitDlg", NULL, L"-1" }, { L"AppSearch", NULL, L"50" }, { L"LaunchConditions", NULL, L"100" },
        { L"CostInitialize", NULL, L"800" }, { L"FileCost", NULL, L"900" }, { L"CostFinalize", NULL, L"1000" }, { L"WelcomeDlg", L"NOT Installed", L"1230" },
        { L"MaintenanceDlg", L"Installed AND NOT RESUME", L"1240" }, { L"ProgressDlg", NULL, L"1280" }, { L"ExecuteAction", NULL, L"1300" } };
    for (int i = 0; i < (int)(sizeof execute / sizeof *execute); i++) row(L"InstallExecuteSequence", execute[i][0], execute[i][1], execute[i][2]);
    for (int i = 0; i < (int)(sizeof shown / sizeof *shown); i++) row(L"InstallUISequence", shown[i][0], shown[i][1], shown[i][2]);
}

static void content(const wchar_t *root)
{
    static const wchar_t *properties[][2] = { { L"ProductCode", L"{4E1E4E1E-0000-4D53-8000-000000000001}" }, { L"UpgradeCode", L"{4E1E4E1E-0000-4D53-8000-000000000002}" },
        { L"ProductName", L"捏捏演示包" }, { L"ProductVersion", L"1.2.3" }, { L"ProductLanguage", L"2052" }, { L"Manufacturer", L"NieNie" }, { L"ALLUSERS", L"1" },
        { L"ARPCOMMENTS", L"验收用的" }, { L"SecureCustomProperties", L"INSTALLDIR" } };
    wchar_t path[MAX_PATH];
    for (int i = 0; i < (int)(sizeof properties / sizeof *properties); i++) row(L"Property", properties[i][0], properties[i][1]);
    row(L"Directory", L"TARGETDIR", NULL, L"SourceDir");
    row(L"Directory", L"ProgramFiles64Folder", L"TARGETDIR", L".");
    row(L"Directory", L"INSTALLDIR", L"ProgramFiles64Folder", L"NIENIE|捏捏演示包");
    row(L"Directory", L"ProgramMenuFolder", L"TARGETDIR", L".");
    row(L"Directory", L"MENU", L"ProgramMenuFolder", L"NIENIE|捏捏演示包");
    row(L"Directory", L"DesktopFolder", L"TARGETDIR", L".");
    row(L"Feature", L"Main", NULL, L"程序本身", L"都装", L"1", L"1", L"INSTALLDIR", L"0");

    swprintf(path, MAX_PATH, L"%ls\\payload", root);
    folder(path, L"INSTALLDIR");
    component(L"C_64", L"INSTALLDIR", 256, L"demo64");
    swprintf(path, MAX_PATH, L"%ls\\demo64.exe", root);
    file(path, L"demo64", L"C_64", L"demo64.exe");
    component(L"C_32", L"INSTALLDIR", 0, L"demo32");
    swprintf(path, MAX_PATH, L"%ls\\demo32.exe", root);
    file(path, L"demo32", L"C_32", L"demo32.exe");
    row(L"Media", L"1", number(sequence), NULL, L"#data.cab", NULL, NULL);

    // 登记项：64 位、32 位部件各写各的那一边；几种值（文档「Registry Table」）
    static const wchar_t *values[][6] = {
        { L"r1", L"2", L"Software\\NieNieMsi", L"Where", L"[INSTALLDIR]", L"C_64" }, { L"r2", L"2", L"Software\\NieNieMsi", L"Side", L"64", L"C_64" },
        { L"r3", L"2", L"Software\\NieNieMsi", L"Side", L"32", L"C_32" }, { L"r4", L"2", L"Software\\NieNieMsi", L"Number", L"#305419896", L"C_64" },
        { L"r5", L"2", L"Software\\NieNieMsi", L"Binary", L"#x00FF10A5", L"C_64" }, { L"r6", L"2", L"Software\\NieNieMsi", L"Expand", L"#%[%]TEMP[%]\\捏", L"C_64" },
        { L"r7", L"2", L"Software\\NieNieMsi", L"Multi", L"One[~]Two[~]三", L"C_64" }, { L"r8", L"2", L"Software\\NieNieMsi", NULL, L"默认的", L"C_64" },
        { L"r9", L"2", L"Software\\NieNieMsi", L"File", L"[#demo64]", L"C_64" }, { L"r10", L"2", L"Software\\NieNieMsi", L"Windows", L"[FOUND]", L"C_64" },
        { L"r11", L"2", L"Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\niemsi.exe", NULL, L"[#demo64]", L"C_64" } };
    for (int i = 0; i < 11; i++) row(L"Registry", values[i][0], values[i][1], values[i][2], values[i][3], values[i][4], values[i][5]);
    row(L"AppSearch", L"FOUND", L"FindWindows");
    row(L"RegLocator", L"FindWindows", L"2", L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", L"CurrentVersion", L"18"); // 18：值本身，看 64 位那边
    row(L"LaunchCondition", L"VersionNT64", L"要 64 位的 Windows");

    row(L"Shortcut", L"s1", L"MENU", L"NIENIE|捏捏演示包", L"C_64", L"[#demo64]", L"\"[INSTALLDIR]例子.nienie\"", L"开捏捏演示", NULL, NULL, NULL, L"1", L"INSTALLDIR");
    row(L"Shortcut", L"s2", L"MENU", L"REPORT|report", L"C_32", L"[#demo32]", L"/report \"[INSTALLDIR]link.txt\" from-link", NULL, NULL, NULL, NULL, NULL, L"INSTALLDIR");
    row(L"Shortcut", L"s3", L"DesktopFolder", L"NIENIE|捏捏演示包", L"C_64", L"[#demo64]", NULL, NULL, NULL, NULL, NULL, L"3", L"INSTALLDIR");
    row(L"ProgId", L"NieNieMsi.Document", NULL, NULL, L"捏捏包的文件", NULL, NULL);
    row(L"Extension", L"niemsi", L"C_32", L"NieNieMsi.Document", NULL, L"Main");
    row(L"Verb", L"niemsi", L"open", L"1", L"开(&O)", L"/report \"[INSTALLDIR]verb.txt\" \"%1\"");
    row(L"Environment", L"e1", L"=-*NIENIE_MSI", L"[INSTALLDIR]", L"C_64");
    row(L"IniFile", L"i1", L"SETUP.INI|setup.ini", L"INSTALLDIR", L"where", L"folder", L"[INSTALLDIR]", L"0", L"C_64");
    row(L"IniFile", L"i2", L"SETUP.INI|setup.ini", L"INSTALLDIR", L"where", L"admin", L"[Privileged]", L"0", L"C_64");
    static const wchar_t *made[] = { L"report.txt", L"link.txt", L"verb.txt", L"apppath.txt" };
    for (int i = 0; i < 4; i++) {
        wchar_t key[20], both[60];
        swprintf(key, 20, L"m%d", i);
        swprintf(both, 60, L"MADE%d.TXT|%ls", i, made[i]);
        row(L"RemoveFile", key, L"C_64", both, L"INSTALLDIR", L"2");
    }
    // 18：装下去的那个文件当程序跑；1024：排进装的过程里；64：退出码不管（它答 7）；192：不等它
    row(L"CustomAction", L"RunReport", L"1106", L"demo64", L"/report \"[INSTALLDIR]report.txt\" 几个 \"带 空格\"");
    row(L"CustomAction", L"RunNow", L"210", L"demo64", L"\"[INSTALLDIR]例子.nienie\"");
}

// ---- 小产品的三版：自定义动作写成 dll，前两版没有自己的对话框 ----

static void steps(const wchar_t *root, int version)
{
    wchar_t text[400], path[MAX_PATH];
    swprintf(text, 400, L"{4E1E4E1E-0000-4D53-8000-00000000002%d}", version);
    row(L"Property", L"ProductCode", text);
    swprintf(text, 400, L"%d.0.0", version);
    row(L"Property", L"ProductVersion", text);
    static const wchar_t *properties[][2] = { { L"UpgradeCode", L"{4E1E4E1E-0000-4D53-8000-000000000020}" }, { L"ProductName", L"捏捏步骤" }, { L"ProductLanguage", L"2052" },
        { L"Manufacturer", L"NieNie" }, { L"ALLUSERS", L"1" }, { L"SecureCustomProperties", L"FAIL;OLDER;SLOW" } };
    for (int i = 0; i < 6; i++) row(L"Property", properties[i][0], properties[i][1]);
    row(L"Directory", L"TARGETDIR", NULL, L"SourceDir");
    row(L"Directory", L"ProgramFiles64Folder", L"TARGETDIR", L".");
    row(L"Directory", L"INSTALLDIR", L"ProgramFiles64Folder", L"STEPS|捏捏步骤");
    row(L"Feature", L"Main", NULL, L"程序本身", NULL, L"1", L"1", L"INSTALLDIR", L"0");
    // 两版都有的一个（内容不一样），和只有这一版有的一个
    for (int i = 0; i < 2; i++) {
        swprintf(path, MAX_PATH, L"%ls\\step.tmp", root);
        FILE *f = _wfopen(path, L"wb");
        fprintf(f, i ? "only %d\r\n" : "version %d\r\n", version);
        fclose(f);
        wchar_t part[20], key[20], name[40];
        swprintf(part, 20, L"C_%d", i);
        swprintf(key, 20, L"step%d", i);
        swprintf(name, 40, i ? L"只有第 %d 版.txt" : L"都有.txt", version);
        component(part, L"INSTALLDIR", 256, key);
        file(path, key, part, name);
        DeleteFileW(path);
    }
    row(L"Media", L"1", number(sequence), NULL, L"#data.cab", NULL, NULL);
    row(L"Registry", L"r1", L"2", L"Software\\NieNieSteps", L"FromDll", L"[FROMDLL]", L"C_0");
    row(L"Registry", L"r2", L"2", L"Software\\NieNieSteps", L"Version", L"[ProductVersion]", L"C_0");
    // 比自己老的都换掉（文档「Upgrade Table」「RemoveExistingProducts Action」，放的地方是 WiX 的 MajorUpgrade 默认的那一处）
    swprintf(text, 400, L"%d.0.0", version);
    row(L"Upgrade", L"{4E1E4E1E-0000-4D53-8000-000000000020}", NULL, text, NULL, L"1", NULL, L"OLDER");
    static const wchar_t *dlls[] = { L"step64", L"step32" };
    for (int i = 0; i < 2; i++) {
        MSIHANDLE record = MsiCreateRecord(2);
        swprintf(path, MAX_PATH, L"%ls\\%ls.dll", root, dlls[i]);
        MsiRecordSetStringW(record, 1, dlls[i]);
        check(path, MsiRecordSetStreamW(record, 2, path));
        execute(L"INSERT INTO `Binary` (`Name`, `Data`) VALUES (?, ?)", record);
        MsiCloseHandle(record);
    }
    // 1：Binary 表里的 dll；1024 排进装的过程里，256 退回来时才跑，512 都成了才跑，2048 不扮成用户（文档「Custom Action In-Script Execution Options」）
    static const wchar_t *actions[][4] = { { L"Prepare", L"1", L"step64", L"Prepare" }, { L"Prepare32", L"1", L"step32", L"Prepare" }, { L"Undo", L"3329", L"step64", L"Undo" },
        { L"Work", L"3073", L"step64", L"Work" }, { L"Work32", L"3073", L"step32", L"Work" }, { L"Break", L"3073", L"step64", L"Break" }, { L"Keep", L"3585", L"step64", L"Keep" } };
    for (int i = 0; i < 7; i++) row(L"CustomAction", actions[i][0], actions[i][1], actions[i][2], actions[i][3]);
    static const wchar_t *order[][2] = { { L"FindRelatedProducts", L"25" }, { L"CostInitialize", L"800" }, { L"FileCost", L"900" }, { L"CostFinalize", L"1000" }, { L"Prepare", L"1010" },
        { L"Prepare32", L"1020" }, { L"InstallValidate", L"1400" }, { L"RemoveExistingProducts", L"1450" }, { L"InstallInitialize", L"1500" }, { L"ProcessComponents", L"1600" },
        { L"UnpublishFeatures", L"1800" }, { L"RemoveRegistryValues", L"2600" }, { L"RemoveFiles", L"3500" }, { L"RemoveFolders", L"3600" }, { L"CreateFolders", L"3700" },
        { L"InstallFiles", L"4000" }, { L"Undo", L"4010" }, { L"Work", L"4020" }, { L"Work32", L"4030" }, { L"WriteRegistryValues", L"5000" }, { L"RegisterUser", L"6000" },
        { L"RegisterProduct", L"6100" }, { L"PublishFeatures", L"6300" }, { L"PublishProduct", L"6400" }, { L"Break", L"6450" }, { L"Keep", L"6460" }, { L"InstallFinalize", L"6600" } };
    for (int i = 0; i < 27; i++) row(L"InstallExecuteSequence", order[i][0], NULL, order[i][1]);
    if (version != 3) return;
    dialogs();
    static const wchar_t *shown[][2] = { { L"FatalDlg", L"-3" }, { L"StopDlg", L"-2" }, { L"CostInitialize", L"800" }, { L"FileCost", L"900" }, { L"CostFinalize", L"1000" },
        { L"ProgressDlg", L"1280" }, { L"ExecuteAction", L"1300" } };
    for (int i = 0; i < 7; i++) row(L"InstallUISequence", shown[i][0], NULL, shown[i][1]);
}

/// `package`：包自己的号的最后一位，每个包不一样
static void summary(int package)
{
    wchar_t code[50];
    swprintf(code, 50, L"{4E1E4E1E-0000-4D53-8000-00000000000%d}", package);
    MSIHANDLE about;
    FILETIME made = { 0xD5B4C000, 0x01DC7B9A };
    const struct { UINT id; const wchar_t *text; } texts[] = { { 2, L"Installation Database" }, { 3, L"捏捏演示包" }, { 4, L"NieNie" }, { 5, L"Installer" },
        { 7, L"x64;2052" }, { 9, code }, { 18, L"msi.c" } };
    check(L"MsiGetSummaryInformation", MsiGetSummaryInformationW(db, NULL, 20, &about));
    MsiSummaryInfoSetPropertyW(about, 1, VT_I2, (short)65001, NULL, NULL);
    for (int i = 0; i < 7; i++) check(texts[i].text, MsiSummaryInfoSetPropertyW(about, texts[i].id, VT_LPSTR, 0, NULL, texts[i].text));
    MsiSummaryInfoSetPropertyW(about, 12, VT_FILETIME, 0, &made, NULL);
    MsiSummaryInfoSetPropertyW(about, 14, VT_I4, 500, NULL, NULL); // 要 Windows Installer 5.0
    MsiSummaryInfoSetPropertyW(about, 15, VT_I4, 2, NULL, NULL);   // 文件压在 cab 里，有长名字
    MsiSummaryInfoSetPropertyW(about, 19, VT_I4, 2, NULL, NULL);
    check(L"MsiSummaryInfoPersist", MsiSummaryInfoPersist(about));
    MsiCloseHandle(about);
}

/// 做一个包。`version`：0 是大的那个，1 到 3 是小产品的三版
static void package(const wchar_t *root, const wchar_t *name, int version)
{
    wchar_t out[MAX_PATH], sql[4000];
    int numbers[40];
    sequence = components = 0;
    swprintf(out, MAX_PATH, L"%ls\\%ls", root, name);
    DeleteFileW(out);
    check(L"MsiOpenDatabase", MsiOpenDatabaseW(out, (LPCWSTR)MSIDBOPEN_CREATE, &db));
    // 库里的字用 UTF-8：拿一个只写代码页的表进来（文档「Setting the Code Page of a Database」）
    wchar_t page[MAX_PATH];
    swprintf(page, MAX_PATH, L"%ls\\codepage.idt", root);
    FILE *idt = _wfopen(page, L"wb");
    fputs("\r\n\r\n65001\t_ForceCodepage\r\n", idt);
    fclose(idt);
    check(L"代码页", MsiDatabaseImportW(db, root, L"codepage.idt"));
    DeleteFileW(page);
    for (int i = 0; i < (int)(sizeof tables / sizeof *tables); i++) {
        statement(&tables[i], sql, 0, numbers);
        execute(sql, 0);
    }
    for (int i = 0; version && i < 2; i++) {
        statement(&more[i], sql, 0, numbers);
        execute(sql, 0);
    }
    open_cabinet(root);
    if (version) steps(root, version);
    else {
        content(root);
        dialogs();
        sequences();
    }
    check(L"FCIFlushCabinet", !FCIFlushCabinet(cabinet, FALSE, next_cabinet, status));
    FCIDestroy(cabinet);
    // cab 放进库里（文档「_Streams Table」）
    MSIHANDLE record = MsiCreateRecord(2);
    wchar_t cab[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, cab_path, -1, cab, MAX_PATH);
    MsiRecordSetStringW(record, 1, L"data.cab");
    check(L"cab 读进来", MsiRecordSetStreamW(record, 2, cab));
    execute(L"INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)", record);
    MsiCloseHandle(record);
    summary(3 + version);
    check(L"MsiDatabaseCommit", MsiDatabaseCommit(db));
    MsiCloseHandle(db);
    DeleteFileW(cab);
}

int main(int argc, char **argv)
{
    wchar_t root[MAX_PATH], step[MAX_PATH];
    if (argc != 2 || strncmp(argv[1], "at:", 3)) return 2;
    MultiByteToWideChar(CP_ACP, 0, argv[1] + 3, -1, root, MAX_PATH);
    package(root, L"demo.msi", 0);
    printf("%d 个文件，%d 个部件\n", sequence, components);
    swprintf(step, MAX_PATH, L"%ls\\step64.dll", root);
    if (GetFileAttributesW(step) == INVALID_FILE_ATTRIBUTES) return 0;
    package(root, L"steps-1.msi", 1);
    package(root, L"steps-2.msi", 2);
    package(root, L"steps-3.msi", 3);
    return 0;
}
