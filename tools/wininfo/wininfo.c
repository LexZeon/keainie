// SPDX-License-Identifier: MIT
// 列出环境里的窗口：顶层窗口和子窗口的句柄、类名、标题、样式、大小、属于哪个进程/线程。
// 用来排查画面问题（比如 Chrome 内核的窗口是谁画的、是不是分层窗口）。
// 用法：wininfo.exe [进程名里包含的文字，不分大小写]
#include <windows.h>
#include <tlhelp32.h>
#include <stdio.h>
#include <string.h>
#include <ctype.h>

static char filter[MAX_PATH];

static void proc_name(DWORD pid, char *out, size_t n) {
    snprintf(out, n, "?");
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) return;
    PROCESSENTRY32 pe;
    pe.dwSize = sizeof(pe);
    for (BOOL ok = Process32First(snap, &pe); ok; ok = Process32Next(snap, &pe)) {
        if (pe.th32ProcessID == pid) {
            snprintf(out, n, "%s", pe.szExeFile);
            break;
        }
    }
    CloseHandle(snap);
}

static int matches(const char *name) {
    if (!filter[0]) return 1;
    char low[MAX_PATH];
    size_t i = 0;
    for (; name[i] && i < sizeof(low) - 1; i++) low[i] = (char)tolower((unsigned char)name[i]);
    low[i] = 0;
    return strstr(low, filter) != NULL;
}

static void show(HWND hwnd, int depth) {
    char cls[128] = "", title[128] = "", pname[MAX_PATH];
    GetClassNameA(hwnd, cls, sizeof(cls));
    GetWindowTextA(hwnd, title, sizeof(title));
    DWORD pid = 0, tid = GetWindowThreadProcessId(hwnd, &pid);
    proc_name(pid, pname, sizeof(pname));
    LONG style = GetWindowLongA(hwnd, GWL_STYLE), ex = GetWindowLongA(hwnd, GWL_EXSTYLE);
    RECT r;
    GetWindowRect(hwnd, &r);
    BYTE alpha = 255;
    DWORD lwa = 0;
    COLORREF key = 0;
    if (ex & WS_EX_LAYERED) GetLayeredWindowAttributes(hwnd, &key, &alpha, &lwa);
    printf("%*s%p pid=%lu(%s) tid=%lu class=\"%s\" title=\"%s\" %ldx%ld at %ld,%ld vis=%d style=%08lx ex=%08lx%s%s%s%s",
           depth * 2, "", (void *)hwnd, pid, pname, tid, cls, title, r.right - r.left, r.bottom - r.top, r.left, r.top,
           IsWindowVisible(hwnd), (unsigned long)style, (unsigned long)ex, (ex & WS_EX_LAYERED) ? " LAYERED" : "",
           (ex & 0x00200000) ? " NOREDIRECTIONBITMAP" : "", (ex & WS_EX_TRANSPARENT) ? " TRANSPARENT" : "",
           (style & WS_CHILD) ? " CHILD" : "");
    if (ex & WS_EX_LAYERED) printf(" lwa_flags=%lu alpha=%u", lwa, alpha);
    printf("\n");
    for (HWND c = GetWindow(hwnd, GW_CHILD); c; c = GetWindow(c, GW_HWNDNEXT)) show(c, depth + 1);
}

int main(int argc, char **argv) {
    if (argc > 1) {
        size_t i = 0;
        for (; argv[1][i] && i < sizeof(filter) - 1; i++) filter[i] = (char)tolower((unsigned char)argv[1][i]);
    }
    for (HWND w = GetTopWindow(NULL); w; w = GetWindow(w, GW_HWNDNEXT)) {
        DWORD pid = 0;
        GetWindowThreadProcessId(w, &pid);
        char pname[MAX_PATH];
        proc_name(pid, pname, sizeof(pname));
        if (matches(pname)) show(w, 0);
    }
    printf("RESULT ok\n");
    return 0;
}
