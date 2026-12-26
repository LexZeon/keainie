/* SPDX-License-Identifier: MIT
 * 第 64 类（删）、第 65 类（改名）带各种标志，在 NTFS、exFAT、FAT32 上答什么、名字什么时候空出来；ReplaceFileW 写错大小写时剩下的叫什么。
 * 文件夹有人开着的时候 RemoveDirectoryW 以后，名字空没空。
 * 没有参数：在临时文件夹里问。给文件夹（末尾带 \）：就在那里问。给 disks：真 Windows 上另建 exFAT、FAT32 两个虚拟磁盘也问一遍。
 * 每行一个答案：PX/<题> <状态码、错误号> <名字=内容>…。
 * 库：-lntdll -lshell32 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static WCHAR d[600];
static WCHAR *at(const WCHAR *n) { static WCHAR a[8][900]; static int k; WCHAR *p = a[k++ & 7]; lstrcpyW(p, d); lstrcatW(p, n); return p; }
#define E(x) ((x) ? 0ul : GetLastError())
static void put(const WCHAR *n, const char *t) { DWORD w; HANDLE f = CreateFileW(at(n), GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, t, strlen(t), &w, NULL); CloseHandle(f); }
static DWORD put_error(const WCHAR *n) { HANDLE f = CreateFileW(at(n), GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL); DWORD e = f == INVALID_HANDLE_VALUE ? GetLastError() : 0; CloseHandle(f); return e; }
static HANDLE op(const WCHAR *n, DWORD a, DWORD s) { return CreateFileW(at(n), a, s, NULL, OPEN_EXISTING, 0, NULL); }
static const char *get(const WCHAR *n) { static char b[8][64]; static int k; char *p = b[k++ & 7]; DWORD r = 0; HANDLE f = op(n, GENERIC_READ, 7); memset(p, 0, 64); if (f == INVALID_HANDLE_VALUE) { sprintf(p, "e%lu", GetLastError()); return p; } ReadFile(f, p, 60, &r, NULL); CloseHandle(f); return p; }
static NTSTATUS rename_as(HANDLE f, const WCHAR *to, ULONG flags, int cls)
{
    struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[700]; } r; IO_STATUS_BLOCK io; UNICODE_STRING nt; memset(&r, 0, sizeof r);
    if (!RtlDosPathNameToNtPathName_U(at(to), &nt, NULL, NULL)) return -1;
    r.flags = flags; r.length = nt.Length; memcpy(r.name, nt.Buffer, nt.Length); return NtSetInformationFile(f, &io, &r, sizeof r, cls);
}
static void all(const char *fs)
{
    static const ULONG del[] = {0, 1, 2, 3, 5, 7, 0x11, 0x13, 8, 9}, ren[] = {0, 1, 2, 3, 0x40, 0x41, 0x43}; char u[60]; WCHAR name[30] = L"?", vol[4] = {d[0], ':', '\\', 0}; DWORD flags = 0, len; ULONG v; IO_STATUS_BLOCK io; NTSTATUS st; HANDLE f, g; unsigned i;
    GetVolumeInformationW(vol, NULL, 0, NULL, &len, &flags, name, 30); WideCharToMultiByte(CP_UTF8, 0, name, -1, u, 60, NULL, NULL);
    CreateDirectoryW(d, NULL); printf("==== %s\nPX/volume %s posix=%d links=%d\n", fs, u, !!(flags & 0x400), !!(flags & 0x400000));
    for (i = 0; i < sizeof del / sizeof *del; i++) {
        put(L"a", "a"); f = op(L"a", DELETE | GENERIC_READ, 7); g = op(L"a", GENERIC_READ, 7); v = del[i]; st = NtSetInformationFile(f, &io, &v, 4, 64); CloseHandle(f);
        printf("PX/del_%lx %08lx set_closed=%s", v, (ULONG)st, get(L"a")); CloseHandle(g); printf(" all_closed=%s\n", get(L"a")); DeleteFileW(at(L"a"));
    }
    for (i = 0; i < sizeof ren / sizeof *ren; i++) for (int open = 0; open < 4; open++) {
        put(L"a", "a"); put(L"b", "b"); if (open == 3) SetFileAttributesW(at(L"b"), 1); f = op(L"a", DELETE | SYNCHRONIZE, 7); g = open && open < 3 ? op(L"b", GENERIC_READ, open == 1 ? 7 : 3) : NULL; st = rename_as(f, L"b", ren[i], 65); CloseHandle(f);
        printf("PX/ren_%lx_%s %08lx a=%s b=%s", ren[i], open == 0 ? "closed" : open == 1 ? "open7" : open == 2 ? "open3" : "readonly", (ULONG)st, get(L"a"), get(L"b")); if (g) CloseHandle(g); printf(" then b=%s\n", get(L"b")); SetFileAttributesW(at(L"b"), 0x80); DeleteFileW(at(L"a")); DeleteFileW(at(L"b"));
    }
    /* 盖过只差大小写的名字，剩下的照谁写：ReplaceFileW（不留、留旧的）、MoveFileExW、按句柄、照 POSIX；链接盖上去的；空文件夹 */
    for (i = 0; i < 7; i++) {
        static const char *const ways[] = {"no", "bak", "move", "handle", "posix", "link", "folder"}; WIN32_FIND_DATAW w; HANDLE h; put(L"doc", "old"); put(L"new", "new");
        if (i == 6) { DeleteFileW(at(L"doc")); DeleteFileW(at(L"new")); CreateDirectoryW(at(L"doc"), NULL); CreateDirectoryW(at(L"new"), NULL); }
        if (i < 2) st = E(ReplaceFileW(at(L"DOC"), at(L"NEW"), i ? at(L"Bak") : NULL, 0, NULL, NULL));
        else if (i == 2) st = E(MoveFileExW(at(L"new"), at(L"DOC"), 1));
        else { f = CreateFileW(at(L"new"), DELETE | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); st = rename_as(f, L"DOC", i == 3 || i == 5 ? 1 : 3, i == 5 ? 11 : i == 3 ? 10 : 65); CloseHandle(f); }
        printf("PX/case_%s %lx", ways[i], (ULONG)st); h = FindFirstFileW(at(L"*"), &w); do if (w.cFileName[0] != '.') printf(" %ls", w.cFileName); while (FindNextFileW(h, &w)); FindClose(h); printf("\n");
        DeleteFileW(at(L"doc")); DeleteFileW(at(L"new")); DeleteFileW(at(L"bak")); RemoveDirectoryW(at(L"doc")); RemoveDirectoryW(at(L"new"));
    }
    /* 文件夹：有人开着（许删、不许删、自己设了要删）时删，名字上马上再建；里头有东西的 */
    for (i = 0; i < 4; i++) {
        static const char *const ways[] = {"open7", "open3", "marked", "full"}; DWORD x, y, z, a; CreateDirectoryW(at(L"dir"), NULL); if (i == 3) put(L"dir\\in", "in");
        f = CreateFileW(at(L"dir"), i == 2 ? DELETE | SYNCHRONIZE : FILE_LIST_DIRECTORY, i == 1 ? 3 : 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); if (i == 2) { v = 1; NtSetInformationFile(f, &io, &v, 1, 13); }
        x = E(RemoveDirectoryW(at(L"dir"))); a = GetFileAttributesW(at(L"dir")) == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0; y = E(CreateDirectoryW(at(L"dir"), NULL)); z = put_error(L"dir\\new"); CloseHandle(f);
        printf("PX/folder_%s %lu there=%lu again=%lu inside=%lu", ways[i], x, a, y, z); DeleteFileW(at(L"dir\\in")); DeleteFileW(at(L"dir\\new")); x = E(RemoveDirectoryW(at(L"dir"))); printf(" removed=%lu\n", x);
    }
    RemoveDirectoryW(d); fflush(stdout);
}
static void disk(const char *fs, char letter, int on)
{
    char path[400], line[600], cmd[700]; FILE *s; GetTempPathA(300, path); sprintf(line, "%spx-%s.txt", path, fs); s = fopen(line, "w");
    if (on) fprintf(s, "create vdisk file=\"%spx-%s.vhd\" maximum=100 type=expandable\nattach vdisk\ncreate partition primary\nformat fs=%s quick\nassign letter=%c\n", path, fs, fs, letter);
    else fprintf(s, "select vdisk file=\"%spx-%s.vhd\"\ndetach vdisk\n", path, fs);
    fclose(s); sprintf(cmd, "diskpart /s \"%s\" > nul", line); system(cmd);
}
int main(void)
{
    int c; WCHAR **v = CommandLineToArgvW(GetCommandLineW(), &c);
    if (c > 1 && v[1][lstrlenW(v[1]) - 1] == '\\') { lstrcpyW(d, v[1]); all("here"); return 0; }
    { WCHAR t[300]; GetTempPathW(300, t); wsprintfW(d, L"%spx-n\\", t); all("ntfs"); }
    if (c < 2) return 0;
    disk("exfat", 'X', 1); lstrcpyW(d, L"X:\\px\\"); all("exfat"); disk("exfat", 'X', 0);
    disk("fat32", 'Y', 1); lstrcpyW(d, L"Y:\\px\\"); all("fat32"); disk("fat32", 'Y', 0);
    return 0;
}
