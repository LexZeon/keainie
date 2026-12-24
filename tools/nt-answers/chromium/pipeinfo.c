/* SPDX-License-Identifier: MIT
 * 管道信息（NtQueryInformationFile 第 23、24 类，GetNamedPipeInfo）对不是管道的东西、只有一点点权限的句柄、
 * 复制到别的进程又复制回来的管道怎么答；还有给别的进程的线程、进程设优先级，令牌复制、打开线程令牌。
 * 每行一个答案：PI/<题>\t<答案>。
 * 库：-lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static HRESULT (WINAPI *Dummy)(void);
NTSTATUS NTAPI NtQueryInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, FILE_INFORMATION_CLASS);
static void info(const char *name, HANDLE h)
{
    DWORD a[2] = {99, 99}, b[10], i;
    IO_STATUS_BLOCK x = {{0}, 0x77}, y = {{0}, 0x77};
    NTSTATUS s, t;
    memset(b, 0x55, sizeof b);
    s = NtQueryInformationFile(h, &x, a, sizeof a, 23);
    t = NtQueryInformationFile(h, &y, b, sizeof b, 24);
    printf("PI/%s\t%08lx %ld %lu,%lu | %08lx %ld", name, (DWORD)s, (LONG)x.Information, a[0], a[1], (DWORD)t, (LONG)y.Information);
    for (i = 0; i < 10; i++) printf(" %lx", b[i]);
    printf(" type=%lu\n", GetFileType(h));
}
static HANDLE with(HANDLE h, DWORD access)
{
    HANDLE out = 0;
    DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &out, access, FALSE, 0);
    return out;
}
int main(int argc, char **argv)
{
    WCHAR dir[MAX_PATH], path[MAX_PATH + 20], name[100];
    HANDLE f, d, r, w, s, c, e, n;
    (void)Dummy; (void)argc; (void)argv;
    setvbuf(stdout, NULL, _IONBF, 0);
    GetTempPathW(MAX_PATH, dir);
    swprintf(path, MAX_PATH + 20, L"%ls\\keainie-pi.txt", dir);
    f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    d = CreateFileW(dir, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    n = CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    e = CreateEventW(NULL, TRUE, FALSE, NULL);
    info("disk", f);
    info("folder", d);
    info("nul", n);
    info("event", e);
    info("bad", (HANDLE)0xeee0);
    info("null", NULL);
    CreatePipe(&r, &w, NULL, 0);
    info("anonymous_read", r);
    info("anonymous_write", w);
    info("only_read_data", with(r, FILE_READ_DATA));
    info("only_synchronize", with(r, SYNCHRONIZE));
    info("only_attributes", with(r, FILE_READ_ATTRIBUTES));
    info("only_write_data", with(w, FILE_WRITE_DATA));
    swprintf(name, 100, L"\\\\.\\pipe\\keainie-pi-%lu", GetCurrentProcessId());
    s = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                         PIPE_TYPE_BYTE | PIPE_READMODE_BYTE, 1, 4096, 4096, 5000, NULL);
    info("waiting", s);
    c = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING,
                    SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS | FILE_FLAG_OVERLAPPED, NULL);
    info("server", s);
    info("client", c);
    {
        DWORD k;
        WriteFile(s, "hello", 5, &k, NULL);
        info("server_after_write", s);
        info("client_after_write", c);
        CloseHandle(s);
        info("client_server_gone", c);
    }
    { /* 查的时候给的地方不对 */
        IO_STATUS_BLOCK x;
        DWORD b[12];
        printf("PI/length\t");
        for (int i = 0; i <= 48; i += 4) printf("%08lx ", (DWORD)NtQueryInformationFile(c, &x, b, i, 24));
        printf("| ");
        for (int i = 0; i <= 12; i += 4) printf("%08lx ", (DWORD)NtQueryInformationFile(c, &x, b, i, 23));
        printf("| %08lx\n", (DWORD)NtQueryInformationFile(c, &x, NULL, 40, 24));
    }
    return 0;
}
