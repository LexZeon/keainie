/* SPDX-License-Identifier: MIT
 * 微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION、GetOverlappedResult、MoveFileExW。
 * Server 2025 的 WD/save_over 问过单次。只听文件名，连存三稿再取，哪些动作放在同一批？
 * --multi 交错存两件，另问先建两份临时稿、短缓冲时的分批。
 * --rotate 换临时名连存三次，第三次再用第一个名字。
 * --reverse 先建 x.tmp 再建 tmp，改名次序相反，问两种正名组合各怎样分批。
 * 在一次性空目录里跑。库：没有。 */
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <stdio.h>
#include <string.h>

static BOOL put(const WCHAR *name, BYTE value)
{
    HANDLE file = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    DWORD count = 0;
    BOOL ok = WriteFile(file, &value, 1, &count, NULL) && count == 1;
    return CloseHandle(file) && ok;
}

static BOOL records(const DWORD *words, DWORD n)
{
    const BYTE *p = (const BYTE *)words;
    printf(" [%lu", n);
    while (n) {
        if (n < 12) return FALSE;
        const FILE_NOTIFY_INFORMATION *f = (const void *)p;
        if (f->FileNameLength > n - 12 || (f->FileNameLength & 1)) return FALSE;
        printf(" %lu:%.*ls", f->Action, (int)(f->FileNameLength / 2), f->FileName);
        DWORD next = f->NextEntryOffset;
        if (!next) break;
        if (next < 12 + f->FileNameLength || next >= n || (next & 3)) return FALSE;
        p += next;
        n -= next;
    }
    printf("]");
    return TRUE;
}

enum pattern { SAME, MULTI, ROTATE };

static BOOL trial(enum pattern pattern, BOOL known, BOOL together, BOOL reverse, DWORD room)
{
    BOOL multi = pattern == MULTI;
    BOOL rotate = pattern == ROTATE;
    DWORD words[1024];
    if (!put(L"doc", 0) || (known && !put(L"tmp", 1))) return FALSE;
    if (multi && !put(L"index", 0)) return FALSE;
    if ((multi || rotate) && known && !put(L"x.tmp", 2)) return FALSE;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    if (dir == INVALID_HANDLE_VALUE) return FALSE;
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    BOOL ok = event != NULL;
    if (reverse) printf("%s/reverse/%lu", multi ? "MS" : "RT", room);
    else if (multi || rotate) printf("%s/known%d/together%d/%lu", multi ? "MS" : "RT", known, together, room);
    else printf("RS/known%d/%lu", known, room);
    for (int batch = 0; ok && batch < 20; ++batch) {
        OVERLAPPED ov = {0};
        ov.hEvent = event;
        ResetEvent(event);
        if (!ReadDirectoryChangesW(dir, words, room, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, NULL, &ov, NULL)) {
            printf(" start=%lu", GetLastError());
            ok = FALSE;
            break;
        }
        if (!batch) {
            BOOL prepared = !together || (reverse
                ? put(L"x.tmp", 2) && put(L"tmp", 1)
                : put(L"tmp", 1) && put(L"x.tmp", 2));
            if (!prepared) {
                printf(" prepare=%lu", GetLastError());
                ok = FALSE;
            }
            /* 轮换时只改第二稿的来源。多件先存正文、索引，再存索引、正文、索引。 */
            for (BYTE i = 1; ok && i <= (multi ? 5 : 3); ++i) {
                BOOL second = multi ? (i == 2 || i == 3 || i == 5) : (rotate && i == 2);
                const WCHAR *from = second ? L"x.tmp" : L"tmp";
                const WCHAR *to = multi && second ? L"index" : L"doc";
                BOOL existing = (known || together) && i <= (pattern == SAME ? 1 : 2);
                if ((!existing && !put(from, i)) || !MoveFileExW(from, to, MOVEFILE_REPLACE_EXISTING)) {
                    printf(" save%u=%lu", (unsigned)i, GetLastError());
                    ok = FALSE;
                    break;
                }
            }
        }
        DWORD wait = WaitForSingleObject(event, batch ? 300 : 2000), n = 0;
        if (wait != WAIT_OBJECT_0) CancelIoEx(dir, &ov);
        if (!GetOverlappedResult(dir, &ov, &n, TRUE)) {
            DWORD error = GetLastError();
            if (wait == WAIT_TIMEOUT && error == ERROR_OPERATION_ABORTED) {
                printf(" quiet");
                break;
            }
            printf(" error=%lu", error);
            break;
        }
        if (n > room || !records(words, n)) ok = FALSE;
        if (batch == 19) printf(" limit");
    }
    puts("");
    if (event) CloseHandle(event);
    CloseHandle(dir);
    if (!DeleteFileW(L"tmp") && GetLastError() != ERROR_FILE_NOT_FOUND) ok = FALSE;
    if (pattern != SAME && !DeleteFileW(L"x.tmp") && GetLastError() != ERROR_FILE_NOT_FOUND) ok = FALSE;
    if (multi && !DeleteFileW(L"index")) ok = FALSE;
    return DeleteFileW(L"doc") && ok;
}

int main(int argc, char **argv)
{
    enum pattern pattern = SAME;
    BOOL reverse = argc == 2 && !strcmp(argv[1], "--reverse");
    if (argc == 2 && !strcmp(argv[1], "--multi")) pattern = MULTI;
    else if (argc == 2 && !strcmp(argv[1], "--rotate")) pattern = ROTATE;
    else if (argc != 1 && !reverse) return 2;
    WCHAR name[64];
    swprintf(name, 64, L"resave-%lu", GetCurrentProcessId());
    if (!CreateDirectoryW(name, NULL) || !SetCurrentDirectoryW(name)) return 2;
    const DWORD room[] = {4096, 160, 80};
    BOOL ok = TRUE;
    if (reverse) {
        for (int i = 0; ok && i < 3; ++i)
            ok = trial(MULTI, FALSE, TRUE, TRUE, room[i]) && trial(ROTATE, FALSE, TRUE, TRUE, room[i]);
    } else {
        for (int mode = 0; ok && mode < (pattern == SAME ? 2 : 3); ++mode)
            for (int i = 0; ok && i < 3; ++i)
                ok = trial(pattern, mode == 1, mode == 2, FALSE, room[i]);
    }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(name) && ok ? 0 : 2;
}
