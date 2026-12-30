// SPDX-License-Identifier: MIT
// 据 winproc.c、threadid.c、q_spawn.h 和微软 GetComboBoxInfo。默认只用消息窗口，child 另开自己。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static DWORD owner;
static HWND target;
static int arrived;
static LRESULT CALLBACK answer(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_MEASUREITEM && a == 126 && b) {
        MEASUREITEMSTRUCT *p = (void *)b;
        if (p->CtlID == 126 && p->itemData == 123 && GetCurrentThreadId() == owner) ++arrived;
        p->itemWidth = 222;
        p->itemHeight = 333;
        return 77;
    }
    return DefWindowProcW(w, m, a, b);
}

static DWORD WINAPI ask(void *arg)
{
    struct { MEASUREITEMSTRUCT item; ULONG_PTR tail; } box = {{0}, 456};
    DWORD before = GetCurrentThreadId();
    box.item.CtlType = ODT_LISTBOX;
    box.item.CtlID = 126;
    box.item.itemData = 123;
    DWORD_PTR result = 0;
    LRESULT sent = SendMessageTimeoutW(target, WM_MEASUREITEM, 126, (LPARAM)&box.item,
                                       SMTO_ABORTIFHUNG | SMTO_BLOCK, 3000, &result);
    DWORD e = sent ? 0 : GetLastError();
    printf("measure %d sent=%d error=%lu result=%ld width=%u height=%u tail=%d same=%d\n",
           arg != NULL, !!sent, e, (LONG)result, box.item.itemWidth, box.item.itemHeight,
           box.tail == 456, before == GetCurrentThreadId());
    return 0;
}

static int child(void)
{
    WCHAR file[32768], cmd[] = L"messages.exe return";
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    si.cb = sizeof si;
    DWORD len = GetModuleFileNameW(NULL, file, 32768);
    if (!len || len >= 32768) return 2;
    if (!CreateProcessW(file, cmd, NULL, NULL, FALSE, CREATE_SUSPENDED | BELOW_NORMAL_PRIORITY_CLASS,
                        NULL, NULL, &si, &pi)) {
        printf("create %lu\n", GetLastError());
        return 2;
    }
    DWORD priority = GetPriorityClass(pi.hProcess);
    DWORD more = SuspendThread(pi.hThread);
    DWORD first = ResumeThread(pi.hThread);
    DWORD wait = WaitForSingleObject(pi.hProcess, 0);
    DWORD second = more != (DWORD)-1 ? ResumeThread(pi.hThread) : (DWORD)-1;
    DWORD end = WaitForSingleObject(pi.hProcess, 5000), code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    printf("child priority=%lx counts=%lx,%lx wait=%lx resume=%lx end=%lx exit=%lx\n",
           priority, more, first, wait, second, end, code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return end == WAIT_OBJECT_0 ? 0 : 2;
}

int main(int argc, char **argv)
{
    if (argc == 2 && !strcmp(argv[1], "return")) return 37;
    if (argc == 2 && !strcmp(argv[1], "child")) return child();
    owner = GetCurrentThreadId();
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = answer;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"B126Measure";
    if (!RegisterClassW(&wc)) return 2;
    target = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE,
                             NULL, wc.hInstance, NULL);
    if (!target) return 2;
    HWND combo = CreateWindowExW(0, L"COMBOBOX", L"", WS_CHILD | CBS_DROPDOWN,
                                 0, 0, 90, 60, target, NULL, wc.hInstance, NULL);
    if (combo) {
        for (int i = -1; i <= 0; ++i) {
            COMBOBOXINFO info = {0};
            info.cbSize = (DWORD)sizeof info + i;
            SetLastError(777);
            BOOL ok = GetComboBoxInfo(combo, &info);
            DWORD e = ok ? 0 : GetLastError();
            printf("combo %d %d %lu edit=%d id=%d\n", i, !!ok, e,
                   ok && !!info.hwndItem, ok && info.hwndItem ? GetDlgCtrlID(info.hwndItem) : -1);
        }
    } else printf("combo failed %lu\n", GetLastError());
    ask(NULL);
    HANDLE t = CreateThread(NULL, 0, ask, target, 0, NULL);
    if (!t) return 2;
    ULONGLONG start = GetTickCount64();
    for (;;) {
        DWORD r = MsgWaitForMultipleObjects(1, &t, FALSE, 5000, QS_SENDMESSAGE);
        if (r == WAIT_OBJECT_0) break;
        if (r != WAIT_OBJECT_0 + 1 || GetTickCount64() - start >= 5000) return 2;
        MSG m;
        PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    }
    CloseHandle(t);
    printf("received %d\n", arrived);
    DestroyWindow(target);
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
    return 0;
}
