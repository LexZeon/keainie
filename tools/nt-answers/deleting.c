// SPDX-License-Identifier: MIT
// DeleteFileW、RemoveDirectoryW 删一个有人开着、映射着的：名字什么时候放，原处建不建得出新的，手里的还读不读得到，外面的文件夹删不删得掉。
// 真 Windows 是 CI 上的 Windows Server 2025（C: 是 NTFS）。一行一种，都在临时文件夹里自己建。
//   gcc -O1 -static -o deleting.exe deleting.c
#define UNICODE
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

static wchar_t folder[MAX_PATH], path[MAX_PATH], other[MAX_PATH];

static DWORD error_of(BOOL ok) { return ok ? 0 : GetLastError(); }

static void put(const wchar_t *name)
{
    DWORD written;
    HANDLE file = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, "original", 8, &written, NULL);
    CloseHandle(file);
}
static HANDLE hold(const wchar_t *name, DWORD access, DWORD share, DWORD flags)
{
    HANDLE file = CreateFileW(name, access, share, NULL, OPEN_EXISTING, flags, NULL);
    if (file == INVALID_HANDLE_VALUE) printf("开不了 %lu ", GetLastError());
    return file;
}

/// 删，打出名字还在不在、原处建不建得出来（建了马上删）、列不列得到、手里的 `held` 还读不读得到
static void delete_it(const char *what, HANDLE held)
{
    char text[9] = "";
    DWORD read;
    WIN32_FIND_DATAW found;
    HANDLE made, find;
    printf("%s：删 %lu", what, error_of(DeleteFileW(path)));
    printf("，属性 %lu", error_of(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES));
    find = FindFirstFileW(path, &found);
    printf("，列 %lu", error_of(find != INVALID_HANDLE_VALUE));
    if (find != INVALID_HANDLE_VALUE) FindClose(find);
    made = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    printf("，建新的 %lu", error_of(made != INVALID_HANDLE_VALUE));
    if (made != INVALID_HANDLE_VALUE) {
        CloseHandle(made);
        printf("，再删 %lu", error_of(DeleteFileW(path)));
    }
    if (held) {
        FILE_STANDARD_INFO info = { 0 };
        SetFilePointer(held, 0, NULL, FILE_BEGIN);
        printf("，手里的 %lu", error_of(ReadFile(held, text, 8, &read, NULL)));
        printf("「%s」", text);
        printf("，查 %lu", error_of(GetFileInformationByHandleEx(held, FileStandardInfo, &info, sizeof info)));
        printf(" 正在删 %d 名字 %lu", info.DeletePending, info.NumberOfLinks);
    }
}
/// 手还没松时外面的文件夹删不删得掉，松了以后名字还在不在
static void finish(HANDLE held)
{
    printf("，外面的文件夹 %lu", error_of(RemoveDirectoryW(folder)));
    if (held) {
        CloseHandle(held);
        printf("；松手以后 属性 %lu", error_of(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES));
    }
    printf("\n");
    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(path);
    DeleteFileW(other);
    RemoveDirectoryW(folder);
}
static void begin(void)
{
    CreateDirectoryW(folder, NULL);
    put(path);
}

int main(void)
{
    wchar_t me[MAX_PATH];
    HANDLE held, map;
    void *view;
    FILE_DISPOSITION_INFO gone = { TRUE };

    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameW(NULL, me, MAX_PATH);
    GetTempPathW(MAX_PATH - 40, folder);
    wcscat(folder, L"nienie-deleting");
    swprintf(path, MAX_PATH, L"%ls\\a.txt", folder);
    swprintf(other, MAX_PATH, L"%ls\\b.txt", folder);

    begin();
    delete_it("没人开", NULL);
    finish(NULL);

    static const struct { const char *what; DWORD access, share, flags; } ways[] = {
        { "开着读，都准", GENERIC_READ, 7, 0 }, { "开着读写，都准", GENERIC_READ | GENERIC_WRITE, 7, 0 },
        { "开着读，不准删", GENERIC_READ, 3, 0 }, { "开着能删的，都准", GENERIC_READ | DELETE, 7, 0 },
        { "开着能删的，不准删", GENERIC_READ | DELETE, 3, 0 }, { "开着只看属性，不准", FILE_READ_ATTRIBUTES, 0, 0 },
        { "开着关掉就删的", GENERIC_READ | DELETE, 7, FILE_FLAG_DELETE_ON_CLOSE } };
    for (int i = 0; i < (int)ARRAYSIZE(ways); i++) {
        begin();
        held = hold(path, ways[i].access, ways[i].share, ways[i].flags);
        delete_it(ways[i].what, held);
        finish(held);
    }

    begin();
    held = hold(path, GENERIC_READ | DELETE, 7, 0);
    printf("（先记成关掉时删 %lu）", error_of(SetFileInformationByHandle(held, FileDispositionInfo, &gone, sizeof gone)));
    delete_it("别人已经记成关掉时删", held);
    finish(held);

    for (int closed = 0; closed < 2; closed++) {
        begin();
        held = hold(path, GENERIC_READ, 7, 0);
        map = CreateFileMappingW(held, NULL, PAGE_READONLY, 0, 0, NULL);
        view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        if (closed) {
            CloseHandle(held);
            held = NULL;
        }
        delete_it(closed ? "映射着，文件的句柄关了" : "映射着，开着", held);
        printf("，看到「%.8s」", (char *)view);
        UnmapViewOfFile(view);
        CloseHandle(map);
        printf("，放掉映射以后 %lu", error_of(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES));
        finish(held);
    }
    for (int viewed = 0; viewed < 2; viewed++) {
        begin();
        CopyFileW(me, path, FALSE);
        held = hold(path, GENERIC_READ | GENERIC_EXECUTE, 7, 0);
        map = CreateFileMappingW(held, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
        view = viewed ? MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0) : NULL;
        CloseHandle(held);
        delete_it(viewed ? "映射着的映像" : "映像只有 section", NULL);
        if (view) UnmapViewOfFile(view);
        CloseHandle(map);
        printf("，放掉以后 %lu", error_of(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES));
        finish(NULL);
    }

    for (int open = 0; open < 2; open++) {
        begin();
        SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY);
        held = open ? hold(path, GENERIC_READ, 7, 0) : NULL;
        delete_it(open ? "只读，开着" : "只读", held);
        finish(held);
    }

    begin();
    printf("（硬链接 %lu）", error_of(CreateHardLinkW(other, path, NULL)));
    held = hold(other, GENERIC_READ, 7, 0);
    delete_it("另一个名字开着", held);
    printf("，另一个名字 %lu", error_of(GetFileAttributesW(other) != INVALID_FILE_ATTRIBUTES));
    finish(held);

    // 文件夹：开着的、里头有开着又删了的
    CreateDirectoryW(folder, NULL);
    printf("拿 DeleteFileW 删文件夹 %lu", error_of(DeleteFileW(folder)));
    held = hold(folder, FILE_LIST_DIRECTORY, 7, FILE_FLAG_BACKUP_SEMANTICS);
    printf("；删开着的文件夹 %lu", error_of(RemoveDirectoryW(folder)));
    printf("，属性 %lu", error_of(GetFileAttributesW(folder) != INVALID_FILE_ATTRIBUTES));
    printf("，原处建 %lu", error_of(CreateDirectoryW(folder, NULL)));
    CloseHandle(held);
    printf("；松手以后 属性 %lu\n", error_of(GetFileAttributesW(folder) != INVALID_FILE_ATTRIBUTES));
    RemoveDirectoryW(folder);
    printf("没有的 %lu\n", error_of(DeleteFileW(path)));
    return 0;
}
