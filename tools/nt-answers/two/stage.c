// SPDX-License-Identifier: MIT
// 几个进程用同一个「舞台」（KEAINIE_BASE_STAGE）时，按键、鼠标只给一个进程一份（stage.sh）。
// stage.exe launch 自己没有窗口，开一个有窗口的 B，等它退（浏览器的启动器那样）；both 自己有窗口 A，B 盖着它的一角；
// heir 自己没有窗口，开好 B，文件 leave 出现就先走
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
    printf("%s downs %d ups %d keys %d chars [%s]\n", me, downs, ups, keys, text);
    fflush(stdout);
    return 0;
}

int main(int argc, char **argv)
{
    char exe[MAX_PATH], line[MAX_PATH + 8];
    STARTUPINFOA si = { sizeof si };
    PROCESS_INFORMATION pi;
    if (argc < 2) return 2;
    if (!strcmp(argv[1], "B")) {
        window("B", 300, 200);
        return run();
    }
    if (!strcmp(argv[1], "both")) window("A", 100, 100);
    GetModuleFileNameA(0, exe, sizeof exe);
    sprintf(line, "\"%s\" B", exe);
    if (!CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 9;
    if (!strcmp(argv[1], "both")) run();
    if (!strcmp(argv[1], "heir")) {
        while (GetFileAttributesA("leave") == INVALID_FILE_ATTRIBUTES) Sleep(20);
        printf("head leaves\n");
        return 0;
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    return 0;
}
