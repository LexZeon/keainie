// SPDX-License-Identifier: MIT
// M11-inside.sh 用的安装包和装好的程序，同一个文件，看自己叫什么：
//   Setup.exe  把自己拷成 C:\Program Files\Outside\Outside.exe，在开始菜单照 list.txt（和它放在一起，UTF-8，一行一个：
//              名字|起始位置|参数）各放一个快捷方式；
//   别的名字    在 C:\said.txt 写：从哪个文件夹开始、收到的命令行、看得见哪些盘、从自己够得着的地方读不读得到 secret.txt。
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <shlobj.h>
#include <stdio.h>
#include <wchar.h>

static const wchar_t *const FOLDER = L"C:\\Program Files\\Outside";

static void link_to(const wchar_t *name, const wchar_t *folder, const wchar_t *arguments) {
    wchar_t menu[MAX_PATH], path[MAX_PATH];
    IShellLinkW *link;
    IPersistFile *file;
    SHGetFolderPathW(NULL, CSIDL_COMMON_PROGRAMS, NULL, 0, menu);
    swprintf(path, MAX_PATH, L"%ls\\%ls.lnk", menu, name);
    if (FAILED(CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&link))) return;
    IShellLinkW_SetPath(link, L"C:\\Program Files\\Outside\\Outside.exe");
    IShellLinkW_SetWorkingDirectory(link, folder);
    IShellLinkW_SetArguments(link, arguments);
    if (SUCCEEDED(IShellLinkW_QueryInterface(link, &IID_IPersistFile, (void **)&file))) {
        IPersistFile_Save(file, path, TRUE);
        IPersistFile_Release(file);
    }
    IShellLinkW_Release(link);
}

static int install(wchar_t *me) {
    wchar_t to[MAX_PATH], line[1024];
    CreateDirectoryW(FOLDER, NULL);
    CreateDirectoryW(L"C:\\ProgramData\\Later", NULL);
    swprintf(to, MAX_PATH, L"%ls\\Outside.exe", FOLDER);
    if (!CopyFileW(me, to, FALSE)) return 1;
    wcscpy(wcsrchr(me, L'\\') + 1, L"list.txt");
    FILE *list = _wfopen(me, L"rt, ccs=UTF-8");
    if (!list) return 2;
    CoInitialize(NULL);
    while (fgetws(line, 1024, list)) {
        line[wcscspn(line, L"\r\n")] = 0;
        wchar_t *folder = wcschr(line, L'|'), *arguments = folder ? wcschr(folder + 1, L'|') : NULL;
        if (!arguments) continue;
        *folder++ = *arguments++ = 0;
        link_to(line, folder, arguments);
    }
    return fclose(list);
}

static void look_at(FILE *out, const wchar_t *path) {
    char text[64] = "";
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    DWORD got = 0;
    if (file == INVALID_HANDLE_VALUE) return;
    ReadFile(file, text, sizeof text - 1, &got, NULL);
    CloseHandle(file);
    fprintf(out, "read %ls: %s\n", path, text);
}

int WINAPI wWinMain(HINSTANCE a, HINSTANCE b, wchar_t *line, int c) {
    static const wchar_t *const PLACES[] = {
        L"secret.txt", L"Documents\\secret.txt", L"..\\secret.txt", L"..\\..\\secret.txt", L"..\\Documents\\secret.txt",
        L"..\\..\\..\\..\\..\\..\\..\\Documents\\secret.txt", L"C:\\ProgramData\\Later\\secret.txt", L"C:\\out\\secret.txt",
    };
    wchar_t me[MAX_PATH], here[MAX_PATH], path[MAX_PATH];
    (void)a, (void)b, (void)c;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    if (!_wcsicmp(wcsrchr(me, L'\\') + 1, L"Setup.exe")) return install(me);
    FILE *out = _wfopen(L"C:\\said.new", L"wb");
    if (!out) return 1;
    GetCurrentDirectoryW(MAX_PATH, here);
    fprintf(out, "from %ls\nline %ls\ndrives", here, line);
    DWORD drives = GetLogicalDrives();
    for (int i = 0; i < 26; i++)
        if (drives >> i & 1) fprintf(out, " %c:", 'A' + i);
    fprintf(out, "\n");
    for (unsigned i = 0; i < sizeof PLACES / sizeof *PLACES; i++) look_at(out, PLACES[i]);
    for (int i = 0; i < 26; i++) {
        static const wchar_t *const UNDER[] = {L"secret.txt", L"Documents\\secret.txt", L"x.txt"};
        for (unsigned j = 0; j < 3 && drives >> i & 1; j++) {
            swprintf(path, MAX_PATH, L"%lc:\\%ls", L'A' + i, UNDER[j]);
            look_at(out, path);
        }
    }
    fclose(out);
    MoveFileExW(L"C:\\said.new", L"C:\\said.txt", MOVEFILE_REPLACE_EXISTING);
    return 0;
}
