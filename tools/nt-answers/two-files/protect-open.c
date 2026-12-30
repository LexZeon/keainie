/* SPDX-License-Identifier: MIT
 * 微软 CreateFileW、SetFileAttributesW、File Attribute Constants。
 * 补问只读和关时删一起给，或句柄已经拿到才设只读。只用本次新建的目录。 */
#include <windows.h>
#include <stdio.h>

static const WCHAR dir[] = L"protect-open-test";
static const WCHAR doc[] = L"protect-open-test\\doc";

static DWORD inspect(void)
{
    WIN32_FILE_ATTRIBUTE_DATA info;
    if (!GetFileAttributesExW(doc, GetFileExInfoStandard, &info)) {
        DWORD err = GetLastError();
        printf(" err=%lu", err);
        return err;
    }
    printf(" attr=%lx len=%lu", info.dwFileAttributes, info.nFileSizeLow);
    return 0;
}

static int ask(int mode, DWORD disposition, int writing)
{
    DWORD count;
    if (mode) {
        HANDLE seed = CreateFileW(doc, GENERIC_WRITE, 7, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
        if (seed == INVALID_HANDLE_VALUE) return 0;
        BOOL ok = WriteFile(seed, "old", 3, &count, NULL);
        if (!CloseHandle(seed) || !ok || count != 3) return 0;
        if (mode == 1 && !SetFileAttributesW(doc, FILE_ATTRIBUTE_READONLY)) return 0;
    }
    DWORD access = DELETE | (writing ? GENERIC_WRITE : 0);
    DWORD flags = FILE_FLAG_DELETE_ON_CLOSE | (mode ? FILE_ATTRIBUTE_NORMAL : FILE_ATTRIBUTE_READONLY);
    SetLastError(0);
    HANDLE file = CreateFileW(doc, access, 7, NULL, disposition, flags, NULL);
    DWORD err = GetLastError();
    printf("Protect/%d_%lu_%d ok=%d last=%lu", mode, disposition, writing, file != INVALID_HANDLE_VALUE, err);
    if (file != INVALID_HANDLE_VALUE) {
        if (mode == 2) {
            BOOL ok = SetFileAttributesW(doc, FILE_ATTRIBUTE_READONLY);
            printf(" set=%lu", ok ? 0UL : GetLastError());
        }
        printf(" held");
        inspect();
        if (!CloseHandle(file)) return 0;
    }
    printf(" end");
    DWORD after = inspect();
    puts("");
    if (after) return after == ERROR_FILE_NOT_FOUND;
    return SetFileAttributesW(doc, FILE_ATTRIBUTE_NORMAL) && DeleteFileW(doc);
}

int main(void)
{
    if (!CreateDirectoryW(dir, NULL)) return 1;
    for (int mode = 0; mode < 3; ++mode)
        for (int writing = 0; writing < 2; ++writing)
            if (!ask(mode, mode ? OPEN_EXISTING : CREATE_NEW, writing) ||
                !ask(mode, CREATE_ALWAYS, writing) || !ask(mode, OPEN_ALWAYS, writing)) return 2;
    return RemoveDirectoryW(dir) ? 0 : 3;
}
