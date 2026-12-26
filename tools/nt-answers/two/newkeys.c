// SPDX-License-Identifier: MIT
// 按着键的时候才开的线程、进程，头一回问 GetKeyState 看得到哪些键（文档「GetKeyState」没说）。
// newkeys.exe：all 是一个一个键试；when 是从什么时候起算头一回；again 是那个键又来一次以后；不带参数三样都做。
// 底座差一行：真机上 E4 又来一次也看不到，底座看得到
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    // 按键不往下做：F10、Alt 开菜单，那以后问的就不是按着的键了
    if ((m >= WM_KEYFIRST && m <= WM_KEYLAST) || m == WM_SYSCOMMAND || m == WM_CONTEXTMENU || m == WM_HELP) return 0;
    return DefWindowProcW(w, m, a, b);
}
static void pump(DWORD ms)
{
    DWORD until = GetTickCount() + ms;
    for (MSG m;;) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        int left = until - GetTickCount();
        if (left <= 0) return;
        MsgWaitForMultipleObjects(0, 0, 0, left, QS_ALLINPUT);
    }
}
static void key(int vk, int up)
{
    static const int button[] = { 0, 2, 8, 0, 0x20, 0x80, 0x80 };
    if (vk != 3 && vk < 7) mouse_event(button[vk] << up, 0, 0, vk > 4 ? vk - 4 : 0, 0);
    else keybd_event(vk, 0, up ? KEYEVENTF_KEYUP : 0, 0);
    pump(20);
}
static void tap(int vk) { key(vk, 0); key(vk, 1); }

// 一条线程，叫它一回做一件：q 建队列，数字问那个键
static HANDLE go, done;
static volatile int what;
static int said;
static DWORD WINAPI other(void *p)
{
    (void)p;
    for (;;) {
        WaitForSingleObject(go, INFINITE);
        MSG m;
        if (what == -1) return 0;
        if (what == -2) PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
        else said = GetKeyState(what) & 0x8001;
        SetEvent(done);
    }
}
static HANDLE begin(void) { return CreateThread(0, 0, other, 0, 0, 0); }
static int ask(int vk)
{
    what = vk; SetEvent(go); WaitForSingleObject(done, 5000);
    return (said >> 15) * 10 + (said & 1);
}
static void queue(void) { ask(-2); }
static void end(HANDLE t) { what = -1; SetEvent(go); WaitForSingleObject(t, 5000); CloseHandle(t); }

static int skip(int vk)
{
    // 会开别的程序、换前台、睡过去的：PrintScreen、Windows 键、睡眠、浏览器和放音乐的键
    return vk == 0x2C || vk == 0x5B || vk == 0x5C || vk == 0x5F || (vk >= 0xA6 && vk <= 0xB7);
}
// 倒着次序试过，一样
static void every(void)
{
    char never[1200] = "";
    printf("seen");
    for (int vk = 1; vk < 0xFF; vk++) {
        if (skip(vk)) continue;
        key(vk, 0);
        HANDLE t = begin();
        int first = ask(vk);
        key(vk, 0);
        int then = ask(vk);
        key(vk, 1);
        end(t);
        if (first / 10) printf(" %02x", vk);
        if (then / 10 != 1) sprintf(never + strlen(never), " %02x", vk);
    }
    printf("\nunseen after a repeat%s\n", never);
}
static void child(const char *line)
{
    char exe[MAX_PATH], all[MAX_PATH + 32];
    STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi;
    GetModuleFileNameA(0, exe, sizeof exe);
    sprintf(all, "\"%s\" %s", exe, line);
    if (!CreateProcessA(0, all, 0, 0, TRUE, 0, 0, 0, &si, &pi)) { printf("no child\n"); return; }
    for (DWORD t0 = GetTickCount(); GetTickCount() - t0 < 10000 && MsgWaitForMultipleObjects(1, &pi.hProcess, 0, 1000, QS_ALLINPUT);) pump(5);
    CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
}

int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 2 && !strcmp(argv[1], "say")) {
        printf("%s", argv[2]);
        for (int i = 3; i < argc; i++) {
            int state = GetKeyState(strtol(argv[i], 0, 16));
            printf(" %s=%d%d", argv[i], state < 0, state & 1);
        }
        printf("\n");
        return 0;
    }
    WNDCLASSW c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleW(0), .lpszClassName = L"newkeys" };
    RegisterClassW(&c);
    HWND w = CreateWindowExW(WS_EX_TOPMOST, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 400, 300, 0, 0, c.hInstance, 0);
    SetForegroundWindow(w);
    pump(300);
    go = CreateEventW(0, 0, 0, 0); done = CreateEventW(0, 0, 0, 0);
    printf("front %d\n", GetForegroundWindow() == w);
    if (argc < 2 || !strcmp(argv[1], "all")) {
        SetCursorPos(250, 250);
        every();
    }
    if (argc < 2 || !strcmp(argv[1], "when")) {
        HANDLE t = begin();
        key('N', 0); key(VK_RETURN, 0);
        printf("thread before, no queue: N %02d enter %02d\n", ask('N'), ask(VK_RETURN));
        key('N', 1); key(VK_RETURN, 1); end(t);
        t = begin(); queue();
        key('N', 0); key(VK_RETURN, 0);
        printf("queue before, never asked: N %02d enter %02d\n", ask('N'), ask(VK_RETURN));
        key('N', 1); key(VK_RETURN, 1); end(t);
        t = begin(); ask('X');
        key('N', 0); key(VK_RETURN, 0);
        printf("asked before: N %02d enter %02d\n", ask('N'), ask(VK_RETURN));
        key('N', 1); key(VK_RETURN, 1);
        printf("let go: N %02d enter %02d\n", ask('N'), ask(VK_RETURN));
        end(t);
        key('N', 0); t = begin(); queue();
        printf("held, then queue: N %02d\n", ask('N'));
        end(t); t = begin(); key('N', 0);
        printf("repeats before the first question: N %02d\n", ask('N'));
        end(t); t = begin(); queue(); key('N', 0);
        printf("repeats before the first question, queue: N %02d\n", ask('N'));
        end(t);
        key('N', 1);
        // 没按着、翻着的
        for (int i = 0; i < 4 && !(GetKeyState('N') & 1); i++) tap('N');
        for (int i = 0; i < 4 && !(GetKeyState(VK_RETURN) & 1); i++) tap(VK_RETURN);
        t = begin();
        printf("turned: here N %02d enter %02d, new N %02d enter %02d\n", GetKeyState('N') & 1, GetKeyState(VK_RETURN) & 1, ask('N'), ask(VK_RETURN));
        tap('O');
        printf("turned, O tapped: N %02d\n", ask('N'));
        end(t);
        child("say turned,child 4e 0d");
    }
    if (argc < 2 || !strcmp(argv[1], "again")) {
        key('N', 0); key('O', 0);
        HANDLE t = begin();
        printf("first: N %02d O %02d\n", ask('N'), ask('O'));
        key('N', 0); tap('P');
        printf("N again, P tapped: N %02d O %02d P %02d\n", ask('N'), ask('O'), ask('P'));
        key('O', 0); key('N', 0);
        printf("O again, N again: N %02d O %02d\n", ask('N'), ask('O'));
        end(t);
        child("say held,child 4e 4f 0d");
        t = begin(); ask('N');
        key(VK_LSHIFT, 0);
        printf("shift down: N %02d O %02d shift %02d\n", ask('N'), ask('O'), ask(VK_SHIFT));
        key(VK_LSHIFT, 1); key('O', 1);
        printf("O up: N %02d O %02d\n", ask('N'), ask('O'));
        end(t);
        key('N', 1);
        key('N', 0);
        t = begin(); ask('X'); key('N', 1);
        printf("let go after: N %02d\n", ask('N') / 10);
        end(t);
    }
    return 0;
}
