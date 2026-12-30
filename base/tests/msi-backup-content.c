// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 Rollback Installation、MsiSetExternalUIW 和 M10 keep 第一段。
// 只改底座自己建的留底。必须由 installs.sh 在标过记号的一次性 C 盘上跑。
#define main original_keep_probe
#include "../../tools/milestones/install/keep.c"
#undef main

static const wchar_t alias[] = ROOT L"\\alias-a";
static wchar_t slot_a[MAX_PATH], slot_ini[MAX_PATH];
static char data[32771] = "user a", ini[] = "[S]\r\nK=user\r\n";
static BOOL commit, attempted, ready, busy, truncate_file, unchanged;
static HANDLE writer = INVALID_HANDLE_VALUE;

static BOOL matches(const wchar_t *path, const char *expected)
{
    char buf[sizeof(data)];
    FILE *f = _wfopen(path, L"rb");
    if (!f) return FALSE;
    size_t size = fread(buf, 1, sizeof(buf), f);
    BOOL ok = !ferror(f) && feof(f) && size == strlen(expected) && !memcmp(buf, expected, size);
    fclose(f);
    return ok;
}

// 微软 SetFileTime。等长改稿后把修改时间设回去，不能靠时间戳辨别。
static BOOL edit(const wchar_t *path, char *bytes)
{
    FILETIME before, after;
    DWORD done, len = (DWORD)strlen(bytes);
    HANDLE file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    if (truncate_file) len = 0;
    else bytes[len - 1] = '!';
    bytes[len] = 0;
    BOOL ok = GetFileTime(file, NULL, NULL, &before) &&
              (!len || (WriteFile(file, bytes, len, &done, NULL) && done == len)) &&
              (!truncate_file || SetEndOfFile(file)) && SetFileTime(file, NULL, NULL, &before);
    CloseHandle(file);
    file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    ok = ok && GetFileTime(file, NULL, NULL, &after) && !CompareFileTime(&before, &after);
    CloseHandle(file);
    return ok && matches(path, bytes);
}

static BOOL change_backups(void)
{
    WIN32_FIND_DATAW item;
    HANDLE search = FindFirstFileW(L"C:\\Config.Msi\\*.rbf", &item);
    if (search == INVALID_HANDLE_VALUE) return FALSE;
    do {
        wchar_t path[MAX_PATH];
        if (swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName) < 0) break;
        if (matches(path, data)) wcscpy(slot_a, path);
        if (matches(path, ini)) wcscpy(slot_ini, path);
    } while (FindNextFileW(search, &item));
    FindClose(search);
    if (!slot_a[0] || !slot_ini[0]) return FALSE;
    if (unchanged) return TRUE;
    if (busy) {
        writer = CreateFileW(alias, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        return writer != INVALID_HANDLE_VALUE;
    }
    // a.txt 从旧名的硬链接改。配置是复制出来的，直接改留底。
    return edit(alias, data) && matches(slot_a, data) && edit(slot_ini, ini);
}

static INT WINAPI intervene(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!attempted && ini_says(APP, L"package 1")) {
        attempted = TRUE;
        ready = change_backups();
    }
    return attempted && !commit ? IDCANCEL : IDOK;
}

int main(int argc, char **argv)
{
    if (argc != 2 || !there(L"C:\\c046-isolated") || there(ROOT) || there(APP) || there(L"C:\\Config.Msi")) return 2;
    BOOL reading = !strcmp(argv[1], "reader");
    BOOL zero = !strcmp(argv[1], "zero");
    HANDLE reader = INVALID_HANDLE_VALUE;
    commit = reading || !strcmp(argv[1], "commit") || !strcmp(argv[1], "held-commit");
    busy = !strcmp(argv[1], "held") || !strcmp(argv[1], "held-commit");
    unchanged = reading || zero || !strcmp(argv[1], "unchanged");
    truncate_file = !strcmp(argv[1], "empty");
    if (!CreateDirectoryW(ROOT, NULL)) return 3;
    package(1, NULL, FALSE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    begin(L"留底后原地改写", TRUE);
    if (zero) {
        data[0] = 0;
        put(APP L"\\a.txt", data);
    } else if (!strcmp(argv[1], "tail")) {
        memset(data, 'a', sizeof(data) - 1);
        put(APP L"\\a.txt", data);
    }
    if (!CreateHardLinkW(alias, APP L"\\a.txt", NULL)) return 4;
    // M10 keep 第十七段。同卷、开着只读柄并共享读写删，提交后手里仍读得到旧稿。
    if (reading) {
        reader = CreateFileW(alias, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (reader == INVALID_HANDLE_VALUE) return 5;
    }
    MsiSetExternalUIW(intervene, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(ROOT L"\\包1\\keep.msi", L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    if (writer != INVALID_HANDLE_VALUE) CloseHandle(writer);
    BOOL held = TRUE;
    if (reading) {
        char buf[20];
        DWORD got;
        held = ReadFile(reader, buf, sizeof(buf), &got, NULL) && got == strlen(data) && !memcmp(buf, data, got);
        CloseHandle(reader);
    }
    BOOL conflict = !unchanged && !busy;
    BOOL slots = (unchanged ? !there(slot_a) : matches(slot_a, data)) &&
                 (conflict ? matches(slot_ini, ini) : !there(slot_ini)) && kept(L"C:") == (conflict ? 2 : busy);
    BOOL targets = matches(APP L"\\a.txt", unchanged && !commit ? data : "package 1") &&
                   ini_says(APP, commit || conflict ? L"package 1" : L"user");
    BOOL other = held && matches(APP L"\\b.txt", commit ? "package 1" : "user b") && matches(alias, data);
    DWORD size = 0;
    LSTATUS pending = RegGetValueW(HKEY_LOCAL_MACHINE, L"System\\CurrentControlSet\\Control\\Session Manager",
                                   L"PendingFileRenameOperations", RRF_RT_REG_MULTI_SZ, NULL, NULL, &size);
    printf("%s code=%u ready=%d slots=%d targets=%d other=%d pending=%ld\n",
           argv[1], code, ready, slots, targets, other, pending);
    UINT expected = reading ? ERROR_SUCCESS_REBOOT_REQUIRED : commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT;
    return !(code == expected && ready && slots && targets && other && pending == ERROR_FILE_NOT_FOUND);
}
