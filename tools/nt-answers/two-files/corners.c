/* SPDX-License-Identifier: MIT
 * 几样边角：文件夹改到自己里头、建硬链接盖自己只差大小写的名字、文件夹带 FILE_FLAG_DELETE_ON_CLOSE 关的时候里面有东西、
 * 往正在删的文件夹里放东西。
 * 每行一个答案：CN/<题> <状态码、错误号> [夹里剩下的名字]。
 * 库：没有 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
static wchar_t root[300];
static wchar_t *in(const wchar_t *name) {
    static wchar_t all[8][400]; static int next; wchar_t *path = all[next++ & 7];
    swprintf(path, 400, L"%ls\\%ls", root, name); return path;
}
typedef struct { ULONG flags; HANDLE folder; ULONG bytes; WCHAR name[300]; } Name;
typedef NTSTATUS (NTAPI *Set)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
static Set set;
static ULONG put(HANDLE file, const wchar_t *to, ULONG flags, ULONG class) {
    IO_STATUS_BLOCK io; static Name name; ZeroMemory(&name, sizeof name);
    name.flags = flags; wcscpy(name.name, L"\\??\\"); wcscat(name.name, to); name.bytes = wcslen(name.name) * 2;
    return set(file, &io, &name, sizeof name, class);
}
static void put_file(const wchar_t *path, const char *text) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0); DWORD n; WriteFile(f, text, strlen(text), &n, 0); CloseHandle(f);
}
static void list(const wchar_t *folder) {
    WIN32_FIND_DATAW found; wchar_t all[400]; swprintf(all, 400, L"%ls\\*", folder); HANDLE h = FindFirstFileW(all, &found);
    if (h == INVALID_HANDLE_VALUE) { printf(" [%lu]", GetLastError()); return; }
    printf(" ["); do if (wcscmp(found.cFileName, L".") && wcscmp(found.cFileName, L"..")) printf("%ls ", found.cFileName); while (FindNextFileW(h, &found)); printf("]"); FindClose(h);
}
static HANDLE folder(const wchar_t *path, DWORD access, DWORD flags) {
    return CreateFileW(path, access, 7, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | flags, 0);
}
static DWORD opens(const wchar_t *path) { HANDLE h = folder(path, FILE_READ_ATTRIBUTES, 0); if (h == INVALID_HANDLE_VALUE) return GetLastError(); CloseHandle(h); return 0; }
#define ERR(call) ((call) ? 0 : GetLastError())
int main(void) {
    set = (Set)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtSetInformationFile");
    GetTempPathW(300, root); wcscat(root, L"leftovers"); CreateDirectoryW(root, 0);
    HANDLE h, g;
    /* 一、改进自己里头 */
    CreateDirectoryW(in(L"d"), 0); CreateDirectoryW(in(L"d\\s"), 0); CreateDirectoryW(in(L"e"), 0);
    printf("CN/into_itself move=%lu", ERR(MoveFileExW(in(L"d"), in(L"d\\x"), 0)));
    printf(" deep=%lu", ERR(MoveFileExW(in(L"d"), in(L"d\\s\\x"), 0)));
    printf(" empty=%lu", ERR(MoveFileExW(in(L"e"), in(L"e\\x"), 0)));
    printf(" replace=%lu", ERR(MoveFileExW(in(L"d"), in(L"d\\x"), MOVEFILE_REPLACE_EXISTING)));
    printf(" over=%lu", ERR(MoveFileExW(in(L"d"), in(L"d\\s"), MOVEFILE_REPLACE_EXISTING)));
    printf(" self=%lu\n", ERR(MoveFileExW(in(L"d"), in(L"d"), MOVEFILE_REPLACE_EXISTING)));
    h = folder(in(L"e"), DELETE | SYNCHRONIZE, 0);
    printf("CN/into_itself_nt 10=%08lx", put(h, in(L"e\\x"), 0, 10));
    printf(" 65=%08lx", put(h, in(L"e\\x"), 0, 65)); printf(" posix=%08lx", put(h, in(L"e\\x"), 3, 65)); CloseHandle(h); list(in(L"e")); printf("\n");
    /* 二、建链接盖自己，只差大小写 */
    put_file(in(L"e\\case.txt"), "x");
    h = CreateFileW(in(L"e\\case.txt"), GENERIC_READ | DELETE, 7, 0, OPEN_EXISTING, 0, 0);
    printf("CN/link_own_case none=%08lx", put(h, in(L"e\\CASE.txt"), 0, 11)); list(in(L"e"));
    printf(" replace=%08lx", put(h, in(L"e\\CASE.txt"), 1, 11)); list(in(L"e"));
    printf(" posix=%08lx", put(h, in(L"e\\Case.TXT"), 3, 72)); list(in(L"e")); printf("\n");
    printf("CN/link_two make=%08lx", put(h, in(L"e\\two.txt"), 0, 11));
    printf(" replace=%08lx", put(h, in(L"e\\TWO.txt"), 1, 11)); list(in(L"e")); printf("\n");
    CloseHandle(h); DeleteFileW(in(L"e\\case.txt")); DeleteFileW(in(L"e\\two.txt"));
    /* 三、文件夹带 DELETE_ON_CLOSE，关的时候里面有东西 */
    put_file(in(L"e\\a"), "x");
    h = folder(in(L"e"), GENERIC_READ | DELETE, FILE_FLAG_DELETE_ON_CLOSE);
    printf("CN/on_close_full open=%d,%lu", h != INVALID_HANDLE_VALUE, h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
    CloseHandle(h); printf(" there=%lu", opens(in(L"e"))); list(in(L"e")); printf("\n");
    g = folder(in(L"e"), GENERIC_READ, 0); h = folder(in(L"e"), GENERIC_READ | DELETE, FILE_FLAG_DELETE_ON_CLOSE);
    printf("CN/on_close_full_held open=%d", h != INVALID_HANDLE_VALUE); CloseHandle(h);
    printf(" after=%lu", opens(in(L"e"))); printf(" del=%lu", ERR(DeleteFileW(in(L"e\\a")))); printf(" emptied=%lu", opens(in(L"e")));
    CloseHandle(g); printf(" there=%lu\n", opens(in(L"e")));
    CreateDirectoryW(in(L"e"), 0);
    /* 关的时候空着、别人还开着：关了那个以后又放东西进去，最后关 */
    g = folder(in(L"e"), GENERIC_READ, 0); h = folder(in(L"e"), GENERIC_READ | DELETE, FILE_FLAG_DELETE_ON_CLOSE); CloseHandle(h);
    printf("CN/on_close_empty_held after=%lu", opens(in(L"e"))); h = CreateFileW(in(L"e\\b"), GENERIC_WRITE, 7, 0, CREATE_NEW, 0, 0);
    printf(" make=%lu", h == INVALID_HANDLE_VALUE ? GetLastError() : 0); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    CloseHandle(g); printf(" there=%lu", opens(in(L"e"))); list(in(L"e")); printf("\n");
    DeleteFileW(in(L"e\\b")); DeleteFileW(in(L"e\\a")); CreateDirectoryW(in(L"e"), 0);
    /* 四、往正在删的文件夹里放东西 */
    put_file(in(L"f"), "x"); g = folder(in(L"e"), GENERIC_READ | DELETE, 0); FILE_DISPOSITION_INFO gone = {TRUE};
    printf("CN/into_marked mark=%lu", ERR(SetFileInformationByHandle(g, FileDispositionInfo, &gone, sizeof gone)));
    h = CreateFileW(in(L"e\\b"), GENERIC_WRITE, 7, 0, CREATE_NEW, 0, 0); printf(" make=%lu", h == INVALID_HANDLE_VALUE ? GetLastError() : 0); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    h = CreateFileW(in(L"e\\no"), GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); printf(" open=%lu", h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
    h = CreateFileW(in(L"e\\no\\no"), GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); printf(" deeper=%lu", h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
    printf(" attributes=%lu", GetFileAttributesW(in(L"e\\no")) == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0);
    printf(" folder=%lu", ERR(CreateDirectoryW(in(L"e\\sub"), 0))); printf(" move=%lu", ERR(MoveFileExW(in(L"f"), in(L"e\\f"), 0)));
    printf(" link=%lu", ERR(CreateHardLinkW(in(L"e\\f2"), in(L"f"), 0)));
    h = CreateFileW(in(L"f"), GENERIC_READ | DELETE, 7, 0, OPEN_EXISTING, 0, 0);
    printf(" nt=%08lx,%08lx", put(h, in(L"e\\f"), 0, 10), put(h, in(L"e\\f3"), 0, 11)); CloseHandle(h);
    CloseHandle(g); printf(" there=%lu", opens(in(L"e"))); list(in(L"e")); printf("\n");
    DeleteFileW(in(L"f")); RemoveDirectoryW(in(L"e")); RemoveDirectoryW(in(L"d\\s")); RemoveDirectoryW(in(L"d\\x")); RemoveDirectoryW(in(L"d")); RemoveDirectoryW(root);
    return 0;
}
