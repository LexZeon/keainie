/* SPDX-License-Identifier: MIT
 * 文档「RegisterHotKey」「UnregisterHotKey」「WM_HOTKEY」。不用真键鼠。
 * 不带参数问 Windows。stage 另外等台子的 hotkey 3 78。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define MODS (MOD_CONTROL | MOD_ALT)

static DWORD WINAPI worker(void *arg) {
    (void)arg;
    return RegisterHotKey(NULL, 7, MODS, VK_F7);
}

int main(int argc, char **argv) {
    setbuf(stdout, NULL);
    if (argc > 1 && !strcmp(argv[1], "child")) {
        SetLastError(777);
        BOOL ok = RegisterHotKey(NULL, 8, MODS, VK_F9);
        DWORD error = GetLastError();
        printf("Hot/child\t%d %lu %d\n", ok, error, RegisterHotKey(NULL, 9, MODS, VK_F8));
        return 0;
    }
    HWND w = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 30, 30, NULL, NULL, NULL, NULL);
    printf("Hot/window\t%d", RegisterHotKey(w, 1, MODS, VK_F6));
    DestroyWindow(w);
    printf(" %d\n", RegisterHotKey(NULL, 1, MODS, VK_F6));
    HANDLE thread = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    DWORD code = 0;
    if (WaitForSingleObject(thread, 5000) == WAIT_OBJECT_0) GetExitCodeThread(thread, &code);
    CloseHandle(thread);
    printf("Hot/thread\t%lu %d\n", code, RegisterHotKey(NULL, 2, MODS, VK_F7));
    printf("Hot/first\t%d\n", RegisterHotKey(NULL, 3, MODS | MOD_NOREPEAT, VK_F9));
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 16];
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    si.cb = sizeof si;
    if (GetModuleFileNameW(NULL, self, MAX_PATH) >= MAX_PATH) return 1;
    wsprintfW(cmd, L"\"%s\" child", self);
    if (!CreateProcessW(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 2;
    if (WaitForSingleObject(pi.hProcess, 5000) != WAIT_OBJECT_0) return 3;
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    printf("Hot/after\t%d\n", RegisterHotKey(NULL, 4, MODS, VK_F8));
    if (argc > 1) {
        MSG m;
        DWORD start = GetTickCount();
        puts("ready");
        while (GetTickCount() - start < 3000) {
            if (PeekMessageW(&m, NULL, WM_HOTKEY, WM_HOTKEY, PM_REMOVE)) {
                printf("Hot/hit\t%u %04x %04x\n", (UINT)m.wParam, LOWORD(m.lParam), HIWORD(m.lParam));
                break;
            }
            Sleep(10);
        }
    }
    printf("Hot/remove\t%d", UnregisterHotKey(NULL, 3));
    printf(" %d\n", RegisterHotKey(NULL, 5, MODS, VK_F9));
    puts("END");
    return 0;
}
