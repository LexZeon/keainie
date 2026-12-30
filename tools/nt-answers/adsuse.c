/* SPDX-License-Identifier: MIT
 * 附加流用起来：往流里抄、流开着时动文件、异步读写、只读和属性、文件夹上接着写、照流的句柄再开、带着流的空文件变成链接。
 * 接着 ads.c 问的，那份没问到的。微软公开文档「File Streams」「CopyFileW」「ReOpenFile」「FSCTL_SET_REPARSE_POINT」。
 * 每行一个答案：Adsuse/<问什么>\t<答案>。只在新建的 adsuse_work 里动。库：-lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static DWORD n;
static HANDLE open4(const WCHAR *name, DWORD access, DWORD share, DWORD how, DWORD flags)
{
    return CreateFileW(name, access, share, NULL, how, flags, NULL);
}
static DWORD put(const WCHAR *name, const char *text)
{
    HANDLE h = open4(name, GENERIC_WRITE, 7, CREATE_ALWAYS, 0);
    DWORD error = 0;
    if (h == INVALID_HANDLE_VALUE) return GetLastError();
    if (!WriteFile(h, text, (DWORD)strlen(text), &n, NULL)) error = GetLastError();
    CloseHandle(h);
    return error;
}
static const char *get(const WCHAR *name)
{
    static char text[8][80]; static int turn;
    char *to = text[turn++ % 8]; DWORD got = 0;
    HANDLE h = open4(name, GENERIC_READ, 7, OPEN_EXISTING, 0);
    if (h == INVALID_HANDLE_VALUE) { sprintf(to, "no(%lu)", GetLastError()); return to; }
    if (!ReadFile(h, to + 1, 60, &got, NULL)) sprintf(to, "unread(%lu)", GetLastError());
    else { to[0] = '"'; to[1 + got] = '"'; to[2 + got] = 0; }
    CloseHandle(h);
    return to;
}
static const char *list(const WCHAR *name)
{
    static char text[4][900]; static int turn;
    char *to = text[turn++ % 4], *at = to;
    WIN32_FIND_STREAM_DATA found;
    HANDLE h = FindFirstStreamW(name, FindStreamInfoStandard, &found, 0);
    if (h == INVALID_HANDLE_VALUE) { sprintf(to, "[no(%lu)]", GetLastError()); return to; }
    at += sprintf(at, "[");
    do at += sprintf(at, "%S=%lld ", found.cStreamName, found.StreamSize.QuadPart); while (FindNextStreamW(h, &found) && at - to < 700);
    sprintf(at - 1, "](%lu)", GetLastError());
    FindClose(h);
    return to;
}
static DWORD done(BOOL ok) { return ok ? 0 : GetLastError(); }
static void zap(const WCHAR *name) { SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL); if (!DeleteFileW(name)) RemoveDirectoryW(name); }
static void fresh(void) { zap(L"ff"); put(L"ff", "main"); put(L"ff:s", "stream"); put(L"ff:t", "two"); }
static NTSTATUS below(HANDLE root, const WCHAR *name, ACCESS_MASK access, ULONG how)
{
    UNICODE_STRING text; OBJECT_ATTRIBUTES about; IO_STATUS_BLOCK io; HANDLE h; NTSTATUS status;
    RtlInitUnicodeString(&text, name); InitializeObjectAttributes(&about, &text, OBJ_CASE_INSENSITIVE, root, NULL);
    status = NtCreateFile(&h, access | SYNCHRONIZE, &about, &io, NULL, 0, 7, how, FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    if (!status) CloseHandle(h);
    return status;
}
static VOID CALLBACK read_done(DWORD error, DWORD count, OVERLAPPED *over) { printf("Adsuse/apc_done\t%lu %lu\n", error, count); }

static void copies(void)
{
    DWORD error;
    /* 往一条流里抄：别的流、正文动不动 */
    fresh(); put(L"plain", "copied in");
    error = done(CopyFileW(L"plain", L"ff:in", FALSE)); printf("Adsuse/copy_in_new\t%lu %s %s %s\n", error, list(L"ff"), get(L"ff:in"), get(L"ff"));
    error = done(CopyFileW(L"plain", L"ff:s", FALSE)); printf("Adsuse/copy_in_over\t%lu %s %s %s\n", error, list(L"ff"), get(L"ff:s"), get(L"ff"));
    error = done(CopyFileW(L"plain", L"ff:s", TRUE)); printf("Adsuse/copy_in_exists\t%lu %s\n", error, list(L"ff"));
    error = done(CopyFileW(L"plain", L"absent:s", FALSE)); printf("Adsuse/copy_in_no_file\t%lu %s %s\n", error, list(L"absent"), get(L"absent:s")); zap(L"absent");
    put(L"plain:p", "p of plain");
    fresh(); error = done(CopyFileW(L"plain", L"ff:in", FALSE)); printf("Adsuse/copy_in_with_streams\t%lu %s %s %s\n", error, list(L"ff"), get(L"ff:in"), get(L"ff"));
    fresh(); error = done(CopyFileW(L"ff", L"ff:own", FALSE)); printf("Adsuse/copy_into_own_stream\t%lu %s %s\n", error, list(L"ff"), get(L"ff"));
    fresh(); error = done(CopyFileW(L"plain", L"ff::$DATA", FALSE)); printf("Adsuse/copy_in_default\t%lu %s %s\n", error, list(L"ff"), get(L"ff"));
    fresh(); error = done(CopyFileW(L"ff::$DATA", L"plain", FALSE)); printf("Adsuse/copy_from_default\t%lu %s %s\n", error, list(L"plain"), get(L"plain"));
    zap(L"plain");
    /* 目标带着流，抄的来源没有流：都去掉 */
    put(L"bare", "bare"); fresh(); error = done(CopyFileW(L"bare", L"ff", FALSE)); printf("Adsuse/copy_over_streams\t%lu %s\n", error, list(L"ff"));
    /* 来源、目标的一条流给人独占开着 */
    { HANDLE h; fresh(); h = open4(L"ff:s", GENERIC_READ, 0, OPEN_EXISTING, 0); error = done(CopyFileW(L"ff", L"out", FALSE)); printf("Adsuse/copy_busy_source\t%lu %s\n", error, list(L"out")); zap(L"out");
      error = done(CopyFileW(L"bare", L"ff", FALSE)); printf("Adsuse/copy_busy_target\t%lu %s %s\n", error, list(L"ff"), get(L"ff")); CloseHandle(h); }
    { HANDLE h; fresh(); h = open4(L"ff:s", GENERIC_READ, 7, OPEN_EXISTING, 0); error = done(CopyFileW(L"bare", L"ff", FALSE)); printf("Adsuse/copy_open_target\t%lu %s %s", error, list(L"ff"), get(L"ff")); CloseHandle(h); printf(" %s\n", list(L"ff")); }
    /* 目标忙着的那条正好和来源的同名；没有流的抄进自己的一条流 */
    { HANDLE h; put(L"bare:s", "from bare"); fresh(); h = open4(L"ff:s", GENERIC_READ, 0, OPEN_EXISTING, 0); error = done(CopyFileW(L"bare", L"ff", FALSE)); printf("Adsuse/copy_busy_same\t%lu %s %s\n", error, list(L"ff"), get(L"ff")); CloseHandle(h); }
    zap(L"bare"); put(L"bare", "bare"); error = done(CopyFileW(L"bare", L"bare:own", FALSE)); printf("Adsuse/copy_own\t%lu %s %s\n", error, list(L"bare"), get(L"bare:own"));
    /* 来源的属性、时间落不落到目标文件身上 */
    { FILETIME old = {0x12345678, 0x01c00000}, to; HANDLE h; fresh(); put(L"bare", "bare"); h = open4(L"bare", FILE_WRITE_ATTRIBUTES, 7, OPEN_EXISTING, 0); SetFileTime(h, NULL, NULL, &old); CloseHandle(h);
      SetFileAttributesW(L"bare", FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN); error = done(CopyFileW(L"bare", L"ff:in", FALSE)); h = open4(L"ff", FILE_READ_ATTRIBUTES, 7, OPEN_EXISTING, 0); GetFileTime(h, NULL, NULL, &to); CloseHandle(h);
      printf("Adsuse/copy_in_attributes\t%lu %lx time=%d", error, GetFileAttributesW(L"ff"), (int)CompareFileTime(&to, &old)); printf(" %s", list(L"ff")); printf(" %s\n", get(L"ff:in")); }
    zap(L"bare");
}

static void handles(void)
{
    HANDLE h, g; char text[80]; DWORD error; OVERLAPPED over = {0};
    BY_HANDLE_FILE_INFORMATION a = {0}, b = {0}; FILE_ID_INFO one = {0}, two = {0}; WCHAR name[400], *last;
    /* 异步开的 */
    fresh(); h = open4(L"ff:s", GENERIC_READ | GENERIC_WRITE, 7, OPEN_EXISTING, FILE_FLAG_OVERLAPPED);
    over.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL); over.Offset = 2; n = 0;
    error = done(ReadFile(h, text, 60, NULL, &over)); if (error == ERROR_IO_PENDING) error = 0; if (!error) error = done(GetOverlappedResult(h, &over, &n, TRUE)); printf("Adsuse/overlapped_read\t%lu %lu %.*s\n", error, n, (int)n, text);
    over.Offset = 4; error = done(WriteFile(h, "ZZZZ", 4, NULL, &over)); if (error == ERROR_IO_PENDING) error = 0; if (!error) error = done(GetOverlappedResult(h, &over, &n, TRUE)); printf("Adsuse/overlapped_write\t%lu %lu %s\n", error, n, get(L"ff:s"));
    over.Offset = 100; error = done(ReadFile(h, text, 60, NULL, &over)); if (error == ERROR_IO_PENDING) error = done(GetOverlappedResult(h, &over, &n, TRUE)); printf("Adsuse/overlapped_end\t%lu\n", error);
    over.Offset = over.OffsetHigh = 0xffffffff; error = done(WriteFile(h, "+", 1, NULL, &over)); if (error == ERROR_IO_PENDING) error = done(GetOverlappedResult(h, &over, &n, TRUE)); printf("Adsuse/overlapped_append\t%lu %s\n", error, get(L"ff:s"));
    over.Offset = over.OffsetHigh = 0; error = done(ReadFileEx(h, text, 60, &over, read_done)); printf("Adsuse/apc\t%lu\n", error); SleepEx(1000, TRUE);
    { HANDLE port = CreateIoCompletionPort(h, NULL, 7, 0); ULONG_PTR key = 0; OVERLAPPED *got = NULL; memset(&over, 0, sizeof(over)); n = 0; error = done(ReadFile(h, text, 3, NULL, &over)); if (error == ERROR_IO_PENDING) error = 0;
      if (!GetQueuedCompletionStatus(port, &n, &key, &got, 2000)) error = GetLastError();
      printf("Adsuse/port\t%lu %lu %lu %.*s\n", error, n, (DWORD)key, (int)n, text); CloseHandle(port); }
    CloseHandle(h);
    /* 说自己是谁 */
    fresh(); h = open4(L"ff:s", GENERIC_READ | GENERIC_WRITE, 7, OPEN_EXISTING, 0); g = open4(L"ff", GENERIC_READ, 7, OPEN_EXISTING, 0);
    GetFileInformationByHandle(h, &a); GetFileInformationByHandle(g, &b); printf("Adsuse/same_index\t%d\n", a.nFileIndexLow == b.nFileIndexLow && a.nFileIndexHigh == b.nFileIndexHigh && a.dwVolumeSerialNumber == b.dwVolumeSerialNumber);
    error = done(GetFileInformationByHandleEx(h, FileIdInfo, &one, sizeof(one))); GetFileInformationByHandleEx(g, FileIdInfo, &two, sizeof(two)); printf("Adsuse/same_id\t%lu %d\n", error, !memcmp(&one, &two, sizeof(one)));
    n = GetFinalPathNameByHandleW(h, name, 400, 0); last = n ? wcsrchr(name, '\\') : NULL; printf("Adsuse/final\t%S\n", last ? last : L"none");
    { FILETIME old = {0, 0x01c00000}, now = {0}; error = done(SetFileTime(h, NULL, NULL, &old)); GetFileTime(g, NULL, NULL, &now); printf("Adsuse/set_time\t%lu %d\n", error, (int)CompareFileTime(&old, &now)); }
    { FILE_BASIC_INFO info = {0}; info.FileAttributes = FILE_ATTRIBUTE_HIDDEN; error = done(SetFileInformationByHandle(h, FileBasicInfo, &info, sizeof(info))); printf("Adsuse/set_attributes\t%lu %lx\n", error, GetFileAttributesW(L"ff")); }
    { HANDLE again = ReOpenFile(h, GENERIC_READ, 7, 0); error = done(again != INVALID_HANDLE_VALUE); n = 0; if (!error) { ReadFile(again, text, 60, &n, NULL); CloseHandle(again); } printf("Adsuse/reopen\t%lu %.*s\n", error, (int)n, text); }
    printf("Adsuse/below_stream\t%08lx", below(h, L":t", GENERIC_READ, FILE_OPEN)); printf(" %08lx", below(h, L":n", GENERIC_WRITE, FILE_CREATE)); printf(" %08lx %s\n", below(h, L"", GENERIC_READ, FILE_OPEN), list(L"ff"));
    { HANDLE copy; DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS); SetFilePointer(h, 3, NULL, FILE_BEGIN); n = 0; ReadFile(copy, text, 60, &n, NULL); printf("Adsuse/duplicate\t%.*s\n", (int)n, text); CloseHandle(copy); }
    CloseHandle(g); CloseHandle(h);
    /* 流开着，正文给 CREATE_ALWAYS 换掉 */
    fresh(); h = open4(L"ff:s", GENERIC_READ | GENERIC_WRITE, 7, OPEN_EXISTING, 0); error = put(L"ff", "again"); n = 0; printf("Adsuse/main_replaced\t%lu", error); error = done(ReadFile(h, text, 60, &n, NULL)); printf(" %lu %lu", error, n); error = done(WriteFile(h, "x", 1, &n, NULL)); printf(" %lu", error); CloseHandle(h); printf(" %s\n", list(L"ff"));
    fresh(); h = open4(L"ff:s", GENERIC_READ, 7, OPEN_EXISTING, 0); put(L"ff", "again"); printf("Adsuse/main_replaced_listed\t%s", list(L"ff")); printf(" again=%s", get(L"ff:s")); CloseHandle(h); printf(" %s\n", list(L"ff"));
    /* 流开着写，这时文件设成只读 */
    fresh(); h = open4(L"ff:s", GENERIC_READ | GENERIC_WRITE, 7, OPEN_EXISTING, 0); SetFileAttributesW(L"ff", FILE_ATTRIBUTE_READONLY); error = done(WriteFile(h, "RO", 2, &n, NULL)); printf("Adsuse/read_only_later\t%lu %s", error, get(L"ff:s")); error = done(SetEndOfFile(h)); printf(" %lu %s\n", error, get(L"ff:s")); CloseHandle(h);
    printf("Adsuse/read_only_look\t%s", get(L"ff:s")); h = open4(L"ff:new", GENERIC_READ, 7, OPEN_ALWAYS, 0); printf(" always=%lu", done(h != INVALID_HANDLE_VALUE)); if (h != INVALID_HANDLE_VALUE) CloseHandle(h); h = open4(L"ff:s", GENERIC_READ, 7, OPEN_ALWAYS, 0); printf(" there=%lu", h != INVALID_HANDLE_VALUE ? 0 : GetLastError()); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    h = open4(L"ff:s", FILE_WRITE_ATTRIBUTES, 7, OPEN_EXISTING, 0); printf(" attributes=%lu", h != INVALID_HANDLE_VALUE ? 0 : GetLastError()); if (h != INVALID_HANDLE_VALUE) CloseHandle(h); h = open4(L"ff:s", DELETE, 7, OPEN_EXISTING, 0); printf(" remove=%lu\n", h != INVALID_HANDLE_VALUE ? 0 : GetLastError()); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    fresh(); SetFileAttributesW(L"ff", FILE_ATTRIBUTE_READONLY); error = done(DeleteFileW(L"ff:s")); printf("Adsuse/read_only_delete\t%lu", error); h = open4(L"ff:s", DELETE, 7, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE); printf(" on_close=%lu", done(h != INVALID_HANDLE_VALUE)); if (h != INVALID_HANDLE_VALUE) CloseHandle(h); printf(" %s\n", list(L"ff"));
    for (int i = 0; i < 6; i++) { static const DWORD access[] = {FILE_WRITE_DATA, FILE_APPEND_DATA, FILE_WRITE_EA, WRITE_DAC, GENERIC_READ, GENERIC_READ}, how[] = {OPEN_EXISTING, OPEN_EXISTING, OPEN_EXISTING, OPEN_EXISTING, TRUNCATE_EXISTING, CREATE_ALWAYS};
        h = open4(L"ff:s", access[i], 7, how[i], 0); printf("Adsuse/read_only_open_%d\t%lu\n", i, h != INVALID_HANDLE_VALUE ? 0 : GetLastError()); if (h != INVALID_HANDLE_VALUE) CloseHandle(h); }
    fresh(); h = open4(L"ff:s", DELETE, 7, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE); SetFileAttributesW(L"ff", FILE_ATTRIBUTE_READONLY); CloseHandle(h); printf("Adsuse/read_only_while_deleting\t%s\n", list(L"ff"));
    /* 系统自己的文件：只要读的 OPEN_ALWAYS 也不能给它添一条。名字每回不同，添上过的不算有 */
    { WCHAR name[80]; wsprintfW(name, L"C:\\Windows\\System32\\notepad.exe:adsuse%lu", GetTickCount()); h = open4(name, GENERIC_READ, 7, OPEN_ALWAYS, 0); }
    printf("Adsuse/system_file\t%lu\n", h != INVALID_HANDLE_VALUE ? 0 : GetLastError()); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    /* 连文件一起建，带着属性 */
    zap(L"ff"); h = open4(L"ff:s", GENERIC_WRITE, 7, CREATE_NEW, FILE_ATTRIBUTE_READONLY); error = done(h != INVALID_HANDLE_VALUE); if (!error) { error = done(WriteFile(h, "born", 4, &n, NULL)); CloseHandle(h); } printf("Adsuse/born_read_only\t%lu %lx %s\n", error, GetFileAttributesW(L"ff"), get(L"ff:s"));
    zap(L"ff"); h = open4(L"ff:s", GENERIC_WRITE, 7, CREATE_NEW, FILE_ATTRIBUTE_HIDDEN); error = done(h != INVALID_HANDLE_VALUE); if (!error) CloseHandle(h); printf("Adsuse/born_hidden\t%lu %lx\n", error, GetFileAttributesW(L"ff"));
    error = put(L"ff:s", "x"); printf("Adsuse/always_on_hidden\t%lu %lx\n", error, GetFileAttributesW(L"ff"));
    zap(L"ff"); h = open4(L"ff:s", GENERIC_WRITE | DELETE, 7, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE); error = done(h != INVALID_HANDLE_VALUE); if (!error) CloseHandle(h); printf("Adsuse/born_on_close\t%lu %s\n", error, list(L"ff"));
    /* 文件夹上的，一段一段接着写、读 */
    CreateDirectoryW(L"dd", NULL); h = open4(L"dd:s", GENERIC_READ | GENERIC_WRITE, 7, CREATE_ALWAYS, 0); for (int i = 0; i < 4; i++) WriteFile(h, "abcdefgh" + i, 3, &n, NULL); printf("Adsuse/folder_pieces\t%s at=%lu", get(L"dd:s"), SetFilePointer(h, 0, NULL, FILE_CURRENT));
    SetFilePointer(h, 5, NULL, FILE_BEGIN); for (int i = 0; i < 3; i++) { n = 0; ReadFile(h, text, 2, &n, NULL); printf(" %.*s", (int)n, text); } puts(""); CloseHandle(h); zap(L"dd");
    /* 大一点的，断断续续 */
    fresh(); h = open4(L"ff:big", GENERIC_READ | GENERIC_WRITE, 7, CREATE_ALWAYS, 0); { static char block[70000]; LARGE_INTEGER at; memset(block, 'q', sizeof(block)); for (int i = 0; i < 5; i++) WriteFile(h, block, sizeof(block), &n, NULL); at.QuadPart = 0; SetFilePointerEx(h, at, NULL, FILE_BEGIN); DWORD all = 0; while (ReadFile(h, block, 65536, &n, NULL) && n) all += n; printf("Adsuse/big\t%lu %lu\n", GetFileSize(h, NULL), all); } CloseHandle(h);
    zap(L"ff");
}

typedef struct { ULONG tag; USHORT length, reserved, sub_at, sub_len, print_at, print_len; ULONG flags; WCHAR names[40]; } LINK_DATA;
static void links(void)
{
    LINK_DATA link = {0xA000000C, 12 + 8, 0, 0, 4, 4, 4, 1, L"TTTT"}; HANDLE h; BYTE gone[8] = {0x0c, 0, 0, 0xa0};
    /* 空文件带着流，变成链接，再变回来 */
    put(L"TT", "target"); zap(L"ff"); put(L"ff", ""); put(L"ff:s", "stream");
    h = open4(L"ff", GENERIC_WRITE, 7, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    printf("Adsuse/link_with_stream\t%lu", done(DeviceIoControl(h, 0x900A4, &link, 28, NULL, 0, &n, NULL))); printf(" %lx %s", GetFileAttributesW(L"ff"), get(L"ff"));
    printf(" back=%lu", done(DeviceIoControl(h, 0x900AC, gone, 8, NULL, 0, &n, NULL))); CloseHandle(h); printf(" %lx %s %s\n", GetFileAttributesW(L"ff"), list(L"ff"), get(L"ff:s"));
    zap(L"ff"); CreateDirectoryW(L"dd", NULL); put(L"dd:s", "on folder"); CreateDirectoryW(L"T2", NULL); link.names[0] = 'T', link.names[1] = '2', link.names[2] = 'T', link.names[3] = '2';
    h = open4(L"dd", GENERIC_WRITE, 7, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    printf("Adsuse/folder_link_with_stream\t%lu", done(DeviceIoControl(h, 0x900A4, &link, 28, NULL, 0, &n, NULL))); printf(" %lx", GetFileAttributesW(L"dd"));
    printf(" back=%lu", done(DeviceIoControl(h, 0x900AC, gone, 8, NULL, 0, &n, NULL))); CloseHandle(h); printf(" %lx %s %s\n", GetFileAttributesW(L"dd"), list(L"dd"), get(L"dd:s"));
    zap(L"dd"); zap(L"T2"); zap(L"TT");
}

static void replaces(void)
{
    DWORD error; HANDLE h;
    /* ReplaceFile：新文件只读、旧文件的流正开着 */
    fresh(); put(L"new", "new"); SetFileAttributesW(L"new", FILE_ATTRIBUTE_READONLY); error = done(ReplaceFileW(L"ff", L"new", NULL, 0, NULL, NULL)); printf("Adsuse/replace_with_read_only\t%lu %s %s\n", error, list(L"ff"), get(L"ff")); zap(L"new"); zap(L"ff");
    fresh(); put(L"new", "new"); h = open4(L"ff:s", GENERIC_READ, 7, OPEN_EXISTING, 0); error = done(ReplaceFileW(L"ff", L"new", NULL, 0, NULL, NULL)); printf("Adsuse/replace_stream_open\t%lu %s %s\n", error, list(L"ff"), get(L"ff")); CloseHandle(h); zap(L"new"); zap(L"ff");
    fresh(); put(L"new", "new"); h = open4(L"ff:s", GENERIC_READ, 0, OPEN_EXISTING, 0); error = done(ReplaceFileW(L"ff", L"new", NULL, 0, NULL, NULL)); printf("Adsuse/replace_stream_busy\t%lu %s %s\n", error, list(L"ff"), get(L"ff")); CloseHandle(h); zap(L"new"); zap(L"ff");
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    CreateDirectoryW(L"adsuse_work", NULL);
    if (!SetCurrentDirectoryW(L"adsuse_work")) return 1;
    copies(); handles(); links(); replaces();
    { WIN32_FIND_DATAW found; HANDLE all = FindFirstFileW(L"*", &found); do if (found.cFileName[0] != '.') { printf("Adsuse/left\t%S\n", found.cFileName); zap(found.cFileName); } while (FindNextFileW(all, &found)); FindClose(all); }
    SetCurrentDirectoryW(L".."); printf("Adsuse/cleaned\t%lu\n", done(RemoveDirectoryW(L"adsuse_work")));
    return 0;
}
