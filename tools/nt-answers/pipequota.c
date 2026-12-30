/* SPDX-License-Identifier: MIT
 * 接 pipes.c 的 anon_write_3、full_shape、their_shape。两头同时有数据，只读走一部分，
 * 第 24 类 FilePipeLocalInformation 的可读量和可写余量怎么变？消息按整条还是按字节归还？ */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { ULONG_PTR status, information; } Io;
static LONG (NTAPI *query)(HANDLE, Io *, void *, ULONG, ULONG);

static int show(const char *kind, const char *step, HANDLE s, HANDLE c)
{
    HANDLE ends[] = {s, c};
    DWORD words[2][10];
    for (int i = 0; i < 2; ++i) {
        Io io = {0};
        LONG st = query(ends[i], &io, words[i], sizeof words[i], 24);
        if (st || io.information != sizeof words[i]) {
            fprintf(stderr, "%s/%s end=%d status=%08lx info=%lu\n", kind, step, i, (ULONG)st, (ULONG)io.information);
            return 0;
        }
    }
    printf("Quota/%s_%s\tin=%lu out=%lu server=%lu,%lu client=%lu,%lu\n", kind, step,
           words[0][4], words[0][6], words[0][5], words[0][7], words[1][5], words[1][7]);
    return 1;
}

static int run(int message)
{
    const char *kind = message ? "message" : "bytes";
    DWORD mode = message ? PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE : PIPE_TYPE_BYTE;
    wchar_t name[100];
    swprintf(name, 100, L"\\\\.\\pipe\\keainie-quota-%lu-%d", GetCurrentProcessId(), message);
    HANDLE s = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                mode, 1, 4096, 8192, 0, NULL);
    if (s == INVALID_HANDLE_VALUE) return 0;
    HANDLE c = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    DWORD n, read_mode = PIPE_READMODE_MESSAGE;
    char data[8];
    int ok = 0;
    if (c == INVALID_HANDLE_VALUE || (message && !SetNamedPipeHandleState(c, &read_mode, NULL, NULL))) goto done;
    if (!show(kind, "empty", s, c)) goto done;
    if (!WriteFile(c, "abc", 3, &n, NULL) || n != 3 || !WriteFile(s, "first", 5, &n, NULL) || n != 5) goto done;
    if (!show(kind, "both", s, c)) goto done;
    BOOL read = ReadFile(s, data, 1, &n, NULL);
    if ((message ? (read || GetLastError() != ERROR_MORE_DATA) : !read) || n != 1 || data[0] != 'a') goto done;
    if (!show(kind, "part", s, c)) goto done;
    if (!ReadFile(s, data, sizeof data, &n, NULL) || n != 2 || memcmp(data, "bc", 2)) goto done;
    if (!show(kind, "one", s, c)) goto done;
    if (!ReadFile(c, data, sizeof data, &n, NULL) || n != 5 || memcmp(data, "first", 5)) goto done;
    ok = show(kind, "drained", s, c);
done:
    if (c != INVALID_HANDLE_VALUE) CloseHandle(c);
    CloseHandle(s);
    return ok;
}

int main(void)
{
    FARPROC proc = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationFile");
    if (!proc) return 1;
    memcpy(&query, &proc, sizeof query);
    return run(0) && run(1) ? 0 : 1;
}
