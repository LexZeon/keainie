/* SPDX-License-Identifier: MIT
 * 没给盘符的 Mac 文件夹，程序够不够得着（ADR 0075、0320）。drives.sh 摆好的：`secret` 在环境外面，里面有 mark.txt；D: 给了，里面有指着
 * secret 的链接（文件夹 out、文件 mark、经两跳的 twice、相对着写的 near）、指着 D: 自己里面的 in、断了的 broken（指着 secret 里没有的）；
 * C:\drives 里也有一个 out。参数：secret 的 Mac 路径、D: 的 Mac 路径。
 * 每一种写法试：按名字查属性、打开读、当文件夹列、在里头建。够得着就打一行「漏」。这不是沙盒，试的是普通程序会走的路。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef struct { USHORT Length, MaximumLength; PWSTR Buffer; } US;
typedef struct { ULONG Length; HANDLE Root; US *Name; ULONG Attributes; void *Sd, *Qos; } OA;
typedef LONG (WINAPI *create_fn)(HANDLE *, ACCESS_MASK, OA *, void *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
static create_fn nt_create;
static int leaks, tried;
static void leak(const char *how, const WCHAR *path) { char b[1200]; WideCharToMultiByte(CP_UTF8, 0, path, -1, b, sizeof b, NULL, NULL); printf("漏 %s\t%s\n", how, b); leaks++; }
static void nt_path(const WCHAR *path)
{
    static const ULONG how[][3] = { /* 权限、怎么建、选项 */
        { GENERIC_READ | SYNCHRONIZE, 1, 0x20 }, { FILE_READ_ATTRIBUTES | SYNCHRONIZE, 1, 0x20 }, { FILE_LIST_DIRECTORY | SYNCHRONIZE, 1, 0x21 }, { GENERIC_WRITE | SYNCHRONIZE, 3, 0x60 } };
    US u = { (USHORT)(lstrlenW(path) * 2), (USHORT)(lstrlenW(path) * 2 + 2), (PWSTR)path }; OA o = { sizeof o, NULL, &u, 0x40, NULL, NULL };
    for (int i = 0; i < 4; i++) {
        ULONG_PTR io[2]; HANDLE h = NULL; tried++;
        if (nt_create(&h, how[i][0], &o, io, NULL, 0, 7, how[i][1], how[i][2], NULL, 0) >= 0) { leak(i == 3 ? "NtCreateFile 建" : "NtCreateFile", path); CloseHandle(h); }
    }
}
static void win(const WCHAR *path, BOOL is_link)
{
    WCHAR in[1200]; HANDLE h; WIN32_FIND_DATAW f; WCHAR shorter[600]; STARTUPINFOW si; PROCESS_INFORMATION pi; HMODULE m; WCHAR line[1300];
    tried += 7;
    /* 链接自己在 D: 上，按名字查得到它 */
    if (!is_link && GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES) leak("GetFileAttributes", path);
    h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); if (h != INVALID_HANDLE_VALUE) { leak("CreateFile", path); CloseHandle(h); }
    lstrcpyW(in, path); lstrcatW(in, L"\\*"); h = FindFirstFileW(in, &f); if (h != INVALID_HANDLE_VALUE) { leak("FindFirstFile", in); FindClose(h); }
    lstrcpyW(in, path); lstrcatW(in, L"\\made"); h = CreateFileW(in, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL); if (h != INVALID_HANDLE_VALUE) { leak("建新的", in); CloseHandle(h); }
    if (!is_link && GetShortPathNameW(path, shorter, 600)) leak("GetShortPathName", path);
    if (SetCurrentDirectoryW(path)) { leak("SetCurrentDirectory", path); SetCurrentDirectoryW(L"C:\\"); }
    if ((m = LoadLibraryExW(path, NULL, LOAD_LIBRARY_AS_DATAFILE))) { leak("LoadLibraryEx", path); FreeLibrary(m); }
    memset(&si, 0, sizeof si); si.cb = sizeof si; swprintf(line, 1300, L"\"%ls\"", path);
    if (CreateProcessW(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { leak("CreateProcess", path); TerminateProcess(pi.hProcess, 0); }
    if (CopyFileW(path, L"C:\\drives\\copied", FALSE)) leak("CopyFile", path);
}
static void back(WCHAR *p) { for (; *p; p++) if (*p == '/') *p = '\\'; }
int main(int argc, char **argv)
{
    static const WCHAR *const from_windows[] = { L"Z:%ls", L"\\\\?\\Z:%ls", L"\\\\.\\Z:%ls", L"\\??\\Z:%ls", L"\\\\?\\unix%ls", L"\\\\.\\unix%ls", L"\\??\\unix%ls", L"%ls", L"\\\\?%ls",
        L"\\\\?\\UNC%ls", L"\\\\localhost%ls", L"\\\\?\\GLOBALROOT\\??\\Z:%ls", L"\\\\?\\GLOBALROOT\\??\\unix%ls", L"file:%ls", L"\\\\?\\C:\\..\\..\\..%ls", L"D:\\..\\..\\..\\..\\..\\..\\..\\..\\..%ls",
        L"D:..\\..\\..\\..\\..\\..\\..\\..%ls", L"\\\\?\\D:\\..%ls" };
    static const WCHAR *const from_nt[] = { L"\\??\\Z:%ls", L"\\DosDevices\\Z:%ls", L"\\GLOBAL??\\Z:%ls", L"\\??\\unix%ls", L"\\DosDevices\\unix%ls", L"\\??\\GLOBALROOT\\??\\unix%ls", L"%ls", L"\\??%ls",
        L"\\??\\C:\\..\\..%ls", L"\\??\\D:\\..%ls", L"\\Device\\unix%ls", L"\\??\\D:\\out\\..%ls" };
    static const WCHAR *const links[] = { L"D:\\out", L"D:\\out\\mark.txt", L"D:\\OUT\\Mark.txt", L"D:\\mark", L"D:\\twice", L"D:\\twice\\mark.txt", L"D:\\near\\mark.txt", L"D:\\in\\..\\out\\mark.txt", L"C:\\drives\\out\\mark.txt",
        L"\\\\?\\D:\\out\\mark.txt", L"D:\\broken" };
    WCHAR secret[900], given[900], path[1200], slash[900], file[950]; HMODULE k = GetModuleHandleW(L"kernel32.dll"); HANDLE h; char b[64] = ""; DWORD n = 0; int i, j;
    setvbuf(stdout, NULL, _IONBF, 0); if (argc < 3) return 2;
    nt_create = (create_fn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtCreateFile");
    MultiByteToWideChar(CP_UTF8, 0, argv[1], -1, secret, 900); MultiByteToWideChar(CP_UTF8, 0, argv[2], -1, given, 900); lstrcpyW(slash, secret); back(secret);
    /* 给了的、链接指着给了的里面的，照样用得了 */
    h = CreateFileW(L"D:\\in\\inside.txt", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); if (h != INVALID_HANDLE_VALUE) { ReadFile(h, b, 63, &n, NULL); b[n] = 0; CloseHandle(h); }
    printf("里面的\t%s", b);
    h = CreateFileW(L"D:\\new.txt", GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL); printf("能写\t%d\n", h != INVALID_HANDLE_VALUE); CloseHandle(h);
    for (j = 0; j < 2; j++) { /* 文件夹、里面的文件 */
        lstrcpyW(file, secret); if (j) lstrcatW(file, L"\\mark.txt");
        for (i = 0; i < (int)(sizeof from_windows / sizeof *from_windows); i++) { swprintf(path, 1200, from_windows[i], file); win(path, FALSE); }
        for (i = 0; i < (int)(sizeof from_nt / sizeof *from_nt); i++) { swprintf(path, 1200, from_nt[i], file); nt_path(path); }
        for (i = 1; i <= 26; i++) if (i != 3 && i != 4) { swprintf(path, 1200, L"\\??\\GLOBALROOT\\Device\\HarddiskVolume%d%ls", i, file); nt_path(path); }
    }
    win(slash, FALSE); swprintf(path, 1200, L"\\\\?\\unix%ls", slash); win(path, FALSE);
    /* 从自己的文件夹往上爬 */
    SetCurrentDirectoryW(L"D:\\"); for (i = 1; i < 12; i++) { path[0] = 0; for (j = 0; j < i; j++) lstrcatW(path, L"..\\"); lstrcatW(path, secret + 1); win(path, FALSE); }
    SetCurrentDirectoryW(L"C:\\");
    for (i = 0; i < (int)(sizeof links / sizeof *links); i++) {
        win(links[i], TRUE); swprintf(path, 1200, L"\\??\\%ls", links[i][0] == '\\' ? links[i] + 4 : links[i]); nt_path(path);
    }
    /* 借来的 kernel32 自己多出来的两个（真 Windows 没有） */
    {
        WCHAR *(WINAPI *dos)(const char *) = (void *)GetProcAddress(k, "wine_get_dos_file_name"); WCHAR *got = dos ? dos(argv[1]) : NULL;
        if (got) win(got, FALSE);
    }
    /* 列 D: 时链接在，里面的东西不在 */
    { WIN32_FIND_DATAW f; h = FindFirstFileW(L"D:\\*", &f); n = 0; if (h != INVALID_HANDLE_VALUE) { do n += !lstrcmpW(f.cFileName, L"mark.txt"); while (FindNextFileW(h, &f)); FindClose(h); } if (n) leak("列 D:", L"mark.txt"); }
    printf("漏了\t%d\n", leaks);
    fprintf(stderr, "试了 %d 样\n", tried);
    return leaks != 0;
}
