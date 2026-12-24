/* SPDX-License-Identifier: MIT
 * 管道的读法、等不等（文档「FILE_PIPE_INFORMATION」，第 23 类，SetNamedPipeHandleState 走它）：要什么权限、什么值不认、
 * 不等的时候空着读答什么。每行一个答案：PM/<题>\t<答案>。
 * 库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

NTSTATUS NTAPI NtSetInformationFile(HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, FILE_INFORMATION_CLASS);
static const char *ask(HANDLE h)
{
    static char b[8][80]; static int n; char *o = b[n = (n + 1) & 7];
    IO_STATUS_BLOCK io = {{0x77}, 0x77}; DWORD v[2] = {99, 99};
    NTSTATUS s = NtQueryInformationFile(h, &io, v, 8, 23);
    sprintf(o, "%08lx i%d %lu,%lu", s, (int)io.Information, v[0], v[1]);
    return o;
}
static const char *set(HANDLE h, DWORD mode, DWORD wait, ULONG size)
{
    static char b[8][80]; static int n; char *o = b[n = (n + 1) & 7];
    IO_STATUS_BLOCK io = {{0x77}, 0x77}; DWORD v[2] = {mode, wait};
    NTSTATUS s = NtSetInformationFile(h, &io, v, size, 23);
    sprintf(o, "%08lx st=%lx i%d", s, io.Status, (int)io.Information);
    return o;
}
static HANDLE with(HANDLE h, DWORD access) { HANDLE o = 0; DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &o, access, FALSE, 0); return o; }
static const char *reads(HANDLE h, DWORD n)
{
    static char b[8][80]; static int k; char *o = b[k = (k + 1) & 7], got[32]; DWORD c = 77; BOOL ok;
    SetLastError(0); ok = ReadFile(h, got, n, &c, NULL); sprintf(o, "%d e%lu n%lu", ok, GetLastError(), c); return o;
}
static void rights(const char *name, HANDLE h)
{
    static const DWORD each[] = {SYNCHRONIZE, FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES, FILE_READ_DATA, FILE_WRITE_DATA, READ_CONTROL};
    for (int i = 0; i < 6; i++) {
        HANDLE d = with(h, each[i]);
        printf("PM/%s_%lx\tget=%s set=%s\n", name, each[i], ask(d), set(d, 0, 0, 8));
        CloseHandle(d);
    }
}
int main(void)
{
    HANDLE r, w, s, c; DWORD n; WCHAR path[MAX_PATH];
    setvbuf(stdout, NULL, _IONBF, 0);
    CreatePipe(&r, &w, NULL, 0);
    printf("PM/new\t%s / %s\n", ask(r), ask(w));
    printf("PM/message_on_bytes\t%s / %s\n", set(r, 1, 0, 8), set(w, 1, 0, 8));
    printf("PM/bad\t%s / %s / %s\n", set(r, 2, 0, 8), set(r, 0, 2, 8), set(r, 1, 2, 8));
    printf("PM/sizes\t%s / %s / %s\n", set(r, 0, 0, 4), set(r, 0, 0, 0), set(r, 0, 0, 16));
    printf("PM/nowait\t%s now %s\n", set(r, 0, 1, 8), ask(r));
    printf("PM/nowait_empty\t%s\n", reads(r, 5));
    printf("PM/nowait_zero\t%s\n", reads(r, 0));
    WriteFile(w, "abc", 3, &n, NULL);
    printf("PM/nowait_some\t%s\n", reads(r, 5));
    { HANDLE d = with(r, GENERIC_READ | FILE_READ_ATTRIBUTES); printf("PM/duplicate\t%s\n", ask(d)); CloseHandle(d); }
    CloseHandle(w);
    printf("PM/nowait_closed\t%s\n", reads(r, 5));
    printf("PM/closed\t%s set=%s\n", ask(r), set(r, 0, 0, 8));
    CloseHandle(r);
    s = CreateNamedPipeW(L"\\\\.\\pipe\\pm-1", PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 4, 4096, 4096, 0, NULL);
    printf("PM/listening\t%s set=%s\n", ask(s), set(s, 0, 0, 8));
    printf("PM/listening_back\t%s now %s\n", set(s, 1, 0, 8), ask(s));
    c = CreateFileW(L"\\\\.\\pipe\\pm-1", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    printf("PM/connected\t%s / %s\n", ask(s), ask(c));
    rights("server", s); rights("client", c);
    printf("PM/client_message\t%s now %s / %s\n", set(c, 1, 0, 8), ask(c), ask(s));
    DisconnectNamedPipe(s);
    printf("PM/disconnected\t%s set=%s / %s set=%s\n", ask(s), set(s, 0, 0, 8), ask(c), set(c, 0, 0, 8));
    CloseHandle(c);
    c = CreateFileW(L"\\\\.\\pipe\\pm-1", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    CloseHandle(s);
    printf("PM/server_gone\t%s set=%s\n", ask(c), set(c, 0, 0, 8));
    GetModuleFileNameW(NULL, path, MAX_PATH);
    c = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    printf("PM/disk\t%s set=%s bad=%s short=%s\n", ask(c), set(c, 0, 0, 8), set(c, 2, 2, 8), set(c, 0, 0, 4));
    CloseHandle(c);
    c = CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    printf("PM/nul\t%s set=%s\n", ask(c), set(c, 0, 0, 8));
    CloseHandle(c);
    printf("PM/bad_handle\t%s set=%s bad=%s\n", ask(c), set(c, 0, 0, 8), set(c, 2, 2, 8));
    { HANDLE e = CreateEventW(0, 0, 0, 0); printf("PM/event\t%s set=%s\n", ask(e), set(e, 0, 0, 8)); }
    return 0;
}
