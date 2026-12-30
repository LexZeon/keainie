/* SPDX-License-Identifier: MIT
 * 删一个文件、拿写好的临时文件换掉旧的：DeleteFileW、ReplaceFileW 各种情形下文件剩在哪、内容是谁的。
 * 没有参数：在临时文件夹里问。给不存在的文件夹（末尾带 \）：就在那里问。给 disks：真 Windows 上另建 exFAT、FAT32 两个虚拟磁盘也问一遍。
 * --local：只问同一进程的题。和 replace.windows-2025.txt 去掉题名带 _far_ 的行逐行比。
 * --links：另问两个硬链接名的打开和删除共享，不计入原卷。
 * 每行一个答案：RP/<题> <错误号> <名字=内容>…。
 * 库：没有 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static WCHAR d[600], self[600], local_root[400];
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
static const struct { DWORD access, share; const char *name; } opens[] = {
    {GENERIC_READ, 7, "r7"}, {GENERIC_READ, 5, "r5"}, {GENERIC_READ, 3, "r3"}, {GENERIC_READ, 1, "r1"}, {GENERIC_READ | GENERIC_WRITE, 7, "rw7"}, {GENERIC_READ | DELETE, 7, "rd7"}, {GENERIC_READ, 0, "r0"}, {FILE_READ_ATTRIBUTES, 0, "a0"},
};
/* Server 2025 原卷中题名带 _far_ 的题都要求另一进程开着指定文件。按微软 CreateFileW、
 * OpenEventW、WaitForMultipleObjects 和 GetExitCodeProcess，打开成功才举手，
 * 父进程等到举手才答题，子进程等到收卷才关文件。失败不能算作一道没占用的题。 */
struct hold { HANDLE file, go, process; };
static unsigned completed;

static HANDLE new_event(const WCHAR *name)
{
    SetLastError(ERROR_SUCCESS);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, name);
    if (event && GetLastError() == ERROR_ALREADY_EXISTS) {
        CloseHandle(event);
        SetLastError(ERROR_ALREADY_EXISTS);
        return NULL;
    }
    return event;
}

static int child(const WCHAR *path, const WCHAR *mode, const WCHAR *token)
{
    WCHAR ready[80], done[80];
    if (lstrlenW(token) > 40 || mode[0] < L'0' || mode[0] > L'9' || mode[1]) return 1;
    unsigned i = mode[0] - L'0';
    if (i >= sizeof opens / sizeof *opens) return 1;
    wsprintfW(ready, L"rp-ok-%s", token);
    wsprintfW(done, L"rp-go-%s", token);
    HANDLE ok = OpenEventW(EVENT_MODIFY_STATE, FALSE, ready);
    HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, done);
    int result = 1;
    if (!ok || !go) {
        fprintf(stderr, "子进程打开事件失败\n");
    } else {
        HANDLE f = CreateFileW(path, opens[i].access, opens[i].share, NULL, OPEN_EXISTING, 0, NULL);
        if (f == INVALID_HANDLE_VALUE) {
            fprintf(stderr, "子进程打开失败 %lu\n", GetLastError());
        } else {
            BOOL held = SetEvent(ok) && WaitForSingleObject(go, 20000) == WAIT_OBJECT_0;
            if (CloseHandle(f) && held) result = 0;
        }
    }
    if (ok) CloseHandle(ok);
    if (go) CloseHandle(go);
    return result;
}

static BOOL release(struct hold *h)
{
    if (h->file) return CloseHandle(h->file);
    DWORD code = 1;
    BOOL waiting = WaitForSingleObject(h->process, 0) == WAIT_TIMEOUT;
    BOOL sent = SetEvent(h->go);
    BOOL ended = WaitForSingleObject(h->process, 20000) == WAIT_OBJECT_0 &&
                 GetExitCodeProcess(h->process, &code) && code == 0;
    CloseHandle(h->process);
    CloseHandle(h->go);
    if (!waiting || !sent || !ended) {
        fprintf(stderr, "占用进程收尾失败，仍在等 %d，已通知 %d，退出码 %lu\n", waiting, sent, code);
        return FALSE;
    }
    completed++;
    return TRUE;
}

static BOOL acquire(struct hold *h, const WCHAR *file, unsigned i, int far_off)
{
    if (!far_off) {
        h->file = op(file, opens[i].access, opens[i].share, 0);
        if (h->file != INVALID_HANDLE_VALUE) return TRUE;
        fprintf(stderr, "同进程打开失败 %s，错误 %lu\n", opens[i].name, GetLastError());
        return FALSE;
    }
    /* 每题两个新事件。进程号隔开同时跑的卷，序号隔开上一题迟到的答复。 */
    static unsigned sequence;
    WCHAR ready[80], done[80], token[40], line[1800];
    wsprintfW(token, L"%lu-%u", GetCurrentProcessId(), ++sequence);
    wsprintfW(ready, L"rp-ok-%s", token);
    wsprintfW(done, L"rp-go-%s", token);
    HANDLE ok = new_event(ready);
    if (!ok) {
        fprintf(stderr, "建就绪事件失败 %lu\n", GetLastError());
        return FALSE;
    }
    h->file = NULL;
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    si.cb = sizeof si;
    h->go = new_event(done);
    if (!h->go ||
        swprintf(line, 1800, L"\"%ls\" kid \"%ls\" %u %ls", self, at(file), i, token) < 0 ||
        !CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        fprintf(stderr, "启动占用进程失败 %s，错误 %lu\n", opens[i].name, GetLastError());
        if (h->go) CloseHandle(h->go);
        CloseHandle(ok);
        return FALSE;
    }
    CloseHandle(pi.hThread);
    h->process = pi.hProcess;
    HANDLE wait[] = {pi.hProcess, ok};
    DWORD result = WaitForMultipleObjects(2, wait, FALSE, 20000);
    CloseHandle(ok);
    if (result == WAIT_OBJECT_0 + 1) return TRUE;
    fprintf(stderr, "子进程没有就绪 %s，等待结果 %lu\n", opens[i].name, result);
    release(h);
    return FALSE;
}

static BOOL links(void) { fresh(NULL); return CreateHardLinkW(at(L"other"), at(L"doc"), NULL); }

static BOOL deletes(int modes)
{
    struct hold h;
    char what[200]; DWORD a, b, c; HANDLE f, g;
    for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) for (int far_off = 0; far_off < modes; far_off++) {
        /* 自己、别的进程开着的时候删，马上在原名上建新的 */
        fresh(NULL); DeleteFileW(at(L"new"));
        if (!acquire(&h, L"doc", i, far_off)) return FALSE;
        a = E(DeleteFileW(at(L"doc"))); b = GetFileAttributesW(at(L"doc")) == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0; c = put_at(at(L"doc"), "NEW", CREATE_NEW);
        if (!release(&h)) return FALSE;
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
    return TRUE;
}

static BOOL replaces(int modes)
{
    struct hold h;
    char what[200]; DWORD a, b; HANDLE f; const WCHAR *const none = NULL;
    for (int k = 0; k < 2; k++) {
        const WCHAR *bak = k ? L"bak" : none; const char *n = k ? "bak" : "no";
        fresh(NULL); a = rep(L"doc", L"new", bak); sprintf(what, "%s %lu", n, a); left(what);
        for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) for (int far_off = 0; far_off < modes; far_off++) for (int which = 0; which < 2; which++) {
            fresh(NULL);
            if (!acquire(&h, which ? L"new" : L"doc", i, far_off)) return FALSE;
            a = rep(L"doc", L"new", bak); b = put_at(at(L"doc"), "AGAIN", CREATE_ALWAYS);
            if (!release(&h)) return FALSE;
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
        { WCHAR temp[600]; char volume[40]; /* 临时文件在系统盘上 */
            lstrcpyW(temp, local_root);
            lstrcatW(temp, L"rp-far.tmp");
            clr(); put_at(at(L"doc"), "old", CREATE_ALWAYS); put_at(temp, "new", CREATE_ALWAYS); a = E(ReplaceFileW(at(L"doc"), temp, bak ? at(bak) : NULL, 0, NULL, NULL)); sprintf(volume, "far=%s", get_at(temp)); sprintf(what, "%s_from_temp %lu %s", n, a, volume); left(what); DeleteFileW(temp); }
    }
    fresh("BAK"); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_there %lu", a); left(what);
    fresh("BAK"); SetFileAttributesW(at(L"bak"), 1); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_read_only %lu", a); left(what);
    for (unsigned i = 0; i < sizeof opens / sizeof *opens; i++) for (int far_off = 0; far_off < modes; far_off++) {
        fresh("BAK");
        if (!acquire(&h, L"bak", i, far_off)) return FALSE;
        a = rep(L"doc", L"new", L"bak");
        if (!release(&h)) return FALSE;
        sprintf(what, "bak_%s_%s %lu", far_off ? "far" : "own", opens[i].name, a); left(what);
    }
    fresh(NULL); CreateDirectoryW(at(L"dir"), NULL); a = rep(L"doc", L"new", L"dir"); sprintf(what, "bak_folder %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"doc"); sprintf(what, "bak_is_doc %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"DOC"); sprintf(what, "bak_is_doc_case %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"new"); sprintf(what, "bak_is_new %lu", a); left(what);
    fresh(NULL); a = rep(L"doc", L"new", L"none\\bak"); sprintf(what, "bak_no_folder %lu", a); left(what);
    if (links()) { CreateHardLinkW(at(L"bak"), at(L"doc"), NULL); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_is_link_of_doc %lu", a); left(what);
        fresh(NULL); CreateHardLinkW(at(L"bak"), at(L"new"), NULL); a = rep(L"doc", L"new", L"bak"); sprintf(what, "bak_is_link_of_new %lu", a); left(what); }
    return TRUE;
}

/* 真机 RP/del_other_name_no_delete 没记录先开是否成功。对照同名、异名，
 * 分开问 CreateFileW 的 DELETE 权限和 DeleteFileW，再看原句柄和两个名字。 */
static DWORD try_open(const WCHAR *name, DWORD access)
{
    HANDLE f = op(name, access, 7, 0);
    if (f == INVALID_HANDLE_VALUE) return GetLastError();
    return E(CloseHandle(f));
}

static int link_sharing(void)
{
    const DWORD shares[] = {0, 3, 7};
    const WCHAR *const paths[] = {L"doc", L"other"};
    for (unsigned i = 0; i < sizeof shares / sizeof *shares; i++) {
        for (int held = 0; held < 2; held++) for (int target = 0; target < 2; target++) {
            if (!links()) return 1;
            HANDLE f = op(paths[held], GENERIC_READ, shares[i], 0);
            if (f == INVALID_HANDLE_VALUE) {
                printf("open %ls %lu share=%lu\n", paths[held], GetLastError(), shares[i]);
                return 1;
            }
            const WCHAR *name = paths[target];
            DWORD read = try_open(name, GENERIC_READ);
            DWORD write = try_open(name, GENERIC_WRITE);
            DWORD del = try_open(name, DELETE);
            DWORD removed = E(DeleteFileW(at(name)));
            DWORD seen = GetFileAttributesW(at(name)) == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0;
            DWORD n;
            char bytes[4] = {0};
            BOOL ok = ReadFile(f, bytes, 3, &n, NULL) && n == 3;
            if (!CloseHandle(f) || !ok) return 1;
            char what[200];
            sprintf(what, "links_%ls_%ls_%lu read=%lu write=%lu delete=%lu remove=%lu look=%lu held=%s",
                    paths[held], name, shares[i], read, write, del, removed, seen, bytes);
            left(what);
        }
    }
    puts("END");
    return 0;
}

static int questions(const char *fs, int modes)
{
    printf("==== %s\n", fs);
    fflush(stdout);
    /* 原卷的 48 道跨进程题和对应的同进程题逐项同答。再数一遍，防止没起子进程也对上。 */
    completed = 0;
    if (!deletes(modes) || !replaces(modes)) return 1;
    if (completed == (modes == 2 ? 48u : 0u)) return 0;
    fprintf(stderr, "跨进程占用次数不对，实际 %u\n", completed);
    return 1;
}

/* 真机 RP/no_from_temp、bak_from_temp：默认卷的新稿放在同卷另一个目录，换盘题仍从临时盘换入。
 * 同进程和跨进程都不借用已有目录和临时文件名，建不成就停，不能让 clr 清别人的文件。 */
static int run(const char *fs, int modes, const WCHAR *folder)
{
    WCHAR t[300];
    DWORD n = GetTempPathW(300, t);
    if (!n || n >= 300) return 1;
    wsprintfW(local_root, L"%srp-%lu\\", t, GetCurrentProcessId());
    if (!CreateDirectoryW(local_root, NULL)) return 1;
    if (folder) lstrcpyW(d, folder);
    else wsprintfW(d, L"%shere\\", local_root);
    if (!CreateDirectoryW(d, NULL)) { RemoveDirectoryW(local_root); return 1; }
    int result = modes ? questions(fs, modes) : link_sharing();
    clr();
    if (!RemoveDirectoryW(d)) result = 1;
    if (!RemoveDirectoryW(local_root)) result = 1;
    return result;
}

static void disk(const char *fs, char letter, int on)
{
    char path[400], line[600], cmd[700]; FILE *s; GetTempPathA(300, path); sprintf(line, "%srp-%s.txt", path, fs); s = fopen(line, "w");
    if (on) fprintf(s, "create vdisk file=\"%srp-%s.vhd\" maximum=100 type=expandable\nattach vdisk\ncreate partition primary\nformat fs=%s quick\nassign letter=%c\n", path, fs, fs, letter);
    else fprintf(s, "select vdisk file=\"%srp-%s.vhd\"\ndetach vdisk\n", path, fs);
    fclose(s); sprintf(cmd, "diskpart /s \"%s\" > nul", line); system(cmd);
}
int main(void)
{
    int c; WCHAR **v = CommandLineToArgvW(GetCommandLineW(), &c); DWORD len = GetModuleFileNameW(NULL, self, 600); SetConsoleOutputCP(65001);
    if (!v || !len || len >= 600) return 1;
    if (c == 2 && !wcscmp(v[1], L"--local")) return run("ntfs", 1, NULL);
    if (c == 2 && !wcscmp(v[1], L"--links")) return run("ntfs", 0, NULL);
    if (c == 5 && !wcscmp(v[1], L"kid")) return child(v[2], v[3], v[4]);
    if (c == 2 && v[1][0] && v[1][lstrlenW(v[1]) - 1] == '\\') {
        if (lstrlenW(v[1]) >= 600) return 1;
        return run("here", 2, v[1]);
    }
    if (c > 1 && (c != 2 || wcscmp(v[1], L"disks"))) return 2;
    int result = run("ntfs", 2, NULL);
    if (result || c < 2) return result;
    disk("exfat", 'X', 1); result = run("exfat", 2, L"X:\\rp\\"); disk("exfat", 'X', 0);
    if (result) return result;
    disk("fat32", 'Y', 1); result = run("fat32", 2, L"Y:\\rp\\"); disk("fat32", 'Y', 0);
    return result;
}
