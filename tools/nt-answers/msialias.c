// SPDX-License-Identifier: MIT
// 微软 Rollback Installation、CreateHardLinkW、FILE_ID_INFO。复用 M10 的 x64 包。
// 只在一次性环境跑。只观察应用文件与自己建的硬链接，不接触安装器内部文件。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main

static const wchar_t original[] = APP L"\\b.txt", alias[] = ROOT L"\\alias.txt";
static BOOL marked, abort_install, edit;
static DWORD mark_error;

// 微软 CreateFileW、WriteFile、SetFileTime。只从自建的另一名改末字节，再设回修改时间。
static DWORD edit_last(void)
{
    FILETIME stamp;
    DWORD written = 0, error = ERROR_SUCCESS;
    HANDLE file = CreateFileW(alias, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return GetLastError();
    if (!GetFileTime(file, NULL, NULL, &stamp) ||
        SetFilePointer(file, -1, NULL, FILE_END) == INVALID_SET_FILE_POINTER ||
        !WriteFile(file, "!", 1, &written, NULL) || !SetFileTime(file, NULL, NULL, &stamp))
        error = GetLastError();
    else if (!written) error = ERROR_WRITE_FAULT;
    CloseHandle(file);
    return error;
}

static INT WINAPI mark_alias(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!marked && ini_says(APP, L"package 1")) {
        marked = TRUE;
        if (edit) mark_error = edit_last();
        else if (!SetFileAttributesW(alias, FILE_ATTRIBUTE_READONLY)) mark_error = GetLastError();
    }
    return marked && abort_install ? IDCANCEL : IDOK;
}

static BOOL identity(const wchar_t *path, FILE_ID_INFO *id)
{
    HANDLE file = CreateFileW(path, FILE_READ_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = GetFileInformationByHandleEx(file, FileIdInfo, id, sizeof(*id));
    CloseHandle(file);
    return ok;
}

int main(int argc, char **argv)
{
    if (argc != 3 || strcmp(argv[1], "--isolated")) return 2;
    edit = !strncmp(argv[2], "edit-", 5);
    const char *mode = argv[2] + (edit ? 5 : 0);
    if (strcmp(mode, "commit") && strcmp(mode, "cancel")) return 2;
    abort_install = !strcmp(mode, "cancel");
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;

    package(1, NULL, FALSE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    if (!CreateDirectoryW(APP, NULL)) return 4;
    put(original, "user b");
    if (!CreateHardLinkW(alias, original, NULL)) return 5;
    FILE_ID_INFO before, after, other;
    if (!identity(alias, &before)) return 6;
    MsiSetExternalUIW(mark_alias, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(ROOT L"\\包1\\keep.msi", L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    BOOL a = identity(original, &after), b = identity(alias, &other);
    printf("%s code=%u marked=%d error=%lu original=%d alias=%d\n", argv[2], code, marked, mark_error,
           a ? !memcmp(&before, &after, sizeof(before)) : -1, b ? !memcmp(&before, &other, sizeof(before)) : -1);
    look(L"原名", original);
    look(L"另一名", alias);
    SetFileAttributesW(alias, FILE_ATTRIBUTE_NORMAL);
    if (MsiQueryProductStateW(PRODUCT_1) > 0) uninstall(L"卸", 1, L"REBOOT=ReallySuppress", NEVER);
    remove_tree(APP);
    remove_tree(ROOT);
    return 0;
}
