// SPDX-License-Identifier: MIT
/* 微软 PostMessageW、PostThreadMessageW、PeekMessageW。只建消息窗口，默认配额。
 * 两扇窗和线程混投，满了只看、取走、补位，再让两条线程争最后一格。
 * --peer 另起一份自己，在父线程满时试投。只在隔离测试桌面跑。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { TAG = WM_APP + 71, LIMIT = 10000 };
static HWND first, second;
static DWORD owner;
static HANDLE start;

static DWORD attempt(HWND win, DWORD tid, unsigned value)
{
    SetLastError(0);
    BOOL ok = win ? PostMessageW(win, TAG, value, 0) : PostThreadMessageW(tid, TAG, value, 0);
    if (ok) return 0;
    DWORD error = GetLastError();
    return error ? error : MAXDWORD;
}

static DWORD WINAPI compete(void *to_window)
{
    MSG m;
    /* 别人的队列满不妨碍这条线程。 */
    if (!PostMessageW(NULL, TAG, 37, 0) || !PeekMessageW(&m, NULL, TAG, TAG, PM_REMOVE)
        || m.hwnd || m.wParam != 37 || WaitForSingleObject(start, 5000) != WAIT_OBJECT_0)
        return MAXDWORD;
    return attempt(to_window ? first : NULL, owner, to_window ? LIMIT + 1 : LIMIT + 2);
}

static int peer(void)
{
    WCHAR path[MAX_PATH], command[MAX_PATH + 80];
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    DWORD size = GetModuleFileNameW(NULL, path, MAX_PATH), code = MAXDWORD;
    si.cb = sizeof si;
    if (!size || size >= MAX_PATH || swprintf(command, sizeof command / sizeof *command,
            L"\"%ls\" --child %lu %lu", path, (DWORD)(ULONG_PTR)first, owner) < 0
        || !CreateProcessW(path, command, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi))
        return 1;
    if (WaitForSingleObject(pi.hProcess, 10000) == WAIT_OBJECT_0) GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    printf("PostLimit/peer\twindow=%lu thread=%lu\n", code >> 16, code & 65535);
    return code != MAKELONG(ERROR_NOT_ENOUGH_QUOTA, ERROR_NOT_ENOUGH_QUOTA);
}

int main(int argc, char **argv)
{
    MSG m;
    if (argc == 4 && !strcmp(argv[1], "--child")) {
        HWND h = (HWND)(ULONG_PTR)strtoul(argv[2], NULL, 10);
        DWORD tid = strtoul(argv[3], NULL, 10);
        WCHAR name[64];
        if (!tid || GetWindowThreadProcessId(h, NULL) != tid || !GetClassNameW(h, name, 64)
            || wcscmp(name, L"PostLimitTarget")) return 2;
        DWORD w = attempt(h, tid, LIMIT + 5), t = attempt(NULL, tid, LIMIT + 6);
        return (int)MAKELONG(t, w);
    }
    if (argc != 1 && (argc != 2 || strcmp(argv[1], "--peer"))) return 2;
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = L"PostLimitTarget";
    wc.hInstance = GetModuleHandleW(NULL);
    if (!RegisterClassW(&wc)) return 2;
    owner = GetCurrentThreadId();
    first = CreateWindowW(wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    second = CreateWindowW(wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    if (!first || !second) return 2;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    unsigned n = 0;
    for (; n < LIMIT; ++n) {
        BOOL ok;
        switch (n % 4) {
        case 0: ok = PostMessageW(first, TAG, n, 0); break;
        case 1: ok = PostMessageA(second, TAG, n, 0); break;
        case 2: ok = PostMessageW(NULL, TAG, n, 0); break;
        default: ok = PostThreadMessageW(owner, TAG, n, 0); break;
        }
        if (!ok) break;
    }
    int bad = n != LIMIT;
    if (argc == 2) bad += peer();
    DWORD window = attempt(second, owner, LIMIT + 3);
    if (!PeekMessageW(&m, NULL, TAG, TAG, PM_NOREMOVE) || m.wParam || m.hwnd != first) ++bad;
    DWORD thread = attempt(NULL, owner, LIMIT + 4);
    SetLastError(0);
    BOOL zero = PostMessageW(NULL, TAG, LIMIT + 7, 0);
    DWORD null_error = zero ? 0 : GetLastError();
    printf("PostLimit/full\taccepted=%u window=%lu peek_thread=%lu null=%lu\n", n, window, thread, null_error);
    if (window != ERROR_NOT_ENOUGH_QUOTA || thread != window || null_error != window) ++bad;
    if (!PeekMessageW(&m, NULL, TAG, TAG, PM_REMOVE) || m.wParam || m.hwnd != first) ++bad;
    DWORD refill = attempt(NULL, owner, LIMIT);
    if (refill || !PeekMessageW(&m, NULL, TAG, TAG, PM_REMOVE) || m.wParam != 1 || m.hwnd != second) ++bad;
    start = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!start) return 2;
    HANDLE workers[2];
    workers[0] = CreateThread(NULL, 0, compete, first, 0, NULL);
    workers[1] = CreateThread(NULL, 0, compete, NULL, 0, NULL);
    if (!workers[0] || !workers[1] || !SetEvent(start)
        || WaitForMultipleObjects(2, workers, TRUE, 10000) != WAIT_OBJECT_0) return 2;
    unsigned accepted = 0, rejected = 0, last = 0;
    for (unsigned i = 0; i < 2; ++i) {
        DWORD code = MAXDWORD;
        GetExitCodeThread(workers[i], &code);
        CloseHandle(workers[i]);
        if (!code) { ++accepted; last = LIMIT + 1 + i; }
        if (code == ERROR_NOT_ENOUGH_QUOTA) ++rejected;
    }
    CloseHandle(start);
    if (accepted != 1 || rejected != 1) ++bad;
    unsigned count = 0;
    while (PeekMessageW(&m, NULL, TAG, TAG, PM_REMOVE)) {
        unsigned want = count + 2;
        HWND win = want % 4 == 0 ? first : want % 4 == 1 ? second : NULL;
        if (want == LIMIT) win = NULL;
        if (want > LIMIT) { want = last; win = last == LIMIT + 1 ? first : NULL; }
        if (m.wParam != want || m.hwnd != win) ++bad;
        ++count;
    }
    if (count != LIMIT) ++bad;
    printf("PostLimit/drain\trefill=%lu race=%u,%u count=%u bad=%d\n", refill, accepted, rejected, count, bad);
    DestroyWindow(second);
    DestroyWindow(first);
    return bad != 0;
}
