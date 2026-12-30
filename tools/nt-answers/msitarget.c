// SPDX-License-Identifier: MIT
// 微软 Rollback Installation、MsiSetExternalUIW、CreateHardLinkW 和 M10 keep 第一段。
// 只在一次性空环境中用自制包。看到新版再移走目标，分别换入只读硬链接、普通文件或留空。
// 真机只观察应用文件。底座另查自己留的旧稿和有没有安排下次启动覆盖。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main

static const wchar_t *const names[] = { APP L"\\a.txt", APP L"\\深\\d.txt", APP L"\\solo.ini", APP L"\\two.ini" };
static const wchar_t *const saved[] = { ROOT L"\\old-a", ROOT L"\\old-d", ROOT L"\\old-s", ROOT L"\\old-t" };
static const wchar_t visitor[] = ROOT L"\\visitor";
static const wchar_t incoming[] = APP L"\\in.txt", outgoing[] = APP L"\\out.txt";
static const wchar_t relocated[] = ROOT L"\\old-out";
static BOOL attempted, moved, missing, plain, commit;

static BOOL says(const wchar_t *path, const wchar_t *expected)
{
    wchar_t text[300];
    text_of(path, text);
    return !wcscmp(text, expected);
}

// 微软 MoveFile Table 和 MoveFiles Action。把用户原有的 in.txt 移到已有的 out.txt。
static BOOL add_move(void)
{
    MSIHANDLE db;
    if (MsiOpenDatabaseW(ROOT L"\\包1\\keep.msi", (LPCWSTR)MSIDBOPEN_TRANSACT, &db)) return FALSE;
    run(db, L"CREATE TABLE `MoveFile` (`FileKey` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, "
            L"`SourceName` CHAR(255), `DestName` CHAR(255), `SourceFolder` CHAR(72) NOT NULL, "
            L"`DestFolder` CHAR(72) NOT NULL, `Options` SHORT NOT NULL PRIMARY KEY `FileKey`)");
    run(db, L"INSERT INTO `MoveFile` (`FileKey`, `Component_`, `SourceName`, `DestName`, `SourceFolder`, `DestFolder`, `Options`) "
            L"VALUES ('swap', 'A', 'in.txt', 'out.txt', 'INSTALLDIR', 'INSTALLDIR', 1)");
    run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Sequence`) VALUES ('MoveFiles', 3800)");
    UINT result = MsiDatabaseCommit(db);
    MsiCloseHandle(db);
    return !result;
}

static INT WINAPI replace_targets(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!attempted && ini_says(APP, L"package 1")) {
        attempted = TRUE;
        unsigned i;
        for (i = 0; i < ARRAYSIZE(names); i++) {
            if (!MoveFileW(names[i], saved[i])) break;
            if (missing) continue;
            if (plain) put(names[i], "guest");
            else if (!CreateHardLinkW(names[i], visitor, NULL)) break;
        }
        moved = i == ARRAYSIZE(names) && !there(incoming) && says(outgoing, L"「in」");
        if (moved && plain) put(incoming, "guest");
        if (moved && !plain && !missing)
            moved = MoveFileW(outgoing, relocated) && CreateHardLinkW(outgoing, visitor, NULL);
    }
    return attempted && !commit ? IDCANCEL : IDOK;
}

#ifdef KEAINIE_TARGET_TEST
static BOOL retained(void)
{
    WIN32_FIND_DATAW item;
    HANDLE search = FindFirstFileW(L"C:\\Config.Msi\\*.rbf", &item);
    BOOL a = FALSE, ini = FALSE, out = FALSE;
    if (search == INVALID_HANDLE_VALUE) return FALSE;
    do {
        wchar_t path[MAX_PATH];
        if (swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName) < 0) break;
        if (says(path, L"「out」")) out = TRUE;
        if (says(path, L"「user a」")) a = TRUE;
        if (says(path, L"「[S]//K=user//」")) ini = TRUE;
    } while (FindNextFileW(search, &item));
    FindClose(search);
    return a && ini && out;
}
#endif

int main(int argc, char **argv)
{
    if (argc != 3 || strcmp(argv[1], "--isolated")) return 2;
    missing = !strcmp(argv[2], "missing");
    plain = !strcmp(argv[2], "plain");
    commit = !strcmp(argv[2], "commit");
    if (!missing && !plain && !commit && strcmp(argv[2], "links")) return 2;
#ifdef KEAINIE_TARGET_TEST
    if (!there(L"C:\\c035-isolated") || there(L"C:\\Config.Msi")) return 3;
#endif
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;
    package(1, NULL, FALSE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    if (!CreateDirectoryW(APP, NULL)) return 4;
    if (!add_move()) return 6;
    put(incoming, "in");
    put(outgoing, "out");
    put(names[0], "user a");
    put(names[2], "[S]\r\nK=user\r\n");
    put(APP L"\\b.txt", "user b");
    put(visitor, "guest");
    if (!SetFileAttributesW(visitor, FILE_ATTRIBUTE_READONLY)) return 5;
    MsiSetExternalUIW(replace_targets, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(ROOT L"\\包1\\keep.msi", L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    BOOL other = says(APP L"\\b.txt", commit ? L"「package 1」" : L"「user b」");
    BOOL guest = says(visitor, L"「guest」") && (GetFileAttributesW(visitor) & FILE_ATTRIBUTE_READONLY);
    BOOL originals = says(saved[0], L"「package 1」") && says(saved[1], L"「package 1」") &&
                     says(saved[2], L"「[S]//K=package 1//」") && says(saved[3], L"「[S]//K=package 1//」");
    BOOL move = missing ? says(incoming, L"「in」") && says(outgoing, L"「out」") :
                plain ? says(incoming, L"「guest」") && says(outgoing, L"「in」") :
                !there(incoming) && says(outgoing, L"「guest」") && says(relocated, L"「in」");
    unsigned mask = 0;
    for (unsigned i = 0; i < ARRAYSIZE(names); ++i) {
        BOOL ok = !missing ? says(names[i], L"「guest」") : i == 0 ? says(names[i], L"「user a」") :
                  i == 2 ? says(names[i], L"「[S]//K=user//」") : !there(names[i]);
        if (ok) mask |= 1u << i;
    }
    printf("%s code=%u moved=%d saved=%d targets=%x guest=%d other=%d move=%d\n", argv[2], code, moved, originals, mask, guest, other, move);
#ifdef KEAINIE_TARGET_TEST
    DWORD size = 0;
    LSTATUS query = RegGetValueW(HKEY_LOCAL_MACHINE, L"System\\CurrentControlSet\\Control\\Session Manager",
                                 L"PendingFileRenameOperations", RRF_RT_REG_MULTI_SZ, NULL, NULL, &size);
    BOOL backups = commit || missing ? !kept(L"C:") : kept(L"C:") == 3 && retained();
    printf("backups=%d pending=%ld\n", backups, query);
    return !(code == (commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT) && moved && originals && mask == 15 &&
             guest && other && move && backups && query == ERROR_FILE_NOT_FOUND);
#else
    for (unsigned i = 0; i < ARRAYSIZE(names); ++i) look(L"原处", names[i]);
    look(L"另一名", visitor);
    look(L"移前", incoming);
    look(L"移后", outgoing);
    return !moved;
#endif
}
