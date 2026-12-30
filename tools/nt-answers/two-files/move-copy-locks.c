// SPDX-License-Identifier: MIT
// 微软 MoveFileExW、CopyFileExW、LockFile、ReadFile 和 keep 第十七段。两头各给一个已有的空目录，须在两个卷。
// --copy 只测单卷复制。--fixture 只给底座本卷替身，替身按目标名让改名报跨卷，并在指定时刻换稿。
// x86_64-w64-mingw32-gcc -std=c11 -O1 -static -municode -Wall -Wextra -Werror move-copy-locks.c -o move-copy-locks.exe
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

static BYTE body[131079], got[sizeof body + 1];
static const BYTE fresh[] = "fresh";
static WCHAR src[MAX_PATH], dst[MAX_PATH], next[MAX_PATH], saved[MAX_PATH], alias[MAX_PATH];

static void require(BOOL ok, const char *what)
{
    if (!ok) {
        fprintf(stderr, "setup/%s %lu\n", what, GetLastError());
        exit(2);
    }
}

static void put(const WCHAR *path, const BYTE *data, DWORD size)
{
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    DWORD n;
    require(h != INVALID_HANDLE_VALUE, "create");
    require(WriteFile(h, data, size, &n, NULL) && n == size, "write");
    require(CloseHandle(h), "close");
}

static const char *check(const WCHAR *path)
{
    DWORD attr = GetFileAttributesW(path), n;
    HANDLE h;
    if (attr == INVALID_FILE_ATTRIBUTES && GetLastError() == ERROR_FILE_NOT_FOUND) return "-";
    h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    require(h != INVALID_HANDLE_VALUE, "open");
    require(ReadFile(h, got, sizeof got, &n, NULL), "read");
    require(CloseHandle(h), "close");
    if (n == sizeof body && !memcmp(body, got, n)) return attr & FILE_ATTRIBUTE_READONLY ? "old.ro" : "old";
    if (n == sizeof body && !memcmp(got, fresh, sizeof fresh) &&
        !memcmp(got + sizeof fresh, body + sizeof fresh, n - sizeof fresh)) return "edited";
    if (n == sizeof fresh && !memcmp(fresh, got, n)) return attr & FILE_ATTRIBUTE_READONLY ? "new.ro" : "new";
    if (!n) return "empty";
    if (n < sizeof body && !memcmp(body, got, n)) return "part";
    return "other";
}

// 微软 LPPROGRESS_ROUTINE：另一卷上复制时，第一次报告写完一块就试着换源。
// 记录两次改名各自的结果。没喊进度或第一步就不准换，不能用来判换稿后的行为。
static LONG tried;
static DWORD away, back;

static DWORD CALLBACK progress(LARGE_INTEGER size, LARGE_INTEGER done, LARGE_INTEGER stream,
                               LARGE_INTEGER copied, DWORD number, DWORD reason, HANDLE from,
                               HANDLE to, void *context)
{
    (void)size; (void)stream; (void)copied; (void)number; (void)from; (void)to; (void)context;
    if (reason == CALLBACK_CHUNK_FINISHED && done.QuadPart && !InterlockedExchange(&tried, 1)) {
        if (!MoveFileExW(src, saved, 0)) away = GetLastError();
        else if (!MoveFileExW(next, src, 0)) back = GetLastError();
    }
    return PROGRESS_CONTINUE;
}

// 微软 MoveFileWithProgressW、GetFileTime、SetFileTime。写完后另开一把句柄，
// 改头几个字节再放回写入时间。单列每一步是否做成，不把没能改写当成保住了源件。
static DWORD edited, restored;
static DWORD CALLBACK change_body(LARGE_INTEGER size, LARGE_INTEGER done, LARGE_INTEGER stream,
                                  LARGE_INTEGER copied, DWORD number, DWORD reason, HANDLE from,
                                  HANDLE to, void *context)
{
    (void)stream; (void)copied; (void)number; (void)from; (void)to;
    if (reason == CALLBACK_CHUNK_FINISHED && done.QuadPart == size.QuadPart && !InterlockedExchange(&tried, 1)) {
        HANDLE h = CreateFileW(context, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        FILETIME time, check;
        DWORD n;
        if (h == INVALID_HANDLE_VALUE) edited = GetLastError();
        else {
            if (!GetFileTime(h, NULL, NULL, &time) || !WriteFile(h, fresh, sizeof fresh, &n, NULL))
                edited = GetLastError();
            else if (n == sizeof fresh) {
                edited = 0;
                if (!SetFileTime(h, NULL, NULL, &time) || !GetFileTime(h, NULL, NULL, &check))
                    restored = GetLastError();
                else if (!CompareFileTime(&time, &check)) restored = 0;
            }
            require(CloseHandle(h), "close-edit");
        }
    }
    return PROGRESS_CONTINUE;
}

enum mode { COPY, EX, TWO, MOVE, OVER, EXISTS, READONLY_SRC, LINK, EMPTY, SWAP, EARLY,
            BLOCK_WRITE, REDIRECT, SYMBOLIC, CALLBACK_SWAP, THROUGH, THROUGH_SWAP, EDIT_SRC, EDIT_DST, EDIT_THROUGH };
static void run(const WCHAR *to, const WCHAR *name, enum mode mode, int lock, BOOL fixture)
{
    HANDLE held = INVALID_HANDLE_VALUE;
    DWORD flags = MOVEFILE_COPY_ALLOWED;
    BOOL ok;
    DWORD error;
    const WCHAR *paths[] = {src, dst, saved, next, alias};

    swprintf(dst, MAX_PATH, L"%ls\\mc-%ls", to, name);
    for (unsigned i = 0; i < ARRAYSIZE(paths); ++i)
        require(GetFileAttributesW(paths[i]) == INVALID_FILE_ATTRIBUTES && GetLastError() == ERROR_FILE_NOT_FOUND, "busy");
    if (mode == SYMBOLIC) {
        put(alias, body, sizeof body);
        DWORD attr = GetFileAttributesW(L"mc-point");
        require(attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_REPARSE_POINT), "point");
        require(MoveFileExW(L"mc-point", src, 0), "symbolic");
    } else put(src, body, mode == EMPTY ? 0 : sizeof body);
    if (mode == OVER || mode == EXISTS || mode == BLOCK_WRITE || mode == EARLY) put(dst, fresh, sizeof fresh);
    if (mode == OVER || mode == BLOCK_WRITE || mode == EARLY) flags |= MOVEFILE_REPLACE_EXISTING;
    // 微软 MoveFileExW、MoveFileWithProgressW。跨卷复制要求刷盘，锁冲突、进度里换稿另问。
    if (mode == THROUGH || mode == THROUGH_SWAP || mode == EDIT_THROUGH) flags |= MOVEFILE_WRITE_THROUGH;
    if (mode == READONLY_SRC || mode == LINK) require(SetFileAttributesW(src, FILE_ATTRIBUTE_READONLY), "readonly");
    if (mode == LINK) require(CreateHardLinkW(alias, src, NULL), "link");
    BOOL edit = mode == EDIT_SRC || mode == EDIT_DST || mode == EDIT_THROUGH;
    if (edit) {
        tried = 0;
        edited = restored = MAXDWORD;
    }
    BOOL callback = mode == CALLBACK_SWAP || mode == THROUGH_SWAP;
    if (mode == SWAP || mode == EARLY || callback) {
        tried = away = back = 0;
        put(next, fresh, sizeof fresh);
        require(SetFileAttributesW(next, FILE_ATTRIBUTE_READONLY), "new-ro");
    }
    if (lock >= 0) {
        held = CreateFileW(mode == BLOCK_WRITE ? dst : src, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
        require(held != INVALID_HANDLE_VALUE && LockFile(held, lock, 0, 1, 0), "lock");
    }
    SetLastError(0);
    if (mode == COPY) ok = CopyFileW(src, dst, TRUE);
    else if (mode == EX) ok = CopyFileExW(src, dst, NULL, NULL, NULL, COPY_FILE_FAIL_IF_EXISTS);
    else if (mode == TWO) {
        HRESULT hr = CopyFile2(src, dst, NULL);
        ok = SUCCEEDED(hr);
        if (!ok) SetLastError(HRESULT_CODE(hr));
    } else if (callback) ok = MoveFileWithProgressW(src, dst, progress, NULL, flags);
    else if (edit) ok = MoveFileWithProgressW(src, dst, change_body, mode == EDIT_SRC ? src : dst, flags);
    else ok = MoveFileExW(src, dst, flags);
    error = ok ? 0 : GetLastError();
    if (held != INVALID_HANDLE_VALUE) {
        require(UnlockFile(held, lock, 0, 1, 0), "unlock");
        require(CloseHandle(held), "close-lock");
    }
    const char *s = check(src), *d = check(dst), *a = check(alias), *b = check(saved);
    printf("MC/%ls ok=%d err=%lu src=%s dst=%s saved=%s alias=%s", name, ok, error, s, d, b, a);
    if (edit) printf(" tried=%ld edit=%lu restore=%lu", tried, edited, restored);
    putchar('\n');
    if (callback)
        printf("MC/callback tried=%ld away=%lu back=%lu next=%s\n", tried, away, back, check(next));
    if (fixture && (mode == SWAP || mode == EARLY))
        require(!strcmp(b, "old") && !strcmp(check(next), "-"), "swap");
    if (mode == REDIRECT) {
        require(!strcmp(check(L"mc-redirect"), "new"), "redirect");
        require(DeleteFileW(L"mc-redirect"), "remove");
    }
    for (unsigned i = 0; i < ARRAYSIZE(paths); ++i) {
        if (GetFileAttributesW(paths[i]) == INVALID_FILE_ATTRIBUTES) continue;
        require(SetFileAttributesW(paths[i], FILE_ATTRIBUTE_NORMAL), "normal");
        require(DeleteFileW(paths[i]), "delete");
    }
}

int wmain(int argc, WCHAR **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    BOOL fixture = argc == 2 && !wcscmp(argv[1], L"--fixture");
    BOOL copy = argc == 2 && !wcscmp(argv[1], L"--copy");
    if (!fixture && !copy && argc != 3) return 2;
    const WCHAR *from = fixture || copy ? L"." : argv[1];
    const WCHAR *to = fixture || copy ? L"." : argv[2];
    if (wcslen(from) > MAX_PATH - 24 || wcslen(to) > MAX_PATH - 24) return 2;
    swprintf(src, MAX_PATH, L"%ls\\mc-src", from);
    swprintf(saved, MAX_PATH, L"%ls\\mc-saved", from);
    swprintf(next, MAX_PATH, L"%ls\\mc-next", from);
    swprintf(alias, MAX_PATH, L"%ls\\mc-alias", from);
    for (unsigned i = 0; i < sizeof body; ++i) body[i] = (BYTE)(i * 17 + i / 65536);
    run(to, L"copy", COPY, -1, fixture);
    run(to, L"first", COPY, 0, fixture);
    run(to, L"late", EX, 65536, fixture);
    run(to, L"two", TWO, 65536, fixture);
    if (copy) return 0;
    run(to, L"move", MOVE, -1, fixture);
    run(to, L"empty", EMPTY, -1, fixture);
    run(to, L"ro", READONLY_SRC, -1, fixture);
    run(to, L"over", OVER, -1, fixture);
    run(to, L"exists", EXISTS, -1, fixture);
    run(to, L"locked", MOVE, 0, fixture);
    run(to, L"partial", MOVE, 65536, fixture);
    run(to, L"write", BLOCK_WRITE, 0, fixture);
    run(to, L"link", LINK, -1, fixture);
    run(to, L"through", THROUGH, -1, fixture);
    run(to, L"through-lock", THROUGH, 65536, fixture);
    run(to, L"edit-source", EDIT_SRC, -1, fixture);
    run(to, L"edit-target", EDIT_DST, -1, fixture);
    run(to, L"edit-through", EDIT_THROUGH, -1, fixture);
    if (fixture) {
        run(to, L"through-deny", THROUGH, -1, fixture);
        run(to, L"swap", SWAP, -1, fixture);
        run(to, L"early", EARLY, -1, fixture);
        run(to, L"symbolic", SYMBOLIC, -1, fixture);
        put(L"mc-redirect", fresh, sizeof fresh);
        run(to, L"out", REDIRECT, -1, fixture);
    } else {
        run(to, L"progress", CALLBACK_SWAP, -1, fixture);
        run(to, L"through-progress", THROUGH_SWAP, -1, fixture);
    }
    return 0;
}
