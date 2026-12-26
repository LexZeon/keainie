/* SPDX-License-Identifier: MIT
 * 关掉时要删的文件（文档「CreateFileW」的 FILE_FLAG_DELETE_ON_CLOSE），句柄交给了别的进程，最后拿着的那个给结束了、退出了、关了：
 * 删的是哪个名字，名字上后来新写的东西还在不在，没删成的文件夹以后还删不删，拿回来关掉马上再建同名的。
 * 每行一个答案：LT/<题>\t<答案>。先交后关、继承这些在 ../chromium/xgone.c。
 * 库：没有 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define SAY(name, ...) do { printf("LT/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
enum { CLOSE, MAKE, MAKEDIR, QUIT, GIVE, SPAWN };
typedef struct { int what; ULONG64 handle; DWORD pid; char path[MAX_PATH]; } Ask;
typedef struct { ULONG64 value; DWORD error; } Told;
typedef struct { HANDLE to, from, process; } Kid;
static char self[MAX_PATH], folder[MAX_PATH];
static int child(void)
{
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE); Ask a; Told t; DWORD n;
    while (ReadFile(in, &a, sizeof(a), &n, NULL) && n == sizeof(a)) {
        HANDLE x; SetLastError(0); t.value = 0;
        switch (a.what) {
        case CLOSE: t.value = CloseHandle((HANDLE)(ULONG_PTR)a.handle); break;
        case MAKE: x = CreateFileA(a.path, GENERIC_READ | GENERIC_WRITE | DELETE, 7, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL); WriteFile(x, "OLD", 3, &n, NULL); t.value = (ULONG_PTR)x; break;
        case MAKEDIR: CreateDirectoryA(a.path, NULL); x = CreateFileA(a.path, GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_DELETE_ON_CLOSE, NULL); t.value = (ULONG_PTR)x; break;
        case QUIT: ExitProcess(3);
        case GIVE: { HANDLE to = OpenProcess(PROCESS_DUP_HANDLE, FALSE, a.pid), y = NULL; DuplicateHandle(GetCurrentProcess(), (HANDLE)(ULONG_PTR)a.handle, to, &y, 0, FALSE, DUPLICATE_SAME_ACCESS); t.error = GetLastError(); CloseHandle(to); t.value = (ULONG_PTR)y; break; }
        case SPAWN: { STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; char line[MAX_PATH + 20]; sprintf(line, "\"%s\" nothing", self); t.value = CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi); WaitForSingleObject(pi.hProcess, 20000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); break; }
        }
        t.error = GetLastError(); WriteFile(out, &t, sizeof(t), &n, NULL);
    }
    return 0;
}
static DWORD other;
static Told ask(Kid *k, int what, ULONG64 h, const char *path) { Ask a = { what, h, other, "" }; Told t = { 0, 0 }; DWORD n; if (path) strcpy(a.path, path); WriteFile(k->to, &a, sizeof(a), &n, NULL); if (what == QUIT || !ReadFile(k->from, &t, sizeof(t), &n, NULL)) t.error = 99999; return t; }
static void start(Kid *k)
{
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE }; HANDLE r, w; char line[MAX_PATH + 20]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    CreatePipe(&r, &k->to, &sa, 0); CreatePipe(&k->from, &w, &sa, 0); SetHandleInformation(k->to, HANDLE_FLAG_INHERIT, 0); SetHandleInformation(k->from, HANDLE_FLAG_INHERIT, 0);
    si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = r; si.hStdOutput = w; si.hStdError = GetStdHandle(STD_ERROR_HANDLE); sprintf(line, "\"%s\" child", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); exit(1); }
    CloseHandle(pi.hThread); CloseHandle(r); CloseHandle(w); k->process = pi.hProcess;
}
static void stop(Kid *k) { CloseHandle(k->to); WaitForSingleObject(k->process, 20000); CloseHandle(k->from); CloseHandle(k->process); }
static const char *there(const char *path) { static char out[8][20]; static int turn; char *o = out[turn = (turn + 1) % 8]; if (GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES) return "1"; DWORD e = GetLastError(); if (e == 2) return "0"; sprintf(o, "e%lu", e); return o; }
static const char *path_of(const char *name) { static char out[8][MAX_PATH]; static int turn; char *o = out[turn = (turn + 1) % 8]; snprintf(o, MAX_PATH, "%s\\%s", folder, name); return o; }
static const char *text(const char *path) { static char out[8][20]; static int turn; char *o = out[turn = (turn + 1) % 8]; DWORD n = 0; HANDLE h = CreateFileA(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); if (h == INVALID_HANDLE_VALUE) { sprintf(o, "e%lu", GetLastError()); return o; } ReadFile(h, o, 10, &n, NULL); o[n] = 0; CloseHandle(h); return o; }
static DWORD put(const char *path, DWORD how, const char *what) { DWORD n; HANDLE h = CreateFileA(path, GENERIC_WRITE, 7, NULL, how, 0, NULL); if (h == INVALID_HANDLE_VALUE) return GetLastError(); WriteFile(h, what, strlen(what), &n, NULL); CloseHandle(h); return 0; }
static HANDLE on_close(const char *path, DWORD flags) { return CreateFileA(path, GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE | flags, NULL); }
static HANDLE given(HANDLE h, Kid *to) { HANDLE there = NULL; if (!DuplicateHandle(GetCurrentProcess(), h, to->process, &there, 0, FALSE, DUPLICATE_SAME_ACCESS)) SAY("dup", "e=%lu", GetLastError()); return there; }
static void hand(HANDLE h, Kid *to) { given(h, to); CloseHandle(h); }
static void kill(Kid *k) { TerminateProcess(k->process, 5); WaitForSingleObject(k->process, 20000); Sleep(200); stop(k); }
int main(int argc, char **argv)
{
    GetModuleFileNameA(NULL, self, sizeof(self)); if (argc > 1 && !strcmp(argv[1], "child")) return child(); if (argc > 1 && !strcmp(argv[1], "nothing")) return 0;
    int rounds = argc > 1 ? atoi(argv[1]) : 200;
    char temp[MAX_PATH]; GetTempPathA(sizeof(temp), temp); snprintf(folder, sizeof(folder), "%slent-%lu", temp, GetCurrentProcessId()); CreateDirectoryA(folder, NULL);
    Kid a, b; const char *p, *q, *s, *u; Told t; HANDLE h, r; DWORD e;
    /* 自己开的交给孩子，自己先关，孩子给结束：文件夹；有两个名字、中间改过名的；开的时候一个名字、后来又加了一个的，关了和给结束 */
    start(&b); p = path_of("dir"); CreateDirectoryA(p, NULL); h = on_close(p, FILE_FLAG_BACKUP_SEMANTICS); hand(h, &b); s = there(p); kill(&b);
    SAY("killed_folder", "held=%s then=%s", s, there(p)); RemoveDirectoryA(p);
    start(&b); p = path_of("two"); q = path_of("two_other"); u = path_of("two_moved"); put(p, CREATE_ALWAYS, "abc"); CreateHardLinkA(q, p, NULL); h = on_close(p, 0); hand(h, &b); s = there(p);
    e = MoveFileA(p, u) ? 0 : GetLastError(); kill(&b); SAY("killed_two_names", "held=%s moved=%lu then=%s,%s,%s", s, e, there(p), there(u), there(q)); DeleteFileA(q); DeleteFileA(u); DeleteFileA(p);
    for (int killed = 0; killed < 2; killed++) {
        start(&b); p = path_of("keep"); q = path_of("keep_other"); put(p, CREATE_ALWAYS, "abc"); h = on_close(p, 0); r = given(h, &b); e = CreateHardLinkA(q, p, NULL) ? 0 : GetLastError(); CloseHandle(h); s = there(p);
        if (killed) kill(&b); else { ask(&b, CLOSE, (ULONG_PTR)r, NULL); stop(&b); }
        SAY(killed ? "linked_killed" : "linked_closed", "link=%lu held=%s then=%s,%s", e, s, there(p), there(q)); DeleteFileA(q); DeleteFileA(p);
    }
    /* 甲开的交给乙，甲先关；乙给结束；名字上新写了东西；甲再退出 */
    start(&a); start(&b);
    p = path_of("orphan.txt"); t = ask(&a, MAKE, 0, p); other = GetProcessId(b.process); r = (HANDLE)(ULONG_PTR)ask(&a, GIVE, t.value, NULL).value; ask(&a, CLOSE, t.value, NULL); q = there(p);
    TerminateProcess(b.process, 5); WaitForSingleObject(b.process, 20000); Sleep(300); s = there(p); e = put(p, CREATE_ALWAYS, "NEW"); u = text(p);
    ask(&a, QUIT, 0, NULL); WaitForSingleObject(a.process, 20000); Sleep(300);
    SAY("orphan", "held=%s killed=%s new=%lu,%s after=%s", q, s, e, u, text(p));
    stop(&a); stop(&b); DeleteFileA(p);
    /* 甲开的交给乙，甲先关；乙给结束；名字上新写了东西；甲再退出 */
    start(&a); start(&b);
    p = path_of("orphan2.txt"); t = ask(&a, MAKE, 0, p); other = GetProcessId(b.process); r = (HANDLE)(ULONG_PTR)ask(&a, GIVE, t.value, NULL).value; ask(&a, CLOSE, t.value, NULL); q = there(p);
    TerminateProcess(b.process, 5); WaitForSingleObject(b.process, 20000); Sleep(300); s = there(p); e = put(p, CREATE_ALWAYS, "NEW"); u = text(p);
    ask(&a, SPAWN, 0, NULL); Sleep(300);
    SAY("orphan_child", "held=%s killed=%s new=%lu,%s after=%s", q, s, e, u, text(p));
    stop(&a); stop(&b); DeleteFileA(p);
    /* 文件夹：最后关的时候里面有东西，没删成；后来空了，先关的那个退出 */
    start(&a); start(&b);
    p = path_of("sub"); q = path_of("sub\\in.txt"); t = ask(&a, MAKEDIR, 0, p); other = GetProcessId(b.process); r = (HANDLE)(ULONG_PTR)ask(&a, GIVE, t.value, NULL).value; ask(&a, CLOSE, t.value, NULL); put(q, CREATE_ALWAYS, "IN");
    ask(&b, CLOSE, (ULONG_PTR)r, NULL); s = there(p); u = text(q); e = DeleteFileA(q) ? 0 : GetLastError();
    ask(&a, QUIT, 0, NULL); WaitForSingleObject(a.process, 20000); Sleep(300);
    SAY("folder", "full=%s,%s emptied=%lu after=%s", s, u, e, there(p));
    stop(&a); stop(&b); RemoveDirectoryA(p);
    /* 交过去、拿回来、关掉，马上再建同名的 */
    start(&b); int still = 0, lost = 0, failed = 0; char seen[20] = "";
    for (int i = 0; i < rounds; i++) {
        char name[40]; sprintf(name, "back-%d.txt", i); p = path_of(name); DWORD n;
        h = CreateFileA(p, GENERIC_READ | GENERIC_WRITE | DELETE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL); WriteFile(h, "OLD", 3, &n, NULL);
        if (!DuplicateHandle(GetCurrentProcess(), h, b.process, &r, 0, FALSE, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE)) failed++;
        if (!DuplicateHandle(b.process, r, GetCurrentProcess(), &h, 0, FALSE, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE)) failed++;
        CloseHandle(h);
        if (i % 2) still += *there(p) != '0';
        if (put(p, CREATE_ALWAYS, "NEW")) failed++;
        Sleep(5); { const char *x = text(p); if (strcmp(x, "NEW")) { lost++; strcpy(seen, x); } }
        DeleteFileA(p);
    }
    printf("info_rounds\t%d\n", rounds); SAY("back", "still=%d lost=%d%s%s failed=%d", still, lost, *seen ? "," : "", seen, failed); stop(&b);
    SAY("folder_empty", "%d", RemoveDirectoryA(folder));
    return 0;
}
