/* SPDX-License-Identifier: MIT
 * 微软「GetDesktopWindow」「GetShellWindow」「WindowFromPoint」「OpenProcess」。
 * 两次网格结果不同。收起别的窗口以后加 --layers，另问命中的窗口归哪个进程。链接 user32。
 * 不开窗口，不输出用户窗口的名字、路径或进程号。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv)
{
    HWND desktop = GetDesktopWindow(), shell = GetShellWindow();
    DWORD pid = 0, other = 0, tid = GetWindowThreadProcessId(desktop, &pid);
    DWORD shell_tid = GetWindowThreadProcessId(shell, &other);
    DWORD access[] = {PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_QUERY_INFORMATION, SYNCHRONIZE};
    unsigned i, counts[5] = {0};
    int layers = argc == 2 && !strcmp(argv[1], "--layers");
    unsigned owners[4] = {0};
    RECT r;
    int x, y;
    printf("desktop %d thread %d shell %d same_pid %d same_tid %d\n", !!desktop, !!tid, !!shell, pid == other, tid == shell_tid);
    if (!pid) return 1;
    for (i = 0; i < sizeof(access)/sizeof(access[0]); i++) {
        HANDLE h = OpenProcess(access[i], FALSE, pid);
        DWORD error = h ? 0 : GetLastError(), n = MAX_PATH;
        WCHAR path[MAX_PATH], expected[MAX_PATH];
        int match = -1;
        if (h && QueryFullProcessImageNameW(h, 0, path, &n)) {
            UINT len = GetSystemWindowsDirectoryW(expected, MAX_PATH);
            if (len && len < MAX_PATH - 24) {
                lstrcatW(expected, L"\\System32\\csrss.exe");
                match = !lstrcmpiW(expected, path);
            }
        }
        printf("open %04lx error %lu system_image %d\n", access[i], error, match);
        if (h) CloseHandle(h);
    }
    if (!GetWindowRect(desktop, &r)) return 1;
    for (y = 0; y < 8; y++) for (x = 0; x < 8; x++) {
        POINT p = {r.left + (r.right-r.left)*(2*x+1)/16, r.top + (r.bottom-r.top)*(2*y+1)/16};
        HWND w = WindowFromPoint(p);
        // GetWindowThreadProcessId：根不是外壳的窗口也可能归外壳进程。只数类别。
        if (layers && w) {
            DWORD owner = 0;
            GetWindowThreadProcessId(w, &owner);
            owners[!owner ? 0 : owner == pid ? 1 : owner == other ? 2 : 3]++;
        }
        counts[!w ? 0 : w == desktop ? 1 : w == shell ? 2 : shell && GetAncestor(w, GA_ROOT) == shell ? 3 : 4]++;
    }
    printf("grid none %u desktop %u shell %u shell_child %u other %u\n", counts[0], counts[1], counts[2], counts[3], counts[4]);
    if (layers) printf("owner unknown %u desktop %u shell %u other %u\n", owners[0], owners[1], owners[2], owners[3]);
    return 0;
}
