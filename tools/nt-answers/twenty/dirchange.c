/* SPDX-License-Identifier: MIT
 * 文档「ReadDirectoryChangesExW」「FILE_NOTIFY_EXTENDED_INFORMATION」：盯文件夹的变化，一条记录里连时间、大小、属性、文件号都带上。
 * 库：-lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

typedef struct { DWORD next, action; LARGE_INTEGER made, wrote, changed, read, allocated, size; DWORD attributes, tag; LARGE_INTEGER id, parent; DWORD bytes; WCHAR name[1]; } EXTENDED;
typedef BOOL (WINAPI *READ)(HANDLE, void *, DWORD, BOOL, DWORD, DWORD *, OVERLAPPED *, LPOVERLAPPED_COMPLETION_ROUTINE, int);
static READ get;
static WCHAR home[MAX_PATH]; static HANDLE dir; static OVERLAPPED o;
static union { BYTE b[65536]; ULONG64 align; } u;
#define ALL (FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SECURITY)

static void path(WCHAR *to, const WCHAR *name) { swprintf(to, MAX_PATH, L"%ls\\%ls", home, name); }
static void make(const WCHAR *name, DWORD bytes) { WCHAR p[MAX_PATH]; HANDLE h; DWORD n; static BYTE z[9000]; path(p, name); h = CreateFileW(p, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL); if (bytes) WriteFile(h, z, bytes, &n, NULL); CloseHandle(h); }

static void facts(const WCHAR *name, BY_HANDLE_FILE_INFORMATION *f) { WCHAR p[MAX_PATH]; HANDLE h; memset(f, 0, sizeof *f); path(p, name); h = CreateFileW(p, 0, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); if (h != INVALID_HANDLE_VALUE) { GetFileInformationByHandle(h, f); CloseHandle(h); } }
static ULONG64 wide(DWORD high, DWORD low) { return (ULONG64)high << 32 | low; }

static BOOL start(DWORD filter, int class, DWORD room, BOOL subtree) { ResetEvent(o.hEvent); o.Internal = 0x77; SetLastError(7); return get(dir, u.b, room, subtree, filter, NULL, &o, NULL, class); }

static void show(const char *what, int class) {
    DWORD got = 0x77; BOOL ok; BY_HANDLE_FILE_INFORMATION f, folder; BYTE *p = u.b;
    if (WaitForSingleObject(o.hEvent, 3000)) { printf("%s 没等到\n", what); CancelIo(dir); GetOverlappedResult(dir, &o, &got, TRUE); return; }
    SetLastError(7); ok = GetOverlappedResult(dir, &o, &got, FALSE); printf("%s %d 错%lu 有%d\n", what, ok, ok ? 0 : GetLastError(), got > 0);
    if (!ok || !got) return;
    facts(L".", &folder);
    for (;;) {
        EXTENDED *e = (EXTENDED *)p; WCHAR name[MAX_PATH] = {0};
        if (class == 1) { FILE_NOTIFY_INFORMATION *i = (FILE_NOTIFY_INFORMATION *)p; memcpy(name, i->FileName, i->FileNameLength); printf("  动作%lu %ls 长%lu\n", i->Action, name, i->FileNameLength); if (!i->NextEntryOffset) break; p += i->NextEntryOffset; continue; }
        memcpy(name, e->name, e->bytes); facts(name, &f);
        printf("  动作%lu %ls 字节%lu 步%% 8=%lu 最小步%d 属性%lx 标记%lx 大小%lld 占%lld", e->action, name, e->bytes, e->next % 8, !e->next || e->next == ((FIELD_OFFSET(EXTENDED, name) + e->bytes + 7) & ~7u), e->attributes, e->tag, e->size.QuadPart, e->allocated.QuadPart);
        if (f.dwFileAttributes) printf(" 号对%d 造对%d 写对%d 读零%d 变零%d", (ULONG64)e->id.QuadPart == wide(f.nFileIndexHigh, f.nFileIndexLow), (ULONG64)e->made.QuadPart == wide(f.ftCreationTime.dwHighDateTime, f.ftCreationTime.dwLowDateTime), (ULONG64)e->wrote.QuadPart == wide(f.ftLastWriteTime.dwHighDateTime, f.ftLastWriteTime.dwLowDateTime), !e->read.QuadPart, !e->changed.QuadPart);
        else printf(" 没了 号零%d 造零%d 写零%d", !e->id.QuadPart, !e->made.QuadPart, !e->wrote.QuadPart);
        printf(" 上级对%d\n", (ULONG64)e->parent.QuadPart == wide(folder.nFileIndexHigh, folder.nFileIndexLow));
        if (!e->next) break; p += e->next;
    }
}

static DWORD called, called_bytes;
static void CALLBACK done(DWORD error, DWORD bytes, OVERLAPPED *x) { called = error + 1; called_bytes = bytes; (void)x; }

int main(int argc, char **argv) { setvbuf(stdout, NULL, _IONBF, 0);
    const char *what = argc > 1 ? argv[1] : "each"; WCHAR p[MAX_PATH], p2[MAX_PATH]; DWORD got; BOOL ok;
    get = (READ)(void *)GetProcAddress(GetModuleHandleA("kernel32"), "ReadDirectoryChangesExW"); printf("有 %d\n", get != NULL); if (!get) { fflush(stdout); return 0; }
    GetTempPathW(MAX_PATH, home); wcscat(home, L"keainie-dirchange"); CreateDirectoryW(home, NULL); make(L"old.txt", 5); path(p, L"sub"); CreateDirectoryW(p, NULL); Sleep(300);
    dir = CreateFileW(home, FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | (strcmp(what, "sync") ? FILE_FLAG_OVERLAPPED : 0), NULL); o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!strcmp(what, "each")) {
        start(ALL, 2, sizeof u, TRUE); make(L"new.txt", 0); show("造", 2); Sleep(200); start(ALL, 2, sizeof u, TRUE); Sleep(100); CancelIo(dir); GetOverlappedResult(dir, &o, &got, TRUE);
        start(FILE_NOTIFY_CHANGE_SIZE, 2, sizeof u, TRUE); make(L"old.txt", 5000); show("写", 2); Sleep(300); CancelIo(dir);
        start(FILE_NOTIFY_CHANGE_ATTRIBUTES, 2, sizeof u, TRUE); show("剩", 2);
        start(FILE_NOTIFY_CHANGE_FILE_NAME, 2, sizeof u, TRUE); path(p, L"new.txt"); path(p2, L"named.txt"); MoveFileW(p, p2); show("改名", 2);
        start(FILE_NOTIFY_CHANGE_FILE_NAME, 2, sizeof u, TRUE); DeleteFileW(p2); show("删", 2);
        start(FILE_NOTIFY_CHANGE_DIR_NAME, 2, sizeof u, TRUE); path(p, L"folder"); CreateDirectoryW(p, NULL); show("造夹", 2);
        start(FILE_NOTIFY_CHANGE_DIR_NAME, 2, sizeof u, TRUE); RemoveDirectoryW(p); show("删夹", 2);
    } else if (!strncmp(what, "mix", 3)) {
        /* 头一回要哪一种，后来换了要哪一种：记录照哪一种摆 */
        int first = what[3] - '0';
        for (int i = 0; i < 2; i++) { DWORD *w = (DWORD *)u.b; int class = i ? 3 - first : first; memset(&u, 0, sizeof u); start(FILE_NOTIFY_CHANGE_FILE_NAME, class, sizeof u, FALSE); make(i ? L"b.txt" : L"a.txt", 0); WaitForSingleObject(o.hEvent, 3000); printf("要%d 动作%lu 短的摆法%d 长的摆法%d\n", class, w[1], w[2] == 10, w[20] == 10); }
        path(p, L"a.txt"); DeleteFileW(p); path(p, L"b.txt"); DeleteFileW(p); Sleep(200);
    } else if (!strcmp(what, "odd")) {
        static const int kinds[] = {0, 1, 2, 3, 4, 5, -1};
        for (int i = 0; i < 7; i++) { ok = start(FILE_NOTIFY_CHANGE_FILE_NAME, kinds[i], sizeof u, FALSE); printf("类%d %d 错%lu\n", kinds[i], ok, GetLastError()); if (ok) { CancelIo(dir); ok = GetOverlappedResult(dir, &o, &got, TRUE); printf("  取消 %d 错%lu\n", ok, GetLastError()); } }
        ok = start(FILE_NOTIFY_CHANGE_FILE_NAME, 2, 40, FALSE); printf("太小 %d 错%lu\n", ok, GetLastError()); if (ok) { make(L"tiny.txt", 0); show("太小", 2); path(p, L"tiny.txt"); DeleteFileW(p); }
        Sleep(200); ok = start(0, 2, sizeof u, FALSE); printf("不筛 %d 错%lu\n", ok, GetLastError());
        ok = start(FILE_NOTIFY_CHANGE_FILE_NAME, 2, 0, FALSE); printf("零 %d 错%lu\n", ok, GetLastError()); if (ok) { make(L"zero.txt", 0); show("零", 2); path(p, L"zero.txt"); DeleteFileW(p); }
        SetLastError(7); ok = get(INVALID_HANDLE_VALUE, u.b, 1000, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, NULL, &o, NULL, 2); printf("坏柄 %d 错%lu\n", ok, GetLastError());
    } else if (!strcmp(what, "routine")) {
        SetLastError(7); ok = get(dir, u.b, sizeof u, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, NULL, &o, done, 2); printf("开 %d 错%lu\n", ok, GetLastError()); make(L"call.txt", 3); got = SleepEx(3000, TRUE);
        printf("叫 %lu 错%lu 有%d 动作%lu\n", got, called - 1, called_bytes > 0, ((EXTENDED *)u.b)->action); path(p, L"call.txt"); DeleteFileW(p);
    } else if (!strcmp(what, "deep")) {
        start(FILE_NOTIFY_CHANGE_FILE_NAME, 2, sizeof u, TRUE); make(L"sub\\in.txt", 7); WaitForSingleObject(o.hEvent, 3000); { EXTENDED *e = (EXTENDED *)u.b; BY_HANDLE_FILE_INFORMATION f; WCHAR name[99] = {0}; memcpy(name, e->name, e->bytes); facts(L"sub", &f); printf("深 动作%lu %ls 上级是夹%d\n", e->action, name, (ULONG64)e->parent.QuadPart == wide(f.nFileIndexHigh, f.nFileIndexLow)); }
        printf("删以前\n"); path(p, L"sub\\in.txt"); DeleteFileW(p); printf("删以后\n"); Sleep(200); printf("等过\n");
    }
    path(p, L"old.txt"); DeleteFileW(p); path(p, L"sub"); RemoveDirectoryW(p); CloseHandle(dir); RemoveDirectoryW(home);
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
