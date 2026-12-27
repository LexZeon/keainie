// SPDX-License-Identifier: MIT
// 开子进程时给一份自己拼的环境变量（只有几条，或者一条都没有）：子进程问用户名、用户的几个文件夹，和父进程答的一样不一样。
// Node、Python、更新程序开子进程常常这样，服务管理器开服务也是。各行：给的什么、问的什么、一样答 1。不打印名字和路径。
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <wchar.h>

static const int folders[] = {CSIDL_PROFILE, CSIDL_APPDATA, CSIDL_LOCAL_APPDATA, CSIDL_PERSONAL, CSIDL_DESKTOPDIRECTORY,
                              CSIDL_COMMON_APPDATA};
static const char *const names[] = {"profile", "appdata", "local", "documents", "desktop", "common"};
#define FOLDERS (int)(sizeof(folders) / sizeof(*folders))

// 用户名、各个文件夹、临时文件夹在不在，按次序
static void look(WCHAR (*all)[MAX_PATH])
{
    DWORD size = MAX_PATH;
    if (!GetUserNameW(all[0], &size)) all[0][0] = 0;
    for (int i = 0; i < FOLDERS; i++)
        if (SHGetFolderPathW(NULL, folders[i], NULL, 0, all[i + 1])) all[i + 1][0] = 0;
}

int wmain(int argc, WCHAR **argv)
{
    static WCHAR mine[FOLDERS + 1][MAX_PATH];
    look(mine);
    if (argc > 1) {
        // 子进程：父进程的答案在共享内存里，把比出来的写回去
        HANDLE map = (HANDLE)(ULONG_PTR)_wcstoui64(argv[1], NULL, 16);
        WCHAR *theirs = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        if (!theirs) return 9;
        for (int i = 0; i <= FOLDERS; i++) {
            WCHAR *one = theirs + i * MAX_PATH;
            int same = mine[i][0] && !_wcsicmp(one, mine[i]);
            one[0] = same ? L'1' : mine[i][0] ? L'0' : L'-';
        }
        return 0;
    }
    WCHAR root[MAX_PATH], self[MAX_PATH], line[MAX_PATH + 40];
    static WCHAR some[3][600];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    GetEnvironmentVariableW(L"SystemRoot", root, MAX_PATH);
    // 每条后面一个 0，最后多一个（数组本来就是 0）
    swprintf(some[1], 600, L"SystemRoot=%ls", root);
    swprintf(some[2], 600, L"PATH=%ls\\system32", root);
    swprintf(some[2] + wcslen(some[2]) + 1, 500, L"SystemRoot=%ls", root);
    static const char *const given[] = {"nothing", "root", "path_root", "all"};
    for (int way = 0; way < 4; way++) {
        SECURITY_ATTRIBUTES hand = {sizeof(hand), NULL, TRUE};
        HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, &hand, PAGE_READWRITE, 0, sizeof(mine), NULL);
        WCHAR *view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        memcpy(view, mine, sizeof(mine));
        swprintf(line, MAX_PATH + 40, L"\"%ls\" %llx", self, (unsigned long long)(ULONG_PTR)map);
        STARTUPINFOW start = {sizeof(start)};
        PROCESS_INFORMATION child;
        DWORD code = 0;
        if (!CreateProcessW(self, line, NULL, NULL, TRUE, CREATE_UNICODE_ENVIRONMENT, way < 3 ? some[way] : NULL, NULL, &start,
                            &child)) {
            printf("BareEnv/%s\t开不成 %lu\n", given[way], GetLastError());
            continue;
        }
        WaitForSingleObject(child.hProcess, 20000);
        GetExitCodeProcess(child.hProcess, &code);
        printf("BareEnv/%s\texit %lx\n", given[way], code);
        if (!code) {
            printf("BareEnv/%s/user\t%lc\n", given[way], view[0]);
            for (int i = 0; i < FOLDERS; i++) printf("BareEnv/%s/%s\t%lc\n", given[way], names[i], view[(i + 1) * MAX_PATH]);
        }
        fflush(stdout);
    }
    return 0;
}
