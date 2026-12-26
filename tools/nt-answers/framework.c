/* SPDX-License-Identifier: MIT
 * 往 C:\Windows\Microsoft.NET 里装东西：建文件、建子文件夹、改 machine.config 都行，系统自己的 dll、exe 改不了、删不掉、盖不掉。
 * 平常的安装包没有打开 SeRestorePrivilege；真机上跑题的那个打开着（DeleteFile 带着「当备份开」，有它就删得掉），先都关掉再问。
 * 每行一个答案：Framework/<哪个文件夹>/<做什么>\t<错误号，0 是成了>。做完都收拾掉。库：-ladvapi32 */
#include <windows.h>
#include <stdio.h>

static const char *const folders[] = {"Framework\\v4.0.30319", "Framework64\\v4.0.30319", "Framework\\v2.0.50727", "Framework64\\v2.0.50727"};
static char path[2][MAX_PATH], temp[MAX_PATH];

static const char *in(int which, const char *folder, const char *name)
{
    sprintf(path[which], "C:\\Windows\\Microsoft.NET\\%s\\%s", folder, name);
    return path[which];
}

static void say(const char *folder, const char *what, BOOL done)
{
    DWORD error = done ? 0 : GetLastError();
    printf("Framework/%s/%s\t%lu\n", folder, what, error);
}

static BOOL put(const char *name)
{
    DWORD n;
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    WriteFile(h, "abc", 3, &n, NULL);
    CloseHandle(h);
    return TRUE;
}

static BOOL opens(const char *name, DWORD access)
{
    HANDLE h = CreateFileA(name, access, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    CloseHandle(h);
    return TRUE;
}

/* 系统自己的一个 */
static void theirs(const char *folder, const char *name)
{
    static const struct { const char *what; DWORD access; } ways[] = {
        {"read", GENERIC_READ}, {"write", GENERIC_WRITE}, {"append", FILE_APPEND_DATA}, {"to_delete", DELETE}, {"write_attributes", FILE_WRITE_ATTRIBUTES}};
    char what[80];
    int i;
    for (i = 0; i < 5; i++) { sprintf(what, "%s_%s", name, ways[i].what); say(folder, what, opens(in(0, folder, name), ways[i].access)); }
    sprintf(what, "%s_delete", name);
    say(folder, what, DeleteFileA(in(0, folder, name)));
    sprintf(what, "%s_rename", name);
    say(folder, what, MoveFileA(in(0, folder, name), in(1, folder, "kea-old.bak")));
    sprintf(what, "%s_copy_over", name);
    put(temp);
    say(folder, what, CopyFileA(temp, in(0, folder, name), FALSE));
    sprintf(what, "%s_move_over", name);
    say(folder, what, MoveFileExA(temp, in(0, folder, name), MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED));
    sprintf(what, "%s_still_there", name);
    say(folder, what, GetFileAttributesA(in(0, folder, name)) != INVALID_FILE_ATTRIBUTES);
}

int main(void)
{
    HANDLE token;
    int i;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &token);
    AdjustTokenPrivileges(token, TRUE, NULL, 0, NULL, NULL);
    GetTempPathA(MAX_PATH, temp);
    strcat(temp, "kea-new.dll");
    for (i = 0; i < 4; i++) {
        const char *f = folders[i];
        say(f, "there", GetFileAttributesA(in(0, f, ".")) != INVALID_FILE_ATTRIBUTES);
        put(temp);
        say(f, "copy_in", CopyFileA(temp, in(0, f, "kea-one.dll"), FALSE));
        say(f, "move_in", MoveFileA(temp, in(0, f, "kea-two.dll")));
        say(f, "write_again", opens(in(0, f, "kea-one.dll"), GENERIC_WRITE));
        say(f, "folder", CreateDirectoryA(in(0, f, "kea-folder"), NULL));
        say(f, "in_the_folder", put(in(0, f, "kea-folder\\three.targets")));
        say(f, "in_the_folder_away", DeleteFileA(in(0, f, "kea-folder\\three.targets")));
        say(f, "folder_away", RemoveDirectoryA(in(0, f, "kea-folder")));
        say(f, "one_away", DeleteFileA(in(0, f, "kea-one.dll")));
        say(f, "two_away", DeleteFileA(in(0, f, "kea-two.dll")));
    }
    for (i = 0; i < 2; i++) {
        const char *f = folders[i];
        say(f, "in_config", put(in(0, f, "Config\\kea.config")));
        say(f, "in_config_away", DeleteFileA(in(0, f, "Config\\kea.config")));
        say(f, "machine_config", opens(in(0, f, "Config\\machine.config"), GENERIC_READ | GENERIC_WRITE));
        theirs(f, "System.dll");
        theirs(f, "csc.exe");
    }
    DeleteFileA(temp);
    return 0;
}
