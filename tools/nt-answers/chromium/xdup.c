/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32
 * 往别的进程里复制句柄、从别的进程里拿句柄（文档「DuplicateHandle」）。mojo 靠它在进程之间传共享内存和管道。
 * 自己开一个子进程（同一个程序，参数 child），用继承的一对匿名管道问它：父进程发 { 做什么, 句柄, 数 }，子进程答 { 三个数 }。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { ULONG op, pad; ULONG64 h, a; } Ask;
typedef struct { ULONG64 a, b, c; } Say;
enum { QUIT = 1, INFO, SET, WAIT, MAP_READ, MAP_WRITE, READ1, WRITE1, CLOSE, PROTECT, MAKE_EVENT, RELEASE, PID, OPEN_PID, TAKE, SEEK, WAIT_BG, JOIN, EXITCODE, MAKE_SECTION, WHO, THREAD_ID };
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
extern NTSTATUS NTAPI NtDuplicateObject(HANDLE, HANDLE, HANDLE, PHANDLE, ACCESS_MASK, ULONG, ULONG);

static DWORD WINAPI background(void *h) { return WaitForSingleObject(h, 5000); }

static int child(HANDLE in, HANDLE out)
{
    Ask q; Say r; DWORD n; HANDLE bg = 0, th = 0;
    while (ReadFile(in, &q, sizeof q, &n, 0) && n == sizeof q) {
        HANDLE h = (HANDLE)(ULONG_PTR)q.h;
        memset(&r, 0, sizeof r);
        SetLastError(0);
        switch (q.op) {
        case QUIT: WriteFile(out, &r, sizeof r, &n, 0); ExitProcess((UINT)q.a);
        case INFO: { Basic b = { 0 }; r.a = (ULONG)NtQueryObject(h, 0, &b, 56, 0); r.b = b.access; r.c = b.attributes; break; }
        case SET: r.a = SetEvent(h); r.b = GetLastError(); break;
        case WAIT: r.a = WaitForSingleObject(h, (DWORD)q.a); r.b = GetLastError(); break;
        case MAP_READ: { volatile ULONG *p = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0); r.b = GetLastError(); if (p) { r.a = *p; UnmapViewOfFile((void *)p); } break; }
        case MAP_WRITE: { volatile ULONG *p = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0); r.b = GetLastError(); if (p) { *p = (ULONG)q.a; r.a = 1; UnmapViewOfFile((void *)p); } break; }
        case READ1: { UCHAR c = 0; r.a = ReadFile(h, &c, 1, &n, 0); r.b = GetLastError(); r.c = c; break; }
        case WRITE1: { UCHAR c = (UCHAR)q.a; r.a = WriteFile(h, &c, 1, &n, 0); r.b = GetLastError(); break; }
        case CLOSE: r.a = CloseHandle(h); r.b = GetLastError(); break;
        case PROTECT: r.a = SetHandleInformation(h, (DWORD)q.a >> 8, (DWORD)q.a & 0xff); break;
        case MAKE_EVENT: r.a = (ULONG_PTR)CreateEventA(0, (int)q.a & 1, ((int)q.a >> 1) & 1, 0); break;
        case RELEASE: { LONG was = -1; r.a = q.a ? ReleaseSemaphore(h, 1, &was) : ReleaseMutex(h); r.b = GetLastError(); r.c = (ULONG)was; break; }
        case PID: r.a = GetProcessId(h); r.b = GetLastError(); r.c = GetCurrentProcessId(); break;
        case OPEN_PID: r.a = (ULONG_PTR)OpenProcess((DWORD)q.a, 0, (DWORD)q.h); r.b = GetLastError(); break;
        case TAKE: { HANDLE x = 0; HANDLE p = OpenProcess(PROCESS_DUP_HANDLE, 0, (DWORD)(q.a >> 32)); r.a = DuplicateHandle(p, h, GetCurrentProcess(), &x, 0, 0, (DWORD)q.a); r.b = GetLastError(); r.c = (ULONG_PTR)x; CloseHandle(p); break; }
        case SEEK: r.a = SetFilePointer(h, (LONG)q.a, 0, FILE_BEGIN); r.b = GetLastError(); break;
        case WAIT_BG: th = CreateThread(0, 0, background, h, 0, 0); bg = h; Sleep(100); r.a = th != 0; break;
        case JOIN: { DWORD c = 0; WaitForSingleObject(th, 8000); GetExitCodeThread(th, &c); r.a = c; CloseHandle(th); (void)bg; break; }
        case EXITCODE: { DWORD c = 0; r.a = GetExitCodeProcess(h, &c); r.b = c; break; }
        case MAKE_SECTION: { r.a = (ULONG_PTR)CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, 0); volatile ULONG *p = MapViewOfFile((HANDLE)r.a, FILE_MAP_WRITE, 0, 0, 0); if (p) { *p = (ULONG)q.a; UnmapViewOfFile((void *)p); } break; }
        case WHO: r.a = GetCurrentProcessId(); r.b = GetCurrentThreadId(); break;
        case THREAD_ID: r.a = GetThreadId(h); r.b = GetLastError(); break;
        }
        WriteFile(out, &r, sizeof r, &n, 0);
    }
    return 0;
}

static HANDLE to, from, kid;
static Say ask(ULONG op, HANDLE h, ULONG64 a)
{
    Ask q = { op, 0, (ULONG_PTR)h, a }; Say r = { 0xdead, 0xdead, 0xdead }; DWORD n;
    WriteFile(to, &q, sizeof q, &n, 0);
    ReadFile(from, &r, sizeof r, &n, 0);
    return r;
}
#ifndef DUPLICATE_SAME_ATTRIBUTES
#define DUPLICATE_SAME_ATTRIBUTES 4
#endif
#define ME GetCurrentProcess()
static NTSTATUS dup(HANDLE sp, HANDLE s, HANDLE tp, HANDLE *t, DWORD access, ULONG attributes, DWORD options)
{
    *t = (HANDLE)(ULONG_PTR)0x5555;
    return NtDuplicateObject(sp, s, tp, t, access, attributes, options);
}
static const char *fresh(HANDLE h) { return h == (HANDLE)(ULONG_PTR)0x5555 ? "untouched" : h ? "new" : "0"; }
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static ULONG count_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.handles; }

static int start(const char *self, PROCESS_INFORMATION *pi)
{
    SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE }; HANDLE r1, w1, r2, w2; char line[1024]; STARTUPINFOA si = { sizeof si };
    CreatePipe(&r1, &w1, &sa, 0); CreatePipe(&r2, &w2, &sa, 0);
    SetHandleInformation(w1, 1, 0); SetHandleInformation(r2, 1, 0);
    snprintf(line, sizeof line, "\"%s\" child %llu %llu", self, (ULONG64)(ULONG_PTR)r1, (ULONG64)(ULONG_PTR)w2);
    if (!CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, pi)) { printf("XD/start %lu\n", GetLastError()); return 0; }
    CloseHandle(r1); CloseHandle(w2); to = w1; from = r2; kid = pi->hProcess;
    return 1;
}

int main(int argc, char **argv)
{
    PROCESS_INFORMATION pi; HANDLE h, r, r2, x; NTSTATUS s; Say a, b; DWORD n; char self[MAX_PATH]; ULONG me = GetCurrentProcessId();
    if (argc > 3 && !strcmp(argv[1], "child")) return child((HANDLE)(ULONG_PTR)strtoull(argv[2], 0, 10), (HANDLE)(ULONG_PTR)strtoull(argv[3], 0, 10));
    setvbuf(stdout, 0, _IONBF, 0);
    GetModuleFileNameA(0, self, sizeof self);
    if (!start(self, &pi)) return 1;

    /* 事件：放过去，两边是同一个 */
    h = CreateEventA(0, TRUE, FALSE, 0);
    s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS);
    a = ask(INFO, r, 0);
    printf("XD/event_put %08lX %s remote=%08llX access=%llX attributes=%llX count=%lu\n", s, fresh(r), a.a, a.b, a.c, count_of(h));
    a = ask(WAIT, r, 0); printf("XD/event_not_set %llu\n", a.a);
    a = ask(SET, r, 0); printf("XD/event_set_there %llu here=%lu\n", a.a, WaitForSingleObject(h, 1000));
    ResetEvent(h); a = ask(WAIT, r, 0); printf("XD/event_reset_here there=%llu\n", a.a);
    ask(WAIT_BG, r, 0); SetEvent(h); a = ask(JOIN, 0, 0); printf("XD/event_wakes_there %llu\n", a.a);
    a = ask(CLOSE, r, 0); printf("XD/event_close_there %llu count=%lu here=%lu\n", a.a, count_of(h), WaitForSingleObject(h, 0));
    CloseHandle(h);

    /* 复制以前就在等的，也叫得醒 */
    { HANDLE t; DWORD code = 0; h = CreateEventA(0, FALSE, FALSE, 0); t = CreateThread(0, 0, background, h, 0, 0); Sleep(100);
      s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(SET, r, 0);
      WaitForSingleObject(t, 8000); GetExitCodeThread(t, &code); printf("XD/event_waiting_before %08lX %llu %lu\n", s, a.a, code);
      a = ask(WAIT, r, 0); printf("XD/auto_event_used_up there=%llu here=%lu\n", a.a, WaitForSingleObject(h, 0));
      SetEvent(h); a = ask(WAIT, r, 0); b = ask(WAIT, r, 0); printf("XD/auto_event_once %llu %llu here=%lu\n", a.a, b.a, WaitForSingleObject(h, 0));
      ask(CLOSE, r, 0); CloseHandle(t); CloseHandle(h); }

    /* 权限和属性 */
    h = CreateEventA(0, TRUE, TRUE, 0);
    s = dup(ME, h, kid, &r, SYNCHRONIZE, 0, 0); a = ask(INFO, r, 0); b = ask(SET, r, 0);
    printf("XD/less_access %08lX access=%llX set=%llu %llu\n", s, a.b, b.a, b.b); ask(CLOSE, r, 0);
    s = dup(ME, h, kid, &r, 0x10000000, OBJ_INHERIT, 0); a = ask(INFO, r, 0);
    printf("XD/generic_all_inherit %08lX access=%llX attributes=%llX\n", s, a.b, a.c); ask(CLOSE, r, 0);
    SetHandleInformation(h, 3, 3);
    s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_SAME_ATTRIBUTES); a = ask(INFO, r, 0); b = ask(CLOSE, r, 0);
    printf("XD/same_attributes %08lX attributes=%llX close=%llu\n", s, a.c, b.a);
    s = dup(kid, r, ME, &x, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); a = ask(INFO, r, 0);
    printf("XD/take_protected %08lX %s there=%08llX\n", s, fresh(x), a.a); if (NT_SUCCESS(s)) CloseHandle(x);
    s = dup(kid, r, 0, &x, 0, 0, DUPLICATE_CLOSE_SOURCE); a = ask(INFO, r, 0);
    printf("XD/close_protected_there %08lX %s there=%08llX\n", s, fresh(x), a.a);
    ask(PROTECT, r, 0x300); ask(CLOSE, r, 0);
    SetHandleInformation(h, 3, 0);
    s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE);
    printf("XD/put_close_source %08lX here=%d", s, GetHandleInformation(h, &n)); a = ask(WAIT, r, 0); printf(" there=%llu\n", a.a);
    /* 拿回来 */
    s = dup(kid, r, ME, &h, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(INFO, r, 0);
    printf("XD/take %08lX access=%lX here=%lu there=%08llX count=%lu\n", s, access_of(h), WaitForSingleObject(h, 0), a.a, count_of(h));
    CloseHandle(h);
    s = dup(kid, r, ME, &h, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); a = ask(INFO, r, 0);
    printf("XD/take_close_source %08lX here=%lu there=%08llX count=%lu\n", s, WaitForSingleObject(h, 0), a.a, count_of(h));
    /* 在那边复制一份 */
    dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS);
    s = dup(kid, r, kid, &r2, SYNCHRONIZE, 0, 0); a = ask(INFO, r2, 0);
    printf("XD/there_to_there %08lX same=%d access=%llX count=%lu\n", s, r == r2, a.b, count_of(h));
    s = dup(kid, r2, 0, &x, 0, 0, DUPLICATE_CLOSE_SOURCE); a = ask(INFO, r2, 0);
    printf("XD/close_there %08lX %s there=%08llX\n", s, fresh(x), a.a);
    s = dup(kid, r2, 0, &x, 0, 0, DUPLICATE_CLOSE_SOURCE); printf("XD/close_there_again %08lX %s\n", s, fresh(x));
    s = dup(kid, r2, 0, &x, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/null_target %08lX %s\n", s, fresh(x));
    s = dup(kid, r2, ME, &x, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/take_closed %08lX %s\n", s, fresh(x));
    s = dup(kid, 0, ME, &x, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/take_null %08lX %s\n", s, fresh(x));
    s = dup(ME, (HANDLE)(ULONG_PTR)0x7ff0, kid, &x, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/put_bad %08lX %s\n", s, fresh(x));
    ask(CLOSE, r, 0); CloseHandle(h);
    /* 子进程自己建的，拿过来 */
    a = ask(MAKE_EVENT, 0, 1); r = (HANDLE)(ULONG_PTR)a.a; s = dup(kid, r, ME, &h, 0, 0, DUPLICATE_SAME_ACCESS); SetEvent(h); a = ask(WAIT, r, 0);
    printf("XD/theirs %08lX access=%lX there=%llu\n", s, access_of(h), a.a); CloseHandle(h); ask(CLOSE, r, 0);

    /* 伪句柄：源进程是谁，-1 就是谁 */
    s = dup(kid, (HANDLE)-1, ME, &h, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/their_pseudo_process %08lX is_kid=%d access=%lX\n", s, GetProcessId(h) == pi.dwProcessId, access_of(h)); if (NT_SUCCESS(s)) CloseHandle(h);
    s = dup(kid, (HANDLE)-2, ME, &h, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/their_pseudo_thread %08lX %s\n", s, fresh(h)); if (NT_SUCCESS(s)) CloseHandle(h);
    s = dup(ME, (HANDLE)-1, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(PID, r, 0); b = ask(INFO, r, 0); printf("XD/my_pseudo_process %08lX is_me=%d access=%llX\n", s, a.a == me, b.b); 
    b = ask(WAIT, r, 0); printf("XD/my_process_not_done %llu\n", b.a); ask(CLOSE, r, 0);
    s = dup(ME, (HANDLE)-2, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(THREAD_ID, r, 0); b = ask(INFO, r, 0); printf("XD/my_pseudo_thread %08lX is_me=%d access=%llX\n", s, a.a == GetCurrentThreadId(), b.b); ask(CLOSE, r, 0);
    s = dup(ME, kid, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(PID, r, 0); printf("XD/kid_itself %08lX is_itself=%d\n", s, a.a == a.c); ask(CLOSE, r, 0);

    /* 共享内存 */
    { volatile ULONG *p; h = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 65536, 0); p = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0); *p = 0x1234;
      s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(MAP_READ, r, 0); b = ask(MAP_WRITE, r, 0x5678); printf("XD/section %08lX read=%llX write=%llu here=%lX\n", s, a.a, b.a, *p); ask(CLOSE, r, 0);
      s = dup(ME, h, kid, &r, FILE_MAP_READ, 0, 0); a = ask(MAP_READ, r, 0); b = ask(MAP_WRITE, r, 1); printf("XD/section_read_only %08lX read=%llX write=%llu %llu\n", s, a.a, b.a, b.b);
      s = dup(kid, r, ME, &x, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/section_back %08lX access=%lX\n", s, access_of(x)); CloseHandle(x); ask(CLOSE, r, 0);
      UnmapViewOfFile((void *)p); CloseHandle(h);
      a = ask(MAKE_SECTION, 0, 0xabcd); r = (HANDLE)(ULONG_PTR)a.a; s = dup(kid, r, ME, &h, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); p = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
      printf("XD/section_theirs %08lX %lX\n", s, p ? *p : 0); if (p) UnmapViewOfFile((void *)p); CloseHandle(h);
      h = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE | SEC_RESERVE, 0, 1 << 20, 0); p = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0); VirtualAlloc((void *)p, 4096, MEM_COMMIT, PAGE_READWRITE); *p = 0x77;
      s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(MAP_READ, r, 0); printf("XD/section_reserved %08lX %llX\n", s, a.a); ask(CLOSE, r, 0); UnmapViewOfFile((void *)p); CloseHandle(h); }

    /* 信号量、互斥体 */
    h = CreateSemaphoreA(0, 1, 3, 0); s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(RELEASE, r, 1); b = ask(WAIT, r, 0);
    printf("XD/semaphore %08lX release=%llu was=%llu wait=%llu here=%lu,%lu\n", s, a.a, a.c, b.a, WaitForSingleObject(h, 0), WaitForSingleObject(h, 0)); ask(CLOSE, r, 0); CloseHandle(h);
    h = CreateMutexA(0, TRUE, 0); s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(WAIT, r, 0); b = ask(RELEASE, r, 0);
    printf("XD/mutex %08lX there=%llu release=%llu %llu", s, a.a, b.a, b.b); ReleaseMutex(h); a = ask(WAIT, r, 0); printf(" after=%llu here=%lu", a.a, WaitForSingleObject(h, 0)); ask(RELEASE, r, 0); printf(" then=%lu\n", WaitForSingleObject(h, 0)); ReleaseMutex(h); ask(CLOSE, r, 0); CloseHandle(h);

    /* 文件：同一个当前位置；管道 */
    { char path[MAX_PATH], dir[MAX_PATH]; GetTempPathA(sizeof dir, dir); snprintf(path, sizeof path, "%s\\xdup-%lu.txt", dir, me);
      h = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0); WriteFile(h, "abcdef", 6, &n, 0); SetFilePointer(h, 2, 0, 0);
      s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(READ1, r, 0); printf("XD/file %08lX %llu %c here=%lu\n", s, a.a, (int)a.c, SetFilePointer(h, 0, 0, 1)); 
      ask(SEEK, r, 5); { char c = 0; ReadFile(h, &c, 1, &n, 0); printf("XD/file_seek_there here=%c\n", c); }
      CloseHandle(h); a = ask(SEEK, r, 0); b = ask(READ1, r, 0); printf("XD/file_only_there %llu %c exists=%d\n", b.a, (int)b.c, GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES); ask(CLOSE, r, 0); printf("XD/file_gone exists=%d\n", GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES); }
    { HANDLE rd, wr; char c = 0; CreatePipe(&rd, &wr, 0, 0); s = dup(ME, wr, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE); a = ask(WRITE1, r, 'k'); ReadFile(rd, &c, 1, &n, 0); printf("XD/pipe %08lX %llu %c\n", s, a.a, c);
      ask(CLOSE, r, 0); c = 0; n = ReadFile(rd, &c, 1, &n, 0); printf("XD/pipe_closed_there %lu %lu\n", n, GetLastError()); CloseHandle(rd); }

    /* 进程句柄的权限 */
    h = CreateEventA(0, TRUE, FALSE, 0);
    x = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pi.dwProcessId); printf("XD/open_kid %d %lu\n", x != 0, x ? 0 : GetLastError());
    s = dup(ME, h, x, &r, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/no_dup_right_target %08lX %s\n", s, fresh(r));
    s = dup(x, (HANDLE)-1, ME, &r, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/no_dup_right_source %08lX %s\n", s, fresh(r)); CloseHandle(x);
    x = OpenProcess(PROCESS_DUP_HANDLE, 0, pi.dwProcessId); s = dup(ME, h, x, &r, 0, 0, DUPLICATE_SAME_ACCESS); a = ask(INFO, r, 0); printf("XD/opened_put %08lX %08llX\n", s, a.a); ask(CLOSE, r, 0); CloseHandle(x);
    /* 子进程打开父进程，从父进程拿 */
    a = ask(TAKE, h, (ULONG64)me << 32 | DUPLICATE_SAME_ACCESS); SetEvent(h); b = ask(WAIT, (HANDLE)(ULONG_PTR)a.c, 0); printf("XD/kid_takes %llu %llu wait=%llu\n", a.a, a.b, b.a); ask(CLOSE, (HANDLE)(ULONG_PTR)a.c, 0);
    a = ask(OPEN_PID, (HANDLE)(ULONG_PTR)me, SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION); b = ask(PID, (HANDLE)(ULONG_PTR)a.a, 0); printf("XD/kid_opens_me %d is_me=%d", a.a != 0, b.a == me); b = ask(WAIT, (HANDLE)(ULONG_PTR)a.a, 0); printf(" wait=%llu", b.a); b = ask(EXITCODE, (HANDLE)(ULONG_PTR)a.a, 0); printf(" code=%llu\n", b.b); ask(CLOSE, (HANDLE)(ULONG_PTR)a.a, 0);
    /* 结束了的进程 */
    s = dup(ME, h, kid, &r2, 0, 0, DUPLICATE_SAME_ACCESS);
    ask(QUIT, 0, 7); WaitForSingleObject(kid, 5000); Sleep(100);
    printf("XD/after_exit_count %lu\n", count_of(h));
    s = dup(ME, h, kid, &r, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/put_after_exit %08lX %s\n", s, fresh(r));
    s = dup(kid, r2, ME, &x, 0, 0, DUPLICATE_SAME_ACCESS); printf("XD/take_after_exit %08lX %s\n", s, fresh(x));
    s = dup(kid, r2, 0, &x, 0, 0, DUPLICATE_CLOSE_SOURCE); printf("XD/close_after_exit %08lX %s\n", s, fresh(x));
    CloseHandle(h);
    return 0;
}
