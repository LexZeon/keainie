/* SPDX-License-Identifier: MIT
 * 文件、目录、卷、登记项的键、原子的每一类：给多长答什么、写了多长，两种位数各问一遍。
 * 一行一类：FL/<哪个>_<类>\t<从-到>:<状态>/<长度>…；长度起先放 5555，没动的写 =。
 * 库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static union { BYTE b[1 << 16]; ULONG64 align; } u;
static NTSTATUS was; static ULONG_PTR need_was; static ULONG from;
static void put(const char *what, ULONG c) { printf("FL/%s_%lu\t", what, c); }
static void step(ULONG len, ULONG most, NTSTATUS s, ULONG_PTR need)
{
    if (!len) { was = s; need_was = need; from = 0; return; }
    if (len <= most && s == was && need == need_was) return;
    if (from == len - 1) printf("%lu", from); else printf("%lu-%lu", from, len - 1);
    if (need_was == 0x5555) printf(":%08lx/= ", (ULONG)was); else printf(":%08lx/%lx ", (ULONG)was, (ULONG)need_was);
    was = s; need_was = need; from = len;
    if (len > most) { printf("\n"); fflush(stdout); }
}
static HANDLE file(const char *path) { return CreateFileA(path, GENERIC_READ | GENERIC_WRITE | DELETE, 7, 0, CREATE_ALWAYS, 0, 0); }
int main(void)
{
    HMODULE n = GetModuleHandleA("ntdll"); char dir[MAX_PATH], path[MAX_PATH + 20], other[MAX_PATH + 20]; HANDLE f, d, r, w; ULONG c, len; DWORD got; HKEY key;
    NTSTATUS (NTAPI *query)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG) = (void *)GetProcAddress(n, "NtQueryInformationFile");
    NTSTATUS (NTAPI *set)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG) = (void *)GetProcAddress(n, "NtSetInformationFile");
    NTSTATUS (NTAPI *volume)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG) = (void *)GetProcAddress(n, "NtQueryVolumeInformationFile");
    NTSTATUS (NTAPI *set_volume)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG) = (void *)GetProcAddress(n, "NtSetVolumeInformationFile");
    NTSTATUS (NTAPI *list)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, ULONG, ULONG, BOOLEAN, UNICODE_STRING *, BOOLEAN) = (void *)GetProcAddress(n, "NtQueryDirectoryFile");
    NTSTATUS (NTAPI *query_key)(HANDLE, ULONG, void *, ULONG, ULONG *) = (void *)GetProcAddress(n, "NtQueryKey");
    NTSTATUS (NTAPI *set_key)(HANDLE, ULONG, void *, ULONG) = (void *)GetProcAddress(n, "NtSetInformationKey");
    NTSTATUS (NTAPI *query_atom)(USHORT, ULONG, void *, ULONG, ULONG *) = (void *)GetProcAddress(n, "NtQueryInformationAtom");
    setvbuf(stdout, NULL, _IONBF, 0);
    GetTempPathA(sizeof dir, dir); SetCurrentDirectoryA(dir); CreateDirectoryA("fcl", 0); GetFullPathNameA("fcl", sizeof dir, dir, 0);
    sprintf(path, "%s\\a.txt", dir); sprintf(other, "%s\\b.txt", dir);
    f = file(path); WriteFile(f, u.b, 1000, &got, 0);
    d = CreateFileA(dir, GENERIC_READ, 7, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0); CreatePipe(&r, &w, 0, 4096);
#define EACH(what, last, most, call) for (c = 0; c <= last; c++) { put(what, c); for (len = 0; len <= most + 1; len++) { IO_STATUS_BLOCK io; ULONG need = 0x5555; NTSTATUS s = 0; \
        io.Information = 0x5555; if (len <= most) { memset(u.b, 0, 512); s = call; } (void)need; step(len, most, s, need != 0x5555 ? need : io.Information); } }
    EACH("query", 82, 120, query(f, &io, u.b, len, c))
    EACH("query_pipe", 40, 60, query(r, &io, u.b, len, c))
    EACH("bad_handle", 82, 9, query((HANDLE)0x7770, &io, u.b, len, c))
    EACH("list", 82, 9, list(d, 0, 0, 0, &io, u.b, len, c, TRUE, 0, TRUE))
    for (c = 0; c <= 82; c++) { IO_STATUS_BLOCK io; NTSTATUS s; io.Information = 0x5555; s = list(d, 0, 0, 0, &io, u.b, 4096, c, TRUE, 0, TRUE); printf("FL/list_long_%lu\t%08lx/%lx\n", c, (ULONG)s, (ULONG)io.Information); }
    EACH("volume", 16, 80, volume(d, &io, u.b, len, c))
    /* 设：每一类一份新文件，全零的一块。4、10 11 65 72 这些里头有名字、有句柄 */
    for (c = 0; c <= 82; c++) {
        HANDLE g = file(other); put("set", c);
        for (len = 0; len <= 49; len++) { IO_STATUS_BLOCK io; NTSTATUS s = 0; io.Information = 0x5555; if (len <= 48) { memset(u.b, 0, 512); s = set(g, &io, u.b, len, c); } step(len, 48, s, io.Information); }
        CloseHandle(g); DeleteFileA(other);
    }
    EACH("set_volume", 16, 40, set_volume(f, &io, u.b, len, c))
    if (!RegCreateKeyA(HKEY_CURRENT_USER, "fclkey", &key)) {
        EACH("key", 12, 70, query_key(key, c, u.b, len, &need))
        EACH("set_key", 8, 20, set_key(key, c, u.b, len))
        RegCloseKey(key); RegDeleteKeyA(HKEY_CURRENT_USER, "fclkey");
    }
    { USHORT atom = GlobalAddAtomA("fclatom"); EACH("atom", 4, 40, query_atom(atom, c, u.b, len, &need)) GlobalDeleteAtom(atom); }
    CloseHandle(f); CloseHandle(d); DeleteFileA(path); RemoveDirectoryA(dir);
    return 0;
}
