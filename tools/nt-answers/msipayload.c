// SPDX-License-Identifier: MIT
// 微软 Rollback Installation、MsiSetExternalUIW 和 M10 keep 第一段。
// 只在一次性环境中运行。等安装器写完，改动已覆盖和新建的两份文件，再取消或提交。
// 复用 M10 做包、压 CAB 的代码。真机只观察自己的文件，底座另查留底和延后操作。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main
#define main original_msi_probe
#define tables msi_tables
#define steps msi_steps
#define package msi_package
#include "../milestones/install/msi.c"
#undef package
#undef tables
#undef steps
#undef main

#define SOURCE ROOT L"\\包1"
#define EXISTING APP L"\\a.txt"
#define CREATED APP L"\\深\\d.txt"
#define ALIAS ROOT L"\\alias.txt"
static char body[32771];
static const char *phase;
static BOOL tried, ready, commit, busy, denied, readonly, unchanged;
static HANDLE held = INVALID_HANDLE_VALUE;

static BOOL matches(const wchar_t *path, const char *expected)
{
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    char bytes[sizeof body];
    DWORD n;
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = ReadFile(file, bytes, sizeof bytes, &n, NULL) && n == strlen(expected) && !memcmp(bytes, expected, n);
    CloseHandle(file);
    return ok;
}

// 微软 Media Table、File Table 和 FCICreate。压缩版删掉散件，防止测到后备路径。
static void prepare(BOOL compressed)
{
    MSIHANDLE edit;
    package(1, NULL, FALSE);
    put(SOURCE L"\\a.txt", body);
    put(SOURCE L"\\深\\d.txt", body);
    check(L"打开", MsiOpenDatabaseW(SOURCE L"\\keep.msi", (LPCWSTR)MSIDBOPEN_TRANSACT, &edit));
    run(edit, L"UPDATE `File` SET `FileSize` = %u WHERE `File` <> 'b.txt'", (unsigned)strlen(body));
    if (compressed) {
        static const wchar_t *const paths[] = {SOURCE L"\\a.txt", SOURCE L"\\b.txt", SOURCE L"\\深\\d.txt"};
        static char names[][6] = {"a.txt", "b.txt", "d.txt"};
        open_cabinet(ROOT);
        for (unsigned i = 0; i < ARRAYSIZE(paths); i++) {
            check(L"移出散件", !MoveFileW(paths[i], ROOT L"\\part"));
            check(L"压入", !FCIAddFile(cabinet, "C:\\Users\\Public\\nienie-keep\\part", names[i], FALSE,
                                        next_cabinet, status, open_info, tcompTYPE_MSZIP));
            check(L"删除散件", !DeleteFileW(ROOT L"\\part"));
        }
        check(L"压完", !FCIFlushCabinet(cabinet, FALSE, next_cabinet, status));
        check(L"关闭", !FCIDestroy(cabinet));
        check(L"放到包旁", !MoveFileW(ROOT L"\\data.cab", SOURCE L"\\data.cab"));
        run(edit, L"UPDATE `Media` SET `Cabinet` = 'data.cab'");
        run(edit, L"UPDATE `File` SET `Attributes` = 16384");
    }
    check(L"保存", MsiDatabaseCommit(edit));
    MsiCloseHandle(edit);
}

// Server 2025 basic_nomtime_then_write。保持文件号和修改时间，等长组只改最末一字节。
static BOOL modify(const wchar_t *path, BOOL empty)
{
    HANDLE file = CreateFileW(path, GENERIC_WRITE | FILE_READ_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
    FILETIME before;
    DWORD done;
    LARGE_INTEGER pos;
    pos.QuadPart = (LONGLONG)strlen(body) - 1;
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = GetFileTime(file, NULL, NULL, &before) &&
              (empty ? SetEndOfFile(file) : SetFilePointerEx(file, pos, NULL, FILE_BEGIN) &&
               WriteFile(file, "!", 1, &done, NULL) && done == 1) && SetFileTime(file, NULL, NULL, &before);
    CloseHandle(file);
    WIN32_FILE_ATTRIBUTE_DATA info;
    if (!ok || !GetFileAttributesExW(path, GetFileExInfoStandard, &info)) return FALSE;
    return !CompareFileTime(&before, &info.ftLastWriteTime);
}

static INT WINAPI interfere(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!tried && ini_says(APP, L"package 1")) {
        tried = TRUE;
        ready = matches(EXISTING, body) && matches(CREATED, body) && CreateHardLinkW(ALIAS, EXISTING, NULL);
        // 真机 two-files/posix 的 ren_3_open3、ren_43_readonly，另查另一名的属性。
        if (ready && readonly) ready = SetFileAttributesW(ALIAS, FILE_ATTRIBUTE_READONLY);
        if (ready && busy) {
            held = CreateFileW(ALIAS, denied ? GENERIC_READ : GENERIC_WRITE,
                               denied ? FILE_SHARE_READ | FILE_SHARE_WRITE : 7, NULL, OPEN_EXISTING, 0, NULL);
            ready = held != INVALID_HANDLE_VALUE;
        } else if (ready && !unchanged) {
            BOOL empty = !strcmp(phase, "empty");
            ready = modify(ALIAS, empty) && modify(CREATED, empty);
            if (empty) body[0] = 0;
            else body[strlen(body) - 1] = '!';
            ready = ready && matches(EXISTING, body) && matches(CREATED, body);
        }
    }
    return tried && !commit ? IDCANCEL : IDOK;
}

#ifdef KEAINIE_PAYLOAD_TEST
// 挪开的改稿都叫 .new。挪不开时留底还在，等重启。
static BOOL put_aside(const wchar_t *mask, int count, const char *expected)
{
    WIN32_FIND_DATAW item;
    wchar_t path[MAX_PATH];
    swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", mask);
    HANDLE search = FindFirstFileW(path, &item);
    if (search == INVALID_HANDLE_VALUE) return FALSE;
    int found = 0;
    do {
        swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName);
        found += matches(path, expected);
    } while (FindNextFileW(search, &item));
    FindClose(search);
    return found == count && kept(L"C:") == count;
}
#endif

int main(int argc, char **argv)
{
    if (argc != 4 || strcmp(argv[1], "--isolated")) return 2;
    BOOL compressed = !strcmp(argv[2], "cab");
    if (!compressed && strcmp(argv[2], "loose")) return 2;
    phase = argv[3];
    commit = !strcmp(phase, "commit");
    denied = !strcmp(phase, "denied");
    busy = denied || !strcmp(phase, "busy");
    readonly = !strcmp(phase, "readonly");
    unchanged = readonly || !strcmp(phase, "unchanged") || !strcmp(phase, "zero");
    if (!strcmp(phase, "tail")) memset(body, 'x', sizeof body - 1);
    else if (strcmp(phase, "zero")) {
        if (!unchanged && !commit && !busy && strcmp(phase, "empty") && strcmp(phase, "equal")) return 2;
        strcpy(body, "package 1");
    }
#ifdef KEAINIE_PAYLOAD_TEST
    if (!there(L"C:\\c052-isolated") || there(L"C:\\Config.Msi")) return 3;
#endif
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    prepare(compressed);
    if (!CreateDirectoryW(APP, NULL)) return 4;
    put(EXISTING, "user a");
    put(APP L"\\b.txt", "user b");
    MsiSetExternalUIW(interfere, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(SOURCE L"\\keep.msi", L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    if (held != INVALID_HANDLE_VALUE) CloseHandle(held);
    // 改过、占着的也还原。只有占着又不让挪的留到重启。
    BOOL existing = matches(EXISTING, commit || denied ? body : "user a");
    BOOL created = commit ? matches(CREATED, body) : !there(CREATED);
    BOOL other = matches(APP L"\\b.txt", commit ? "package 1" : "user b");
    BOOL alias = matches(ALIAS, body) && (!readonly || (GetFileAttributesW(ALIAS) & FILE_ATTRIBUTE_READONLY));
    printf("%s %s code=%u ready=%d existing=%d alias=%d created=%d other=%d\n",
           argv[2], phase, code, ready, existing, alias, created, other);
#ifdef KEAINIE_PAYLOAD_TEST
    DWORD size = 0;
    LSTATUS query = RegGetValueW(HKEY_LOCAL_MACHINE, L"System\\CurrentControlSet\\Control\\Session Manager",
                                 L"PendingFileRenameOperations", RRF_RT_REG_MULTI_SZ, NULL, NULL, &size);
    BOOL backup = commit || unchanged ? !kept(L"C:") : denied ? put_aside(L"*.rbf", 1, "user a") :
                  put_aside(L"*.new", busy ? 1 : 2, body);
    printf("backup=%d pending=%ld\n", backup, query);
    return !(code == (commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT) && ready && existing && created &&
             other && alias && backup && query == (denied ? ERROR_SUCCESS : ERROR_FILE_NOT_FOUND));
#else
    look(L"已有", EXISTING);
    look(L"另一名", ALIAS);
    look(L"新建", CREATED);
    return !ready;
#endif
}
