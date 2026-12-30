// SPDX-License-Identifier: MIT
// 盘写满时，CopyFileExW、MoveFileExW、WritePrivateProfileStringW 答什么、目标那边剩下什么。
//   fulldisk           真 Windows：自己用 diskpart 做一个 40 MB 的虚拟盘，问完卸掉、删掉
//   fulldisk <文件夹>  已经有一个小盘，直接在这个文件夹里问（底座：小磁盘映像）
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <stdio.h>
#include <string.h>

static wchar_t disk[MAX_PATH] = L"R:\\", image[MAX_PATH], source[MAX_PATH];

static void part(const char *orders)
{
    wchar_t script[MAX_PATH], line[MAX_PATH + 40];
    STARTUPINFOW start = {.cb = sizeof start, .dwFlags = STARTF_USESTDHANDLES};
    PROCESS_INFORMATION made;
    char text[2000], name[MAX_PATH];
    DWORD done;
    GetTempPathW(MAX_PATH, script);
    wcscat(script, L"nn-part.txt");
    WideCharToMultiByte(CP_ACP, 0, image, -1, name, sizeof name, NULL, NULL);
    sprintf(text, orders, name);
    HANDLE file = CreateFileW(script, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, text, (DWORD)strlen(text), &done, NULL);
    CloseHandle(file);
    swprintf(line, ARRAYSIZE(line), L"diskpart.exe /s \"%ls\"", script);
    if (CreateProcessW(NULL, line, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &start, &made)) {
        WaitForSingleObject(made.hProcess, 60000);
        CloseHandle(made.hProcess);
        CloseHandle(made.hThread);
    }
    DeleteFileW(script);
}

static const wchar_t *on(const wchar_t *name)
{
    static wchar_t path[4][MAX_PATH];
    static int turn;
    wchar_t *to = path[turn++ % 4];
    swprintf(to, MAX_PATH, L"%ls%ls", disk, name);
    return to;
}

static BOOL put(const wchar_t *path, char fill, DWORD size)
{
    static char block[65536];
    DWORD done, now;
    BOOL ok = TRUE;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    memset(block, fill, sizeof block);
    for (; ok && size; size -= now) {
        now = min(size, sizeof block);
        ok = WriteFile(file, block, now, &done, NULL) && done == now;
    }
    CloseHandle(file);
    return ok;
}

// 没有、原来那一千个 o、别的
static const char *state(const wchar_t *path)
{
    char text[1001] = "";
    DWORD done = 0;
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return "none";
    DWORD size = GetFileSize(file, NULL);
    ReadFile(file, text, 1000, &done, NULL);
    CloseHandle(file);
    return size == 1000 && text[0] == 'o' && text[999] == 'o' ? "old" : !size ? "empty" : size == 30000000 ? "whole size" : "part";
}

// 只留六兆：三千万字节的写不下
static void fill(void)
{
    ULARGE_INTEGER room;
    int n = 0;
    wchar_t name[20];
    while (GetDiskFreeSpaceExW(disk, &room, NULL, NULL) && room.QuadPart > (6 << 20) && n < 2000) {
        swprintf(name, 20, L"fill%d", n++);
        if (!put(on(name), 'f', 1 << 20)) break;
    }
}
static void full(void)
{
    wchar_t name[20];
    int n = 0;
    fill();
    for (DWORD size = 1 << 20; size >= 512; size /= 2)
        while (n < 3000) {
            swprintf(name, 20, L"more%d", n++);
            if (!put(on(name), 'f', size)) break;
        }
}
static void clear(void)
{
    WIN32_FIND_DATAW item;
    HANDLE search = FindFirstFileW(on(L"*"), &item);
    if (search == INVALID_HANDLE_VALUE) return;
    do DeleteFileW(on(item.cFileName)); while (FindNextFileW(search, &item));
    FindClose(search);
}

int main(int argc, char **argv)
{
    BOOL own = argc < 2 || !strcmp(argv[1], "run"), ok;
    char text[3000];
    DWORD error, done;

    GetTempPathW(MAX_PATH, image);
    wcscpy(source, image);
    wcscat(image, L"nn-small.vhd");
    wcscat(source, L"nn-source.bin");
    if (own) part("create vdisk file=\"%s\" maximum=40 type=fixed\r\nattach vdisk\r\ncreate partition primary\r\nformat fs=ntfs quick\r\nassign letter=R\r\n");
    else {
        MultiByteToWideChar(CP_ACP, 0, argv[1], -1, disk, MAX_PATH - 1);
        wcscat(disk, L"\\");
    }
    printf("disk ready=%d\n", GetFileAttributesW(disk) != INVALID_FILE_ATTRIBUTES);
    for (int old = 0; old < 2; old++)
        for (int move = 0; move < 2; move++) {
            clear();
            put(source, 's', 30000000);
            if (old) put(on(L"there"), 'o', 1000);
            fill();
            SetLastError(0);
            ok = move ? MoveFileExW(source, on(L"there"), MOVEFILE_COPY_ALLOWED | MOVEFILE_REPLACE_EXISTING)
                      : CopyFileExW(source, on(L"there"), NULL, NULL, NULL, 0);
            error = GetLastError();
            printf("%s %s: %d error=%lu", move ? "move" : "copy", old ? "over old" : "new", ok, ok ? 0 : error);
            printf(" source=%s there=%s\n", state(source), state(on(L"there")));
            fflush(stdout);
        }
    // 存一个键要多占地方，盘已经满了
    clear();
    strcpy(text, "[S]\r\n");
    while (strlen(text) < 2000) strcat(text, "keep=this line stays here\r\n");
    HANDLE file = CreateFileW(on(L"set.ini"), GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, text, (DWORD)strlen(text), &done, NULL);
    CloseHandle(file);
    full();
    static wchar_t many[60000];
    for (unsigned i = 0; i < ARRAYSIZE(many) - 1; i++) many[i] = 'x';
    SetLastError(0);
    ok = WritePrivateProfileStringW(L"S", L"added", many, on(L"set.ini"));
    error = GetLastError();
    char now[3000] = "";
    file = CreateFileW(on(L"set.ini"), GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD size = GetFileSize(file, NULL);
    ReadFile(file, now, (DWORD)strlen(text), &done, NULL);
    CloseHandle(file);
    printf("ini: %d error=%lu %s\n", ok, ok ? 0 : error, !size ? "empty" : size == strlen(text) && !strcmp(now, text) ? "old" : strcmp(now, text) ? "other" : "old and more");
    clear();
    DeleteFileW(source);
    if (own) {
        part("select vdisk file=\"%s\"\r\ndetach vdisk\r\n");
        DeleteFileW(image);
    }
    return 0;
}
