// SPDX-License-Identifier: MIT
// 据微软 WM_GETTEXT、EM_GETLINE、WM_ASKCBFORMATNAME、WM_COPYDATA、SendMessageTimeoutW：别的进程的窗口答的字数和写的字
// 不一样（少说、说没有）、等过了时间时，发的人那块里剩下什么；说 0 个字节的 WM_COPYDATA，那边拿到的指针是空的、读得到的还是读不得的。
// 父进程开窗口收，子进程发。库：-luser32
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

enum { HOW = WM_APP + 2, GOT, FULL = 0, FEWER, NOTHING, LATE, FORMAT = 0x30c };

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    static int how, got; // 两种窗口在同一个线程上，合用
    if (m == HOW) { how = (int)w; return 1; }
    if (m == GOT) return got;
    if (m == WM_COPYDATA) {
        const COPYDATASTRUCT *c = (const COPYDATASTRUCT *)l;
        got = !c->lpData ? 0 : IsBadReadPtr(c->lpData, 1) ? 1 : 2;
        return 5;
    }
    if (m == WM_GETTEXT || m == EM_GETLINE || m == FORMAT) {
        WCHAR *wide = (WCHAR *)l;
        char *narrow = (char *)l;
        int most = m == EM_GETLINE ? wide[0] : (int)w, w16 = IsWindowUnicode(h);
        if (how == LATE) Sleep(300);
        for (int i = 0; i < most; i++) {
            int c = i == most - 1 || (how == FEWER && i == 4) ? 0 : 'x';
            if (w16) wide[i] = (WCHAR)c; else narrow[i] = (char)c;
        }
        return how == NOTHING ? 0 : how == FEWER ? 1 : most - 1;
    }
    return DefWindowProcW(h, m, w, l);
}

static void ask(const char *name, HWND h, UINT m, int most, int w16, int how)
{
    static WCHAR wide[64];
    static char narrow[64];
    DWORD_PTR r = 9;
    WPARAM w = m == EM_GETLINE ? 0 : most;
    UINT wait = how == LATE ? 100 : 5000;
    for (int i = 0; i < 64; i++) { wide[i] = '#'; narrow[i] = '#'; }
    if (m == EM_GETLINE) { wide[0] = (WCHAR)most; *(WORD *)narrow = (WORD)most; }
    int ok = w16 ? SendMessageTimeoutW(h, m, w, (LPARAM)wide, SMTO_NORMAL, wait, &r) != 0
                 : SendMessageTimeoutA(h, m, w, (LPARAM)narrow, SMTO_NORMAL, wait, &r) != 0;
    // 等过了时间的那边还在写：等它写完再看
    SendMessageW(h, WM_NULL, 0, 0);
    printf("XR/%s_%d_%d\t%d %d ", name, most, how, ok, (int)r);
    for (int i = 0; i < most + 3; i++) {
        int c = w16 ? wide[i] : (unsigned char)narrow[i];
        printf(c > 31 && c < 127 ? "%c" : "<%x>", c);
    }
    puts("");
}

static void copy(const char *name, HWND h, DWORD size, void *data)
{
    COPYDATASTRUCT c = { 7, size, data };
    int answer = (int)SendMessageW(h, WM_COPYDATA, 0, (LPARAM)&c);
    printf("XR/copy_%s\t%d got=%d\n", name, answer, (int)SendMessageW(h, GOT, 0, 0));
}

int main(int argc, char **argv)
{
    if (argc > 2) {
        HWND h = (HWND)(ULONG_PTR)strtoull(argv[1], NULL, 16), n = (HWND)(ULONG_PTR)strtoull(argv[2], NULL, 16);
        // 收的那边没有东西的地址：原样交过去就读不得
        void *text = VirtualAlloc((void *)0x5a5a0000, 16, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        for (int how = FULL; how <= LATE; how++) {
            SendMessageW(h, HOW, how, 0);
            for (int most = 2; most <= 32; most *= 4) {
                ask("wide", h, WM_GETTEXT, most, 1, how);
                ask("narrow", n, WM_GETTEXT, most, 0, how);
            }
            ask("line", h, EM_GETLINE, 12, 1, how);
            ask("nline", n, EM_GETLINE, 12, 0, how);
            ask("format", h, FORMAT, 12, 1, how);
        }
        copy("some", h, 16, text);
        copy("0", h, 0, text);
        copy("null", h, 0, NULL);
        return 0;
    }
    HINSTANCE me = GetModuleHandleW(NULL);
    WNDCLASSW wide = { .lpfnWndProc = proc, .hInstance = me, .lpszClassName = L"KeainieAnswerW" };
    WNDCLASSA narrow = { .lpfnWndProc = proc, .hInstance = me, .lpszClassName = "KeainieAnswerA" };
    RegisterClassW(&wide);
    RegisterClassA(&narrow);
    HWND h = CreateWindowExW(0, wide.lpszClassName, NULL, WS_POPUP, 0, 0, 10, 10, NULL, NULL, me, NULL);
    HWND n = CreateWindowExA(0, narrow.lpszClassName, NULL, WS_POPUP, 0, 0, 10, 10, NULL, NULL, me, NULL);
    char line[600], path[300];
    GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" %llx %llx", path, (ULONG64)(ULONG_PTR)h, (ULONG64)(ULONG_PTR)n);
    STARTUPINFOA si = { sizeof(si) };
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
    DWORD from = GetTickCount();
    while (MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 1000, QS_ALLINPUT) != WAIT_OBJECT_0) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {}
        if (GetTickCount() - from > 30000) { TerminateProcess(pi.hProcess, 9); break; }
    }
    return 0;
}
