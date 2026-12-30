// SPDX-License-Identifier: MIT
// 微软 CreateFile、GetFileAttributesEx、FindFirstFileEx、ReplaceFile、MoveFileEx、
// DeleteFile、CreateFileMapping、MapViewOfFile。用当前目录下面新建的私有工作夹。
// 用法 files.exe [0|1|4|8] [all|small|big|query|read|verify]，0 跑三组。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <winternl.h>
#include "files-work.h"

static HANDLE file(const char *p, DWORD access, DWORD how, DWORD flags) {
    return CreateFileA(p, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                       NULL, how, flags, NULL);
}
static int write_new(const char *p, const unsigned char *bytes, int size) {
    HANDLE h = file(p, GENERIC_WRITE, CREATE_NEW, 0);
    if (h == INVALID_HANDLE_VALUE) return 0;
    DWORD done;
    int ok = !size || (WriteFile(h, bytes, size, &done, NULL) && done == (DWORD)size);
    return CloseHandle(h) && ok;
}

// 真 Windows two-files/replace.windows-2025.txt 的 RP/no：原名留下新稿，临时名消失。
// 每份新稿带自己的编号，大小和旧稿一样。准备、读回都在计时外。
static DWORD draft(const Job *j, int i, unsigned char *bytes) {
    DWORD size = small_size(i);
    DWORD id = j->id * j->count + i;
    memset(bytes, 0xa5, size);
    memcpy(bytes, &id, sizeof id);
    return size;
}
static int seed_replacement(const Job *j, int i, const char *path) {
    unsigned char bytes[8192];
    DWORD size = draft(j, i, bytes);
    return write_new(path, bytes, size);
}
static int check_replaced(Job *j) {
    for (int i = 0; i < j->count; i++) {
        char path[160], other[160];
        filename(path, j, i, 'g');
        filename(other, j, i, 's');
        if (GetFileAttributesA(other) != INVALID_FILE_ATTRIBUTES || GetLastError() != ERROR_FILE_NOT_FOUND) {
            fprintf(stderr, "ReplaceFile 临时名没有消失 %s\n", other);
            return 0;
        }
        unsigned char bytes[8192];
        DWORD size = draft(j, i, bytes), done;
        HANDLE h = file(path, GENERIC_READ, OPEN_EXISTING, 0);
        int ok = 0;
        if (h != INVALID_HANDLE_VALUE) {
            // 多要一个字节，不能把末尾多了一截的文件算对。
            ok = ReadFile(h, j->buffer, size + 1, &done, NULL) && done == size && !memcmp(j->buffer, bytes, size);
            if (!CloseHandle(h)) ok = 0;
        }
        if (!ok) {
            fprintf(stderr, "ReplaceFile 读回新稿不符 %s\n", path);
            return 0;
        }
    }
    return 1;
}

static int small(Job *j, int size, const char *path, const char *other) {
    DWORD done;
    WIN32_FILE_ATTRIBUTE_DATA info;
    switch (j->op) {
    case CREATE: return j->verify ? write_new(path, j->buffer, size) : seed(path, size);
    case ATTR: case CASE: case DEEP:
        return GetFileAttributesExA(path, GetFileExInfoStandard, &info) && info.nFileSizeLow == (DWORD)size;
    case MISS:
        return !GetFileAttributesExA(path, GetFileExInfoStandard, &info) && GetLastError() == ERROR_FILE_NOT_FOUND;
    case RENAME: return MoveFileExA(path, other, 0);
    case REPLACE: return ReplaceFileA(path, other, NULL, 0, NULL, NULL);
    case MOVE: return MoveFileExA(other, path, MOVEFILE_REPLACE_EXISTING);
    case DELETE_FILE: return remove_one(path);
    default: break;
    }
    HANDLE h = j->op == TEMP ? file(path, DELETE, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE) :
               file(path, j->op == OPEN_ATTR ? FILE_READ_ATTRIBUTES : GENERIC_READ, OPEN_EXISTING, 0);
    if (h == INVALID_HANDLE_VALUE) return 0;
    int ok = 1;
    if (j->op == READ) ok = ReadFile(h, j->buffer, read_size(j, size), &done, NULL) && done == (DWORD)size;
    if (j->op == MAP) {
        HANDLE mapping = CreateFileMappingW(h, NULL, PAGE_READONLY, 0, 0, NULL);
        ok = mapping != NULL;
        if (ok) {
            void *p = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, size);
            ok = p != NULL;
            if (ok) {
                memcpy(j->buffer, p, size);
                ok = UnmapViewOfFile(p);
            }
            if (!CloseHandle(mapping)) ok = 0;
        }
    }
    return CloseHandle(h) && ok;
}

// 微软 NtQueryDirectoryFile、FILE_DIRECTORY_INFORMATION，照 q_listdir.h 逐条走。
NTSYSAPI NTSTATUS NTAPI NtQueryDirectoryFile(HANDLE, HANDLE, PIO_APC_ROUTINE, PVOID, PIO_STATUS_BLOCK,
                                             PVOID, ULONG, FILE_INFORMATION_CLASS, BOOLEAN,
                                             PUNICODE_STRING, BOOLEAN);
static int listing(Job *j) {
    int count = 0, ok = 1;
    if (j->op == FIND) {
        WIN32_FIND_DATAA data;
        char pattern[128];
        sprintf(pattern, "%s/*", j->folder);
        HANDLE h = FindFirstFileExA(pattern, FindExInfoBasic, &data, FindExSearchNameMatch,
                                    NULL, FIND_FIRST_EX_LARGE_FETCH);
        if (h == INVALID_HANDLE_VALUE) return 0;
        do { if (data.cFileName[0] != '.') count++; } while (FindNextFileA(h, &data));
        ok = GetLastError() == ERROR_NO_MORE_FILES;
        if (!FindClose(h)) ok = 0;
    } else {
        HANDLE h = file(j->folder, FILE_LIST_DIRECTORY, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS);
        if (h == INVALID_HANDLE_VALUE) return 0;
        while (ok) {
            IO_STATUS_BLOCK io = {0};
            NTSTATUS status = NtQueryDirectoryFile(h, NULL, NULL, NULL, &io, j->buffer, 65536,
                                                    FileDirectoryInformation, FALSE, NULL, FALSE);
            if ((ULONG)status == 0x80000006) break;
            if (status || io.Information > 65536) { ok = 0; break; }
            ULONG at = 0;
            for (;;) {
                if (at + 66 > io.Information) { ok = 0; break; }
                if (j->buffer[at + 64] != '.') count++;
                ULONG next;
                memcpy(&next, j->buffer + at, 4);
                if (!next) break;
                if (next < 66 || next > io.Information - at) { ok = 0; break; }
                at += next;
            }
        }
        if (!CloseHandle(h)) ok = 0;
    }
    return ok && count == j->count;
}

// 微软 File Buffering、Synchronization and Overlapped Input and Output、GetOverlappedResult。
// 同步句柄也给明确偏移。每批先交完八份，逐份等齐再复用内存，出错也等已交的。
static int large(Job *j) {
    int size = j->op == RANDOM4 ? PAGE4 : MB, blocks = GB / size / j->threads;
    int writing = j->op == WRITE_SEQ, random = 7, ok = 1;
    DWORD flags = (j->depth == 8 ? FILE_FLAG_OVERLAPPED : 0) | (j->direct ? FILE_FLAG_NO_BUFFERING : 0);
    HANDLE h = file(big, writing ? GENERIC_WRITE : GENERIC_READ, OPEN_EXISTING, flags);
    if (h == INVALID_HANDLE_VALUE) return 0;
    HANDLE events[8] = {0};
    if (j->depth == 8)
        for (int k = 0; ok && k < 8; k++) ok = (events[k] = CreateEventW(NULL, TRUE, FALSE, NULL)) != NULL;
    for (int i = 0; ok && i < blocks; i += j->depth) {
        OVERLAPPED ov[8] = {0};
        DWORD bytes[8] = {0};
        int sent = 0;
        for (int k = 0; k < j->depth; k++) {
            ov[k].Offset = offset_of(i + k, blocks, &random, j);
            ov[k].hEvent = events[k];
            void *p = j->buffer + k * size;
            BOOL done = writing ? WriteFile(h, p, size, &bytes[k], ov + k) : ReadFile(h, p, size, &bytes[k], ov + k);
            if (!done && (j->depth == 1 || GetLastError() != ERROR_IO_PENDING)) { ok = 0; break; }
            sent++;
        }
        for (int k = 0; k < sent; k++) {
            if (events[k] && !GetOverlappedResult(h, ov + k, &bytes[k], TRUE)) ok = 0;
            if (bytes[k] != (DWORD)size) ok = 0;
        }
    }
    for (int k = 0; k < 8; k++) if (events[k] && !CloseHandle(events[k])) ok = 0;
    return CloseHandle(h) && ok;
}

int main(int argc, char **argv) { return run_files(argc, argv); }
