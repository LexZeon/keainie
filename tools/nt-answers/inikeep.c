// SPDX-License-Identifier: MIT
// 微软 WritePrivateProfileStringW：存一个键时，原来那份文件怎么改、改不成时剩下什么。
// 映射着、只读，都能让它写不成，不用真的把盘写满。
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <stdio.h>
#include <string.h>

static wchar_t path[MAX_PATH], other[MAX_PATH], stream[MAX_PATH];
static char before[4000];

static HANDLE open(const wchar_t *name, DWORD access, DWORD share, DWORD how)
{
    return CreateFileW(name, access, share, NULL, how, 0, NULL);
}
static DWORD load(const wchar_t *name, char *text, DWORD size)
{
    DWORD n = 0;
    HANDLE h = open(name, GENERIC_READ, 7, OPEN_EXISTING);
    memset(text, 0, size);
    if (h == INVALID_HANDLE_VALUE) return 0;
    ReadFile(h, text, size - 1, &n, NULL);
    CloseHandle(h);
    return n;
}
// 三十个键，一千来字节。每题从头来过
static void fresh(void)
{
    DWORD n;
    char text[4000] = "; keep me\r\n[S]\r\n";
    WritePrivateProfileStringW(NULL, NULL, NULL, path);
    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(path);
    DeleteFileW(other);
    for (int i = 0; i < 30; i++) sprintf(text + strlen(text), "key%02d=value number %02d is here\r\n", i, i);
    HANDLE h = open(path, GENERIC_WRITE, 7, CREATE_ALWAYS);
    WriteFile(h, text, (DWORD)strlen(text), &n, NULL);
    CloseHandle(h);
    load(path, before, sizeof before);
}
static void say(const char *what, BOOL ok, DWORD error)
{
    char after[8000];
    DWORD n = load(path, after, sizeof after);
    const char *state = !strcmp(after, before) ? "same" : !n ? "empty" : strstr(after, "key29=value number 29") && strstr(after, "keep me") ? "changed" : "damaged";
    printf("%s: %d error=%lu %s new=%d attrs=%lx\n", what, ok, ok ? 0 : error, state, strstr(after, "added") != NULL,
           GetFileAttributesW(path) & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_READONLY));
    fflush(stdout);
}
static void set(const char *what, const wchar_t *key, const wchar_t *value)
{
    SetLastError(0);
    BOOL ok = WritePrivateProfileStringW(L"S", key, value, path);
    say(what, ok, GetLastError());
}

static HANDLE locked;
static DWORD WINAPI holder(void *offset)
{
    OVERLAPPED at = {0};
    HANDLE h = open(path, GENERIC_READ | GENERIC_WRITE, 7, OPEN_EXISTING);
    at.Offset = *(const DWORD *)offset;
    LockFileEx(h, LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY, 0, 16, 0, &at);
    SetEvent(locked);
    Sleep(700);
    UnlockFileEx(h, 0, 16, 0, &at);
    CloseHandle(h);
    return 0;
}
static HANDLE hold(DWORD offset)
{
    static DWORD where;
    where = offset;
    HANDLE thread = CreateThread(NULL, 0, holder, &where, 0, NULL);
    WaitForSingleObject(locked, INFINITE);
    return thread;
}

int main(void)
{
    BY_HANDLE_FILE_INFORMATION a = {0}, b = {0};
    static wchar_t many[1000];
    char text[64];
    HANDLE h, map;
    void *view;

    locked = CreateEventW(NULL, FALSE, FALSE, NULL);
    GetTempPathW(MAX_PATH, path);
    wcscpy(other, path);
    wcscat(path, L"nn-inikeep.ini");
    wcscat(other, L"nn-inikeep-other.ini");
    swprintf(stream, MAX_PATH, L"%ls:note", path);
    for (int i = 0; i < 999; i++) many[i] = 'x';

    fresh();
    CreateHardLinkW(other, path, NULL);
    h = open(path, 0, 7, OPEN_EXISTING); GetFileInformationByHandle(h, &a); CloseHandle(h);
    set("plain", L"added", L"1");
    h = open(path, 0, 7, OPEN_EXISTING); GetFileInformationByHandle(h, &b); CloseHandle(h);
    load(other, text, sizeof text);
    printf("same file=%d created=%d links=%lu\n", a.nFileIndexLow == b.nFileIndexLow && a.nFileIndexHigh == b.nFileIndexHigh,
           !CompareFileTime(&a.ftCreationTime, &b.ftCreationTime), b.nNumberOfLinks);
    fresh(); set("shorter", L"key05", NULL);
    fresh(); set("longer", L"added", many);
    fresh(); SetFileAttributesW(path, FILE_ATTRIBUTE_HIDDEN); set("hidden", L"added", L"1");
    fresh(); SetFileAttributesW(path, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM); set("system", L"added", L"1");
    fresh(); SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY); set("readonly", L"added", L"1");
    fresh(); h = open(path, GENERIC_READ, 7, OPEN_EXISTING); set("read by another", L"added", L"1"); CloseHandle(h);
    fresh(); h = open(path, GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING); set("read only shared", L"added", L"1"); CloseHandle(h);
    // 别人锁着一段，七百毫秒后放开：等不等，等到了写成没有
    static const DWORD offsets[] = {0, 500, 5000};
    for (int i = 0; i < 3; i++) {
        fresh();
        h = hold(offsets[i]);
        DWORD start = GetTickCount();
        SetLastError(0);
        BOOL ok = WritePrivateProfileStringW(L"S", L"added", L"1", path);
        DWORD error = GetLastError(), took = GetTickCount() - start;
        WaitForSingleObject(h, INFINITE);
        CloseHandle(h);
        sprintf(text, "locked at %lu, waited=%d", offsets[i], took > 400);
        say(text, ok, error);
        wchar_t got[40];
        fresh();
        h = hold(offsets[i]);
        start = GetTickCount();
        GetPrivateProfileStringW(L"S", L"key00", L"none", got, 40, path);
        took = GetTickCount() - start;
        WaitForSingleObject(h, INFINITE);
        CloseHandle(h);
        printf(" read %ls waited=%d\n", got, took > 400);
        fflush(stdout);
    }
    // 映射着：变短要截，截不动
    for (int i = 0; i < 2; i++) {
        fresh();
        h = open(path, GENERIC_READ, 7, OPEN_EXISTING);
        map = CreateFileMappingW(h, NULL, PAGE_READONLY, 0, 0, NULL);
        view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        set(i ? "mapped, longer" : "mapped, shorter", i ? L"added" : L"key05", i ? L"1" : NULL);
        UnmapViewOfFile(view);
        CloseHandle(map);
        CloseHandle(h);
    }
    fresh();
    DeleteFileW(path);
    set("new", L"added", L"1");
    fresh();
    DeleteFileW(path);
    return 0;
}
