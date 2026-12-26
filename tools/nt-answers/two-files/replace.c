/* SPDX-License-Identifier: MIT
 * 删一个文件、拿写好的临时文件换掉旧的：DeleteFileW、ReplaceFileW 各种情形下文件剩在哪、内容是谁的。
 * 没有参数：在临时文件夹里问。给文件夹（末尾带 \）：就在那里问。给 disks：真 Windows 上另建 exFAT、FAT32 两个虚拟磁盘也问一遍。
 * 每行一个答案：RP/<题> <错误号> <名字=内容>…。
 * 库：没有 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static WCHAR d[600], self[600];
static WCHAR *at(const WCHAR *n) { static WCHAR a[8][900]; static int k; WCHAR *p = a[k++ & 7]; lstrcpyW(p, d); lstrcatW(p, n); return p; }
#define E(x) ((x) ? 0ul : GetLastError())
static DWORD put_at(const WCHAR *path, const char *t, DWORD how)
{
    DWORD w; HANDLE f = CreateFileW(path, GENERIC_WRITE, 7, NULL, how, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return GetLastError();
    WriteFile(f, t, strlen(t), &w, NULL); CloseHandle(f); return 0;
}
static const char *get_at(const WCHAR *path)
{
    static char b[8][64]; static int k; char *p = b[k++ & 7]; DWORD r = 0; HANDLE f = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    memset(p, 0, 64);
    if (f == INVALID_HANDLE_VALUE) { sprintf(p, "e%lu", GetLastError()); return p; }
    if (!ReadFile(f, p, 60, &r, NULL) || !r) strcpy(p, "(empty)");
    CloseHandle(f); return p;
}
static HANDLE op(const WCHAR *n, DWORD a, DWORD s, DWORD fl) { return CreateFileW(at(n), a, s, NULL, OPEN_EXISTING, fl, NULL); }
static const WCHAR *const names[] = {L"doc", L"new", L"bak", L"other", L"dir\\in", L"far"};
/* 夹里有哪些名字、各是什么内容；不认得的名字只数个数 */
static void left(const char *what)
{
    WIN32_FIND_DATAW f; HANDLE h = FindFirstFileW(at(L"*"), &f); int strange = 0;
    printf("RP/%s", what);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            unsigned i; if (f.cFileName[0] == '.' && f.cFileName[1] != 'k') continue;
            for (i = 0; i < 6; i++) if (!lstrcmpiW(names[i], f.cFileName)) break;
            if (i == 6 && lstrcmpiW(f.cFileName, L"dir")) strange++;
        } while (FindNextFileW(h, &f));
        FindClose(h);
    }
    for (unsigned i = 0; i < 4; i++) { const char *g = get_at(at(names[i])); if (strcmp(g, "e2")) printf(" %ls=%s", names[i], g); }
    if (strange) printf(" strange=%d", strange);
    printf("\n"); fflush(stdout);
}
static void clr(void)
{
    for (unsigned i = 0; i < 6; i++) { SetFileAttributesW(at(names[i]), 0x80); DeleteFileW(at(names[i])); }
    SetFileAttributesW(at(L"dir"), 0x80); RemoveDirectoryW(at(L"dir"));
    { WIN32_FIND_DATAW f; HANDLE h = FindFirstFileW(at(L"*"), &f); if (h != INVALID_HANDLE_VALUE) { do if (f.cFileName[0] != '.') DeleteFileW(at(f.cFileName)); while (FindNextFileW(h, &f)); FindClose(h); } }
}
static void fresh(const char *bak) { clr(); put_at(at(L"doc"), "old", CREATE_ALWAYS); put_at(at(L"new"), "new", CREATE_ALWAYS); if (bak) put_at(at(L"bak"), bak, CREATE_ALWAYS); }
static DWORD rep(const WCHAR *to, const WCHAR *from, const WCHAR *bak) { return E(ReplaceFileW(at(to), at(from), bak ? at(bak) : NULL, 0, NULL, NULL)); }
static HANDLE kid(const char *how)
{
    WCHAR l[1500]; STARTUPINFOW si; PROCESS_INFORMATION pi; HANDLE ok = CreateEventW(NULL, TRUE, FALSE, L"rp-ok");
    wsprintfW(l, L"\"%s\" \"%s|\" kid %S", self, d, how); memset(&si, 0, sizeof si); si.cb = sizeof si;
    if (!CreateProcessW(self, l, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { printf("CreateProcess %lu\n", GetLastError()); return NULL; }
    WaitForSingleObject(ok, 20000); CloseHandle(ok); CloseHandle(pi.hThread); return pi.hProcess;
}
static void kid_ends(HANDLE k) { HANDLE go = CreateEventW(NULL, TRUE, FALSE, L"rp-go"); SetEvent(go); WaitForSingleObject(k, 20000); ResetEvent(go); CloseHandle(go); CloseHandle(k); }
static const struct { DWORD access, share; const char *name; } opens[] = {
    {GENERIC_READ, 7, "r7"}, {GENERIC_READ, 5, "r5"}, {GENERIC_READ, 3, "r3"}, {GENERIC_READ, 1, "r1"}, {GENERIC_READ | GENERIC_WRITE, 7, "rw7"}, {GENERIC_READ | DELETE, 7, "rd7"}, {GENERIC_READ, 0, "r0"}, {FILE_READ_ATTRIBUTES, 0, "a0"},
};
static BOOL links(void) { fresh(NULL); return CreateHardLinkW(at(L"other"), at(L"doc"), NULL); }

static void deletes(void)
{
    char what[200]; DWORD a, b, c; HANDLE f, g;
    for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) for (int far_off = 0; far_off < 2; far_off++) {
        /* 自己、别的进程开着的时候删，马上在原名上建新的 */
        fresh(NULL); DeleteFileW(at(L"new"));
        f = NULL; g = NULL; if (far_off) g = kid(opens[i].name); else f = op(L"doc", opens[i].access, opens[i].share, 0);
        a = E(DeleteFileW(at(L"doc"))); b = GetFileAttributesW(at(L"doc")) == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0; c = put_at(at(L"doc"), "NEW", CREATE_NEW);
        if (far_off) kid_ends(g); else CloseHandle(f);
        sprintf(what, "del_%s_%s %lu look=%lu again=%lu", far_off ? "far" : "own", opens[i].name, a, b, c); left(what);
    }
    fresh(NULL); f = op(L"doc", GENERIC_READ, 7, 0); a = E(DeleteFileW(at(L"doc"))); b = E(MoveFileW(at(L"new"), at(L"doc"))); CloseHandle(f); sprintf(what, "del_then_move %lu %lu", a, b); left(what);
    fresh(NULL); SetFileAttributesW(at(L"doc"), 1); a = E(DeleteFileW(at(L"doc"))); sprintf(what, "del_read_only %lu", a); left(what);
    clr(); CreateDirectoryW(at(L"dir"), NULL); a = E(DeleteFileW(at(L"dir"))); b = GetFileAttributesW(at(L"dir")); sprintf(what, "del_folder %lu attr=%lx", a, b & 0x10); left(what);
    clr(); a = E(DeleteFileW(at(L"doc"))); b = E(DeleteFileW(at(L"none\\doc"))); sprintf(what, "del_missing %lu %lu", a, b); left(what);
    /* 自己映射着：只读映射、映像的不算；数据映射照 POSIX 删得掉 */
    fresh(NULL); f = op(L"doc", GENERIC_READ, 7, 0); g = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL); { void *v = MapViewOfFile(g, FILE_MAP_READ, 0, 0, 0); CloseHandle(f); CloseHandle(g);
        a = E(DeleteFileW(at(L"doc"))); c = put_at(at(L"doc"), "NEW", CREATE_NEW); sprintf(what, "del_mapped %lu again=%lu still=%.3s", a, c, v ? (char *)v : "?"); UnmapViewOfFile(v); left(what); }
    /* 设了删除还没关的，再删 */
    fresh(NULL); { FILE_DISPOSITION_INFO q = {TRUE}; f = op(L"doc", GENERIC_READ | DELETE, 7, 0); SetFileInformationByHandle(f, FileDispositionInfo, &q, sizeof q); a = E(DeleteFileW(at(L"doc"))); q.DeleteFile = FALSE; b = E(SetFileInformationByHandle(f, FileDispositionInfo, &q, sizeof q)); CloseHandle(f); sprintf(what, "del_pending %lu undo=%lu", a, b); left(what); }
    if (links()) {
        f = op(L"other", GENERIC_READ, 7, 0); a = E(DeleteFileW(at(L"doc"))); c = put_at(at(L"doc"), "NEW", CREATE_NEW); CloseHandle(f); sprintf(what, "del_other_name_open %lu again=%lu", a, c); left(what);
        links(); f = op(L"other", GENERIC_READ, 3, 0); a = E(DeleteFileW(at(L"doc"))); CloseHandle(f); sprintf(what, "del_other_name_no_delete %lu", a); left(what);
    }
}

static void replaces(void)
{
    char what[200]; DWORD a, b; HANDLE f, g; const WCHAR *const none = NULL;
    for (int k = 0; k < 2; k++) {
        const WCHAR *bak = k ? L"bak" : none; const char *n = k ? "bak" : "no";
        fresh(NULL); a = rep(L"doc", L"new", bak); sprintf(what, "%s %lu", n, a); left(what);
        for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) for (int far_off = 0; far_off < 2; far_off++) for (int which = 0; which < 2; which++) {
            fresh(NULL); f = g = NULL; if (far_off) { char h[20]; sprintf(h, "%s%s", which ? "+" : "", opens[i].name); g = kid(h); } else f = op(which ? L"new" : L"doc", opens[i].access, opens[i].share, 0);
            a = rep(L"doc", L"new", bak); b = put_at(at(L"doc"), "AGAIN", CREATE_ALWAYS);
            if (far_off) kid_ends(g); else CloseHandle(f);
            sprintf(what, "%s_%s_%s_%s %lu then=%lu", n, which ? "new" : "doc", far_off ? "far" : "own", opens[i].name, a, b); left(what);
        }
        fresh(NULL); a = rep(L"doc", L"doc", bak); sprintf(what, "%s_same %lu", n, a); left(what);
        fresh(NULL); a = rep(L"doc", L"DOC", bak); sprintf(what, "%s_same_case %lu", n, a); left(what);
        fresh(NULL); DeleteFileW(at(L"doc")); a = rep(L"doc", L"new", bak); sprintf(what, "%s_doc_missing %lu", n, a); left(what);
        fresh(NULL); DeleteFileW(at(L"new")); a = rep(L"doc", L"new", bak); sprintf(what, "%s_new_missing %lu", n, a); left(what);
        fresh(NULL); SetFileAttributesW(at(L"doc"), 1); a = rep(L"doc", L"new", bak); sprintf(what, "%s_doc_read_only %lu", n, a); left(what);
        fresh(NULL); SetFileAttributesW(at(L"new"), 1); a = rep(L"doc", L"new", bak); sprintf(what, "%s_new_read_only %lu attr=%lx", n, a, GetFileAttributesW(at(L"doc")) & 7); left(what);
        clr(); put_at(at(L"new"), "new", CREATE_ALWAYS); CreateDirectoryW(at(L"dir"), NULL); a = rep(L"dir", L"new", bak); sprintf(what, "%s_doc_folder %lu", n, a); left(what);
        clr(); put_at(at(L"doc"), "old", CREATE_ALWAYS); CreateDirectoryW(at(L"dir"), NULL); a = rep(L"doc", L"dir", bak); sprintf(what, "%s_new_folder %lu", n, a); left(what);
        if (links()) {
            a = rep(L"doc", L"new", bak); sprintf(what, "%s_doc_has_link %lu", n, a); left(what);
            fresh(NULL); DeleteFileW(at(L"new")); CreateHardLinkW(at(L"new"), at(L"doc"), NULL); a = rep(L"doc", L"new", bak); sprintf(what, "%s_new_is_link_of_doc %lu", n, a); left(what);
        }
        { /* 属性、建立时间跟谁走 */
            FILETIME made = {0, 30000000}, mm = {0, 30500000}, x, y; SYSTEMTIME t1, t2; fresh(NULL); f = op(L"doc", GENERIC_WRITE, 7, 0); SetFileTime(f, &made, NULL, &made); CloseHandle(f); f = op(L"new", GENERIC_WRITE, 7, 0); SetFileTime(f, &mm, NULL, &mm); CloseHandle(f);
            SetFileAttributesW(at(L"doc"), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM); a = rep(L"doc", L"new", bak); b = GetFileAttributesW(at(L"doc")); f = op(L"doc", GENERIC_READ, 7, 0); GetFileTime(f, &x, NULL, &y); CloseHandle(f); FileTimeToSystemTime(&x, &t1); FileTimeToSystemTime(&y, &t2);
            sprintf(what, "%s_keeps %lu attr=%lx made=%s written=%s", n, a, b & 7, t1.wYear == 2009 ? "?" : (CompareFileTime(&x, &made) < 0 ? "earlier" : CompareFileTime(&x, &mm) < 0 ? "doc" : "new"), CompareFileTime(&y, &mm) < 0 ? "doc" : "new"); SetFileAttributesW(at(L"doc"), 0x80); left(what);
        }
        { WCHAR temp[600]; char volume[40]; GetTempPathW(500, temp); lstrcatW(temp, L"rp-far.tmp"); /* 临时文件在系统盘上 */
            clr(); put_at(at(L"doc"), "old", CREATE_ALWAYS); put_at(temp, "new", CREATE_ALWAYS); a = E(ReplaceFileW(at(L"doc"), temp, bak ? at(bak) : NULL, 0, NULL, NULL)); sprintf(volume, "far=%s", get_at(temp)); sprintf(what, "%s_from_temp %lu %s", n, a, volume); left(what); DeleteFileW(temp); }
    }
    fresh("BAK"); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_there %lu", a); left(what);
    fresh("BAK"); SetFileAttributesW(at(L"bak"), 1); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_read_only %lu", a); left(what);
    for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) for (int far_off = 0; far_off < 2; far_off++) {
        fresh("BAK"); f = g = NULL; if (far_off) { char h[20]; sprintf(h, "-%s", opens[i].name); g = kid(h); } else f = op(L"bak", opens[i].access, opens[i].share, 0);
        a = rep(L"doc", L"new", L"bak"); if (far_off) kid_ends(g); else CloseHandle(f); sprintf(what, "bak_%s_%s %lu", far_off ? "far" : "own", opens[i].name, a); left(what);
    }
    fresh(NULL); CreateDirectoryW(at(L"dir"), NULL); a = rep(L"doc", L"new", L"dir"); sprintf(what, "bak_folder %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"doc"); sprintf(what, "bak_is_doc %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"DOC"); sprintf(what, "bak_is_doc_case %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"new"); sprintf(what, "bak_is_new %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"none\\bak"); sprintf(what, "bak_no_folder %lu", a); left(what);
    if (links()) { CreateHardLinkW(at(L"bak"), at(L"doc"), NULL); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_is_link_of_doc %lu", a); left(what);
        fresh(NULL); CreateHardLinkW(at(L"bak"), at(L"new"), NULL); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_is_link_of_new %lu", a); left(what); }
}

static void all(const char *fs) { CreateDirectoryW(d, NULL); printf("==== %s\n", fs); fflush(stdout); deletes(); replaces(); clr(); RemoveDirectoryW(d); }
static void disk(const char *fs, char letter, int on)
{
    char path[400], line[600], cmd[700]; FILE *s; GetTempPathA(300, path); sprintf(line, "%srp-%s.txt", path, fs); s = fopen(line, "w");
    if (on) fprintf(s, "create vdisk file=\"%srp-%s.vhd\" maximum=100 type=expandable\nattach vdisk\ncreate partition primary\nformat fs=%s quick\nassign letter=%c\n", path, fs, fs, letter);
    else fprintf(s, "select vdisk file=\"%srp-%s.vhd\"\ndetach vdisk\n", path, fs);
    fclose(s); sprintf(cmd, "diskpart /s \"%s\" > nul", line); system(cmd);
}
int main(void)
{
    int c; WCHAR **v = CommandLineToArgvW(GetCommandLineW(), &c); GetModuleFileNameW(NULL, self, 600); SetConsoleOutputCP(65001);
    if (c > 3 && !wcscmp(v[2], L"kid")) {
        const WCHAR *file = v[3][0] == '+' ? L"new" : v[3][0] == '-' ? L"bak" : L"doc", *how = v[3] + (v[3][0] == '+' || v[3][0] == '-'); HANDLE f = NULL, go = CreateEventW(NULL, TRUE, FALSE, L"rp-go"), ok = CreateEventW(NULL, TRUE, FALSE, L"rp-ok");
        lstrcpyW(d, v[1]); d[lstrlenW(d) - 1] = 0;
        for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) { WCHAR w[20]; wsprintfW(w, L"%S", opens[i].name); if (!lstrcmpW(w, how)) f = op(file, opens[i].access, opens[i].share, 0); }
        SetEvent(ok); WaitForSingleObject(go, 20000); CloseHandle(f); return 0;
    }
    if (c > 1 && v[1][lstrlenW(v[1]) - 1] == '\\') { lstrcpyW(d, v[1]); all("here"); return 0; }
    { WCHAR t[300]; GetTempPathW(300, t); wsprintfW(d, L"%srp-n\\", t); all("ntfs"); }
    if (c < 2) return 0;
    disk("exfat", 'X', 1); lstrcpyW(d, L"X:\\rp\\"); all("exfat"); disk("exfat", 'X', 0);
    disk("fat32", 'Y', 1); lstrcpyW(d, L"Y:\\rp\\"); all("fat32"); disk("fat32", 'Y', 0);
    return 0;
}
