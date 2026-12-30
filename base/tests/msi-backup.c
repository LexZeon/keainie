// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 Rollback Installation、MsiSetExternalUIW 和 M10 keep 第 1 段。
// 只在底座的一次性 C 盘上测我们自己的留底文件，不能用来改 Windows 安装器的文件。
#define main original_keep_probe
#include "../../tools/milestones/install/keep.c"
#undef main

static const wchar_t saved_a[] = ROOT L"\\saved-a", saved_ini[] = ROOT L"\\saved-ini";
static wchar_t slot_a[MAX_PATH], slot_ini[MAX_PATH];
static BOOL commit, attempted, moved, occupied;
static const wchar_t alias[] = ROOT L"\\other-b";

static BOOL replace_backup(const wchar_t *path, const wchar_t *saved, wchar_t *slot)
{
    if (!MoveFileW(path, saved)) return FALSE;
    wcscpy(slot, path);
    if (!occupied) return TRUE;
    // 换入别的文件的硬链接，同时检查两处内容和只读位，不能只看原名还在。
    return CreateHardLinkW(path, ROOT L"\\visitor", NULL);
}

static BOOL displace(void)
{
    WIN32_FIND_DATAW item;
    HANDLE search = FindFirstFileW(L"C:\\Config.Msi\\*.rbf", &item);
    if (search == INVALID_HANDLE_VALUE) return FALSE;
    do {
        wchar_t path[MAX_PATH], text[300];
        if (swprintf(path, MAX_PATH, L"C:\\Config.Msi\\%ls", item.cFileName) < 0) break;
        text_of(path, text);
        if (!wcscmp(text, L"「user a」") && !replace_backup(path, saved_a, slot_a)) break;
        if (!wcscmp(text, L"「[S]//K=user//」") && !replace_backup(path, saved_ini, slot_ini)) break;
    } while (FindNextFileW(search, &item));
    FindClose(search);
    return slot_a[0] && slot_ini[0];
}

static INT WINAPI swap_files(void *context, UINT type, LPCWSTR message)
{
    (void)context;
    (void)type;
    (void)message;
    if (!attempted && ini_says(APP, L"package 1")) {
        attempted = TRUE;
        moved = displace();
        // b 的留底没有被换走。提交前从另一个名字设只读，清理时这里只能少一个名字。
        if (commit && !SetFileAttributesW(alias, FILE_ATTRIBUTE_READONLY)) moved = FALSE;
    }
    return attempted && !commit ? IDCANCEL : IDOK;
}

static BOOL says(const wchar_t *path, const wchar_t *expected)
{
    wchar_t text[300];
    text_of(path, text);
    return !wcscmp(text, expected);
}

int main(int argc, char **argv)
{
    if (argc != 2 || !there(L"C:\\c032-isolated") || there(ROOT) || there(APP) || there(L"C:\\Config.Msi")) return 2;
    commit = !strcmp(argv[1], "commit");
    occupied = strcmp(argv[1], "missing") != 0;
    if (!CreateDirectoryW(ROOT, NULL)) return 3;
    package(1, NULL, FALSE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    begin(L"留底后换名", TRUE);
    if (!CreateHardLinkW(alias, APP L"\\b.txt", NULL)) return 5;
    put(ROOT L"\\visitor", "guest");
    if (!SetFileAttributesW(ROOT L"\\visitor", FILE_ATTRIBUTE_READONLY)) return 4;
    MsiSetExternalUIW(swap_files, INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA | INSTALLLOGMODE_PROGRESS, NULL);
    UINT code = MsiInstallProductW(ROOT L"\\包1\\keep.msi", L"REBOOT=ReallySuppress");
    MsiSetExternalUIW(NULL, 0, NULL);
    BOOL saved = says(saved_a, L"「user a」") && says(saved_ini, L"「[S]//K=user//」");
    BOOL slots = moved && (occupied ? says(slot_a, L"「guest」") && says(slot_ini, L"「guest」")
                                    : !there(slot_a) && !there(slot_ini));
    BOOL guest = says(ROOT L"\\visitor", L"「guest」") && (GetFileAttributesW(ROOT L"\\visitor") & FILE_ATTRIBUTE_READONLY);
    BOOL targets = says(APP L"\\a.txt", L"「package 1」") && ini_says(APP, L"package 1");
    BOOL other = says(APP L"\\b.txt", commit ? L"「package 1」" : L"「user b」");
    DWORD attrs = GetFileAttributesW(alias);
    BOOL linked = says(alias, L"「user b」") && attrs != INVALID_FILE_ATTRIBUTES && (!commit || (attrs & FILE_ATTRIBUTE_READONLY));
    // 第 1 段里 two.ini 也要原地恢复。核对没有因两份留底失效而漏掉其余几项。
    BOOL ini = commit ? (says(APP L"\\two.ini", L"「[S]//K=package 1//Other=user//」") ||
                         says(APP L"\\two.ini", L"「[S]//Other=user//K=package 1//」")) :
        (says(APP L"\\two.ini", L"「[S]//K=user//Other=user//」") || says(APP L"\\two.ini", L"「[S]//Other=user//K=user//」"));
    BOOL clean = kept(L"C:") == (occupied ? 2 : 0);
    printf("%s code=%u moved=%d saved=%d slots=%d guest=%d targets=%d other=%d linked=%d ini=%d clean=%d\n",
           argv[1], code, moved, saved, slots, guest, targets, other, linked, ini, clean);
    return !(code == (commit ? ERROR_SUCCESS : ERROR_INSTALL_USEREXIT) && saved && slots && guest && targets && other && linked && ini && clean);
}
