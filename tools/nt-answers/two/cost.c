/* SPDX-License-Identifier: MIT
 * 问别的进程的窗口要多久：父进程开几扇窗口、一直取消息，子进程一样问一千几百回，打一回多少微秒。
 * 不对答案，只量快慢（tools/nt-answers/two/）。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
static double now(void) { LARGE_INTEGER t, f; QueryPerformanceCounter(&t); QueryPerformanceFrequency(&f); return (double)t.QuadPart * 1e6 / (double)f.QuadPart; }
static HWND top, kid, mine; static int seen;
static BOOL CALLBACK each(HWND h, LPARAM l) { (void)h; (void)l; seen++; return TRUE; }
#define TIME(name, n, what) do { double best = 1e9; for (int k = 0; k < 5; k++) { double t = now(); for (int i = 0; i < (n); i++) { what; } t = (now() - t) / (n); if (t < best) best = t; } printf("量 %-22s %9.2f 微秒\n", name, best); fflush(stdout); } while (0)
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return m == WM_APP ? 1 : DefWindowProcW(h, m, w, l); }
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"CostWindow"; RegisterClassW(&c);
    if (argc > 2) {
        RECT r; WCHAR text[64]; DWORD pid; DWORD_PTR got; top = (HWND)(ULONG_PTR)strtoull(argv[1], NULL, 16); kid = (HWND)(ULONG_PTR)strtoull(argv[2], NULL, 16);
        mine = CreateWindowExW(0, L"CostWindow", L"mine", WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, NULL, NULL, c.hInstance, NULL);
        for (int k = 0; k < 2; k++) {
            printf("量 == %s\n", k ? "自己的" : "别的进程的"); if (k) top = mine;
            TIME("IsWindow", 1000, IsWindow(top)); TIME("GetWindowRect", 1000, GetWindowRect(top, &r)); TIME("GetClientRect", 1000, GetClientRect(top, &r));
            TIME("IsWindowVisible", 1000, IsWindowVisible(top)); TIME("GetWindowLong", 1000, GetWindowLongPtrW(top, GWL_STYLE)); TIME("ThreadProcessId", 1000, GetWindowThreadProcessId(top, &pid));
            TIME("GetAncestor", 1000, GetAncestor(top, GA_ROOT)); TIME("GetParent", 1000, GetParent(top)); TIME("GetWindow owner", 1000, GetWindow(top, GW_OWNER)); TIME("GetClassName", 1000, GetClassNameW(top, text, 64)); TIME("GetWindowText", 1000, GetWindowTextW(top, text, 64));
            TIME("IsHungAppWindow", 1000, IsHungAppWindow(top)); TIME("IsIconic", 1000, IsIconic(top)); TIME("GetProp", 1000, GetPropW(top, L"Cost")); TIME("PostMessage", 200, PostMessageW(top, WM_APP, 0, 0));
            TIME("SendMessage", 200, SendMessageW(top, WM_APP, 0, 0)); TIME("SendMessageTimeout", 200, SendMessageTimeoutW(top, WM_APP, 0, 0, SMTO_ABORTIFHUNG, 1000, &got));
        }
        TIME("GetForegroundWindow", 1000, GetForegroundWindow()); TIME("EnumWindows", 200, EnumWindows(each, 0)); TIME("FindWindow 有", 200, FindWindowW(L"CostWindow", L"cost top")); TIME("FindWindow 没有", 200, FindWindowW(L"NoSuchClass", NULL));
        return 0;
    }
    top = CreateWindowExW(0, L"CostWindow", L"cost top", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 400, 300, NULL, NULL, c.hInstance, NULL);
    kid = CreateWindowExW(0, L"Static", L"kid", WS_CHILD | WS_VISIBLE, 10, 20, 90, 30, top, NULL, c.hInstance, NULL);
    char line[500], path[300]; GetModuleFileNameA(NULL, path, sizeof(path)); STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    snprintf(line, sizeof(line), "\"%s\" %llx %llx", path, (ULONG64)(ULONG_PTR)top, (ULONG64)(ULONG_PTR)kid);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
    for (MSG m;;) { DWORD w = MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 60000, QS_ALLINPUT); if (w != WAIT_OBJECT_0 + 1) return 0; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
}
