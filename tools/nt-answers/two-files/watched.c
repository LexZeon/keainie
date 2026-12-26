/* SPDX-License-Identifier: MIT
 * 文件夹有人盯着（文档「ReadDirectoryChangesW」）时，删、改名、存盘各报什么：刚建就删的，删了马上写回同名的，搬出去、搬进来的，
 * 两个子文件夹里同时改名的，写临时文件再盖上去的，没改成的。
 * 每行一个答案：WD/<题>\t<几回>x <收到的，去掉父文件夹自己的「改了」>。
 * 库：没有 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ROUNDS 5
#define ALL 0x1f
static WCHAR top[MAX_PATH], root[MAX_PATH], outside[MAX_PATH];
static HANDLE dir; static OVERLAPPED ov; static BYTE buf[64000]; static DWORD filter; static BOOL deep;

/* 各条线程各一份，免得名字串了 */
static WCHAR *path(const WCHAR *base, const WCHAR *name) { static __thread WCHAR out[8][MAX_PATH]; static __thread int turn; WCHAR *o = out[turn = (turn + 1) % 8]; swprintf(o, MAX_PATH, L"%ls\\%ls", base, name); return o; }
#define AT(name) path(root, name)
#define AWAY(name) path(outside, name)
static void put(const WCHAR *to, const char *text) { DWORD n; HANDLE h = CreateFileW(to, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(h, text, strlen(text), &n, NULL); CloseHandle(h); }
static HANDLE named(const WCHAR *what) { return CreateFileW(what, DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, NULL); }
static void gone(const WCHAR *what) { FILE_DISPOSITION_INFO d = {TRUE}; HANDLE h = named(what); SetFileInformationByHandle(h, FileDispositionInfo, &d, sizeof d); CloseHandle(h); }
static DWORD moved(const WCHAR *from, const WCHAR *to, BOOL over)
{
    BYTE room[sizeof(FILE_RENAME_INFO) + MAX_PATH * 2] = {0}; FILE_RENAME_INFO *r = (void *)room; HANDLE h = named(from); DWORD e;
    r->ReplaceIfExists = over; r->FileNameLength = lstrlenW(to) * 2; lstrcpyW(r->FileName, to);
    e = SetFileInformationByHandle(h, FileRenameInfo, r, sizeof room) ? 0 : GetLastError(); CloseHandle(h); return e;
}

static void ask(void) { ResetEvent(ov.hEvent); ReadDirectoryChangesW(dir, buf, sizeof buf, deep, filter, NULL, &ov, NULL); }
static void begin(DWORD what, BOOL subtree)
{
    filter = what; deep = subtree;
    dir = CreateFileW(root, FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL); ask(); Sleep(100);
}
static void end(void) { DWORD n; CancelIoEx(dir, &ov); GetOverlappedResult(dir, &ov, &n, TRUE); CloseHandle(dir); CloseHandle(ov.hEvent); }
/* 收到静下来为止，写进 line；答头一件等了多久。一样的接连两件算一件（写一次报几回「改了」说不准） */
static DWORD heard(char *line, size_t size, DWORD quiet)
{
    DWORD from = GetTickCount(), first = 0, n; char last[80] = ""; *line = 0;
    while (WaitForSingleObject(ov.hEvent, quiet) == WAIT_OBJECT_0) {
        if (!first) first = GetTickCount() - from + 1;
        if (!GetOverlappedResult(dir, &ov, &n, FALSE) || !n) strncat(line, " lost", size - strlen(line) - 1);
        for (BYTE *p = buf; n;) {
            FILE_NOTIFY_INFORMATION *f = (void *)p; char one[80]; int at = snprintf(one, sizeof one, " %lu:%.*ls", f->Action, (int)(f->FileNameLength / 2), f->FileName);
            if (at > 0 && strcmp(one, " 3:sub") && strcmp(one, " 3:sub2") && strcmp(one, last)) { strncat(line, one, size - strlen(line) - 1); strcpy(last, one); }
            if (!f->NextEntryOffset) break;
            p += f->NextEntryOffset;
        }
        ask();
    }
    return first;
}
static char seen[ROUNDS][400]; static int times[ROUNDS], kinds;
static void tally(DWORD quiet)
{
    char line[400]; int i; heard(line, sizeof line, quiet);
    for (i = 0; i < kinds; i++) if (!strcmp(seen[i], line)) { times[i]++; return; }
    strcpy(seen[kinds], line); times[kinds++] = 1;
}
static void say(const char *name) { int i; printf("WD/%s\t", name); for (i = 0; i < kinds; i++) printf("%s%dx%s", i ? " | " : "", times[i], *seen[i] ? seen[i] : " nothing"); printf("\n"); fflush(stdout); kinds = 0; }
/* 做几回：先备好、等静下来，做一回，收，再收拾 */
#define TIMES(name, ready, act, after) do { char quiet[400]; for (int i = 0; i < ROUNDS; i++) { ready; if (*#ready) heard(quiet, sizeof quiet, 250); act; tally(250); after; if (*#after) heard(quiet, sizeof quiet, 250); } say(name); } while (0)

static DWORD WINAPI renamer(void *sub)
{
    for (int i = 0; i < 200; i++) { WCHAR a[60], b[60]; swprintf(a, 60, L"%ls\\r%d", (WCHAR *)sub, i); swprintf(b, 60, L"%ls\\s%d", (WCHAR *)sub, i); moved(AT(a), AT(b), FALSE); }
    return 0;
}
/* 两个子文件夹里同时改名：旧名字、新名字各报几个，说成删加建的几个。答 0 是一口气来得太多、程序给的地方放不下（真 Windows 也会），没数成 */
static int both(int last)
{
    static char line[60000]; const char *p; int old = 0, new = 0, odd = 0; HANDLE t[2]; WCHAR one[60];
    for (int i = 0; i < 200; i++) { swprintf(one, 60, L"sub\\r%d", i); put(AT(one), "x"); swprintf(one, 60, L"sub2\\r%d", i); put(AT(one), "x"); }
    Sleep(300); begin(ALL, TRUE);
    t[0] = CreateThread(NULL, 0, renamer, L"sub", 0, NULL); t[1] = CreateThread(NULL, 0, renamer, L"sub2", 0, NULL);
    heard(line, sizeof line, 600); WaitForMultipleObjects(2, t, TRUE, INFINITE); CloseHandle(t[0]); CloseHandle(t[1]); end();
    for (p = line; (p = strchr(p, ':')); p++) { if (p[-1] == '4') old++; else if (p[-1] == '5') new++; else if (p[-1] != '3') odd++; }
    if (strstr(line, "lost") && last) printf("info_two_folders\tlost\n");
    else if (!strstr(line, "lost")) printf("WD/two_folders_renaming\told=%d new=%d other=%d\n", old, new, odd);
    for (int i = 0; i < 200; i++) { swprintf(one, 60, L"sub\\s%d", i); DeleteFileW(AT(one)); swprintf(one, 60, L"sub2\\s%d", i); DeleteFileW(AT(one)); }
    return !strstr(line, "lost");
}

int main(void)
{
    WCHAR temp[MAX_PATH]; HANDLE h; char line[400]; DWORD slow, e = 0;
    GetTempPathW(MAX_PATH, temp); swprintf(top, MAX_PATH, L"%lswd-%lu", temp, GetCurrentProcessId());
    wcscpy(root, path(top, L"root")); wcscpy(outside, path(top, L"outside"));
    CreateDirectoryW(top, NULL); CreateDirectoryW(root, NULL); CreateDirectoryW(outside, NULL); CreateDirectoryW(AT(L"sub"), NULL); CreateDirectoryW(AT(L"sub2"), NULL);
    put(AT(L"doc"), "old text"); put(AT(L"sub\\doc"), "old text"); Sleep(1200);

    begin(ALL, FALSE);
    TIMES("temp_delete_on_close", , h = CreateFileW(AT(L"t"), GENERIC_WRITE | DELETE, 7, NULL, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE, NULL); CloseHandle(h), );
    TIMES("made_then_gone_by_handle", , put(AT(L"t"), "x"); gone(AT(L"t")), );
    TIMES("made_then_DeleteFile", , put(AT(L"t"), "x"); DeleteFileW(AT(L"t")), );
    TIMES("made_then_moved_out", , put(AT(L"t"), "x"); MoveFileW(AT(L"t"), AWAY(L"t")); DeleteFileW(AWAY(L"t")), );
    TIMES("folder_made_then_gone_by_handle", , CreateDirectoryW(AT(L"d"), NULL); gone(AT(L"d")), );
    TIMES("folder_made_then_RemoveDirectory", , CreateDirectoryW(AT(L"d"), NULL); RemoveDirectoryW(AT(L"d")), );
    TIMES("save_over", , put(AT(L"doc.tmp"), "new text"); moved(AT(L"doc.tmp"), AT(L"doc"), TRUE), );
    TIMES("save_delete_then_rename", , gone(AT(L"doc")); put(AT(L"doc.tmp"), "new text"); moved(AT(L"doc.tmp"), AT(L"doc"), FALSE), );
    TIMES("delete_then_write_back", , gone(AT(L"doc")); put(AT(L"doc"), "new text"), );
    TIMES("renamed_then_gone", put(AT(L"r"), "x"), moved(AT(L"r"), AT(L"s"), FALSE); gone(AT(L"s")), );
    TIMES("case_only", , MoveFileW(AT(L"doc"), AT(L"DOC")), MoveFileW(AT(L"DOC"), AT(L"doc")));
    put(AT(L".keainie-notes.tmp"), "x"); tally(250); say("a_name_like_a_temporary"); DeleteFileW(AT(L".keainie-notes.tmp")); tally(250); say("a_name_like_a_temporary_gone");
    /* 改不成的：目标开着、不许删；目标在不存在的文件夹里 */
    h = CreateFileW(AT(L"doc"), GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL); put(AT(L"new"), "x"); heard(line, sizeof line, 250);
    e = moved(AT(L"new"), AT(L"doc"), TRUE); tally(250); say("refused_over_open"); CloseHandle(h); printf("WD/refused_over_open_error\t%lu\n", e);
    e = moved(AT(L"new"), AT(L"none\\new"), TRUE); tally(250); say("refused_no_folder"); printf("WD/refused_no_folder_error\t%lu\n", e); DeleteFileW(AT(L"new"));
    end();

    begin(ALL, TRUE);
    TIMES("deep_gone_then_moved_in", put(AT(L"sub\\b"), "bbb"); put(AWAY(L"x"), "xx"), gone(AT(L"sub\\b")); MoveFileW(AWAY(L"x"), AT(L"sub\\c")), DeleteFileW(AT(L"sub\\c")));
    TIMES("deep_moved_out_then_moved_in", put(AT(L"sub\\b"), "bbb"); put(AWAY(L"x"), "xx"), MoveFileW(AT(L"sub\\b"), AWAY(L"y")); MoveFileW(AWAY(L"x"), AT(L"sub\\c")), DeleteFileW(AT(L"sub\\c")); DeleteFileW(AWAY(L"y")));
    TIMES("deep_save_over", , put(AT(L"sub\\doc.tmp"), "new text"); moved(AT(L"sub\\doc.tmp"), AT(L"sub\\doc"), TRUE), );
    end();
    for (int i = 0; i < 3 && !both(i == 2); i++) Sleep(300);

    /* 搬出去的多久听得到：静得下来的话都是一转眼，忙的时候也用不了半秒 */
    begin(ALL, TRUE); slow = 0;
    for (int i = 0; i < ROUNDS; i++) { DWORD took; put(AT(i % 2 ? L"sub\\m" : L"m"), "x"); heard(line, sizeof line, 250); moved(AT(i % 2 ? L"sub\\m" : L"m"), AWAY(L"m"), TRUE); took = heard(line, sizeof line, 450); if (!took) slow++; }
    printf("WD/moved_out_told_late\t%lu\n", slow); end();

    /* 只听内容的 */
    begin(FILE_NOTIFY_CHANGE_LAST_WRITE, FALSE);
    TIMES("contents_save_over", , put(AT(L"doc.tmp"), "new text"); moved(AT(L"doc.tmp"), AT(L"doc"), TRUE), );
    TIMES("contents_save_delete_then_rename", , gone(AT(L"doc")); put(AT(L"doc.tmp"), "new text"); moved(AT(L"doc.tmp"), AT(L"doc"), FALSE), );
    TIMES("contents_delete_then_write_back", , gone(AT(L"doc")); put(AT(L"doc"), "new text"), );
    TIMES("contents_DeleteFile_then_write_back", , DeleteFileW(AT(L"doc")); put(AT(L"doc"), "new text"), );
    end();

    DeleteFileW(AWAY(L"m")); DeleteFileW(AT(L"doc")); DeleteFileW(AT(L"sub\\doc")); RemoveDirectoryW(AT(L"sub")); RemoveDirectoryW(AT(L"sub2")); RemoveDirectoryW(root); RemoveDirectoryW(outside);
    printf("WD/folder_empty\t%d\n", RemoveDirectoryW(top));
    return 0;
}
