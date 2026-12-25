/* SPDX-License-Identifier: MIT
 * 关掉时要删的文件，句柄交给了别的进程（文档「CreateFileW」的 FILE_FLAG_DELETE_ON_CLOSE：指着它的句柄都关了才删；「DuplicateHandle」：
 * 两个句柄指着同一个对象）。谁先关、谁删的、只给了读的权限、先设删除再交、继承给子进程、子进程没关就没了，各看文件还在不在。
 * 参数是 child 时是子进程，照管道里来的做。每行一个答案：XO/<题>\t<答案>。
 * 库：没有 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define SAY(name, ...) do { printf("XO/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
enum { CLOSE, MARK, UNMARK, READ, DUP_AND_CLOSE, QUIT, OPEN, NOP };
typedef struct { int what; ULONG64 handle; char path[MAX_PATH]; } Ask;
typedef struct { ULONG64 value; DWORD error; } Told;
static char self[MAX_PATH], folder[MAX_PATH]; static HANDLE to_kid, from_kid, kid;

static int child(void)
{
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE); Ask a; Told t; DWORD n; FILE_DISPOSITION_INFO d;
    while (ReadFile(in, &a, sizeof(a), &n, NULL) && n == sizeof(a)) {
        HANDLE h = (HANDLE)(ULONG_PTR)a.handle, x; char c = 0; SetLastError(0); t.value = 0;
        switch (a.what) {
        case CLOSE: t.value = CloseHandle(h); break;
        case MARK: case UNMARK: d.DeleteFile = a.what == MARK; t.value = SetFileInformationByHandle(h, FileDispositionInfo, &d, sizeof(d)); break;
        case READ: SetFilePointer(h, 0, NULL, FILE_BEGIN); t.value = ReadFile(h, &c, 1, &n, NULL) && n == 1 ? (BYTE)c : 0; break;
        case DUP_AND_CLOSE: t.value = DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &x, 0, FALSE, DUPLICATE_SAME_ACCESS); CloseHandle(h); t.value = (ULONG_PTR)x; break;
        case QUIT: ExitProcess(3);
        case OPEN: x = CreateFileA(a.path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); t.value = x == INVALID_HANDLE_VALUE ? 0 : (ULONG_PTR)x; break;
        }
        t.error = GetLastError(); WriteFile(out, &t, sizeof(t), &n, NULL);
    }
    return 0;
}
static Told ask(int what, HANDLE h, const char *path) { Ask a = { what, (ULONG_PTR)h, "" }; Told t = { 0, 0 }; DWORD n; if (path) strcpy(a.path, path); WriteFile(to_kid, &a, sizeof(a), &n, NULL); if (!ReadFile(from_kid, &t, sizeof(t), &n, NULL)) t.error = 99999; return t; }
static void start(void)
{
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE }; HANDLE r, w; char line[MAX_PATH + 20]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    CreatePipe(&r, &to_kid, &sa, 0); CreatePipe(&from_kid, &w, &sa, 0); SetHandleInformation(to_kid, HANDLE_FLAG_INHERIT, 0); SetHandleInformation(from_kid, HANDLE_FLAG_INHERIT, 0);
    si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = r; si.hStdOutput = w; si.hStdError = GetStdHandle(STD_ERROR_HANDLE); sprintf(line, "\"%s\" child", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { SAY("child", "e=%lu", GetLastError()); exit(1); }
    CloseHandle(pi.hThread); CloseHandle(r); CloseHandle(w); kid = pi.hProcess;
}
static void stop(void) { CloseHandle(to_kid); WaitForSingleObject(kid, 5000); CloseHandle(from_kid); CloseHandle(kid); }
/* 还在不在：属性问得到是 1，不在是 0，别的错误照说 */
static const char *there(const char *path) { static char out[4][20]; static int turn; char *o = out[turn = (turn + 1) % 4]; SetLastError(0); if (GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES) return "1"; DWORD e = GetLastError(); if (e == 2) return "0"; sprintf(o, "e%lu", e); return o; }
static const char *path_of(const char *name) { static char out[8][MAX_PATH]; static int turn; char *o = out[turn = (turn + 1) % 8]; snprintf(o, MAX_PATH, "%s\\%s.txt", folder, name); return o; }
static HANDLE make(const char *path, DWORD access, DWORD share, DWORD flags, BOOL inherit)
{
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, inherit }; DWORD n; HANDLE h = CreateFileA(path, access, share, &sa, CREATE_ALWAYS, flags, NULL); WriteFile(h, "abc", 3, &n, NULL); return h;
}
static HANDLE give(HANDLE h, DWORD access, DWORD options) { HANDLE there = NULL; if (!DuplicateHandle(GetCurrentProcess(), h, kid, &there, access, FALSE, options)) SAY("dup", "e=%lu", GetLastError()); return there; }
#define RW (GENERIC_READ | GENERIC_WRITE)

int main(int argc, char **argv)
{
    GetModuleFileNameA(NULL, self, sizeof(self)); if (argc > 1) return child();
    char temp[MAX_PATH]; GetTempPathA(sizeof(temp), temp); snprintf(folder, sizeof(folder), "%sxgone-%lu", temp, GetCurrentProcessId()); CreateDirectoryA(folder, NULL);
    HANDLE h, r, x; const char *p; Told t; FILE_DISPOSITION_INFO d = { TRUE }; const char *a, *b, *c; DWORD e;
    start();
    p = path_of("mine_first"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); a = there(p); t = ask(READ, r, NULL); ask(CLOSE, r, NULL); SAY("mine_first", "%s read=%c then=%s", a, (int)t.value, there(p));
    p = path_of("theirs_first"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); ask(CLOSE, r, NULL); a = there(p); CloseHandle(h); SAY("theirs_first", "%s then=%s", a, there(p));
    p = path_of("read_only"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, GENERIC_READ, 0); CloseHandle(h); a = there(p); ask(CLOSE, r, NULL); SAY("read_only", "%s then=%s", a, there(p));
    p = path_of("close_source"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); a = there(p); ask(CLOSE, r, NULL); SAY("close_source", "%s then=%s", a, there(p));
    p = path_of("two_there"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); x = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); ask(CLOSE, r, NULL); a = there(p); ask(CLOSE, x, NULL); SAY("two_there", "%s then=%s", a, there(p));
    p = path_of("dup_there"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); t = ask(DUP_AND_CLOSE, r, NULL); a = there(p); ask(CLOSE, (HANDLE)(ULONG_PTR)t.value, NULL); SAY("dup_there", "%s then=%s", a, there(p));
    /* 拿回来 */
    p = path_of("back"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); DuplicateHandle(kid, r, GetCurrentProcess(), &h, 0, FALSE, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); a = there(p); CloseHandle(h); SAY("back", "%s then=%s", a, there(p));
    /* 这边另外按名字开着 */
    p = path_of("other_open"); h = make(p, RW, 7, FILE_FLAG_DELETE_ON_CLOSE, FALSE); x = CreateFileA(p, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); a = there(p); ask(CLOSE, r, NULL); b = there(p); CloseHandle(x); SAY("other_open", "%s then=%s last=%s", a, b, there(p));
    /* 那边另外按名字开着 */
    p = path_of("opened_there"); h = make(p, RW, 7, FILE_FLAG_DELETE_ON_CLOSE, FALSE); t = ask(OPEN, NULL, p); CloseHandle(h); a = there(p); ask(CLOSE, (HANDLE)(ULONG_PTR)t.value, NULL); SAY("opened_there", "open=%d %s then=%s", t.value != 0, a, there(p));
    /* 打开以后才设成关掉时删除 */
    p = path_of("marked_here"); h = make(p, RW | DELETE, 0, 0, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); SetFileInformationByHandle(h, FileDispositionInfo, &d, sizeof(d)); CloseHandle(h); a = there(p); t = ask(READ, r, NULL); ask(CLOSE, r, NULL); SAY("marked_here", "%s read=%c then=%s", a, (int)t.value, there(p));
    p = path_of("marked_there"); h = make(p, RW | DELETE, 0, 0, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); t = ask(MARK, r, NULL); ask(CLOSE, r, NULL); a = there(p); CloseHandle(h); SAY("marked_there", "%llu %s then=%s", t.value, a, there(p));
    p = path_of("marked_before"); h = make(p, RW | DELETE, 0, 0, FALSE); SetFileInformationByHandle(h, FileDispositionInfo, &d, sizeof(d)); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); a = there(p); ask(CLOSE, r, NULL); SAY("marked_before", "%s then=%s", a, there(p));
    p = path_of("unmarked_there"); h = make(p, RW | DELETE, 0, 0, FALSE); SetFileInformationByHandle(h, FileDispositionInfo, &d, sizeof(d)); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); t = ask(UNMARK, r, NULL); a = there(p); ask(CLOSE, r, NULL); SAY("unmarked_there", "%llu %s then=%s", t.value, a, there(p)); DeleteFileA(p);
    p = path_of("unmarked_on_close"); h = make(p, RW | DELETE, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); t = ask(UNMARK, r, NULL); a = there(p); ask(CLOSE, r, NULL); SAY("unmarked_on_close", "%llu e=%lu %s then=%s", t.value, t.error, a, there(p)); DeleteFileA(p);
    /* 中间改了名 */
    p = path_of("renamed"); c = path_of("renamed_to"); h = make(p, RW | DELETE, 7, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); e = MoveFileA(p, c) ? 0 : GetLastError(); CloseHandle(h); a = there(p); b = there(c); ask(CLOSE, r, NULL); SAY("renamed", "e=%lu %s,%s then=%s", e, a, b, there(c));
    /* 那边没关就没了：自己退出、给结束 */
    p = path_of("quit"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); a = there(p); ask(QUIT, NULL, NULL); WaitForSingleObject(kid, 5000); Sleep(200); SAY("quit", "%s then=%s", a, there(p)); stop(); start();
    p = path_of("killed"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); a = there(p); TerminateProcess(kid, 5); WaitForSingleObject(kid, 5000); Sleep(200); SAY("killed", "%s then=%s", a, there(p)); stop(); start();
    p = path_of("killed_first"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, FALSE); r = give(h, 0, DUPLICATE_SAME_ACCESS); TerminateProcess(kid, 5); WaitForSingleObject(kid, 5000); Sleep(200); a = there(p); CloseHandle(h); SAY("killed_first", "%s then=%s", a, there(p)); stop();
    /* 继承给子进程 */
    p = path_of("inherited"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, TRUE); start(); CloseHandle(h); a = there(p); t = ask(READ, h, NULL); ask(CLOSE, h, NULL); SAY("inherited", "%s read=%c then=%s", a, (int)t.value, there(p));
    stop();
    p = path_of("inherited_kept"); h = make(p, RW, 0, FILE_FLAG_DELETE_ON_CLOSE, TRUE); start(); ask(CLOSE, h, NULL); a = there(p); CloseHandle(h); SAY("inherited_kept", "%s then=%s", a, there(p));
    stop();
    /* 文件夹 */
    { char f[MAX_PATH]; snprintf(f, sizeof(f), "%s\\sub", folder); CreateDirectoryA(f, NULL); start(); h = CreateFileA(f, GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_DELETE_ON_CLOSE, NULL); r = give(h, 0, DUPLICATE_SAME_ACCESS); CloseHandle(h); a = there(f); ask(CLOSE, r, NULL); SAY("folder", "%d %s then=%s", h != INVALID_HANDLE_VALUE, a, there(f)); stop(); RemoveDirectoryA(f); }
    SAY("folder_empty", "%d", RemoveDirectoryA(folder));
    return 0;
}
