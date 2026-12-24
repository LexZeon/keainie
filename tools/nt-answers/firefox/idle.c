/* SPDX-License-Identifier: MIT
 * 等别的程序头一回闲下来（文档「WaitForInputIdle」「PeekMessageW」的 PM_NOYIELD）：火狐的启动进程靠它等到真正的浏览器进程认出「是谁开的我」才退。
 * 子进程照一串字母一步步走，走到第几步写在共享内存里；父进程等到以后看它走到第几步。这个 exe 自己是控制台程序，
 * 要窗口程序时拷一份、把文件头里的 Subsystem 改成 2。整个跑一遍 40 秒上下。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define say(id, ...) (printf("答 II/%s ", id), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
struct shared { volatile LONG step, looks; HWND parent; DWORD answer, error; };
static struct shared *at;
static HANDLE section;
static char me[MAX_PATH], gui[MAX_PATH];
static int sent, apc;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { if (m == WM_USER + 5) { sent++; return 77; } return DefWindowProcA(w, m, a, b); }
static HWND window(int visible)
{
    WNDCLASSA c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleA(NULL); c.lpszClassName = "Idle"; RegisterClassA(&c);
    return CreateWindowA("Idle", "idle", WS_OVERLAPPEDWINDOW | (visible ? WS_VISIBLE : 0), 10, 10, 200, 100, NULL, NULL, c.hInstance, NULL);
}
/* 一直看，看不到就隔 ms 毫秒再看，记看了几次 */
static void look(int times, int ms, UINT how) { MSG m; for (int i = 0; i < times; i++) { InterlockedIncrement(&at->looks); PeekMessageA(&m, NULL, 0, 0, how); if (ms) Sleep(ms); } }
static DWORD WINAPI go(void *p)
{
    MSG m;
    for (const char *s = p; *s; s++) {
        InterlockedIncrement(&at->step);
        switch (*s) {
        case 'S': Sleep(400); break;
        case 'P': PeekMessageA(&m, NULL, 0, 0, PM_NOREMOVE); break;
        case 'G': SetTimer(NULL, 0, 400, NULL); GetMessageA(&m, NULL, 0, 0); break;
        case 'W': SetTimer(NULL, 0, 400, NULL); WaitMessage(); break;
        case 'M': MsgWaitForMultipleObjects(0, NULL, FALSE, 400, QS_ALLINPUT); break;
        case 'I': MsgWaitForMultipleObjects(0, NULL, FALSE, 0, QS_ALLINPUT); break;
        case 'C': window(0); break;
        case 'V': window(1); break;
        case 'F': look(400, 0, PM_REMOVE); break;
        case 'L': look(150, 20, PM_REMOVE); break;
        case 'Y': look(400, 0, PM_NOREMOVE | PM_NOYIELD); break;
        case 'm': SendMessageA(at->parent, WM_USER + 5, 0, 0); break;
        case 'Z': SetLastError(4321); at->answer = WaitForInputIdle(GetCurrentProcess(), 200); at->error = GetLastError(); break;
        case 'T': CreateThread(NULL, 0, go, (void *)(s + 1), 0, NULL); Sleep(9000); return 0;
        case 'X': ExitProcess(9);
        }
    }
    InterlockedIncrement(&at->step); Sleep(9000); return 0;
}
static void CALLBACK on_apc(ULONG_PTR x) { (void)x; apc++; }
static PROCESS_INFORMATION start(int windows, const char *steps, DWORD flags)
{
    char line[MAX_PATH + 100]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi = { 0 };
    at->step = at->looks = 0; snprintf(line, sizeof(line), "\"%s\" child %llu %s", windows ? gui : me, (ULONG64)(ULONG_PTR)section, steps);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, flags, NULL, NULL, &si, &pi)) say("create", "%lu", GetLastError());
    return pi;
}
static void stop(PROCESS_INFORMATION pi) { TerminateProcess(pi.hProcess, 1); WaitForSingleObject(pi.hProcess, 5000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); Sleep(50); }
static void wait(const char *id, HANDLE h, DWORD ms) { SetLastError(4321); DWORD r = WaitForInputIdle(h, ms), e = GetLastError(); LONG step = at->step; say(id, "%lx e=%lu step=%ld", r, e, step); }
static void one(const char *id, int windows, const char *steps, DWORD ms) { PROCESS_INFORMATION pi = start(windows, steps, 0); wait(id, pi.hProcess, ms); stop(pi); }
/* 那一步马上就走过去了：在那一步、下一步都算 */
static void about(const char *id, const char *steps, LONG step) { PROCESS_INFORMATION pi = start(1, steps, 0); DWORD r = WaitForInputIdle(pi.hProcess, 3000); LONG n = at->step; say(id, "%lx %d", r, n == step || n == step + 1); stop(pi); }
static void bare(const char *id, HANDLE h) { SetLastError(4321); DWORD r = WaitForInputIdle(h, 200); say(id, "%lx e=%lu", r, GetLastError()); }
int main(int argc, char **argv)
{
    if (argc > 3) { section = (HANDLE)(ULONG_PTR)strtoull(argv[2], NULL, 10); at = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0); return go(argv[3]); }
    PROCESS_INFORMATION pi; char dir[MAX_PATH - 40]; GetModuleFileNameA(NULL, me, MAX_PATH); GetTempPathA(sizeof(dir), dir); snprintf(gui, sizeof(gui), "%sidle-%lu.exe", dir, GetCurrentProcessId());
    CopyFileA(me, gui, FALSE);
    { HANDLE f = CreateFileA(gui, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); DWORD n, pe; WORD two = 2;
      SetFilePointer(f, 0x3c, NULL, FILE_BEGIN); ReadFile(f, &pe, 4, &n, NULL); SetFilePointer(f, pe + 24 + 68, NULL, FILE_BEGIN); WriteFile(f, &two, 2, &n, NULL); CloseHandle(f); }
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE }; section = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 0x1000, NULL); at = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
    /* 什么算闲下来：真去等了的 */
    one("get", 1, "SGS", 3000); one("wait_message", 1, "SWS", 3000); one("msg_wait", 1, "SMS", 3000); about("msg_wait_0", "SIS", 2); one("thread_get", 1, "STSGS", 3000);
    /* 光看不等的 */
    one("peek", 1, "SP", 1200); one("window_peek", 1, "SCP", 1200); about("thread_peek", "STSPS", 4); one("noyield", 1, "SY", 1200); one("paint_waits", 1, "SVF", 1400);
    pi = start(1, "SF", 0); { DWORD r = WaitForInputIdle(pi.hProcess, 3000); LONG n = at->looks; say("spin_fast", "%lx %d", r, n >= 90); } stop(pi);
    pi = start(1, "SL", 0); { DWORD r = WaitForInputIdle(pi.hProcess, 3000); LONG n = at->looks; say("spin_slow", "%lx %d", r, n >= 10 && n < 75); } stop(pi);
    /* 一直没闲、没闲就退了、控制台程序 */
    one("never", 1, "SC", 900); one("exit", 1, "SX", 3000); one("exit_window", 1, "SCX", 3000); one("console", 0, "SSG", 3000);
    pi = start(0, "GSS", 0); Sleep(200); wait("console_after", pi.hProcess, 3000); stop(pi);
    /* 等过以后、早闲过、没了、还没开始跑 */
    pi = start(1, "SGSSSS", 0); wait("first", pi.hProcess, 3000); wait("again", pi.hProcess, 3000); Sleep(600); wait("later", pi.hProcess, 0); stop(pi);
    pi = start(1, "SSSGS", 0); wait("zero", pi.hProcess, 0); wait("timeout", pi.hProcess, 200); wait("after_timeout", pi.hProcess, 3000); stop(pi);
    pi = start(1, "X", 0); WaitForSingleObject(pi.hProcess, 5000); wait("dead", pi.hProcess, 3000); stop(pi);
    pi = start(1, "GX", 0); WaitForSingleObject(pi.hProcess, 5000); wait("dead_idle", pi.hProcess, 3000); stop(pi);
    pi = start(1, "G", CREATE_SUSPENDED); wait("suspended", pi.hProcess, 300); stop(pi);
    pi = start(1, "SG", 0); wait("forever", pi.hProcess, INFINITE); stop(pi);
    /* 句柄、问自己 */
    pi = start(1, "GSSSSSSSS", 0); WaitForInputIdle(pi.hProcess, 3000);
    { static const DWORD rights[] = { SYNCHRONIZE, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE };
      for (int i = 0; i < 4; i++) { char id[40]; HANDLE h = OpenProcess(rights[i], FALSE, pi.dwProcessId); sprintf(id, "rights_%lx", rights[i]); bare(id, h); CloseHandle(h); } }
    bare("thread_handle", pi.hThread); stop(pi); bare("bad_handle", (HANDLE)0xbad0); bare("null", NULL); bare("self", GetCurrentProcess());
    pi = start(1, "ZS", 0); Sleep(500); say("self_gui", "%lx e=%lu", at->answer, at->error); stop(pi);
    /* 等的时候：别的进程发给这条线程的消息照样做，排给它的 APC、投递的消息不做 */
    at->parent = window(0); pi = start(1, "SmSG", 0); wait("sent", pi.hProcess, 3000); say("sent_count", "%d", sent); stop(pi); sent = 0;
    pi = start(1, "SG", 0); QueueUserAPC(on_apc, GetCurrentThread(), 1); PostMessageA(at->parent, WM_USER + 5, 0, 0); wait("busy", pi.hProcess, 3000); say("apc", "%d posted=%d", apc, sent); stop(pi);
    DestroyWindow(at->parent); DeleteFileA(gui); return 0;
}
