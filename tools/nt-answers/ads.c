/* SPDX-License-Identifier: MIT
 * 文件的附加流（f.txt:notes）：建、读写、各种打开方式、列出来、大小归谁、改名、硬链接、抄、删、共享、名字的写法、文件夹上的。
 * 微软公开文档「File Streams」「FindFirstStreamW」「CreateFileW」，[MS-FSCC] 2.4.44 FileStreamInformation。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static DWORD n;
static HANDLE open3(const WCHAR *name, DWORD access, DWORD share, DWORD how, DWORD flags)
{
    return CreateFileW(name, access, share, NULL, how, flags, NULL);
}
static DWORD put(const WCHAR *name, const char *text, DWORD how)
{
    HANDLE h = open3(name, GENERIC_WRITE, 7, how, 0);
    DWORD error = GetLastError();
    if (h == INVALID_HANDLE_VALUE) return error;
    if (!WriteFile(h, text, (DWORD)strlen(text), &n, NULL)) error = GetLastError(); else error = 0;
    CloseHandle(h);
    return error;
}
/* 读得到的字；打不开的是错误号 */
static const char *get(const WCHAR *name)
{
    static char text[8][80]; static int turn;
    char *to = text[turn++ % 8]; DWORD got = 0;
    HANDLE h = open3(name, GENERIC_READ, 7, OPEN_EXISTING, 0);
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
static long long size(const WCHAR *name)
{
    WIN32_FILE_ATTRIBUTE_DATA data;
    if (!GetFileAttributesExW(name, GetFileExInfoStandard, &data)) return -(long long)GetLastError();
    return ((long long)data.nFileSizeHigh << 32) | data.nFileSizeLow;
}
static void answer(const char *name, DWORD error) { printf("Ads/%s\t%lu\n", name, error); }
static DWORD done(BOOL ok) { return ok ? 0 : GetLastError(); }
static DWORD try(const WCHAR *name, DWORD access, DWORD share, DWORD how, DWORD flags)
{
    SetLastError(0);
    HANDLE h = open3(name, access, share, how, flags);
    DWORD error = GetLastError();
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h); else error |= 0x80000000;
    return error & 0xffff ? (error & 0x80000000 ? error & 0xffff : 1000 + error) : 0;
}
static void info(const char *what, HANDLE h)
{
    static BYTE raw[2000]; IO_STATUS_BLOCK io; char line[600]; int at = 0;
    FILE_STANDARD_INFO standard = {0}; BY_HANDLE_FILE_INFORMATION all = {0}; LARGE_INTEGER sized = {0};
    NTSTATUS status;
    GetFileInformationByHandleEx(h, FileStandardInfo, &standard, sizeof(standard)); GetFileInformationByHandle(h, &all); GetFileSizeEx(h, &sized);
    printf("Ads/%s_info\tend=%lld links=%lu pending=%d folder=%d size=%lld attr=%lx by=%lu type=%lu\n", what, standard.EndOfFile.QuadPart, standard.NumberOfLinks,
           standard.DeletePending, standard.Directory, sized.QuadPart, all.dwFileAttributes & ~0x2000, all.nFileSizeLow, GetFileType(h));
    status = NtQueryInformationFile(h, &io, raw, sizeof(raw), 9);
    if (!status) { WCHAR *name = (WCHAR *)(raw + 4), *last = name; DWORD chars = *(DWORD *)raw / 2; for (DWORD i = 0; i < chars; i++) if (name[i] == '\\') last = name + i + 1;
        while (last < name + chars) at += sprintf(line + at, "%c", (char)*last++); }
    line[at] = 0;
    printf("Ads/%s_name\t%08lx %s\n", what, status, line);
    status = NtQueryInformationFile(h, &io, raw, sizeof(raw), 22);
    printf("Ads/%s_streams\t%08lx", what, status);
    if (!status) for (BYTE *p = raw;;) { printf(" %.*S=%lld", (int)(*(DWORD *)(p + 4) / 2), (WCHAR *)(p + 24), *(long long *)(p + 8)); if (!*(DWORD *)p) break; p += *(DWORD *)p; }
    puts("");
}
static NTSTATUS below(HANDLE root, const WCHAR *name, ACCESS_MASK access, ULONG how)
{
    UNICODE_STRING text; OBJECT_ATTRIBUTES about; IO_STATUS_BLOCK io; HANDLE h; NTSTATUS status;
    RtlInitUnicodeString(&text, name); InitializeObjectAttributes(&about, &text, OBJ_CASE_INSENSITIVE, root, NULL);
    status = NtCreateFile(&h, access | SYNCHRONIZE, &about, &io, NULL, 0, 7, how, FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    if (!status) CloseHandle(h);
    return status;
}
static void zap(const WCHAR *name) { if (!DeleteFileW(name)) RemoveDirectoryW(name); }

int main(void)
{
    HANDLE h, g; char text[80]; DWORD error; WCHAR longest[300];
    CreateDirectoryW(L"ads_work", NULL);
    if (!SetCurrentDirectoryW(L"ads_work")) return 1;

    put(L"ff", "main", CREATE_ALWAYS);
    printf("Ads/plain\t%s %s\n", list(L"ff"), get(L"ff:notes"));
    answer("create", put(L"ff:notes", "stream", CREATE_NEW)); printf("Ads/created\t%s %s %s size=%lld\n", get(L"ff"), get(L"ff:notes"), list(L"ff"), size(L"ff"));
    answer("create_again", put(L"ff:notes", "x", CREATE_NEW)); answer("always", try(L"ff:notes", GENERIC_WRITE, 7, OPEN_ALWAYS, 0)); printf("Ads/still\t%s\n", get(L"ff:notes"));
    answer("over", put(L"ff:notes", "new", CREATE_ALWAYS)); printf("Ads/overwritten\t%s %s\n", get(L"ff"), get(L"ff:NOTES"));
    answer("truncate", try(L"ff:notes", GENERIC_WRITE, 7, TRUNCATE_EXISTING, 0)); printf("Ads/truncated\t%s %s\n", get(L"ff:notes"), list(L"ff"));
    answer("missing", try(L"ff:none", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("missing_truncate", try(L"ff:none", GENERIC_WRITE, 7, TRUNCATE_EXISTING, 0));
    answer("no_file_open", try(L"absent:s", GENERIC_READ, 7, OPEN_EXISTING, 0)); printf("Ads/no_file_open_left\t%lld\n", size(L"absent"));
    answer("no_file_create", put(L"fresh:s", "alone", CREATE_NEW)); printf("Ads/no_file_created\t%s %s %s\n", get(L"fresh"), get(L"fresh:s"), list(L"fresh")); zap(L"fresh");
    answer("no_folder", put(L"nodir\\ff:s", "x", CREATE_NEW));

    put(L"ff:Zone.Identifier", "[ZoneTransfer]", CREATE_ALWAYS); put(L"ff:b", "bb", CREATE_ALWAYS); put(L"ff:A", "a", CREATE_ALWAYS); put(L"ff:\x4e2d\x6587", "cn", CREATE_ALWAYS);
    h = FindFirstStreamW(L"ff", FindStreamInfoStandard, &(WIN32_FIND_STREAM_DATA){0}, 0); FindClose(h);
    printf("Ads/many\t%s size=%lld\n", list(L"ff"), size(L"ff"));
    /* 写法 */
    answer("typed", try(L"ff:b:$DATA", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("typed_lower", try(L"ff:b:$data", GENERIC_READ, 7, OPEN_EXISTING, 0));
    answer("default", try(L"ff::$DATA", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("default_write", put(L"ff::$DATA", "MAIN", CREATE_ALWAYS)); printf("Ads/default_written\t%s %s\n", get(L"ff"), list(L"ff"));
    answer("colon_only", try(L"ff:", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("two_colons", try(L"ff::", GENERIC_READ, 7, OPEN_EXISTING, 0));
    answer("other_type", try(L"ff:b:$INDEX_ALLOCATION", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("unknown_type", try(L"ff:b:odd", GENERIC_READ, 7, OPEN_EXISTING, 0));
    answer("empty_type", try(L"ff:b:", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("three_colons", try(L"ff:b:$DATA:x", GENERIC_READ, 7, OPEN_EXISTING, 0));
    answer("star", put(L"ff:a*b", "x", CREATE_ALWAYS)); answer("question", put(L"ff:a?b", "x", CREATE_ALWAYS)); answer("quote", put(L"ff:a\"<>|b", "x", CREATE_ALWAYS));
    answer("slash", put(L"ff:a/b", "x", CREATE_ALWAYS)); answer("space_dot", put(L"ff:sp .", "x", CREATE_ALWAYS)); answer("control", put(L"ff:a\x01" L"b", "x", CREATE_ALWAYS));
    printf("Ads/odd_names\t%s\n", list(L"ff"));
    wcscpy(longest, L"ff:"); for (int i = 0; i < 255; i++) wcscat(longest, L"n"); answer("name_255", put(longest, "long", CREATE_ALWAYS)); printf("Ads/name_255_read\t%s\n", get(longest)); answer("name_255_delete", done(DeleteFileW(longest)));
    wcscat(longest, L"n"); answer("name_256", put(longest, "long", CREATE_ALWAYS));
    zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS); put(L"ff:t", "two", CREATE_ALWAYS);

    /* 开着的句柄说自己是什么 */
    h = open3(L"ff:s", GENERIC_READ | GENERIC_WRITE | DELETE, 7, OPEN_EXISTING, 0); info("open", h);
    SetFilePointer(h, 10, NULL, FILE_BEGIN); WriteFile(h, "end", 3, &n, NULL); g = open3(L"ff:s", GENERIC_READ, 7, OPEN_EXISTING, 0);
    printf("Ads/hole\t%lu", GetFileSize(g, NULL)); error = ReadFile(g, text, 60, &n, NULL); for (DWORD i = 0; i < n; i++) printf(" %02x", (BYTE)text[i]); printf(" at=%lu\n", SetFilePointer(g, 0, NULL, FILE_CURRENT));
    error = done(ReadFile(g, text, 60, &n, NULL)); printf("Ads/at_end\t%lu %lu\n", error, n);
    SetFilePointer(h, 4, NULL, FILE_BEGIN); answer("set_end", done(SetEndOfFile(h))); printf("Ads/set_end_after\t%s %lu\n", get(L"ff:s"), GetFileSize(g, NULL));
    answer("lock", done(LockFile(h, 0, 0, 2, 0))); printf("Ads/locked\t%lu ", done(ReadFile(g, text, 4, &n, NULL))); SetFilePointer(g, 0, NULL, FILE_BEGIN); printf("%lu main=%s\n", done(ReadFile(g, text, 4, &n, NULL)), get(L"ff")); UnlockFile(h, 0, 0, 2, 0);
    answer("flush", done(FlushFileBuffers(h))); { HANDLE m = CreateFileMappingW(h, NULL, PAGE_READWRITE, 0, 0, NULL); error = done(m != NULL); char *view = m ? MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0) : NULL;
        printf("Ads/mapping\t%lu %d", error, view && !memcmp(view, "stre", 4)); if (view) { view[0] = 'S'; UnmapViewOfFile(view); } if (m) CloseHandle(m); printf(" %s\n", get(L"ff:s")); }
    CloseHandle(g); CloseHandle(h);
    h = open3(L"ff:s", FILE_APPEND_DATA, 7, OPEN_EXISTING, 0); WriteFile(h, "+more", 5, &n, NULL); CloseHandle(h); printf("Ads/append\t%s\n", get(L"ff:s"));
    { FILETIME old = { 0, 0x01c00000 }, now; h = open3(L"ff", GENERIC_WRITE, 7, OPEN_EXISTING, 0); SetFileTime(h, NULL, NULL, &old); CloseHandle(h); put(L"ff:s", "touch", CREATE_ALWAYS);
      h = open3(L"ff", GENERIC_READ, 7, OPEN_EXISTING, 0); GetFileTime(h, NULL, NULL, &now); CloseHandle(h); printf("Ads/write_time_moves\t%d\n", CompareFileTime(&old, &now) != 0); }
    printf("Ads/attributes\t%d %lx %lx %d\n", GetFileAttributesW(L"ff:s") != INVALID_FILE_ATTRIBUTES, GetFileAttributesW(L"ff:s"), GetFileAttributesW(L"ff:none"), (int)size(L"ff:s"));
    { WIN32_FIND_DATAW found; h = FindFirstFileW(L"ff:s", &found); printf("Ads/find_file\t%lu\n", done(h != INVALID_HANDLE_VALUE)); if (h != INVALID_HANDLE_VALUE) FindClose(h);
      h = FindFirstFileW(L"*", &found); int count = 0; do count++; while (FindNextFileW(h, &found)); FindClose(h); printf("Ads/folder_lists\t%d\n", count); }

    /* 共享方式各管各的；删文件时流开着 */
    h = open3(L"ff", GENERIC_READ | GENERIC_WRITE, 0, OPEN_EXISTING, 0); printf("Ads/main_exclusive\t%lu\n", try(L"ff:s", GENERIC_READ, 0, OPEN_EXISTING, 0)); CloseHandle(h);
    h = open3(L"ff:s", GENERIC_READ | GENERIC_WRITE, 0, OPEN_EXISTING, 0);
    printf("Ads/stream_exclusive\tmain=%lu other=%lu same=%lu", try(L"ff", GENERIC_READ, 0, OPEN_EXISTING, 0), try(L"ff:t", GENERIC_READ, 0, OPEN_EXISTING, 0), try(L"ff:S", GENERIC_READ, 7, OPEN_EXISTING, 0));
    printf(" over=%lu", try(L"ff", GENERIC_WRITE, 7, CREATE_ALWAYS, 0)); error = done(MoveFileW(L"ff", L"f2")); printf(" move=%lu", error); if (!error) MoveFileW(L"f2", L"ff"); printf(" delete=%lu", done(DeleteFileW(L"ff"))); CloseHandle(h);
    printf(" after=%lld\n", size(L"ff")); zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS); put(L"ff:t", "two", CREATE_ALWAYS);
    h = open3(L"ff:s", GENERIC_READ, 7, OPEN_EXISTING, 0); printf("Ads/stream_shared\tdelete=%lu", done(DeleteFileW(L"ff"))); error = done(ReadFile(h, text, 60, &n, NULL)); printf(" read=%lu,%lu left=%lld", error, n, size(L"ff")); CloseHandle(h); printf(" closed=%lld\n", size(L"ff"));
    zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS); put(L"ff:t", "two", CREATE_ALWAYS);

    /* 跟着文件走 */
    answer("move", done(MoveFileW(L"ff", L"moved"))); printf("Ads/moved\t%s %s\n", get(L"moved:s"), get(L"ff:s")); MoveFileW(L"moved", L"ff");
    CreateHardLinkW(L"hard", L"ff", NULL); printf("Ads/hard\t%s", get(L"hard:s")); put(L"hard:s", "by link", CREATE_ALWAYS); printf(" %s\n", get(L"ff:s")); zap(L"hard");
    answer("copy", done(CopyFileW(L"ff", L"copied", FALSE))); printf("Ads/copied\t%s %s\n", list(L"copied"), get(L"copied:s"));
    put(L"other", "other", CREATE_ALWAYS); put(L"other:mine", "mine", CREATE_ALWAYS); CopyFileW(L"ff", L"other", FALSE); printf("Ads/copied_over\t%s\n", list(L"other"));
    put(L"other", "again", CREATE_ALWAYS); printf("Ads/create_always_main\t%s\n", list(L"other")); try(L"ff", GENERIC_WRITE, 7, TRUNCATE_EXISTING, 0); printf("Ads/truncate_main\t%s\n", list(L"ff"));
    put(L"target", "target", CREATE_ALWAYS); put(L"target:theirs", "t", CREATE_ALWAYS); MoveFileExW(L"copied", L"target", MOVEFILE_REPLACE_EXISTING); printf("Ads/move_over\t%s\n", list(L"target"));
    put(L"new", "new", CREATE_ALWAYS); put(L"new:n", "n", CREATE_ALWAYS); answer("replace", done(ReplaceFileW(L"target", L"new", L"backup", 0, NULL, NULL))); printf("Ads/replaced\t%s %s\n", list(L"target"), list(L"backup"));
    zap(L"target"); zap(L"backup"); zap(L"other"); zap(L"new"); zap(L"copied");
    answer("copy_stream_out", done(CopyFileW(L"ff:s", L"out", FALSE))); printf("Ads/copied_out\t%s\n", get(L"out")); answer("copy_stream_in", done(CopyFileW(L"out", L"ff:in", FALSE))); printf("Ads/copied_in\t%s\n", get(L"ff:in")); zap(L"out");

    /* 删一条 */
    answer("delete", done(DeleteFileW(L"ff:s"))); printf("Ads/deleted\t%s\n", list(L"ff")); answer("delete_again", done(DeleteFileW(L"ff:s"))); answer("delete_default", done(DeleteFileW(L"ff::$DATA"))); printf("Ads/deleted_default\t%lld\n", size(L"ff"));
    zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS);
    h = open3(L"ff:s", GENERIC_READ | DELETE, 7, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE); printf("Ads/on_close\t%s", list(L"ff")); CloseHandle(h); printf(" %s\n", list(L"ff"));
    put(L"ff:s", "stream", CREATE_ALWAYS); h = open3(L"ff:s", GENERIC_READ, 7, OPEN_EXISTING, 0); printf("Ads/delete_open\t%lu", done(DeleteFileW(L"ff:s"))); printf(" %s", list(L"ff")); error = done(ReadFile(h, text, 60, &n, NULL)); printf(" %lu,%lu", error, n); CloseHandle(h); printf(" %s\n", list(L"ff"));
    zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS);
    answer("rename_stream", done(MoveFileW(L"ff:s", L"ff:r"))); printf("Ads/renamed_stream\t%s\n", list(L"ff")); answer("link_stream", done(CreateHardLinkW(L"ff:l", L"ff", NULL)));
    { struct { FILE_RENAME_INFO info; WCHAR more[8]; } name = {0}; zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS); h = open3(L"ff:s", DELETE | GENERIC_READ, 7, OPEN_EXISTING, 0); name.info.FileNameLength = 4; wcscpy(name.info.FileName, L":q");
      printf("Ads/rename_by_handle\t%lu", done(SetFileInformationByHandle(h, FileRenameInfo, &name, sizeof(name)))); CloseHandle(h); printf(" %s\n", list(L"ff")); }

    /* 照文件的句柄开它的流；抄只读的；NtCreateFile 三种清空的留不留流 */
    zap(L"ff"); put(L"ff", "main", CREATE_ALWAYS); put(L"ff:s", "stream", CREATE_ALWAYS); h = open3(L"ff", GENERIC_READ, 7, OPEN_EXISTING, 0);
    printf("Ads/below_file\t%08lx %08lx %08lx %08lx %s\n", below(h, L":s", GENERIC_READ, 1), below(h, L":new", GENERIC_WRITE, 2), below(h, L":s:$DATA", GENERIC_READ, 1), below(h, L"::$DATA", GENERIC_READ, 1), list(L"ff")); CloseHandle(h);
    SetFileAttributesW(L"ff", FILE_ATTRIBUTE_READONLY); error = done(CopyFileW(L"ff", L"copied", FALSE)); printf("Ads/copied_read_only\t%lu %s %lx\n", error, list(L"copied"), GetFileAttributesW(L"copied"));
    SetFileAttributesW(L"copied", FILE_ATTRIBUTE_NORMAL); zap(L"copied"); SetFileAttributesW(L"ff", FILE_ATTRIBUTE_NORMAL);
    for (ULONG how = 0; how < 6; how += how ? 1 : 4) { put(L"ff:s", "stream", CREATE_ALWAYS); h = open3(L".", GENERIC_READ, 7, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
        printf("Ads/native_%lu\t%08lx %s\n", how, below(h, L"ff", GENERIC_WRITE, how), list(L"ff")); CloseHandle(h); }

    /* 只读的、文件夹的 */
    SetFileAttributesW(L"ff", FILE_ATTRIBUTE_READONLY); printf("Ads/read_only\topen=%lu new=%lu read=%lu delete=%lu\n", try(L"ff:q", GENERIC_WRITE, 7, OPEN_EXISTING, 0), put(L"ff:w", "x", CREATE_NEW), try(L"ff:q", GENERIC_READ, 7, OPEN_EXISTING, 0), done(DeleteFileW(L"ff:q"))); SetFileAttributesW(L"ff", FILE_ATTRIBUTE_NORMAL);
    CreateDirectoryW(L"dd", NULL); answer("on_folder", put(L"dd:s", "folder", CREATE_NEW)); printf("Ads/on_folder_read\t%s %s attr=%lx\n", get(L"dd:s"), list(L"dd"), GetFileAttributesW(L"dd"));
    h = open3(L"dd:s", GENERIC_READ, 7, OPEN_EXISTING, 0); if (h != INVALID_HANDLE_VALUE) { info("folder", h); CloseHandle(h); }
    answer("folder_default", try(L"dd::$DATA", GENERIC_READ, 7, OPEN_EXISTING, 0)); answer("folder_index", try(L"dd::$INDEX_ALLOCATION", GENERIC_READ, 7, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS)); answer("folder_through", try(L"dd:s\\x", GENERIC_READ, 7, OPEN_EXISTING, 0));
    answer("folder_removed", done(RemoveDirectoryW(L"dd"))); { DWORD flags = 0; WCHAR root[4] = L"C:\\", cwd[300]; GetCurrentDirectoryW(300, cwd); root[0] = cwd[0]; GetVolumeInformationW(root, NULL, 0, NULL, NULL, &flags, NULL, 0); printf("Ads/volume\t%d\n", (flags & FILE_NAMED_STREAMS) != 0); }
    zap(L"ff"); SetCurrentDirectoryW(L".."); { WIN32_FIND_DATAW found; WCHAR path[600]; HANDLE all = FindFirstFileW(L"ads_work\\*", &found); do if (found.cFileName[0] != '.') { swprintf(path, 600, L"ads_work\\%s", found.cFileName); printf("Ads/left\t%S\n", found.cFileName); zap(path); } while (FindNextFileW(all, &found)); FindClose(all); }
    answer("cleaned", done(RemoveDirectoryW(L"ads_work")));
    return 0;
}
