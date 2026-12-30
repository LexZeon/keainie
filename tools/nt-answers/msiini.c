// SPDX-License-Identifier: MIT
// 微软 Rollback Installation、IniFile Table、MsiSetExternalUIW，M10 keep 第一段。
// 只在一次性环境用自制包。安装器写好已有和新建的 ini 后，经原文件或另一硬链接改字。
// 底座另查旧稿与延后换件。真机只记结果，不预设并发写入的取舍。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main

static const wchar_t *const files[] = { APP L"\\solo.ini", APP L"\\two.ini" };
static const wchar_t alias[] = ROOT L"\\also.ini";
static BOOL commit, unchanged, truncate_file, between, attempted, edited;
static BOOL tail, busy, reader, second;
static HANDLE held = INVALID_HANDLE_VALUE;
static char old[8192] = "[S]\r\nK=user\r\n", changed[8192];
static const char installed[] = "[S]\r\nK=package 1\r\n";
static const char guest[] = "[S]\r\nK=visitor 2\r\n";

// keep 的 text_of 只为显示读前 199 字节。最后一个键可能在第二块。
static BOOL read_ini(const wchar_t *path, char *buf, size_t capacity, size_t *size)
{
    FILE *file = _wfopen(path, L"rb");
    if (!file) return FALSE;
    *size = fread(buf, 1, capacity, file);
    BOOL ok = !ferror(file) && *size < capacity;
    if (ok) buf[*size] = 0;
    fclose(file);
    return ok;
}

static BOOL matches(const wchar_t *path, const char *text)
{
    char buf[8192];
    size_t size;
    return read_ini(path, buf, sizeof(buf), &size) && size == strlen(text) && !memcmp(buf, text, size);
}

// 微软 SetFileTime。写完恢复原时间，长度不变也要看得出内容变了。
static BOOL edit(const wchar_t *path, const char *text)
{
    HANDLE file = CreateFileW(path, GENERIC_WRITE | FILE_READ_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
    FILETIME stamp, after;
    DWORD n;
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    DWORD len = (DWORD)strlen(text);
    BOOL ok = GetFileTime(file, NULL, NULL, &stamp) &&
              WriteFile(file, text, len, &n, NULL) && n == len &&
              SetEndOfFile(file) && SetFileTime(file, NULL, NULL, &stamp) &&
              GetFileTime(file, NULL, NULL, &after) && !CompareFileTime(&stamp, &after);
    CloseHandle(file);
    return ok && matches(path, text);
}

static INT WINAPI intervene(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)message;
    if (!attempted && ini_says(APP, L"package 1") && matches(files[1], installed)) {
        attempted = TRUE;
        if (busy || reader) {
            // 微软 CreateFileW。写者仍在，允许其他人读、写、删，测试撤销一方是否主动排除写者。
            // 另一组让读者只共享读，能核对却不能写回。
            held = CreateFileW(alias, reader ? GENERIC_READ : GENERIC_WRITE, reader ? FILE_SHARE_READ : 7,
                                 NULL, OPEN_EXISTING, 0, NULL);
            edited = held != INVALID_HANDLE_VALUE;
        } else {
            if (tail && !unchanged) {
                if (!matches(alias, changed)) return IDCANCEL;
                changed[strlen(changed)-3] = 'X';
            }
            edited = unchanged || (edit(alias, tail ? changed : truncate_file ? "" : guest) &&
                                   edit(files[1], truncate_file ? "" : guest));
        }
        if (between) return IDOK;
    }
    if (attempted && between && !second) {
        if ((type & 0xff000000) != INSTALLMESSAGE_ACTIONSTART) return IDOK;
        char buf[8192];
        size_t size;
        second = unchanged ? read_ini(files[0], buf, sizeof(buf), &size) && strstr(buf, "Extra=more\r\n")
                           : matches(files[0], guest);
    }
    return attempted && !commit ? IDCANCEL : IDOK;
}

// 微软 IniFile Table。第三行再写已有文件，检查连续写是否误把外来的修改当成安装器自己的。
static BOOL another_key(void)
{
    MSIHANDLE db;
    if (MsiOpenDatabaseW(ROOT L"\\包1\\keep.msi", (LPCWSTR)MSIDBOPEN_TRANSACT, &db)) return FALSE;
    run(db, L"INSERT INTO `IniFile` (`IniFile`, `FileName`, `DirProperty`, `Section`, `Key`, `Value`, `Action`, `Component_`) "
            L"VALUES ('i3', 'solo.ini', 'INSTALLDIR', 'S', 'Extra', 'more', 0, 'A')");
    UINT result = MsiDatabaseCommit(db);
    MsiCloseHandle(db);
    return !result;
}

int main(int argc, char **argv)
{
    if (argc != 3 || strcmp(argv[1], "--isolated")) return 2;
    commit = !strcmp(argv[2], "commit");
    unchanged = !strcmp(argv[2], "unchanged");
    truncate_file = !strcmp(argv[2], "empty");
    between = !strcmp(argv[2], "between") || unchanged;
    tail = !strcmp(argv[2], "tail") || unchanged;
    reader = !strcmp(argv[2], "reader");
    busy = !strcmp(argv[2], "busy");
    if (!commit && !truncate_file && !between && !tail && !busy && !reader && strcmp(argv[2], "equal")) return 2;
#ifdef KEAINIE_INI_TEST
    if (!there(L"C:\\c039-isolated") || there(L"C:\\Config.Msi")) return 3;
#endif
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;
    package(1, NULL, FALSE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    if (!CreateDirectoryW(APP, NULL) || (between && !another_key())) return 4;
    if (tail) {
        // 第一块完全一样，只改第二块末尾的一个字节。
        strcpy(changed, installed);
        for (int i = 0; i < 400; ++i) {
            strcat(old, "Other=value\r\n");
            strcat(changed, "Other=value\r\n");
        }
    }
    put(files[0], old);
    put(APP L"\\b.txt", "user b");
    if (!CreateHardLinkW(alias, files[0], NULL)) return 5;
    MsiSetExternalUIW(intervene, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(ROOT L"\\包1\\keep.msi", L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    if (held != INVALID_HANDLE_VALUE) CloseHandle(held);
    const char *expected = unchanged ? old : (busy || reader) ? installed : tail ? changed : truncate_file ? "" : guest;
    BOOL existing = matches(files[0], expected), link = matches(alias, expected);
    BOOL created = unchanged || busy || reader ? !there(files[1]) : matches(files[1], truncate_file ? "" : guest);
    BOOL other = matches(APP L"\\b.txt", commit ? "package 1" : "user b");
    if (between) printf("second=%d\n", second);
    printf("%s code=%u edited=%d existing=%d link=%d created=%d other=%d\n",
           argv[2], code, edited, existing, link, created, other);
#ifdef KEAINIE_INI_TEST
    DWORD size = 0;
    LSTATUS query = RegGetValueW(HKEY_LOCAL_MACHINE, L"System\\CurrentControlSet\\Control\\Session Manager",
                                 L"PendingFileRenameOperations", RRF_RT_REG_MULTI_SZ, NULL, NULL, &size);
    WIN32_FIND_DATAW item;
    HANDLE search = FindFirstFileW(L"C:\\Config.Msi\\*.rbf", &item);
    BOOL backup = commit || unchanged ? !kept(L"C:") : FALSE;
    if (search != INVALID_HANDLE_VALUE) {
        wchar_t path[MAX_PATH];
        if (swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName) >= 0)
            backup = !commit && !unchanged && kept(L"C:") == 1 && matches(path, old);
        FindClose(search);
    }
    printf("backup=%d pending=%ld\n", backup, query);
    return !((!between || second) && code == (commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT) && edited && existing && link &&
             created && other && backup && query == ERROR_FILE_NOT_FOUND);
#else
    look(L"已有", files[0]);
    look(L"另一名", alias);
    look(L"新建", files[1]);
    return !edited;
#endif
}
