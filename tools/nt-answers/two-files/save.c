/* SPDX-License-Identifier: MIT
 * 一个文件开着、几个名字、关掉时要删，这时存盘、删掉、改名盖过去：各答什么，名字上剩下谁的内容。
 * 开着的那边和存盘的那边分在两个进程里（二进制旁边再开一份自己，参数是 kid），也有在一个进程里的。
 * 每行一个答案：SV/<题>\t<错误号，0 是做成了> <名字=内容>…；没有的名字不写，读不了的写 e<错误号>。
 * 库：没有 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ERR(x) ((x) ? 0ul : GetLastError())
#define COUNT(list) ((int)(sizeof(list) / sizeof *(list)))
static WCHAR folder[MAX_PATH], self[MAX_PATH];
static const WCHAR *const names[] = {L"a", L"b", L"c", L"doc", L"bak", L"new"};

static WCHAR *at(const WCHAR *name) { static WCHAR out[8][MAX_PATH]; static int turn; WCHAR *o = out[turn = (turn + 1) % 8]; swprintf(o, MAX_PATH, L"%ls\\%ls", folder, name); return o; }
static DWORD put(const WCHAR *name, const char *text, DWORD how, DWORD share)
{
    DWORD n; HANDLE h = CreateFileW(at(name), GENERIC_WRITE, share, NULL, how, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError();
    WriteFile(h, text, strlen(text), &n, NULL); CloseHandle(h); return 0;
}
static HANDLE opened(const WCHAR *name, DWORD access, DWORD share, DWORD flags) { return CreateFileW(at(name), access, share, NULL, OPEN_EXISTING, flags, NULL); }
static DWORD moved(HANDLE h, const WCHAR *to, DWORD flags)
{
    BYTE room[sizeof(FILE_RENAME_INFO) + MAX_PATH * 2] = {0}; FILE_RENAME_INFO *r = (void *)room;
    *(DWORD *)room = flags; r->FileNameLength = lstrlenW(at(to)) * 2; lstrcpyW(r->FileName, at(to));
    /* 22 是 FileRenameInfoEx：头一格是标志（1 盖掉，2 照 POSIX） */
    return ERR(SetFileInformationByHandle(h, flags & 2 ? 22 : FileRenameInfo, r, sizeof room));
}
static DWORD marked(HANDLE h, BOOL on) { FILE_DISPOSITION_INFO d = {on}; return ERR(SetFileInformationByHandle(h, FileDispositionInfo, &d, sizeof d)); }
static void left(void)
{
    for (int i = 0; i < COUNT(names); i++) {
        char text[64] = ""; DWORD n = 0; HANDLE h = opened(names[i], GENERIC_READ, 7, 0);
        if (h == INVALID_HANDLE_VALUE) { if (GetLastError() != ERROR_FILE_NOT_FOUND) printf(" %ls=e%lu", names[i], GetLastError()); continue; }
        ReadFile(h, text, 60, &n, NULL); CloseHandle(h); printf(" %ls=%s", names[i], n ? text : "(empty)");
    }
}
static void fresh(void) { for (int i = 0; i < COUNT(names); i++) DeleteFileW(at(names[i])); }

/* 存盘的那边做的 */
enum { MOVE_OVER, REPLACE, POSIX_OVER, DELETE_IT, TO_BAK, DELETE_WRITE, REPLACE_BAK, LINK_MOVE, MOVE_B_A, UNMARK, MOVE_A_C };
static void act(int what)
{
    HANDLE h; DWORD x, y;
    switch (what) {
    case MOVE_OVER: printf("%lu", ERR(MoveFileExW(at(L"new"), at(L"doc"), MOVEFILE_REPLACE_EXISTING))); break;
    case REPLACE: printf("%lu", ERR(ReplaceFileW(at(L"doc"), at(L"new"), NULL, 0, NULL, NULL))); break;
    case POSIX_OVER: h = opened(L"new", DELETE, 7, 0); printf("%lu", moved(h, L"doc", 3)); CloseHandle(h); break;
    case DELETE_IT: printf("%lu", ERR(DeleteFileW(at(L"doc")))); break;
    case TO_BAK: x = ERR(MoveFileW(at(L"doc"), at(L"bak"))); y = put(L"doc", "new", CREATE_ALWAYS, FILE_SHARE_READ); printf("%lu,%lu", x, y); break;
    case DELETE_WRITE: x = ERR(DeleteFileW(at(L"doc"))); y = put(L"doc", "new", CREATE_NEW, FILE_SHARE_READ); printf("%lu,%lu", x, y); break;
    case REPLACE_BAK: x = ERR(ReplaceFileW(at(L"doc"), at(L"new"), at(L"bak"), 0, NULL, NULL)); y = put(L"doc", "new2", OPEN_EXISTING, FILE_SHARE_READ); printf("%lu,%lu", x, y); break;
    case LINK_MOVE: x = ERR(CreateHardLinkW(at(L"b"), at(L"a"), NULL)); y = ERR(MoveFileW(at(L"b"), at(L"a"))); printf("%lu,%lu", x, y); break;
    case MOVE_B_A: printf("%lu", ERR(MoveFileW(at(L"b"), at(L"a")))); break;
    case UNMARK: h = opened(L"a", GENERIC_READ | DELETE, 7, 0); printf("%lu", h == INVALID_HANDLE_VALUE ? GetLastError() : marked(h, FALSE)); CloseHandle(h); break;
    case MOVE_A_C: printf("%lu", ERR(MoveFileW(at(L"a"), at(L"c")))); break;
    }
    fflush(stdout);
}
static void other(int what)
{
    WCHAR line[MAX_PATH * 2 + 40]; STARTUPINFOW si = {sizeof si}; PROCESS_INFORMATION pi;
    fflush(stdout); swprintf(line, COUNT(line), L"\"%ls\" kid %d \"%ls\"", self, what, folder);
    if (!CreateProcessW(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("CreateProcess %lu", GetLastError()); return; }
    WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}

static void elsewhere(void)
{
    static const DWORD shares[] = {0, 1, 3, 7}; static const char *const ways[] = {"MoveFileEx", "ReplaceFile", "posix", "DeleteFile"};
    static const struct { DWORD access, share; const char *name; } holds[] = {{GENERIC_READ, 7, "read_7"}, {GENERIC_READ, 5, "read_5"}, {GENERIC_READ | DELETE, 7, "read_delete_7"}};
    static const char *const saves[] = {"to_bak", "delete_write", "replace_bak"};
    HANDLE h, g; DWORD n; BOOL wrote;
    /* 那边开着在写，这边拿写好的盖过去；那边接着写的写到了哪 */
    for (int way = 0; way < COUNT(ways); way++) for (int i = 0; i < COUNT(shares); i++) {
        fresh(); put(L"doc", "old", CREATE_ALWAYS, 0); put(L"new", "new", CREATE_ALWAYS, 0);
        h = opened(L"doc", GENERIC_READ | GENERIC_WRITE, shares[i], 0); printf("SV/writing_%lu_%s\t", shares[i], ways[way]); other(MOVE_OVER + way);
        wrote = WriteFile(h, "later", 5, &n, NULL); CloseHandle(h); printf(" wrote=%d", wrote); left(); printf("\n");
    }
    /* 那边开着在看，这边照编辑器的几种写法存盘 */
    for (int way = 0; way < COUNT(saves); way++) for (int i = 0; i < COUNT(holds); i++) {
        fresh(); put(L"doc", "old", CREATE_ALWAYS, 0); if (way == 2) put(L"new", "new", CREATE_ALWAYS, 0);
        h = opened(L"doc", holds[i].access, holds[i].share, 0); printf("SV/%s_%s\t", holds[i].name, saves[way]); other(TO_BAK + way); left(); CloseHandle(h); printf(" closed"); left(); printf("\n");
    }
    /* 那边关掉时要删、或者设了要删，这边动它的名字 */
    fresh(); put(L"a", "x", CREATE_ALWAYS, 0); h = opened(L"a", GENERIC_READ | DELETE, 7, FILE_FLAG_DELETE_ON_CLOSE); printf("SV/on_close_link_move_back\t"); other(LINK_MOVE); CloseHandle(h); left(); printf("\n");
    fresh(); put(L"a", "x", CREATE_ALWAYS, 0); CreateHardLinkW(at(L"b"), at(L"a"), NULL); h = opened(L"a", GENERIC_READ | DELETE, 7, FILE_FLAG_DELETE_ON_CLOSE); printf("SV/on_close_other_name_over\t"); other(MOVE_B_A); CloseHandle(h); left(); printf("\n");
    fresh(); put(L"a", "x", CREATE_ALWAYS, 0); h = opened(L"a", GENERIC_READ | DELETE, 7, 0); marked(h, TRUE); printf("SV/marked_moved\t"); other(MOVE_A_C); CloseHandle(h); left(); printf("\n");
    fresh(); put(L"a", "x", CREATE_ALWAYS, 0); g = opened(L"a", GENERIC_READ | DELETE, 7, 0); h = opened(L"a", GENERIC_READ | DELETE, 7, 0); marked(h, TRUE); CloseHandle(h); printf("SV/marked_closed_other_open_moved\t"); other(MOVE_A_C); CloseHandle(g); left(); printf("\n");
    fresh(); put(L"a", "x", CREATE_ALWAYS, 0); h = opened(L"a", GENERIC_READ | DELETE, 7, 0); marked(h, TRUE); printf("SV/marked_undone_elsewhere\t"); other(UNMARK); CloseHandle(h); left(); printf("\n");
}

static void alone(void)
{
    HANDLE h, g; DWORD x, y, z;
#define START(...) fresh(); put(L"a", "x", CREATE_ALWAYS, 0); __VA_ARGS__
#define ON_CLOSE opened(L"a", GENERIC_READ | DELETE, 7, FILE_FLAG_DELETE_ON_CLOSE)
#define LINK ERR(CreateHardLinkW(at(L"b"), at(L"a"), NULL))
    START(h = ON_CLOSE); x = LINK; CloseHandle(h); printf("SV/own_on_close_link\t%lu", x); left(); printf("\n");
    START(h = ON_CLOSE); x = LINK; y = ERR(MoveFileW(at(L"b"), at(L"a"))); CloseHandle(h); printf("SV/own_on_close_link_move_back\t%lu,%lu", x, y); left(); printf("\n");
    START(h = ON_CLOSE); x = LINK; y = ERR(MoveFileExW(at(L"b"), at(L"a"), MOVEFILE_REPLACE_EXISTING)); CloseHandle(h); printf("SV/own_on_close_link_over\t%lu,%lu", x, y); left(); printf("\n");
    START(h = ON_CLOSE); x = LINK; y = ERR(MoveFileW(at(L"b"), at(L"a"))); z = moved(h, L"c", 0); CloseHandle(h); printf("SV/own_on_close_link_back_moved\t%lu,%lu,%lu", x, y, z); left(); printf("\n");
    START(LINK; h = ON_CLOSE); x = ERR(MoveFileW(at(L"b"), at(L"a"))); CloseHandle(h); printf("SV/two_names_other_moved_over\t%lu", x); left(); printf("\n");
    START(LINK; h = ON_CLOSE); x = moved(h, L"b", 0); CloseHandle(h); printf("SV/two_names_itself_to_other\t%lu", x); left(); printf("\n");
    for (int posix = 0; posix < 2; posix++) { START(LINK; h = ON_CLOSE); g = opened(L"b", DELETE | FILE_READ_ATTRIBUTES, 7, 0); x = moved(g, L"a", posix ? 3 : 1); CloseHandle(g); CloseHandle(h); printf("SV/two_names_handle_over_%s\t%lu", posix ? "posix" : "plain", x); left(); printf("\n"); }
    START(LINK; h = ON_CLOSE); g = opened(L"b", DELETE | FILE_READ_ATTRIBUTES, 7, 0); x = moved(g, L"a", 1); CloseHandle(h); printf("SV/two_names_on_close_closed_first\t%lu", x); left(); CloseHandle(g); printf(" closed"); left(); printf("\n");
    START(LINK; h = opened(L"a", GENERIC_READ | DELETE, 7, 0)); marked(h, TRUE); x = ERR(MoveFileW(at(L"b"), at(L"a"))); CloseHandle(h); printf("SV/two_names_marked_other_moved_over\t%lu", x); left(); printf("\n");
    START(h = opened(L"a", GENERIC_READ, 7, 0)); x = ERR(DeleteFileW(at(L"a"))); y = put(L"a", "new", CREATE_NEW, 7); z = put(L"a", "new", CREATE_NEW, 7); CloseHandle(h); printf("SV/own_open_deleted_made_again\t%lu,%lu,%lu", x, y, z); left(); printf("\n");
    START(h = opened(L"a", GENERIC_READ, 7, 0)); put(L"b", "y", CREATE_ALWAYS, 0); x = ERR(DeleteFileW(at(L"a"))); y = ERR(MoveFileW(at(L"b"), at(L"a"))); CloseHandle(h); printf("SV/own_open_deleted_other_moved_in\t%lu,%lu", x, y); left(); printf("\n");
    for (int by_a = 0; by_a < 2; by_a++) { START(LINK; put(L"c", "new", CREATE_ALWAYS, 0)); h = opened(by_a ? L"a" : L"b", GENERIC_READ, 7, 0); x = ERR(MoveFileExW(at(L"c"), at(L"a"), MOVEFILE_REPLACE_EXISTING)); CloseHandle(h); printf("SV/%s_open_name_covered\t%lu", by_a ? "that" : "other", x); left(); printf("\n"); }
}

int wmain(int argc, WCHAR **argv)
{
    WCHAR temp[MAX_PATH]; GetModuleFileNameW(NULL, self, MAX_PATH);
    if (argc > 3 && !lstrcmpW(argv[1], L"kid")) { lstrcpyW(folder, argv[3]); act(_wtoi(argv[2])); return 0; }
    /* 给了文件夹的在那里问（disks.sh 在别的盘上） */
    if (argc > 1) lstrcpyW(temp, argv[1]); else GetTempPathW(MAX_PATH, temp);
    swprintf(folder, MAX_PATH, L"%lssv-%lu", temp, GetCurrentProcessId()); CreateDirectoryW(folder, NULL);
    elsewhere(); alone(); fresh();
    printf("SV/folder_empty\t%d\n", RemoveDirectoryW(folder)); return 0;
}
