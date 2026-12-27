// SPDX-License-Identifier: MIT
// ADR 0324：文档「WM_SYSCOMMAND」「WM_CLOSE」。窗口过程只记关窗口、结束会话这几条。收到的和 quit.py 里逐条比。
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const char *mode;
static HWND main_window;
static int ended;
static int is(const char *name) { return !strcmp(mode, name); }

// 文档「MessageBox」：等它弹出来，再替用户点「取消」或「否」。
static DWORD WINAPI answer(void *unused) {
    HWND box;
    (void)unused;
    while (!(box = FindWindowA("#32770", "save?"))) Sleep(20);
    Sleep(500);
    PostMessageA(box, WM_COMMAND, is("cancel") ? IDCANCEL : IDNO, 0);
    return 0;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    const char *who = h == main_window ? "main" : "other";
    if (m == WM_SYSCOMMAND && (w & 0xfff0) == SC_CLOSE) printf("%s SC_CLOSE\n", who);
    if (m == WM_QUERYENDSESSION) {
        printf("%s query %lx\n", who, (unsigned long)l);
        return !(is("refuse") && (l & ENDSESSION_CLOSEAPP));
    }
    if (m == WM_ENDSESSION) {
        printf("%s end %d\n", who, (int)w);
        ended = !!w;
        return 0;
    }
    if (m == WM_CLOSE) {
        printf("%s close\n", who);
        if (is("crash") && ended) RaiseException(0xe0000001, EXCEPTION_NONCONTINUABLE, 0, NULL);
        if (is("tray") && !ended) { ShowWindow(h, SW_HIDE); return 0; }
        if (is("cancel") || is("discard") || is("background")) {
            CloseHandle(CreateThread(NULL, 0, answer, NULL, 0, NULL));
            int id = MessageBoxA(h, "save?", "save?", MB_YESNOCANCEL);
            printf("answer %d\n", id);
            if (is("background")) ShowWindow(h, SW_HIDE);
            if (id == IDCANCEL || is("background")) { SetTimer(h, 1, 500, NULL); return 0; }
        }
    }
    if (m == WM_TIMER) { puts(IsWindowVisible(h) ? "visible" : "hidden"); PostQuitMessage(0); }
    if (m == WM_DESTROY && (h == main_window || is("modal"))) PostQuitMessage(0);
    return DefWindowProcA(h, m, w, l);
}

int main(int argc, char **argv) {
    WNDCLASSA c = {0};
    MSG m;
    if (argc != 2) return 2;
    mode = argv[1];
    setbuf(stdout, NULL);
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleA(NULL);
    c.lpszClassName = "QuitProbe";
    if (!RegisterClassA(&c)) return 3;
    main_window = CreateWindowA(c.lpszClassName, "main", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                                0, 0, 300, 160, NULL, NULL, c.hInstance, NULL);
    if (!main_window) return 4;
    if (is("two") || is("modal")) {
        if (is("modal")) EnableWindow(main_window, FALSE);
        HWND other = CreateWindowA(c.lpszClassName, "other", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                                   20, 20, 200, 100, is("modal") ? main_window : NULL, NULL, c.hInstance, NULL);
        if (!other || (is("modal") && GetLastActivePopup(main_window) != other)) return 5;
    }
    puts("ready");
    while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
    return 0;
}
