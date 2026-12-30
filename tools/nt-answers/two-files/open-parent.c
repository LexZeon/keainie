/* SPDX-License-Identifier: MIT
 * 据微软 CreateFileW、CreateHardLinkW、MoveFileExW、SetFileInformationByHandle 和
 * Server 2025 的 link_then_rename。拿到文件句柄，尝试移动父目录并换入同名硬链接，
 * 再按句柄改名或删除。只在独占新建的空目录下操作。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

static const WCHAR *const paths[] = {L"src\\doc", L"moved\\doc", L"other\\doc", L"next"};
#define ERROR_OF(call) ((call) ? 0UL : GetLastError())
#define SKIPPED 0xffffffffUL

static DWORD move_file(HANDLE file)
{
    union {
        FILE_RENAME_INFO info;
        BYTE bytes[sizeof(FILE_RENAME_INFO) + MAX_PATH * sizeof(WCHAR)];
    } to = {0};
    DWORD n = GetFullPathNameW(paths[3], MAX_PATH, to.info.FileName, NULL);
    if (!n || n >= MAX_PATH) return ERROR_BAD_PATHNAME;
    to.info.FileNameLength = n * sizeof(WCHAR);
    return ERROR_OF(SetFileInformationByHandle(file, FileRenameInfo, &to, sizeof(to)));
}

static BOOL write_one(HANDLE file)
{
    DWORD count = 0;
    return WriteFile(file, "X", 1, &count, NULL) && count == 1;
}

static char content(const WCHAR *path)
{
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) {
        DWORD e = GetLastError();
        return e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND ? '-' : '?';
    }
    DWORD count = 0;
    char ch;
    BOOL ok = ReadFile(file, &ch, 1, &count, NULL);
    return CloseHandle(file) && ok && count == 1 ? ch : '?';
}

static int run(int mode, int action, int change)
{
    if (!CreateDirectoryW(L"src", NULL) || !CreateDirectoryW(L"other", NULL)) return 2;
    if (mode != 2) {
        HANDLE seed = CreateFileW(paths[0], GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
        if (seed == INVALID_HANDLE_VALUE) return 3;
        BOOL ok = write_one(seed);
        if (!CloseHandle(seed) || !ok) return 4;
    }
    DWORD link = SKIPPED, shift = SKIPPED, swap = SKIPPED, op = SKIPPED;
    if (!mode) link = ERROR_OF(CreateHardLinkW(paths[2], paths[0], NULL));
    HANDLE file = CreateFileW(paths[0], DELETE | GENERIC_WRITE, 7, NULL, mode == 2 ? CREATE_NEW : OPEN_EXISTING,
                              action == 2 ? FILE_FLAG_DELETE_ON_CLOSE : 0, NULL);
    DWORD opened = file == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    if (!opened) {
        if (mode == 2 && !write_one(file)) { CloseHandle(file); return 5; }
        if (mode) link = ERROR_OF(CreateHardLinkW(paths[2], paths[0], NULL));
        if (change) {
            shift = ERROR_OF(MoveFileExW(L"src", L"moved", 0));
            if (!shift) swap = ERROR_OF(MoveFileExW(L"other", L"src", 0));
        }
        if (action == 0) op = move_file(file);
        if (action == 1) {
            FILE_DISPOSITION_INFO d = {TRUE};
            op = ERROR_OF(SetFileInformationByHandle(file, FileDispositionInfo, &d, sizeof(d)));
        }
        if (!CloseHandle(file)) return 6;
    }
    char left[5] = {0};
    for (int i = 0; i < 4; i++) left[i] = content(paths[i]);
    printf("OpenParent/%d%d%d open=%08lx link=%08lx shift=%08lx swap=%08lx op=%08lx left=%s\n",
           mode, action, change, opened, link, shift, swap, op, left);
    for (int i = 0; i < 4; i++)
        if (left[i] != '-' && !DeleteFileW(paths[i])) return 7;
    if ((!shift && !RemoveDirectoryW(L"moved")) || (swap && !RemoveDirectoryW(L"other")) ||
        ((shift || !swap) && !RemoveDirectoryW(L"src"))) return 8;
    return 0;
}

int main(void)
{
    if (!CreateDirectoryW(L"open-parent-test", NULL) || !SetCurrentDirectoryW(L"open-parent-test")) return 1;
    for (int mode = 0; mode < 3; mode++)
        for (int action = 0; action < 3; action++)
            for (int change = 0; change < 2; change++) {
                int error = run(mode, action, change);
                if (error) return error;
            }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"open-parent-test") ? 0 : 9;
}
