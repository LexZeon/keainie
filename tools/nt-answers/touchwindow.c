// SPDX-License-Identifier: MIT
/* 微软 RegisterTouchWindow、IsTouchWindow、UnregisterTouchWindow。
 * check 只核登记、更新、撤销和归属，不用触屏，不投触控消息。
 * 无参数另记未登记、重复撤销和坏句柄时的答复。pair 只在沙盒外跑，子进程只查不改。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

static HWND make(HWND parent)
{
    HWND w = CreateWindowExW(0, L"Static", L"", parent ? WS_CHILD : WS_POPUP,
                            0, 0, 80, 60, parent, NULL, NULL, NULL);
    if (!w) ExitProcess(2);
    return w;
}

static void drop(HWND w)
{
    if (!DestroyWindow(w)) ExitProcess(3);
}

/* 未登记时不看输出格。已登记时用两旁的数检查写入宽度。 */
static int read_flags(HWND w)
{
    ULONG box[3] = { 111, 222, 333 };
    int yes = !!IsTouchWindow(w, &box[1]);
    if (box[0] != 111 || box[2] != 333 || !!IsTouchWindow(w, NULL) != yes) return -2;
    return yes ? (int)box[1] : -1;
}

struct attempt {
    HWND w;
    int seen, set, after, unset;
    DWORD error, last;
};

static DWORD WINAPI other_thread(void *p)
{
    struct attempt *a = p;
    a->seen = read_flags(a->w);
    SetLastError(777);
    a->set = !!RegisterTouchWindow(a->w, TWF_WANTPALM);
    a->error = GetLastError();
    a->after = read_flags(a->w);
    SetLastError(777);
    a->unset = !!UnregisterTouchWindow(a->w);
    a->last = GetLastError();
    return 0;
}

static void detail(const char *name, HWND w)
{
    ULONG flags = 222;
    DWORD error;
    int result;
    SetLastError(777);
    result = !!IsTouchWindow(w, &flags);
    error = GetLastError();
    printf("Extra/%s query=%d,%lu,%lu", name, result, flags, error);
    SetLastError(777);
    result = !!UnregisterTouchWindow(w);
    error = GetLastError();
    printf(" unset=%d,%lu\n", result, error);
}

/* 微软 IsTouchWindow、GetWindowThreadProcessId。让新进程读父进程登记的标志。
 * 不传指针，不需要继承句柄。子进程只用退出码交回答案。 */
static int pair(void)
{
    WCHAR path[MAX_PATH], command[MAX_PATH + 64];
    STARTUPINFOW start = {0};
    PROCESS_INFORMATION pi;
    DWORD n = GetModuleFileNameW(NULL, path, MAX_PATH), result = 0;
    HWND w = make(NULL);
    if (!n || n >= MAX_PATH || !RegisterTouchWindow(w, TWF_FINETOUCH | TWF_WANTPALM)) return 7;
    start.cb = sizeof start;
    swprintf(command, sizeof command / sizeof command[0], L"\"%ls\" read %lu %lu",
             path, (ULONG)(ULONG_PTR)w, GetCurrentProcessId());
    if (!CreateProcessW(path, command, NULL, NULL, FALSE, 0, NULL, NULL, &start, &pi)) return 8;
    CloseHandle(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 15000) != WAIT_OBJECT_0 ||
        !GetExitCodeProcess(pi.hProcess, &result)) return 9;
    CloseHandle(pi.hProcess);
    printf("Extra/pair reader=%lu owner=%d\n", result, read_flags(w));
    drop(w);
    return result == 13 ? 0 : 10;
}

int main(int argc, char **argv)
{
    if (argc == 2 && !strcmp(argv[1], "pair")) return pair();
    if (argc == 4 && !strcmp(argv[1], "read"))
    {
        HWND w = (HWND)(ULONG_PTR)strtoul(argv[2], NULL, 10);
        DWORD pid = 0;
        if (!GetWindowThreadProcessId(w, &pid) || pid != strtoul(argv[3], NULL, 10)) return 7;
        return 10 + read_flags(w);
    }
    static const ULONG modes[] = { 0, TWF_FINETOUCH, TWF_WANTPALM, TWF_FINETOUCH | TWF_WANTPALM, 0 };
    int check = argc == 2 && !strcmp(argv[1], "check");
    HWND top = make(NULL), child = make(top), peer = make(top);
    struct attempt a = {0};
    HANDLE thread;
    unsigned i, clean = 0, kept = 0;
    if (!check) detail("fresh", peer);
    printf("Touch/fresh %d %d %d\n", read_flags(top), read_flags(child), read_flags(peer));
    for (i = 0; i < sizeof modes / sizeof modes[0]; i++)
    {
        int ok = !!RegisterTouchWindow(top, modes[i]);
        printf("Touch/set%u ok=%d top=%d child=%d\n", i, ok, read_flags(top), read_flags(child));
    }
    if (!RegisterTouchWindow(child, TWF_FINETOUCH)) return 4;
    printf("Touch/child top=%d child=%d peer=%d\n", read_flags(top), read_flags(child), read_flags(peer));
    a.w = child;
    thread = CreateThread(NULL, 0, other_thread, &a, 0, NULL);
    if (!thread || WaitForSingleObject(thread, 5000) != WAIT_OBJECT_0) ExitProcess(5);
    CloseHandle(thread);
    printf("Touch/thread seen=%d set=%d after=%d unset=%d owner=%d\n",
           a.seen, a.set, a.after, a.unset, read_flags(child));
    if (!check) printf("Extra/thread errors=%lu,%lu\n", a.error, a.last);
    if (!UnregisterTouchWindow(top)) return 6;
    printf("Touch/unset top=%d child=%d\n", read_flags(top), read_flags(child));
    if (!check) detail("again", top);
    drop(child);
    if (!check) detail("gone", child);
    for (i = 0; i < 64; i++)
    {
        HWND next = make(top);
        clean += read_flags(next) == -1;
        if (RegisterTouchWindow(next, i % 4) && read_flags(next) == (int)(i % 4)) kept++;
        drop(next);
    }
    printf("Touch/recreate fresh=%u registered=%u peer=%d\n", clean, kept, read_flags(peer));
    if (!check)
    {
        int ok;
        DWORD error;
        detail("null", NULL);
        SetLastError(777);
        ok = !!RegisterTouchWindow(peer, 0x4000);
        error = GetLastError();
        printf("Extra/unknown ok=%d err=%lu flags=%d\n", ok, error, read_flags(peer));
    }
    drop(top);
    return 0;
}
