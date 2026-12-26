/* SPDX-License-Identifier: MIT
 * 窗口多的时候快不快：一扇窗口下面 20、100、200 个子窗口，挪它、列举、提到最上面、一步步走、按 Tab；旁边开着三个别的程序、各 20 扇窗口时
 * 一样来一遍（自己的子窗口不该跟着慢）。三扇顶层窗口之间走、列举，不带子窗口、带 120 个各一遍。再是问键盘、按键入队。不对答案，一行一样：名字、一回多少纳秒（61 趟的中位数）。
 *   many          旁边没有别的程序
 *   many beside   先开三个 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static double now(void) { LARGE_INTEGER t, f; QueryPerformanceCounter(&t); QueryPerformanceFrequency(&f); return (double)t.QuadPart * 1e9 / (double)f.QuadPart; }
static int seen;
static BOOL CALLBACK each(HWND h, LPARAM l) { (void)h; (void)l; seen++; return TRUE; }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }
static int order(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }
static void drain(void) { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
#define TIME(n, what) do { static double v[61]; for (int k = 0; k < 61; k++) { double t = now(); for (int i = 0; i < (n); i++) { what; } v[k] = (now() - t) / (n); drain(); } qsort(v, 61, sizeof(*v), order); printf("%s\t%.1f\n", name, v[30]); fflush(stdout); } while (0)
#define NAME(...) snprintf(name, sizeof(name), __VA_ARGS__)

static int sit(int windows)
{
    HWND first = NULL;
    for (int i = 0; i < windows; i++) {
        HWND h = CreateWindowExW(0, L"ManyWindow", L"beside", (first ? WS_CHILD : WS_OVERLAPPEDWINDOW) | WS_VISIBLE, i * 5, i * 5, 40, 40, first, NULL, NULL, NULL);
        if (!first) first = h;
    }
    drain();
    HANDLE ready = OpenSemaphoreW(SEMAPHORE_ALL_ACCESS, FALSE, L"ManyReady"), over = OpenEventW(SYNCHRONIZE, FALSE, L"ManyOver"); ReleaseSemaphore(ready, 1, NULL);
    while (MsgWaitForMultipleObjects(1, &over, FALSE, 60000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) drain();
    return 0;
}

int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"ManyWindow"; RegisterClassW(&c);
    if (argc > 2) return sit(atoi(argv[2]));
    char name[80]; const char *with = argc > 1 ? "旁边三个 " : ""; HANDLE over = CreateEventW(NULL, TRUE, FALSE, L"ManyOver"), ready = CreateSemaphoreW(NULL, 0, 9, L"ManyReady");
    for (int i = 0; argc > 1 && i < 3; i++) {
        char me[300], line[400]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; GetModuleFileNameA(NULL, me, sizeof(me)); snprintf(line, sizeof(line), "\"%s\" sit 20", me);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi) || WaitForSingleObject(ready, 20000) != WAIT_OBJECT_0) { printf("没开起来\n"); return 1; }
        CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
    }
    static const int many[] = { 20, 100, 200 };
    for (int s = 0; s < 3; s++) {
        int n = many[s]; HWND top = CreateWindowExW(0, L"ManyWindow", L"many", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 600, 500, NULL, NULL, c.hInstance, NULL);
        for (int i = 0; i < n; i++) CreateWindowExW(0, L"ManyWindow", L"kid", WS_CHILD | WS_VISIBLE | WS_TABSTOP, i % 25 * 20, i / 25 * 20, 18, 18, top, NULL, NULL, NULL);
        drain(); HWND one = GetWindow(top, GW_CHILD), two = GetWindow(one, GW_HWNDNEXT);
        NAME("%s%d 个子窗口：挪父窗口", with, n); TIME(20, SetWindowPos(top, NULL, i % 5, i % 7, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE));
        NAME("%s%d 个子窗口：EnumChildWindows", with, n); TIME(20, EnumChildWindows(top, each, 0));
        NAME("%s%d 个子窗口：GetWindow 走一圈", with, n); TIME(5, for (HWND x = GetWindow(top, GW_CHILD); x; x = GetWindow(x, GW_HWNDNEXT)) seen++);
        NAME("%s%d 个子窗口：GW_HWNDNEXT 一步", with, n); TIME(200, GetWindow(one, GW_HWNDNEXT));
        NAME("%s%d 个子窗口：一个提到最上面", with, n); TIME(20, SetWindowPos(i & 1 ? one : two, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
        NAME("%s%d 个子窗口：GetNextDlgTabItem", with, n); TIME(10, GetNextDlgTabItem(top, one, FALSE));
        DestroyWindow(top);
    }
    /* 顶层窗口之间走一步、列举：各自开着多少子窗口不该有关系 */
    HWND tops[3]; for (int i = 0; i < 3; i++) tops[i] = CreateWindowExW(0, L"ManyWindow", L"three", WS_OVERLAPPEDWINDOW | WS_VISIBLE, i * 9, i * 9, 600, 500, NULL, NULL, c.hInstance, NULL);
    for (int n = 0; n <= 120; n += 120) {
        for (int i = 0; i < n; i++) CreateWindowExW(0, L"ManyWindow", L"kid", WS_CHILD | WS_VISIBLE, i % 25 * 20, i / 25 * 20, 18, 18, tops[i % 2], NULL, NULL, NULL);
        drain();
        NAME("%s三扇顶层、共 %d 个子窗口：GW_HWNDNEXT 一步", with, n); TIME(500, GetWindow(tops[1], GW_HWNDNEXT));
        NAME("%s三扇顶层、共 %d 个子窗口：GW_ENABLEDPOPUP", with, n); TIME(500, GetWindow(tops[1], GW_ENABLEDPOPUP));
        NAME("%s三扇顶层、共 %d 个子窗口：GetTopWindow(0)", with, n); TIME(500, GetTopWindow(NULL));
        NAME("%s三扇顶层、共 %d 个子窗口：EnumWindows", with, n); TIME(100, EnumWindows(each, 0));
        NAME("%s三扇顶层、共 %d 个子窗口：FindWindow 没有的", with, n); TIME(100, FindWindowW(L"ManyWindow", L"none"));
        NAME("%s三扇顶层、共 %d 个子窗口：WindowFromPoint", with, n); POINT at = { 30, 60 }; TIME(100, WindowFromPoint(at));
    }
    for (int i = 0; i < 3; i++) DestroyWindow(tops[i]);
    HWND a = CreateWindowExW(0, L"ManyWindow", L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 300, 200, NULL, NULL, c.hInstance, NULL), b = CreateWindowExW(0, L"ManyWindow", L"b", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 300, 200, NULL, NULL, c.hInstance, NULL);
    NAME("%s两扇顶层窗口换前后", with); TIME(20, SetWindowPos(i & 1 ? a : b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
    if (argc == 1) {
        INPUT press[2]; memset(press, 0, sizeof(press)); press[0].type = press[1].type = INPUT_KEYBOARD; press[0].ki.wVk = press[1].ki.wVk = 'A'; press[1].ki.dwFlags = KEYEVENTF_KEYUP;
        SetForegroundWindow(a); drain();
        NAME("GetAsyncKeyState"); TIME(2000, seen += GetAsyncKeyState('W'));
        NAME("GetKeyState"); TIME(2000, seen += GetKeyState(VK_SHIFT));
        NAME("按一下键入队"); TIME(50, SendInput(2, press, sizeof(*press)));
        NAME("按一下键、取走、换成字"); TIME(50, MSG m; SendInput(2, press, sizeof(*press)); while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); });
        NAME("GetCursorPos"); POINT p; TIME(2000, GetCursorPos(&p));
        NAME("动一下鼠标入队"); TIME(50, mouse_event(MOUSEEVENTF_MOVE, i & 1 ? 1 : -1, 0, 0, 0));
    }
    SetEvent(over);
    return 0;
}
