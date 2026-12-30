// SPDX-License-Identifier: MIT
// 微软 Registry Table、Rollback Installation、MsiSetExternalUIW，M10 keep 第一、六段。
// 只在一次性空环境测。等包写好值或删完值以后再改，另留同键的值不动。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main

#define DEEP KEY L"\\Deep\\Deeper"
#define SUB KEY L"\\Empty\\Child"
#define OPTIONS L"REBOOT=ReallySuppress"
static const wchar_t package_text[] = L"package 1", visitor[] = L"visitor 2", original[] = L"old";
static const BYTE binary[] = {0, 0, 1, 0, 0xff}, package_binary[] = {0, 0, 1, 0, 0xfe};
static BOOL removing_values, edit_values, commit, reached, changed;

static BOOL store(const WCHAR *path, const WCHAR *name, DWORD type, const void *bytes, DWORD size)
{
    HKEY key;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, path, 0, NULL, 0, KEY_SET_VALUE | KEY_WOW64_64KEY, NULL, &key, NULL))
        return FALSE;
    LONG err = bytes ? RegSetValueExW(key, name, 0, type, bytes, size) : RegDeleteValueW(key, name);
    RegCloseKey(key);
    return !err;
}

// 微软 RegQueryValueExW。零字节的二进制值和没有值分开比，不展开字符串。
static BOOL matches(const WCHAR *path, const WCHAR *name, DWORD type, const void *bytes, DWORD size)
{
    HKEY key;
    BYTE buf[128];
    DWORD length = sizeof buf, actual;
    LONG err = RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_QUERY_VALUE | KEY_WOW64_64KEY, &key);
    if (!err) {
        err = RegQueryValueExW(key, name, NULL, &actual, buf, &length);
        RegCloseKey(key);
    }
    if (!bytes) return err == ERROR_FILE_NOT_FOUND;
    return !err && actual == type && length == size && !memcmp(buf, bytes, size);
}

static BOOL installed_value(const WCHAR *path, const WCHAR *name)
{
    return matches(path, name, REG_SZ, package_text, sizeof package_text);
}

#ifndef KEAINIE_REG_TEST
// 真机另印原始答案，区分旧值、包里的值、后改的值和没这把键。
static void show_bytes(const WCHAR *path, const WCHAR *name)
{
    HKEY key;
    BYTE bytes[128];
    DWORD size = sizeof bytes, type = 0;
    LONG opened = RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_QUERY_VALUE | KEY_WOW64_64KEY, &key);
    LONG status = opened;
    if (!opened) {
        status = RegQueryValueExW(key, name, NULL, &type, bytes, &size);
        RegCloseKey(key);
    }
    printf("%ls/%ls open=%ld query=%ld", path, name ? name : L"@", opened, status);
    if (!status) {
        printf(" type=%lu size=%lu ", type, size);
        for (DWORD i = 0; i < size; ++i) printf("%02x", bytes[i]);
    }
    puts("");
}
#endif

static BOOL ready(void)
{
    const WCHAR *names[] = {NULL, L"Mine", L"Fresh", L"Other", L"EmptyData", L"Delete"};
    for (unsigned i = 0; i < ARRAYSIZE(names); ++i) {
        if (removing_values ? !matches(KEY, names[i], 0, NULL, 0) : !installed_value(KEY, names[i])) return FALSE;
    }
    if (!removing_values)
        return installed_value(DEEP, L"Fresh") && matches(KEY, L"Bytes", REG_BINARY, package_binary, sizeof package_binary);
    return matches(DEEP, L"Fresh", 0, NULL, 0) && matches(KEY, L"Bytes", 0, NULL, 0) &&
           matches(SUB, L"Changed", 0, NULL, 0) && matches(SUB, L"Untouched", 0, NULL, 0);
}

static INT WINAPI edit(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!reached && (removing_values ? !there(APP L"\\b.txt") : ini_says(APP, package_text))) {
        reached = TRUE;
        if (!ready()) return IDCANCEL;
        changed = !edit_values ||
            (store(KEY, L"mINE", REG_SZ, visitor, sizeof visitor) &&
             store(KEY, L"Fresh", REG_BINARY, binary, 0) &&
             store(DEEP, L"Fresh", REG_BINARY, binary, sizeof binary) &&
             store(KEY, NULL, REG_EXPAND_SZ, package_text, sizeof package_text) &&
             store(KEY, L"Bytes", REG_BINARY, binary, sizeof binary) &&
             (removing_values ? store(SUB, L"Changed", REG_SZ, visitor, sizeof visitor) :
                                store(KEY, L"Delete", 0, NULL, 0)));
    }
    return reached && !commit ? IDCANCEL : IDOK;
}

int main(int argc, char **argv)
{
    if (argc != 3 || strcmp(argv[1], "--isolated")) return 2;
    removing_values = !strcmp(argv[2], "remove") || !strcmp(argv[2], "restore");
    commit = !strcmp(argv[2], "commit");
    edit_values = strcmp(argv[2], "clean") && strcmp(argv[2], "restore");
    if (!removing_values && !commit && edit_values && strcmp(argv[2], "edit")) return 2;
#ifdef KEAINIE_REG_TEST
    if (!there(L"C:\\c041-isolated")) return 3;
#endif
    HKEY key;
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN ||
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEY, 0, KEY_READ | KEY_WOW64_64KEY, &key) != ERROR_FILE_NOT_FOUND ||
        !CreateDirectoryW(ROOT, NULL)) return 3;
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    package(1, NULL, FALSE);
    MSIHANDLE db;
    const WCHAR *msi = ROOT L"\\包1\\keep.msi";
    if (MsiOpenDatabaseW(msi, (LPCWSTR)MSIDBOPEN_TRANSACT, &db)) return 4;
    const WCHAR *extra[] = { L"Delete", L"EmptyData", L"Other" };
    for (unsigned i = 0; i < ARRAYSIZE(extra); ++i)
        run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) "
                L"VALUES ('x%u', 2, '" KEY L"', '%ls', 'package 1', 'A')", i, extra[i]);
    // 微软 Registry Table，#x 后每两位写一个字节。
    run(db, L"INSERT INTO `Registry` (`Registry`, `Root`, `Key`, `Name`, `Value`, `Component_`) "
            L"VALUES ('xb', 2, '" KEY L"', 'Bytes', '#x00000100FE', 'A')");
    if (MsiDatabaseCommit(db)) return 5;
    MsiCloseHandle(db);
    if (!store(KEY, NULL, REG_SZ, original, sizeof original) ||
        !store(KEY, L"Mine", REG_SZ, original, sizeof original) ||
        !store(KEY, L"Delete", REG_SZ, original, sizeof original) ||
        !store(KEY, L"EmptyData", REG_BINARY, binary, 0) ||
        !store(KEY, L"Other", REG_BINARY, binary, sizeof binary)) return 6;
    // 包里的 * 项在卸载时删掉 Empty 整棵树。在同一子键里重写一个值，另一个让安装器还原。
    if (removing_values && (MsiInstallProductW(msi, OPTIONS) || !there(APP L"\\b.txt") ||
        !store(SUB, L"Changed", REG_SZ, original, sizeof original) ||
        !store(SUB, L"Untouched", REG_SZ, original, sizeof original))) return 7;
    MsiSetExternalUIW(edit, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = removing_values ? MsiConfigureProductExW(PRODUCT_1, 0, INSTALLSTATE_DEFAULT, L"REMOVE=ALL " OPTIONS) :
                                  MsiInstallProductW(msi, OPTIONS);
    MsiSetExternalUIW(NULL, 0, NULL);

    BOOL installed = removing_values || commit;
    BOOL mine = edit_values ? matches(KEY, L"Mine", REG_SZ, visitor, sizeof visitor) :
                installed ? installed_value(KEY, L"Mine") : matches(KEY, L"Mine", REG_SZ, original, sizeof original);
    BOOL fresh = edit_values ? matches(KEY, L"Fresh", REG_BINARY, binary, 0) :
                 installed ? installed_value(KEY, L"Fresh") : matches(KEY, L"Fresh", 0, NULL, 0);
    BOOL deep = edit_values ? matches(DEEP, L"Fresh", REG_BINARY, binary, sizeof binary) :
                installed ? installed_value(DEEP, L"Fresh") : matches(DEEP, L"Fresh", 0, NULL, 0);
    BOOL unnamed = edit_values ? matches(KEY, NULL, REG_EXPAND_SZ, package_text, sizeof package_text) :
                   installed ? installed_value(KEY, NULL) : matches(KEY, NULL, REG_SZ, original, sizeof original);
    BOOL deleted = removing_values ? installed_value(KEY, L"Delete") : edit_values ? matches(KEY, L"Delete", 0, NULL, 0) :
                   matches(KEY, L"Delete", REG_SZ, original, sizeof original);
    BOOL controls = installed ? installed_value(KEY, L"Other") && installed_value(KEY, L"EmptyData") :
                    matches(KEY, L"Other", REG_BINARY, binary, sizeof binary) && matches(KEY, L"EmptyData", REG_BINARY, binary, 0);
    BOOL bytes = edit_values ? matches(KEY, L"Bytes", REG_BINARY, binary, sizeof binary) :
                 installed ? matches(KEY, L"Bytes", REG_BINARY, package_binary, sizeof package_binary) :
                             matches(KEY, L"Bytes", 0, NULL, 0);
    BOOL tree = !removing_values || (matches(SUB, L"Untouched", REG_SZ, original, sizeof original) &&
                (edit_values ? matches(SUB, L"Changed", REG_SZ, visitor, sizeof visitor) :
                               matches(SUB, L"Changed", REG_SZ, original, sizeof original)));
    printf("%s code=%u reached=%d changed=%d mine=%d fresh=%d deep=%d type=%d deleted=%d controls=%d bytes=%d tree=%d\n",
           argv[2], code, reached, changed, mine, fresh, deep, unnamed, deleted, controls, bytes, tree);
#ifdef KEAINIE_REG_TEST
    return !(code == (commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT) && reached && changed && mine && fresh &&
             deep && unnamed && deleted && controls && bytes && tree);
#else
    show_bytes(KEY, L"Mine");
    show_bytes(KEY, L"Fresh");
    show_bytes(DEEP, L"Fresh");
    show_bytes(KEY, NULL);
    for (unsigned i = 0; i < ARRAYSIZE(extra); ++i) show_bytes(KEY, extra[i]);
    show_bytes(KEY, L"Bytes");
    if (removing_values) {
        show_bytes(SUB, L"Changed");
        show_bytes(SUB, L"Untouched");
    }
    return !(reached && changed);
#endif
}
