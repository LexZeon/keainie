/* SPDX-License-Identifier: MIT
 * 盯文件夹时只要「建立时间」「看过的时间」这两种（文档「ReadDirectoryChangesW」的 FILE_NOTIFY_CHANGE_CREATION、FILE_NOTIFY_CHANGE_LAST_ACCESS）：
 * 改哪个时间、写、读、改属性、建新的、改名，各说不说。一种条件盯一个新文件夹，一件事做完等半秒看来了什么。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static WCHAR root[MAX_PATH];
static char got[4096]; static OVERLAPPED over; static HANDLE folder;

static const WCHAR *path(const WCHAR *name) { static WCHAR out[2][MAX_PATH]; static int turn; WCHAR *p = out[turn ^= 1]; lstrcpyW(p, root); lstrcatW(p, L"\\"); lstrcatW(p, name); return p; }

/* 哪几个时间：1 建立，2 看过，4 写过。日子从 2001 年起往后数 `day` 天 */
static void times(const WCHAR *name, int which, int day)
{
    ULARGE_INTEGER t; FILETIME f; HANDLE h = CreateFileW(path(name), FILE_WRITE_ATTRIBUTES, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    t.QuadPart = 126227808000000000ull + day * 864000000000ull; f.dwLowDateTime = t.LowPart; f.dwHighDateTime = t.HighPart;
    if (!SetFileTime(h, which & 1 ? &f : NULL, which & 2 ? &f : NULL, which & 4 ? &f : NULL)) printf(" set=%lu", GetLastError());
    CloseHandle(h);
}
static void put(const WCHAR *name, int bytes) { DWORD n; HANDLE h = CreateFileW(path(name), GENERIC_WRITE, 7, NULL, OPEN_ALWAYS, 0, NULL); SetFilePointer(h, 0, NULL, FILE_END); if (bytes) WriteFile(h, "0123456789", bytes, &n, NULL); CloseHandle(h); }
static void look(const WCHAR *name) { char some[16]; DWORD n; HANDLE h = CreateFileW(path(name), GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); ReadFile(h, some, sizeof(some), &n, NULL); CloseHandle(h); }

static void ask(DWORD filter) { ResetEvent(over.hEvent); if (!ReadDirectoryChangesW(folder, got, sizeof(got), FALSE, filter, NULL, &over, NULL)) printf(" ask=%lu", GetLastError()); }

/* 半秒里来的都写出来；同一样连着来几回的只写一回 */
static void heard(DWORD filter)
{
    char last[300] = ""; int any = 0;
    while (WaitForSingleObject(over.hEvent, 500) == WAIT_OBJECT_0) {
        DWORD n = 0; char *at = got; GetOverlappedResult(folder, &over, &n, FALSE);
        while (n) {
            FILE_NOTIFY_INFORMATION *e = (FILE_NOTIFY_INFORMATION *)at; char text[300];
            snprintf(text, sizeof(text), " %lu:%.*ls", e->Action, (int)(e->FileNameLength / 2), e->FileName);
            if (strcmp(text, last)) printf("%s", text);
            strcpy(last, text); any = 1;
            if (!e->NextEntryOffset) break;
            at += e->NextEntryOffset;
        }
        ask(filter);
    }
    if (!any) printf(" none");
    printf("\n"); fflush(stdout);
}

static void one(const char *name, DWORD filter)
{
    static const char *const acts[] = { "created", "accessed", "written", "all", "again", "content", "read", "attributes", "new", "new_full", "folder_created", "rename", "delete" };
    int i; WCHAR temp[MAX_PATH]; static int turn;
    GetTempPathW(MAX_PATH, temp); wsprintfW(root, L"%skeainie-time-%lu-%d", temp, GetCurrentProcessId(), turn++);
    CreateDirectoryW(root, NULL); put(L"a.txt", 5); put(L"b.txt", 5); CreateDirectoryW(path(L"sub"), NULL); Sleep(1500);
    folder = CreateFileW(root, FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    ask(filter);
    for (i = 0; i < (int)(sizeof(acts) / sizeof(*acts)); i++) {
        printf("答 WT/%s_%s", name, acts[i]);
        switch (i) {
        case 0: times(L"a.txt", 1, 10); break;
        case 1: times(L"a.txt", 2, 20); break;
        case 2: times(L"a.txt", 4, 30); break;
        case 3: times(L"b.txt", 7, 40); break;
        case 4: times(L"b.txt", 7, 40); break; /* 和现在的一样 */
        case 5: put(L"a.txt", 3); break;
        case 6: look(L"b.txt"); break;
        case 7: SetFileAttributesW(path(L"b.txt"), FILE_ATTRIBUTE_READONLY); break;
        case 8: put(L"c.txt", 0); break;
        case 9: put(L"d.txt", 7); break;
        case 10: times(L"sub", 1, 50); break;
        case 11: MoveFileW(path(L"c.txt"), path(L"e.txt")); break;
        case 12: DeleteFileW(path(L"d.txt")); break;
        }
        heard(filter);
    }
    CancelIo(folder); WaitForSingleObject(over.hEvent, 1000); CloseHandle(folder);
    SetFileAttributesW(path(L"b.txt"), FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(path(L"a.txt")); DeleteFileW(path(L"b.txt")); DeleteFileW(path(L"e.txt")); RemoveDirectoryW(path(L"sub")); RemoveDirectoryW(root);
}

int main(void)
{
    over.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    one("creation", FILE_NOTIFY_CHANGE_CREATION);
    one("access", FILE_NOTIFY_CHANGE_LAST_ACCESS);
    return 0;
}
