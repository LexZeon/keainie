// SPDX-License-Identifier: MIT
// 微软 Environment Table、WriteEnvironmentStrings、RemoveEnvironmentStrings、Rollback Installation。
// 只在一次性环境中运行。复用 M10 的 x64 测试包，变量名只用自己的前缀，读登记原文，不展开 %TEMP%。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main

#define MACHINE L"SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment"
#define PREFIX L"KeainieEnvTest_"
#define OPTIONS L"REBOOT=ReallySuppress"

static const struct variable {
    const wchar_t *id, *flags, *value, *before;
    DWORD type;
} vars[] = {
    { L"Keep", L"+", L"package", L"user", REG_SZ },
    { L"New", L"+-", L"package", NULL, REG_SZ },
    { L"Match", L"!", L"old", L"old", REG_SZ },
    { L"Other", L"!", L"old", L"new", REG_SZ },
    { L"Absent", L"!", L"old", NULL, REG_SZ },
    { L"Clear", L"!", NULL, L"old", REG_SZ },
    { L"List", L"=-", L"[~];bin", L"%TEMP%;binary", REG_EXPAND_SZ },
    { L"Head", L"=-", L"bin;[~]", L"binary;lib", REG_SZ },
    { L"First", L"=-", L"bin;[~]", NULL, REG_SZ },
    { L"Middle", L"=-", L"[~];bin", L"lib", REG_SZ },
    { L"Full", L"=-", L"one;two", NULL, REG_SZ },
    { L"Changed", L"=-", L"bin", NULL, REG_SZ },
    { L"Machine", L"=-*", L"[INSTALLDIR]", NULL, REG_SZ },
    { L"Stay", L"=*", L"package", L"old", REG_SZ },
    { L"Default", L"", L"package", NULL, REG_SZ },
};

static HKEY env[2];

static HKEY variable_key(const struct variable *v, wchar_t *name)
{
    swprintf(name, 80, PREFIX L"%ls", v->id);
    return env[wcschr(v->flags, '*') != NULL];
}

static void set_variable(const struct variable *v, const wchar_t *text)
{
    wchar_t name[80];
    HKEY key = variable_key(v, name);
    if (RegSetValueExW(key, name, 0, v->type, (const BYTE *)text, (wcslen(text) + 1) * sizeof(wchar_t))) exit(4);
}

static void show(const wchar_t *stage)
{
    for (size_t i = 0; i < ARRAYSIZE(vars); i++) {
        wchar_t name[80], text[512] = {0};
        HKEY key = variable_key(&vars[i], name);
        DWORD size = sizeof text - sizeof(wchar_t), type = 0;
        LONG r = RegQueryValueExW(key, name, NULL, &type, (BYTE *)text, &size);
        if (r == ERROR_FILE_NOT_FOUND) line(L"%ls %ls -", stage, vars[i].id);
        else if (r || size != (wcslen(text) + 1) * sizeof(wchar_t)) line(L"%ls %ls error=%ld bytes=%lu", stage, vars[i].id, r, size);
        else line(L"%ls %ls %lu [%ls]", stage, vars[i].id, type, text);
    }
}

static void make_environment(void)
{
    MSIHANDLE db;
    package(1, NULL, FALSE);
    if (MsiOpenDatabaseW(ROOT L"\\包1\\keep.msi", (LPCWSTR)MSIDBOPEN_TRANSACT, &db)) exit(5);
    run(db, L"CREATE TABLE `Environment` (`Environment` CHAR(72) NOT NULL, `Name` CHAR(255) NOT NULL LOCALIZABLE, "
            L"`Value` CHAR(255) LOCALIZABLE, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Environment`)");
    run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Sequence`) VALUES ('RemoveEnvironmentStrings', 3300)");
    run(db, L"INSERT INTO `InstallExecuteSequence` (`Action`, `Sequence`) VALUES ('WriteEnvironmentStrings', 5150)");
    for (size_t i = 0; i < ARRAYSIZE(vars); i++) {
        const struct variable *v = &vars[i];
        run(db, L"INSERT INTO `Environment` (`Environment`, `Name`, `Component_`) VALUES ('%ls', '%ls" PREFIX L"%ls', 'A')",
            v->id, v->flags, v->id);
        if (v->value) run(db, L"UPDATE `Environment` SET `Value` = '%ls' WHERE `Environment` = '%ls'", v->value, v->id);
    }
    if (MsiDatabaseCommit(db)) exit(6);
    MsiCloseHandle(db);
}

// 微软 MsiSetExternalUIW。确认删了旧值、添了新值、改了列表才取消，不靠表的遍历次序。
static INT WINAPI cancel_install(void *context, UINT type, LPCWSTR message)
{
    wchar_t text[80];
    DWORD size = sizeof text;
    (void)context;
    (void)message;
    if (!cancelled && ((type >> 24) == (INSTALLMESSAGE_ACTIONDATA >> 24) ||
                       (type >> 24) == (INSTALLMESSAGE_PROGRESS >> 24)) &&
        RegQueryValueExW(env[0], PREFIX L"Match", NULL, NULL, NULL, NULL) == ERROR_FILE_NOT_FOUND &&
        !RegQueryValueExW(env[1], PREFIX L"Machine", NULL, NULL, NULL, NULL) &&
        !RegQueryValueExW(env[0], PREFIX L"List", NULL, NULL, (BYTE *)text, &size) &&
        size == sizeof L"%TEMP%;binary;bin" && !memcmp(text, L"%TEMP%;binary;bin", size)) cancelled = 1;
    return cancelled ? IDCANCEL : IDOK;
}

int main(int argc, char **argv)
{
    if (argc != 3 || strcmp(argv[1], "--isolated")) return 2;
    BOOL abort_install = !strcmp(argv[2], "abort");
    if (!abort_install && strcmp(argv[2], "cycle") && strcmp(argv[2], "cancel")) return 2;
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN ||
        RegOpenKeyExW(HKEY_CURRENT_USER, L"Environment", 0, KEY_QUERY_VALUE | KEY_SET_VALUE, &env[0]) ||
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, MACHINE, 0, KEY_QUERY_VALUE | KEY_SET_VALUE, &env[1])) return 3;
    for (size_t i = 0; i < ARRAYSIZE(vars); i++) {
        wchar_t name[80];
        HKEY key = variable_key(&vars[i], name);
        if (RegQueryValueExW(key, name, NULL, NULL, NULL, NULL) != ERROR_FILE_NOT_FOUND) return 3;
    }
    if (!CreateDirectoryW(ROOT, NULL)) return 3;
    make_environment();
    for (size_t i = 0; i < ARRAYSIZE(vars); i++)
        if (vars[i].before) set_variable(&vars[i], vars[i].before);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    if (abort_install) {
        MsiSetExternalUIW(cancel_install, INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
        UINT code = MsiInstallProductW(ROOT L"\\包1\\keep.msi", OPTIONS);
        line(L"半途装：答 %u，取消 %d", code, cancelled);
        show(L"aborted");
        goto done;
    }
    MsiSetExternalUIW(handler, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    install(L"装", 1, OPTIONS, NEVER);
    show(L"installed");
    if (!strcmp(argv[2], "cycle")) {
        install(L"修", 1, L"REINSTALL=ALL REINSTALLMODE=omus " OPTIONS, NEVER);
        show(L"repaired");
        for (size_t i = 0; i < ARRAYSIZE(vars); i++) {
            if (!wcscmp(vars[i].id, L"Changed")) set_variable(&vars[i], L"lib;bin;tools");
            if (!wcscmp(vars[i].id, L"Middle")) set_variable(&vars[i], L"lib;bin;tools");
        }
    } else {
        // RemoveEnvironmentStrings 在 RemoveFiles 之前，看到 b.txt 没了才取消。
        uninstall(L"半途卸", 1, OPTIONS, REMOVED);
        show(L"cancelled");
    }
    uninstall(L"卸", 1, OPTIONS, NEVER);
    show(L"removed");
done:
    for (size_t i = 0; i < ARRAYSIZE(vars); i++) {
        wchar_t name[80];
        HKEY key = variable_key(&vars[i], name);
        RegDeleteValueW(key, name);
    }
    RegCloseKey(env[0]);
    RegCloseKey(env[1]);
    remove_tree(ROOT);
    return 0;
}
