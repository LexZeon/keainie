// SPDX-License-Identifier: MIT
// 微软 Shortcut Table、CreateShortcuts Action、Rollback Installation、MsiSetExternalUIW。
// 只在一次性环境运行。沿用 M10 的包，快捷方式全在安装目录，只重读，不执行。
#define COBJMACROS
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main
#include <shobjidl.h>

#define MSI_PATH ROOT L"\\包1\\keep.msi"
#define OLD APP L"\\old.lnk"
#define NEW_LINK APP L"\\new.lnk"
#define OTHER_LINK ROOT L"\\alias.lnk"
static const char *phase;
static BOOL tried, ready, commit, unchanged, locked;
static HANDLE held = INVALID_HANDLE_VALUE;

static BOOL prepare(void)
{
    MSIHANDLE db;
    package(1, NULL, FALSE);
    if (MsiOpenDatabaseW(MSI_PATH, (LPCWSTR)MSIDBOPEN_TRANSACT, &db)) return FALSE;
    run(db, L"CREATE TABLE `Shortcut` (`Shortcut` CHAR(72) NOT NULL, `Directory_` CHAR(72) NOT NULL, "
            L"`Name` CHAR(128) NOT NULL LOCALIZABLE, `Component_` CHAR(72) NOT NULL, `Target` CHAR(72) NOT NULL, "
            L"`Arguments` CHAR(255), `Description` CHAR(255) LOCALIZABLE, `Hotkey` SHORT, `Icon_` CHAR(72), "
            L"`IconIndex` SHORT, `ShowCmd` SHORT, `WkDir` CHAR(72) PRIMARY KEY `Shortcut`)");
    run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Sequence`) VALUES ('CreateShortcuts', 4500)");
    const wchar_t *names[] = {L"old", L"new", L"control"};
    for (unsigned i = 0; i < ARRAYSIZE(names); i++)
        run(db, L"INSERT INTO `Shortcut` (`Shortcut`, `Directory_`, `Name`, `Component_`, `Target`, `Arguments`, `WkDir`) "
                L"VALUES ('%ls', 'INSTALLDIR', '%ls', 'A', '[#a.txt]', '--package', 'INSTALLDIR')", names[i], names[i]);
    BOOL ok = !MsiDatabaseCommit(db);
    MsiCloseHandle(db);
    return ok;
}

// [MS-SHLLINK] 2.1、2.4 和 M10 msi-silent。另查相对路径的标志和带长度的宽串。
static BOOL relative_path(const wchar_t *path)
{
    static const wchar_t relative[] = L".\\a.txt";
    BYTE bytes[16384];
    DWORD n;
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = ReadFile(file, bytes, sizeof bytes, &n, NULL);
    CloseHandle(file);
    if (!ok || n < 76 || (bytes[20] & 0x88) != 0x88) return FALSE;
    for (DWORD i = 76; i + sizeof relative <= n; ++i)
        if (bytes[i] == ARRAYSIZE(relative) - 1 && !bytes[i + 1] &&
            !memcmp(bytes + i + 2, relative, sizeof relative - 2)) return TRUE;
    return FALSE;
}

// 微软 IPersistFile::Load、IShellLinkW。查保存后重新打开的内容。
static BOOL link_says(const wchar_t *path, const wchar_t *args)
{
    IShellLinkW *link;
    IPersistFile *file;
    wchar_t got[64], target[MAX_PATH], dir[MAX_PATH];
    BOOL ok = FALSE;
    if (FAILED(CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&link)))
        return FALSE;
    if (SUCCEEDED(IShellLinkW_QueryInterface(link, &IID_IPersistFile, (void **)&file))) {
        ok = SUCCEEDED(IPersistFile_Load(file, path, STGM_READ)) &&
             SUCCEEDED(IShellLinkW_GetArguments(link, got, ARRAYSIZE(got))) && !wcscmp(got, args) &&
             SUCCEEDED(IShellLinkW_GetPath(link, target, ARRAYSIZE(target), NULL, SLGP_RAWPATH)) &&
             !wcsicmp(target, APP L"\\a.txt") &&
             SUCCEEDED(IShellLinkW_GetWorkingDirectory(link, dir, ARRAYSIZE(dir))) &&
             (!wcsicmp(dir, APP L"\\") || !wcsicmp(dir, APP));
        IPersistFile_Release(file);
    }
    IShellLinkW_Release(link);
    return ok;
}

// [MS-SHLLINK] StringData、真机 basic_nomtime_then_write。直接改一处宽字符串，文件号、长度和改动时间不变。
static BOOL modify(const wchar_t *path)
{
    HANDLE file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    static const wchar_t args[] = L"--package";
    const DWORD length = sizeof args - sizeof *args;
    BYTE bytes[16384];
    FILETIME time;
    DWORD n, done;
    BOOL ok = FALSE;
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    if (!strcmp(phase, "empty")) ok = SetEndOfFile(file);
    else if (GetFileTime(file, NULL, NULL, &time) && ReadFile(file, bytes, sizeof bytes, &n, NULL)) {
        for (DWORD i = 0; i + length <= n; ++i) {
            if (memcmp(bytes + i, args, length)) continue;
            ok = SetFilePointer(file, i, NULL, FILE_BEGIN) == i &&
                 WriteFile(file, L"--changed", length, &done, NULL) && done == length &&
                 SetFileTime(file, NULL, NULL, &time);
            break;
        }
    }
    CloseHandle(file);
    WIN32_FILE_ATTRIBUTE_DATA info;
    if (!ok || !GetFileAttributesExW(path, GetFileExInfoStandard, &info)) return FALSE;
    if (!strcmp(phase, "empty")) return !info.nFileSizeLow && !info.nFileSizeHigh;
    return !CompareFileTime(&time, &info.ftLastWriteTime) && link_says(path, L"--changed");
}

static BOOL original(const wchar_t *path)
{
    static const char expected[] = "original";
    char bytes[sizeof expected];
    DWORD count;
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = ReadFile(file, bytes, sizeof bytes, &count, NULL) &&
              count == sizeof expected - 1 && !memcmp(bytes, expected, count);
    CloseHandle(file);
    return ok;
}

#ifdef KEAINIE_LINK_TEST
// 微软 BY_HANDLE_FILE_INFORMATION。挪开的就是安装器写的那一份，另一名还指着它。
static BOOL same_file(const wchar_t *path, const wchar_t *other)
{
    BY_HANDLE_FILE_INFORMATION info[2] = {0};
    for (unsigned i = 0; i < 2; ++i) {
        HANDLE file = CreateFileW(i ? other : path, 0, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (file == INVALID_HANDLE_VALUE) return FALSE;
        GetFileInformationByHandle(file, &info[i]);
        CloseHandle(file);
    }
    return info[0].nFileIndexLow == info[1].nFileIndexLow && info[0].nFileIndexHigh == info[1].nFileIndexHigh &&
           info[0].dwVolumeSerialNumber == info[1].dwVolumeSerialNumber && info[0].nFileIndexLow;
}
#endif

static INT WINAPI interfere(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!tried && ini_says(APP, L"package 1")) {
        tried = TRUE;
        ready = link_says(NEW_LINK, L"--package") && link_says(APP L"\\control.lnk", L"--package");
#ifdef KEAINIE_LINK_TEST
        ready = ready && relative_path(NEW_LINK);
#else
        printf("before original=%d installed=%d new=%d relative=%d\n", original(OLD),
               link_says(OLD, L"--package"), link_says(NEW_LINK, L"--package"), relative_path(NEW_LINK));
#endif
        if (locked) ready = ready && original(OLD);
        else ready = ready && link_says(OLD, L"--package") && CreateHardLinkW(OTHER_LINK, OLD, NULL);
        if (ready && (!strcmp(phase, "busy") || !strcmp(phase, "reader"))) {
            held = CreateFileW(OTHER_LINK, unchanged ? GENERIC_READ : GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
            ready = held != INVALID_HANDLE_VALUE;
        } else if (ready && !strcmp(phase, "swap")) {
            ready = MoveFileW(OLD, ROOT L"\\moved") && CopyFileW(OTHER_LINK, OLD, TRUE) &&
                    MoveFileW(NEW_LINK, ROOT L"\\second") && CopyFileW(OTHER_LINK, NEW_LINK, TRUE);
        } else if (ready && !unchanged) ready = modify(OTHER_LINK) && modify(NEW_LINK);
    }
    return tried && !commit ? IDCANCEL : IDOK;
}

static BOOL changed(const wchar_t *path)
{
    if (!strcmp(phase, "empty")) {
        WIN32_FILE_ATTRIBUTE_DATA info;
        return GetFileAttributesExW(path, GetFileExInfoStandard, &info) && !info.nFileSizeLow && !info.nFileSizeHigh;
    }
    return link_says(path, unchanged || !strcmp(phase, "swap") || !strcmp(phase, "busy") ? L"--package" : L"--changed");
}

int main(int argc, char **argv)
{
    if (argc != 3 || strcmp(argv[1], "--isolated")) return 2;
    phase = argv[2];
    locked = !strcmp(phase, "locked");
    BOOL disabled = !strcmp(phase, "disabled");
    unchanged = locked || !strcmp(phase, "unchanged") || !strcmp(phase, "reader");
    commit = disabled || !strcmp(phase, "commit");
    BOOL busy = !strcmp(phase, "busy");
    if (!commit && !unchanged && !busy && strcmp(phase, "equal") && strcmp(phase, "empty") && strcmp(phase, "swap")) return 2;
#ifdef KEAINIE_LINK_TEST
    if (!there(L"C:\\c055-isolated") || there(L"C:\\Config.Msi")) return 3;
#endif
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;
    if (FAILED(CoInitialize(NULL))) return 4;
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    if (!prepare()) return 6;
    if (!CreateDirectoryW(APP, NULL)) return 5;
    put(OLD, "original");
    // 微软 CreateFileW。可以读写，不共享删除。无法移走时不应该截短原件。
    if (locked) {
        held = CreateFileW(OLD, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
        if (held == INVALID_HANDLE_VALUE) return 7;
    }
    MsiSetExternalUIW(interfere, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(MSI_PATH, disabled ? L"REBOOT=ReallySuppress DISABLEROLLBACK=1" : L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    if (held != INVALID_HANDLE_VALUE) CloseHandle(held);
    // 原处改过、占着的，挪开改稿后照样还原。换成另一份文件的不碰。
    BOOL swap = !strcmp(phase, "swap");
    BOOL existing = commit || swap ? changed(OLD) : original(OLD);
    BOOL created = commit || swap ? changed(NEW_LINK) : !there(NEW_LINK);
    BOOL alias = locked ? !there(OTHER_LINK) : changed(OTHER_LINK);
    BOOL control = commit ? link_says(APP L"\\control.lnk", L"--package") : !there(APP L"\\control.lnk");
    printf("%s code=%u ready=%d existing=%d created=%d alias=%d control=%d\n", phase, code, ready, existing, created, alias, control);
#ifndef KEAINIE_LINK_TEST
    printf("after installed=%d/%d edited=%d/%d\n", link_says(OLD, L"--package"), link_says(NEW_LINK, L"--package"),
           link_says(OLD, L"--changed"), link_says(NEW_LINK, L"--changed"));
#endif
    CoUninitialize();
#ifdef KEAINIE_LINK_TEST
    DWORD size = 0;
    LSTATUS query = RegGetValueW(HKEY_LOCAL_MACHINE, L"System\\CurrentControlSet\\Control\\Session Manager",
                                 L"PendingFileRenameOperations", RRF_RT_REG_MULTI_SZ, NULL, NULL, &size);
    BOOL backup = !kept(L"C:");
    if (!commit && !unchanged) {
        WIN32_FIND_DATAW item;
        wchar_t path[MAX_PATH];
        HANDLE find = FindFirstFileW(swap ? L"C:\\Config.Msi\\*.rbf" : L"C:\\Config.Msi\\*.new", &item);
        backup = FALSE;
        if (find != INVALID_HANDLE_VALUE) {
            do {
                swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName);
                if (swap ? original(path) : same_file(path, OTHER_LINK)) backup = TRUE;
            } while (FindNextFileW(find, &item));
            FindClose(find);
        }
        // 改过的新建稿也挪过去了。
        backup = backup && kept(L"C:") == (swap || busy ? 1 : 2);
    }
    printf("backup=%d pending=%ld\n", backup, query);
    return !(ready && existing && created && alias && control && backup && query == ERROR_FILE_NOT_FOUND &&
             code == (commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT));
#else
    printf("original=%d present=%d/%d relative=%d\n", original(OLD), there(OLD), there(NEW_LINK), relative_path(NEW_LINK));
    return !ready;
#endif
}
