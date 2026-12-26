/* SPDX-License-Identifier: MIT
 * 用户在 Mac 上切回一个程序时哪扇窗口到前面来、切走以后松开和按下的 Ctrl、Shift 回来时看不看得到、后台的程序要前台不许时请没请人注意
 * （back.sh 跑它、替人切换）。真 Windows 上没有
 * 「切换程序」，只有切换窗口，所以没有答案文件，该是什么写在 back.sh 里。
 * 程序 P 有两扇主窗口 m1、m2，一扇浮在最上面的工具窗口 t（只显示、没激活过），一扇从来不激活的 n；程序 C 的窗口 c 到前台去。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <string.h>

static HWND w[5]; static const char *names[] = { "m1", "m2", "t", "n", "d" };
static int typed; /* 最近打出来的字 */
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp) { if (m == WM_CHAR) typed = (int)wp; return DefWindowProcW(h, m, wp, lp); }
static void pump(DWORD ms)
{
    DWORD until = GetTickCount() + ms; MSG m;
    for (;;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        int left = (int)(until - GetTickCount()); if (left <= 0) return;
        MsgWaitForMultipleObjects(0, NULL, FALSE, left, QS_ALLINPUT);
    }
}
static HWND make(DWORD ex, HWND owner, int show)
{
    HWND h = CreateWindowExW(ex, L"BackWindow", L"", WS_OVERLAPPEDWINDOW, 50, 50, 200, 150, owner, NULL, GetModuleHandleW(NULL), NULL);
    ShowWindow(h, show); return h;
}
static const char *name(HWND h) { for (int i = 0; i < 5; i++) if (h && w[i] == h) return names[i]; return h ? "c" : "0"; }
/* 前台给 c，说一声轮到人来切换，再等前台回来 */
static void away(HWND c, const char *what)
{
    SetForegroundWindow(c); pump(800);
    printf("BACK/%s away %s\n", what, name(GetForegroundWindow())); fflush(stdout);
    for (int i = 0; i < 100 && GetForegroundWindow() == c; i++) pump(50);
    pump(200); printf("BACK/%s back %s active %s\n", what, name(GetForegroundWindow()), name(GetActiveWindow())); fflush(stdout);
}

/* 这时按着没有（GetAsyncKeyState、GetKeyState），按一下 A 打出来什么 */
static void keys(const char *what)
{
    INPUT k[2]; memset(k, 0, sizeof(k)); k[0].type = k[1].type = INPUT_KEYBOARD; k[0].ki.wVk = k[1].ki.wVk = 'A'; k[1].ki.dwFlags = KEYEVENTF_KEYUP;
    int ctrl = GetAsyncKeyState(VK_CONTROL) < 0, shift = GetAsyncKeyState(VK_SHIFT) < 0;
    int own = GetKeyState(VK_CONTROL) < 0, too = GetKeyState(VK_SHIFT) < 0; typed = 0; SendInput(2, k, sizeof(*k)); pump(200);
    printf("BACK/%s ctrl %d %d shift %d %d types %x front %s\n", what, ctrl, own, shift, too, typed, name(GetForegroundWindow())); fflush(stdout);
}

int main(int argc, char **argv)
{
    WNDCLASSW k = { 0 }; k.lpfnWndProc = proc; k.hInstance = GetModuleHandleW(NULL); k.lpszClassName = L"BackWindow"; RegisterClassW(&k);
    if (argc > 1) { /* C：开一扇窗口，把句柄写给 P */
        MSG m; HWND c = make(0, NULL, SW_SHOW); HANDLE map = OpenFileMappingA(FILE_MAP_WRITE, FALSE, argv[1]);
        volatile LONG64 *at = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8); *at = (LONG64)(INT_PTR)c;
        while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
        return 0;
    }
    _setmode(1, _O_BINARY); /* back.sh 边跑边看 */
    char where[60], path[300], line[500]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    snprintf(where, sizeof(where), "Local\\back-%lu", GetCurrentProcessId());
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 8, where); volatile LONG64 *at = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8);
    w[0] = make(0, NULL, SW_SHOW); w[1] = make(0, NULL, SW_SHOW); w[2] = make(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w[0], SW_SHOWNA); w[3] = make(WS_EX_NOACTIVATE | WS_EX_TOPMOST, NULL, SW_SHOWNA);
    SetForegroundWindow(w[0]); pump(200);
    GetModuleFileNameA(NULL, path, sizeof(path)); snprintf(line, sizeof(line), "\"%s\" %s", path, where);
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return 1;
    for (int i = 0; i < 100 && !*at; i++) pump(50);
    HWND c = (HWND)(INT_PTR)*at;
    printf("BACK/hwnd %lx\n", (unsigned long)(ULONG_PTR)w[0]); fflush(stdout);
    away(c, "used");
    /* m1 开着对话框：m1 禁用着 */
    w[4] = make(0, w[0], SW_SHOW); EnableWindow(w[0], FALSE); pump(100); away(c, "dialog");
    /* 对话框关了、m1 最小化着 */
    EnableWindow(w[0], TRUE); DestroyWindow(w[4]); w[4] = NULL; ShowWindow(w[0], SW_MINIMIZE); pump(100); away(c, "minimized");
    /* 前台给了 c、许了 c：再要前台都不许 */
    AllowSetForegroundWindow(pi.dwProcessId); SetForegroundWindow(c); pump(300);
    int no = 0; for (int i = 0; i < 3; i++) { no += !SetForegroundWindow(w[1]); pump(50); }
    printf("BACK/refused %d front %s\n", no, name(GetForegroundWindow())); fflush(stdout); pump(700);
    /* 回来时按着 Ctrl；再切走，回来时松开了；再切走，回来时按着 Shift；没切走，松开了 */
    away(c, "held"); keys("held"); away(c, "let go"); keys("let go"); away(c, "pressed"); keys("pressed"); pump(500); keys("here");
    /* 前台给 c，在它那里按着 Ctrl，它被结束了：放开 */
    printf("BACK/theirs %lx\n", (unsigned long)(ULONG_PTR)c); fflush(stdout); SetForegroundWindow(c);
    for (int i = 0; i < 100 && GetAsyncKeyState(VK_CONTROL) >= 0; i++) pump(50);
    int held = GetAsyncKeyState(VK_CONTROL) < 0; TerminateProcess(pi.hProcess, 0); WaitForSingleObject(pi.hProcess, 5000);
    printf("BACK/gone ctrl %d then %d\n", held, GetAsyncKeyState(VK_CONTROL) < 0); fflush(stdout);
    return 0;
}
