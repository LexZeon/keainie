/* SPDX-License-Identifier: MIT
 * 微软 MoveFileExW、CreateHardLinkW。两个整路径在同一目录，和另一线程换目录同时做。
 * 每轮只换一次，按目录自己的稿子判断。只在新建的空目录运行，不改旧题和计分。
 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HANDLE start, done;
static volatile LONG finish;
static BOOL draft;
static DWORD draft_error;
static DWORD WINAPI shift(void *unused)
{
    (void)unused;
    for (;;) {
        if (WaitForSingleObject(start, INFINITE) != WAIT_OBJECT_0) return 1;
        if (InterlockedCompareExchange(&finish, 0, 0)) return 0;
        if (draft) {
            draft_error = MoveFileExW(L"x\\next", L"x\\doc", MOVEFILE_REPLACE_EXISTING) ? 0 : GetLastError();
        }
        if (MoveFileExW(L"x", L"moved", 0)) MoveFileExW(L"other", L"x", 0);
        if (!SetEvent(done)) return 3;
    }
}

static BOOL put(const WCHAR *path, char ch)
{
    DWORD n;
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = WriteFile(f, &ch, 1, &n, NULL) && n == 1;
    return CloseHandle(f) && ok;
}

static char take(const WCHAR *dir, const WCHAR *name, DWORD *links)
{
    WCHAR path[32];
    DWORD n;
    char ch;
    swprintf(path, 32, L"%ls\\%ls", dir, name);
    HANDLE f = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    BOOL ok = ReadFile(f, &ch, 1, &n, NULL) && n == 1;
    if (links) {
        BY_HANDLE_FILE_INFORMATION info;
        if (GetFileInformationByHandle(f, &info)) *links = info.nNumberOfLinks;
    }
    CloseHandle(f);
    return DeleteFileW(path) && ok ? ch : '?';
}

static BOOL full(const WCHAR *path, WCHAR *out)
{
    DWORD n = GetFullPathNameW(path, MAX_PATH, out, NULL);
    return n && n < MAX_PATH;
}

/* --new 按 MoveFileExW 不给覆盖标志。原目录里 doc 空着，换入的目录分空名和已有新稿两种。 */
/* --link 问 CreateHardLinkW。另一目录的 doc 或者空着，或者本来就是它自己 tmp 的另一个名字。
 * 同目录建成后 tmp 和 doc 都要在。失败也要查两个目录，另一个已有的 doc 不能消失或换稿。 */
static int run(BOOL fresh, BOOL variant, BOOL linking)
{
    BOOL alias = !fresh && variant;
    BOOL occupied = !fresh || variant;
    const char *label = linking ? "link occupied" : fresh ? "new occupied" : "cover alias";
    char previous = !occupied ? '-' : alias ? 'a' : linking ? 'B' : 'b';
    WCHAR from[MAX_PATH], to[MAX_PATH];
    int both = 0, first = 0, second = 0, failed = 0, other = 0;
    if (!full(L"x\\tmp", from) || !full(L"x\\doc", to)) return 1;
    DWORD begin = GetTickCount();
    for (int i = 0; i < 500 && GetTickCount() - begin < 12000; ++i) {
        if (!CreateDirectoryW(L"x", NULL) || !CreateDirectoryW(L"other", NULL) ||
            !put(from, 'A') || (!fresh && !put(to, 'a')) || !put(L"other\\tmp", 'B') ||
            (occupied && !(alias || linking ? CreateHardLinkW(L"other\\doc", linking ? L"other\\tmp" : to, NULL)
                                           : put(L"other\\doc", 'b')))) return 2;
        if (!SetEvent(start)) return 3;
        if (i % 2) SwitchToThread();
        BOOL ok = linking ? CreateHardLinkW(to, from, NULL) : MoveFileExW(from, to, fresh ? 0 : MOVEFILE_REPLACE_EXISTING);
        DWORD error = ok ? 0 : GetLastError();
        if (WaitForSingleObject(done, 5000) != WAIT_OBJECT_0) return 4;
        BOOL moved = GetFileAttributesW(L"moved") != INVALID_FILE_ATTRIBUTES;
        BOOL replaced = GetFileAttributesW(L"other") == INVALID_FILE_ATTRIBUTES;
        const WCHAR *a = moved ? L"moved" : L"x", *b = replaced ? L"x" : L"other";
        if (moved && replaced) both++;
        /* GetFileInformationByHandle。各目录先问 tmp 有几个名字，再清本目录的 doc。 */
        DWORD na = 0, nb = 0;
        char t = take(a, L"tmp", linking ? &na : NULL), d = take(a, L"doc", NULL);
        char u = take(b, L"tmp", linking ? &nb : NULL), e = take(b, L"doc", NULL);
        BOOL old_a = t == 'A' && d == (fresh ? '-' : 'a') && (!linking || na == 1);
        BOOL old_b = u == 'B' && e == previous && (!linking || nb == (occupied ? 2u : 1u));
        BOOL done_a = d == 'A' && (linking ? t == 'A' && na == 2 : t == '-');
        BOOL done_b = e == 'B' && (linking ? u == 'B' && nb == 2 : u == '-');
        if (error && old_a && old_b) failed++;
        else if (!error && done_a && old_b) first++;
        else if (!error && replaced && !(fresh && occupied) && done_b && old_a) second++;
        else if (++other <= 5) {
            printf("detail %s=%d moved=%d replaced=%d error=%lu A=%c%c B=%c%c",
                   linking ? "link" : fresh ? "occupied" : "alias", variant, moved, replaced, error, t, d, u, e);
            if (linking) printf(" links=%lu,%lu", na, nb);
            putchar('\n');
        }
        if (!RemoveDirectoryW(a) || !RemoveDirectoryW(b)) return 5;
    }
    printf("%s=%d swapped=%d A=%d B=%d failed=%d other=%d\n",
           label, variant, both, first, second, failed, other);
    return 0;
}

/* MoveFileExW、SetFileAttributesW。把一份只读稿换到正名，再换目录。只记结果，
 * 不预定两个整路径解析和两次替换的先后。事件交接后才读 draft_error 和清理。 */
static int with_draft(void)
{
    WCHAR from[MAX_PATH], to[MAX_PATH];
    if (!full(L"x\\tmp", from) || !full(L"x\\doc", to)) return 12;
    DWORD begin = GetTickCount();
    for (int i = 0; i < 200 && GetTickCount() - begin < 10000; ++i) {
        if (!CreateDirectoryW(L"x", NULL) || !CreateDirectoryW(L"other", NULL) ||
            !put(from, 'A') || !put(to, 'a') || !put(L"x\\next", 'N') ||
            !SetFileAttributesW(L"x\\next", FILE_ATTRIBUTE_READONLY) ||
            !put(L"other\\tmp", 'B') || !put(L"other\\doc", 'b')) return 13;
        if (!SetEvent(start)) return 14;
        if (i % 2) SwitchToThread();
        DWORD error = MoveFileExW(from, to, MOVEFILE_REPLACE_EXISTING) ? 0 : GetLastError();
        if (WaitForSingleObject(done, 5000) != WAIT_OBJECT_0) return 15;
        BOOL moved = GetFileAttributesW(L"moved") != INVALID_FILE_ATTRIBUTES;
        BOOL replaced = GetFileAttributesW(L"other") == INVALID_FILE_ATTRIBUTES;
        const WCHAR *a = moved ? L"moved" : L"x", *b = replaced ? L"x" : L"other";
        WCHAR path[32];
        swprintf(path, 32, L"%ls\\%ls", a, draft_error ? L"next" : L"doc");
        DWORD attr = GetFileAttributesW(path);
        if (attr == INVALID_FILE_ATTRIBUTES) return 16;
        BOOL ro = !!(attr & FILE_ATTRIBUTE_READONLY);
        if (ro && !SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL)) return 17;
        char t = take(a, L"tmp", NULL), d = take(a, L"doc", NULL), n = take(a, L"next", NULL);
        char u = take(b, L"tmp", NULL), e = take(b, L"doc", NULL);
        printf("draft moved=%d replaced=%d error=%lu next=%lu ro=%d A=%c%c%c B=%c%c\n",
               moved, replaced, error, draft_error, ro, t, d, n, u, e);
        if (t == '?' || d == '?' || n == '?' || u == '?' || e == '?' ||
            !RemoveDirectoryW(a) || !RemoveDirectoryW(b)) return 18;
    }
    return 0;
}

int main(int argc, char **argv)
{
    BOOL linking = argc == 2 && !strcmp(argv[1], "--link");
    BOOL fresh = linking || (argc == 2 && !strcmp(argv[1], "--new"));
    draft = argc == 2 && !strcmp(argv[1], "--draft");
    if (argc != 1 && !fresh && !draft) return 11;
    if (!CreateDirectoryW(L"cover-parent", NULL) || !SetCurrentDirectoryW(L"cover-parent")) return 6;
    start = CreateEventW(NULL, FALSE, FALSE, NULL);
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!start || !done) return 7;
    HANDLE worker = CreateThread(NULL, 0, shift, NULL, 0, NULL);
    if (!worker) return 8;
    int result = draft ? with_draft() : run(fresh, FALSE, linking);
    if (!draft && !result) result = run(fresh, TRUE, linking);
    InterlockedExchange(&finish, 1);
    if (!SetEvent(start) || WaitForSingleObject(worker, 5000) != WAIT_OBJECT_0) return 9;
    CloseHandle(worker);
    CloseHandle(start);
    CloseHandle(done);
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"cover-parent")) return result ? result : 10;
    return result;
}
