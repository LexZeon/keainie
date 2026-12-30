// SPDX-License-Identifier: MIT
// 只读、隐藏的文件带着附加流，拷过去、盖过去、挪过去以后：答什么、属性是什么、流在不在、时间照不照抄。
#include <stdio.h>
#include <windows.h>

static const WCHAR *names[] = {L"from", L"to"};

static void zap(void) {
    for (int i = 0; i < 2; ++i) { SetFileAttributesW(names[i], FILE_ATTRIBUTE_NORMAL); DeleteFileW(names[i]); }
}

static void put(const WCHAR *name, const char *text) {
    DWORD n;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { printf("put %lu\n", GetLastError()); return; }
    WriteFile(h, text, (DWORD)strlen(text), &n, NULL);
    CloseHandle(h);
}

static const char *get(const WCHAR *name) {
    static char text[4][32];
    static int turn;
    char *out = text[turn++ & 3];
    DWORD n = 0;
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { sprintf(out, "e%lu", GetLastError()); return out; }
    if (!ReadFile(h, out, 31, &n, NULL)) n = 0;
    out[n] = 0;
    CloseHandle(h);
    return out;
}

static FILETIME when(const WCHAR *name) {
    WIN32_FILE_ATTRIBUTE_DATA data = {0};
    GetFileAttributesExW(name, GetFileExInfoStandard, &data);
    return data.ftLastWriteTime;
}

int main(void) {
    static const DWORD mine[] = {0x20, 1, 0x21, 3, 0x23, 0x27, 0x80}, theirs[] = {0, 0x20, 0x80, 2, 1, 6};
    WCHAR where[MAX_PATH];
    GetTempPathW(MAX_PATH, where);
    SetCurrentDirectoryW(where);
    for (int way = 0; way < 2; ++way) for (int stream = 0; stream < 2; ++stream)
        for (unsigned i = 0; i < ARRAYSIZE(mine); ++i) for (unsigned j = 0; j < (way ? 1 : ARRAYSIZE(theirs)); ++j) {
            FILETIME old, now;
            zap();
            put(L"from", "main");
            if (stream) put(L"from:s", "side");
            HANDLE h = CreateFileW(L"from", FILE_WRITE_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
            FILETIME then = {0x12345680, 0x1d00000};
            SetFileTime(h, NULL, NULL, &then);
            CloseHandle(h);
            if (theirs[j]) { put(L"to", "old"); put(L"to:t", "keep"); SetFileAttributesW(L"to", theirs[j]); }
            SetFileAttributesW(L"from", mine[i]);
            old = when(L"from");
            SetLastError(0);
            BOOL ok = way ? MoveFileExW(L"from", L"to", MOVEFILE_COPY_ALLOWED) : CopyFileW(L"from", L"to", FALSE);
            DWORD error = ok ? 0 : GetLastError();
            now = when(L"to");
            printf("Copyro/%s_%d_%lx_%lx\t%lu %lx %s s=%s t=%s time=%d\n", way ? "move" : "copy", stream, mine[i], theirs[j], error,
                   GetFileAttributesW(L"to"), get(L"to"), get(L"to:s"), get(L"to:t"), !CompareFileTime(&old, &now));
        }
    zap();
    puts("END");
    return 0;
}
