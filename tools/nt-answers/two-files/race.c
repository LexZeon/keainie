/* SPDX-License-Identifier: MIT
 * 两个程序同时动同一个名字、写到一半给结束：文件的内容任何时候都得在、都得整。数的是丢了几回，真 Windows 和底座都该是 0；
 * 各自答什么错误、谁先谁后说不准，只在 info_ 行里。
 *   没有参数          四样各跑一阵，参数是给第几号孩子的活
 * disks.sh 用的：
 *   work <文件夹>         一直存盘、改名，等人从外面 kill -9
 *   ready <文件夹>        备好一份文档、一个要改名的、九份等着盖上去的
 *   full <文件夹> <回数>  盘满了接着写新的存、接着改名，再拿备好的九份盖；答成了几回、最后的错误号
 *   check <文件夹>        那以后看丢没丢
 * 每行一个答案：RC/<题>\t<数>。
 * 库：没有 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define ERR(x) ((x) ? 0ul : GetLastError())
/* 一份内容 4000 个字节，都是同一个字母，头尾少了、混了都看得出 */
#define SIZE 4000
static char folder[MAX_PATH - 40], self[MAX_PATH];

static const char *at(const char *name) { static char out[8][MAX_PATH]; static int turn; char *o = out[turn = (turn + 1) % 8]; sprintf(o, "%s\\%s", folder, name); return o; }
/* 写好才算：盘满、开不了的答错误号，写了一半的自己删掉 */
static DWORD put(const char *name, char letter)
{
    char text[SIZE]; DWORD n = 0, e = 0; HANDLE h = CreateFileA(at(name), GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError();
    memset(text, letter, SIZE); if (!WriteFile(h, text, SIZE, &n, NULL) || n != SIZE) e = GetLastError() | 0x10000;
    CloseHandle(h); return e;
}
/* 内容整的答字母；没有这个名字 0，正开着不让看 1，不整 2 */
static int whole(const char *name)
{
    char text[SIZE + 10]; DWORD n = 0, e; HANDLE h = CreateFileA(at(name), GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { e = GetLastError(); return e == ERROR_FILE_NOT_FOUND ? 0 : 1; }
    ReadFile(h, text, sizeof text, &n, NULL); CloseHandle(h);
    if (n != SIZE) return 2;
    for (DWORD i = 1; i < n; i++) if (text[i] != *text) return 2;
    return *text;
}
static HANDLE named(const char *name) { return CreateFileA(at(name), DELETE | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); }
static DWORD moved(const char *from, const char *to, BOOL over)
{
    BYTE room[sizeof(FILE_RENAME_INFO) + MAX_PATH * 2] = {0}; FILE_RENAME_INFO *r = (void *)room; HANDLE h = named(from); DWORD e;
    if (h == INVALID_HANDLE_VALUE) return GetLastError();
    r->ReplaceIfExists = over; r->FileNameLength = (MultiByteToWideChar(CP_ACP, 0, at(to), -1, r->FileName, MAX_PATH) - 1) * 2;
    e = ERR(SetFileInformationByHandle(h, FileRenameInfo, r, sizeof room)); CloseHandle(h); return e;
}

/* 盖上去的三种写法，换着来：改名盖上去、按句柄盖上去、ReplaceFile */
static DWORD over(const char *mine, int way)
{
    switch (way % 3) {
    case 0: return ERR(MoveFileExA(at(mine), at("doc"), MOVEFILE_REPLACE_EXISTING));
    case 1: return moved(mine, "doc", TRUE);
    default: return ERR(ReplaceFileA(at("doc"), at(mine), NULL, 0, NULL, NULL));
    }
}
static DWORD save(const char *mine, char letter, int way) { DWORD e = put(mine, letter); return e ? e : over(mine, way); }

/* 孩子的活，做到让人结束或者 rounds 回 */
static int kid(int what, int number, int rounds)
{
    char mine[20], from[20], to[20]; int done = 0; sprintf(mine, "new%d", number);
    for (int i = 0; i < rounds; i++) switch (what) {
    case 0: done += !save(mine, 'A' + number, i); break;                                             /* 存盘，三种写法换着来 */
    case 10: case 11: case 12: done += !save(mine, 'A' + number, what - 10); break;                  /* 只用一种 */
    case 1: done += !moved(number ? "b" : "a", number ? "a" : "b", FALSE); break;                    /* 一个 a 改 b，一个 b 改 a，不许盖 */
    case 20: done += !save("new", 'S', 0); break;                                                    /* 一直换掉 doc */
    case 21: DeleteFileA(at("doc")); done += !put("doc", 'S'); break;                                /* 一直删了重写 */
    case 2: sprintf(from, "n%d", i); sprintf(to, "n%d", i + 1); done += !moved(from, to, FALSE); break; /* 一个名字接一个名字地改 */
    }
    return done;
}
static HANDLE start(int what, int number, int rounds)
{
    char line[MAX_PATH * 2 + 60]; STARTUPINFOA si; PROCESS_INFORMATION pi; memset(&si, 0, sizeof si); si.cb = sizeof si;
    snprintf(line, sizeof line, "\"%s\" kid %d %d %d \"%s\"", self, what, number, rounds, folder);
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { printf("RC/CreateProcess\t%lu\n", GetLastError()); exit(1); }
    CloseHandle(pi.hThread); return pi.hProcess;
}
static DWORD finish(HANDLE kid) { DWORD code = 0; WaitForSingleObject(kid, 60000); GetExitCodeProcess(kid, &code); CloseHandle(kid); return code; }
/* 夹里别的名字：留下来的临时文件有几个。Mac 在 exFAT、FAT32 上把扩展属性放在旁边一个 ._ 开头的文件里，不算 */
static int others(void)
{
    WIN32_FIND_DATAA f; int count = 0; HANDLE h = FindFirstFileA(at("*"), &f);
    do if (strcmp(f.cFileName, ".") && strcmp(f.cFileName, "..") && strncmp(f.cFileName, "._", 2)) count++; while (FindNextFileA(h, &f));
    FindClose(h); return count;
}
static void clear(void)
{
    WIN32_FIND_DATAA f; HANDLE h = FindFirstFileA(at("*"), &f);
    do if (strcmp(f.cFileName, ".") && strcmp(f.cFileName, "..")) DeleteFileA(at(f.cFileName)); while (FindNextFileA(h, &f));
    FindClose(h);
}
static int survivors(void)
{
    WIN32_FIND_DATAA f; int count = 0; HANDLE h = FindFirstFileA(at("*"), &f);
    do if (f.cFileName[0] == 'n' && whole(f.cFileName) == 'N') count++; while (FindNextFileA(h, &f));
    FindClose(h); return count;
}

static void together(void)
{
    HANDLE a, b; int gone = 0, torn = 0, seen = 0, x; DWORD done;
    /* 两个程序不停地存同一份，旁边一个不停地看。ReplaceFile 的真 Windows 自己也会空一阵、剩下临时文件，只记着看 */
    for (int way = 0; way < 3; way++) {
        static const char *const names[] = {"MoveFileEx", "handle", "ReplaceFile"};
        gone = torn = seen = 0; clear(); put("doc", 'O'); a = start(10 + way, 0, 300); b = start(10 + way, 1, 300);
        while (WaitForSingleObject(a, 0) || WaitForSingleObject(b, 0)) { x = whole("doc"); seen++; gone += !x; torn += x == 2; }
        done = finish(a) + finish(b); x = whole("doc");
        printf("info_saving_together_%s\tlooked=%d gone=%d saved=%lu others=%d\n", names[way], seen, gone, done, others() - 1);
        if (way < 2) printf("RC/saving_together_%s\tgone=%d torn=%d left=%d\n", names[way], gone, torn, x >= 'A');
    }
    /* 一个把 a 改成 b，一个把 b 改成 a */
    clear(); put("a", 'N'); a = start(1, 0, 3000); b = start(1, 1, 3000); done = finish(a) + finish(b);
    printf("info_renaming_back\tmoved=%lu\n", done); printf("RC/renaming_back\twhole=%d others=%d\n", (whole("a") == 'N') + (whole("b") == 'N'), others() - 1);
}

/* 一个一直换掉、删掉 doc，这边一直开它写：开着又不许别人删，名字上就一直得是这一个，不然写进去的跟着没了的文件一起没 */
static void opened(void)
{
    for (int way = 0; way < 2; way++) {
        HANDLE a, h, again; BY_HANDLE_FILE_INFORMATION mine, there; int count = 0, unnamed = 0, other = 0; DWORD n;
        clear(); put("doc", 'O'); a = start(20 + way, 0, 1500);
        while (WaitForSingleObject(a, 0)) {
            h = CreateFileA(at("doc"), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE) continue;
            count++; WriteFile(h, "S", 1, &n, NULL); if (count % 4 == 0) Sleep(0);
            unnamed += !GetFileInformationByHandle(h, &mine) || mine.nNumberOfLinks != 1;
            again = CreateFileA(at("doc"), FILE_READ_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
            other += again == INVALID_HANDLE_VALUE || !GetFileInformationByHandle(again, &there) || there.nFileIndexLow != mine.nFileIndexLow || there.nFileIndexHigh != mine.nFileIndexHigh;
            CloseHandle(again); CloseHandle(h);
        }
        printf("info_opened_while_%s\topened=%d changed=%lu\n", way ? "deleted" : "replaced", count, finish(a));
        printf("RC/opened_while_%s\tunnamed=%d other=%d\n", way ? "deleted" : "replaced", unnamed, other);
    }
}

static void killed(void)
{
    int gone = 0, torn = 0, lost = 0, twice = 0, x; HANDLE a;
    for (int way = 0; way < 2; way++) {
        gone = torn = 0;
        for (int i = 0; i < 24; i++) {
            clear(); put("doc", 'O'); a = start(way ? 12 : 10 + i % 2, 0, 1000000); Sleep(30 + i * 7 % 50); TerminateProcess(a, 9); finish(a);
            x = whole("doc"); gone += !x; torn += x == 2;
        }
        printf("%s\tgone=%d torn=%d\n", way ? "info_killed_while_ReplaceFile" : "RC/killed_while_saving", gone, torn);
    }
    for (int i = 0; i < 25; i++) {
        clear(); put("n0", 'N'); a = start(2, 0, 1000000); Sleep(30 + i * 7 % 50); TerminateProcess(a, 9); finish(a);
        x = survivors(); lost += !x; twice += x > 1;
    }
    printf("RC/killed_while_renaming\tlost=%d twice=%d\n", lost, twice); fflush(stdout);
}

int main(int argc, char **argv)
{
    char temp[MAX_PATH - 80] = ""; GetModuleFileNameA(NULL, self, MAX_PATH);
    if (argc > 5 && !strcmp(argv[1], "kid")) { strcpy(folder, argv[5]); return kid(atoi(argv[2]), atoi(argv[3]), atoi(argv[4])); }
    if (argc > 2 && !strcmp(argv[1], "work")) {
        char from[20], to[20]; DWORD e, full = 0; strcpy(folder, argv[2]); put("doc", 'O'); put("n0", 'N'); printf("ready\n"); fflush(stdout);
        for (int i = 0;; i++) {
            e = save("new0", 'a' + i % 20, i); full += e != 0; sprintf(from, "n%d", i); sprintf(to, "n%d", i + 1); e = moved(from, to, FALSE);
            if (e) { printf("rename %d: %lu\n", i, e); return 1; }
            if (i % 100 == 99) { printf("%d saved=%lu\n", i + 1, i + 1 - full); fflush(stdout); }
        }
    }
    if (argc > 2 && !strcmp(argv[1], "ready")) {
        char name[20]; DWORD e; strcpy(folder, argv[2]); e = put("doc", 'O') | put("n0", 'N');
        for (int i = 0; i < 9; i++) { sprintf(name, "r%d", i); e |= put(name, 'R'); }
        printf("ready %lu\n", e); return e != 0;
    }
    if (argc > 3 && !strcmp(argv[1], "full")) {
        char name[20], from[20], to[20]; int covered = 0, saved = 0, renamed = 0, now = 0; DWORD e, cover = 0, save_ = 0, rename_ = 0; strcpy(folder, argv[2]);
        for (sprintf(from, "n%d", now); now < 1000 && !whole(from); sprintf(from, "n%d", ++now)) ;
        for (int i = 0; i < atoi(argv[3]); i++) {
            e = save("new0", 'a' + i % 20, i); if (e) save_ = e; else saved++;
            sprintf(from, "n%d", now); sprintf(to, "n%d", now + 1); e = moved(from, to, FALSE); if (e) rename_ = e; else renamed++, now++;
        }
        for (int i = 0; i < 9; i++) { sprintf(name, "r%d", i); if (!whole(name)) continue; e = over(name, i); if (e) cover = e; else covered++; }
        printf("saved=%d,%lu renamed=%d,%lu covered=%d,%lu\n", saved, save_, renamed, rename_, covered, cover); return 0;
    }
    if (argc > 2 && !strcmp(argv[1], "check")) { strcpy(folder, argv[2]); int x = whole("doc"); printf("RC/check\tgone=%d torn=%d names=%d\n", !x, x == 2, survivors()); return 0; }
    if (argc > 1) strcpy(temp, argv[1]); else GetTempPathA(sizeof temp, temp);
    sprintf(folder, "%src-%lu", temp, GetCurrentProcessId()); CreateDirectoryA(folder, NULL);
    together(); opened(); killed(); clear(); printf("RC/folder_empty\t%d\n", RemoveDirectoryA(folder)); return 0;
}
