/* SPDX-License-Identifier: MIT
 * [MS-FSA] FileNormalizedNameInformation：从打开的那一项算起。问第 9、48 类在盘根、管道、
 * 别名、改名和删除后的答法。只列自建的尾巴是否相同，绝不打印临时路径。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static const char *tail(const WCHAR *name, ULONG bytes)
{
    static const WCHAR *const ends[] = {
        L"\\MiXeD\\Long File.TxT", L"\\mixed\\long file.txt", L"\\Second.txt", L"\\Moved.txt", L"\\MiXeD"
    };
    static const char *const which[] = {"stored", "asked", "second", "moved", "folder"};
    if (bytes == 2 && *name == L'\\') return "root";
    for (unsigned i = 0; i < sizeof(ends) / sizeof(*ends); ++i) {
        size_t n = wcslen(ends[i]) * sizeof(WCHAR);
        if (n <= bytes && !memcmp((const BYTE *)name + bytes - n, ends[i], n)) return which[i];
    }
    return "other";
}

static void ask(const char *tag, HANDLE file, ULONG room)
{
    const int kinds[] = {9, 48};
    for (unsigned i = 0; i < sizeof(kinds) / sizeof(*kinds); ++i) {
        int kind = kinds[i];
        struct { ULONG bytes; WCHAR text[1024]; } out;
        IO_STATUS_BLOCK io;
        memset(&out, 0xa5, sizeof(out));
        memset(&io, 0x55, sizeof(io));
        NTSTATUS s = NtQueryInformationFile(file, &io, &out, room, (FILE_INFORMATION_CLASS)kind);
        ULONG used = (ULONG)io.Information;
        const char *end = !s && out.bytes <= sizeof(out.text) && 4 + out.bytes <= used && used <= room
                        ? tail(out.text, out.bytes) : "-";
        int untouched = 1;
        ULONG first = (!s || (ULONG)s == 0x80000005) ? used : 0;
        if (first > room) untouched = 0;
        for (ULONG i = first; i < sizeof(out); ++i)
            if (((BYTE *)&out)[i] != 0xa5) untouched = 0;
        printf("Norm/%s_%d\t%08lx io=%08lx:%lx len=%lx tail=%s spare=%d\n",
               tag, kind, (ULONG)s, (ULONG)io.Status, used, out.bytes, end, untouched);
    }
}

static HANDLE open_name(const WCHAR *path, DWORD access)
{
    return CreateFileW(path, access, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
}

static BOOL probe(void)
{
    HANDLE a = INVALID_HANDLE_VALUE, b = INVALID_HANDLE_VALUE, r, w;
    BOOL ok = FALSE;
    IO_STATUS_BLOCK io;
    ULONG flags = 3; /* FILE_DISPOSITION_DELETE | FILE_DISPOSITION_POSIX_SEMANTICS */
    if (!CreatePipe(&r, &w, NULL, 0)) return FALSE;
    ask("pipe", r, 2048);
    CloseHandle(w);
    CloseHandle(r);
    a = open_name(L"\\", FILE_READ_ATTRIBUTES);
    if (a == INVALID_HANDLE_VALUE) return FALSE;
    ask("root", a, 2048);
    CloseHandle(a);
    if (!CreateDirectoryW(L"MiXeD", NULL)) return FALSE;
    a = open_name(L"mixed", FILE_READ_ATTRIBUTES);
    if (a == INVALID_HANDLE_VALUE) goto done;
    ask("folder", a, 2048);
    CloseHandle(a);
    a = CreateFileW(L"MiXeD\\Long File.TxT", GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (a == INVALID_HANDLE_VALUE) goto done;
    CloseHandle(a);
    a = open_name(L"mixed\\long file.txt", SYNCHRONIZE);
    if (a == INVALID_HANDLE_VALUE) goto done;
    ask("sync", a, 2048);
    CloseHandle(a);
    a = open_name(L"mixed\\long file.txt", GENERIC_READ);
    if (a == INVALID_HANDLE_VALUE) goto done;
    ask("case", a, 2048);
    ask("short", a, 7);
    ask("odd", a, 11);
    if (!CreateHardLinkW(L"Second.txt", L"MiXeD\\Long File.TxT", NULL)) goto done;
    b = open_name(L"Second.txt", GENERIC_READ | DELETE);
    if (b == INVALID_HANDLE_VALUE) goto done;
    ask("other", b, 2048);
    ask("first", a, 2048);
    if (!MoveFileW(L"Second.txt", L"Moved.txt")) goto done;
    ask("renamed", b, 2048);
    /* 另开一个句柄设删除并关掉，原来的两个仍开着。记下此时按名字还能不能看到。 */
    HANDLE drop = open_name(L"Moved.txt", DELETE);
    if (drop == INVALID_HANDLE_VALUE) goto done;
    NTSTATUS s = NtSetInformationFile(drop, &io, &flags, sizeof(flags), (FILE_INFORMATION_CLASS)64);
    CloseHandle(drop);
    DWORD attr = GetFileAttributesW(L"Moved.txt");
    printf("Norm/dispose\t%08lx lookup=%lu\n", (ULONG)s, attr == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0UL);
    ask("after", b, 2048);
    ask("kept", a, 2048);
    ok = TRUE;
done:
    if (b != INVALID_HANDLE_VALUE) CloseHandle(b);
    if (a != INVALID_HANDLE_VALUE) CloseHandle(a);
    DeleteFileW(L"Moved.txt");
    DeleteFileW(L"Second.txt");
    DeleteFileW(L"MiXeD\\Long File.TxT");
    return RemoveDirectoryW(L"MiXeD") && ok;
}

int main(void)
{
    WCHAR temp[MAX_PATH], dir[MAX_PATH], old[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 65) return 1;
    n = GetCurrentDirectoryW(MAX_PATH, old);
    if (!n || n >= MAX_PATH) return 1;
    if (swprintf(dir, MAX_PATH, L"%lsnorm-%lu-%lu", temp, GetCurrentProcessId(), GetTickCount()) < 0 ||
        !CreateDirectoryW(dir, NULL)) return 1;
    if (!SetCurrentDirectoryW(dir)) { RemoveDirectoryW(dir); return 1; }
    BOOL ok = probe();
    if (!SetCurrentDirectoryW(old) || !RemoveDirectoryW(dir)) return 3;
    return ok ? 0 : 2;
}
