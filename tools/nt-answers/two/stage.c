// SPDX-License-Identifier: MIT
// 几个进程用同一个「舞台」（KEAINIE_BASE_STAGE）时，按键、鼠标只给一个进程一份（stage.sh）。
// stage.exe launch 自己没有窗口，开一个有窗口的 B，等它退（浏览器的启动器那样）；both 自己有窗口 A，B 盖着它的一角；
// heir 自己没有窗口，开好 B，文件 leave 出现就先走；drag 同 heir，多开一个 C，不挨着 B；gone 开好 B、C，等它们退
#include <stdio.h>
#include <string.h>
#include <windows.h>

static const char *me;
static int downs, ups, keys;
static char text[100];

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    switch (m) {
    case WM_LBUTTONDOWN: downs++; SetCapture(w); return 0;
    case WM_LBUTTONUP: ups++; ReleaseCapture(); return 0;
    case WM_KEYDOWN: keys++; return 0;
    case WM_CHAR: if (strlen(text) + 1 < sizeof text) text[strlen(text)] = (char)a; return 0;
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcA(w, m, a, b);
}

static void window(const char *name, int x, int y)
{
    WNDCLASSA c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleA(0), .lpszClassName = "stage" };
    me = name;
    RegisterClassA(&c);
    HWND w = CreateWindowExA(0, "stage", name, WS_POPUP | WS_VISIBLE, x, y, 400, 300, 0, 0, c.hInstance, 0);
    SetForegroundWindow(w);
    printf("%s hwnd %lx\n", me, (unsigned long)(ULONG_PTR)w);
    fflush(stdout);
}

static int run(void)
{
    for (MSG m; GetMessageA(&m, 0, 0, 0) > 0;) {
        TranslateMessage(&m);
        DispatchMessageA(&m);
    }
    printf("%s downs %d ups %d keys %d chars [%s]", me, downs, ups, keys, text);
    // 别人那里按下的左键，走的时候还算不算按着
    printf(strcmp(me, "C") ? "\n" : " left %d\n", GetAsyncKeyState(VK_LBUTTON) < 0);
    fflush(stdout);
    return 0;
}

static HANDLE start(const char *name)
{
    char exe[MAX_PATH], line[MAX_PATH + 8];
    STARTUPINFOA si = { sizeof si };
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(0, exe, sizeof exe);
    sprintf(line, "\"%s\" %s", exe, name);
    if (!CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) ExitProcess(9);
    return pi.hProcess;
}

int main(int argc, char **argv)
{
    HANDLE all[2];
    if (argc < 2) return 2;
    BOOL both = !strcmp(argv[1], "both"), drag = !strcmp(argv[1], "drag");
    BOOL two = drag || !strcmp(argv[1], "gone");
    if (!strcmp(argv[1], "B") || !strcmp(argv[1], "C")) {
        window(argv[1], *argv[1] == 'B' ? 300 : 800, 200);
        return run();
    }
    if (both) window("A", 100, 100);
    all[0] = start("B");
    if (two) all[1] = start("C");
    if (both) run();
    if (drag || !strcmp(argv[1], "heir")) {
        while (GetFileAttributesA("leave") == INVALID_FILE_ATTRIBUTES) Sleep(20);
        printf("head leaves\n");
        return 0;
    }
    WaitForMultipleObjects(two ? 2 : 1, all, TRUE, INFINITE);
    return 0;
}
