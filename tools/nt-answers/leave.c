/* SPDX-License-Identifier: MIT
 * 停一个环境时程序遇到什么（ADR 0320，leave.sh 跑它）。第一个参数：
 * - save <文件>：有窗口。问它时答应，说结束时花 0.3 秒把经过写进 <文件>，像存盘；它开着一个没有窗口的帮手，写的时候帮手要还在；
 * - slow <文件>：有窗口。说结束时花 8 秒一行行写 <文件>，不取消息；写完最后一行是 DONE；
 * - busy <文件>：同上，一边写一边还取消息；
 * - hide <文件> <end|close|main> <秒>：同上，花这么多秒，写以前先把窗口藏起来（很多程序这样退）。在 WM_ENDSESSION、WM_CLOSE
 *   里写，或者窗口都没了、离开消息循环以后写；
 * - refuse：有窗口，问它时不答应；说了结束，经过写进 refused.txt；
 * - hidden：只有一扇没显示的窗口，问它时不答应；经过写进 hidden.txt；
 * - ask <文件>：有窗口，问它时弹框问用户（<文件>.answer 里写 6、7、2 就是点了是、否、取消）：是的把字写进 <文件>，取消的不答应。
 *   问一回打一行 asked；
 * - think <文件>：有窗口，问它时想 3 秒才答应；
 * - hang：有窗口，再也不取消息；
 * - quiet：没有窗口，一直睡；
 * - runas <文件>：用管理员开一个 save <文件>，自己走；
 * - token <文件>：用管理员再开一个自己，由它经 CreateProcessWithTokenW 开 save <文件>（借来的 advapi32 给这一种另放一种记号），都走。
 * 最后再加一个 hidden：窗口不显示。再加一个 two：另一条线程也有一扇窗口，问它时答应，一秒后关掉窗口、线程正常结束。
 * 最后加 gives 的，一按键就把前台给最后加了 taken 的那个程序。
 * 不带「用管理员」的先打一行 ready；save 窗口开好了还建一个 <文件>.ready，管理员开的那些标准输出不接在这边。库：-ladvapi32 -lshell32 */
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static const char *file;
static HANDLE helper;
/* slow：花几秒写文件；when：在哪条消息里写，0 是离开消息循环以后；hides：写以前先把窗口藏起来；
   pumps：写着的时候还取消息 */
static int slow, hides, pumps, gives, thinks;
static UINT when = WM_ENDSESSION;
static char seen[200], answer[MAX_PATH];
/* 替用户点：框开着、有人写了答案，才点 */
static DWORD WINAPI hand(void *unused)
{
    int id; FILE *f; HWND box;
    for (;; Sleep(20)) {
        if (!(box = FindWindowA("#32770", "ask")) || !(f = fopen(answer, "r"))) continue;
        if (fscanf(f, "%d", &id) != 1) id = 0;
        fclose(f); DeleteFileA(answer); PostMessageA(box, WM_COMMAND, id, 0);
    }
    return (DWORD)(ULONG_PTR)unused;
}
static int raise_it(const char *how, const char *what)
{
    char me[MAX_PATH], line[600]; WCHAR wide[600]; HANDLE mine; STARTUPINFOW si; PROCESS_INFORMATION pi; SHELLEXECUTEINFOA run;
    GetModuleFileNameA(NULL, me, MAX_PATH);
    if (!strcmp(how, "with")) {
        memset(&si, 0, sizeof si); si.cb = sizeof si;
        snprintf(line, sizeof line, "\"%s\" save \"%s\"", me, what); MultiByteToWideChar(CP_ACP, 0, line, -1, wide, 600);
        if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mine)) return 4;
        return CreateProcessWithTokenW(mine, 0, NULL, wide, 0, NULL, NULL, &si, &pi) ? 0 : 5;
    }
    snprintf(line, sizeof line, "%s \"%s\"", strcmp(how, "token") ? "save" : "with", what);
    memset(&run, 0, sizeof run); run.cbSize = sizeof run; run.lpVerb = "runas"; run.lpFile = me; run.lpParameters = line; run.nShow = SW_SHOW;
    return ShellExecuteExA(&run) ? 0 : 6;
}
static void write_slowly(HWND h)
{
    int i; FILE *f; MSG m;
    if (hides) ShowWindow(h, SW_HIDE);
    f = fopen(file, "w");
    for (i = 0; f && i < slow * 10; i++) {
        fprintf(f, "line %d\n", i); fflush(f); Sleep(100);
        while (pumps && PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
    }
    if (f) { fprintf(f, "DONE\n"); fclose(f); }
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    char one[60];
    if (m == WM_QUERYENDSESSION || m == WM_ENDSESSION) {
        snprintf(one, sizeof one, "%s(%d,%lx) ", m == WM_ENDSESSION ? "end" : "query", (int)w, (unsigned long)l); strncat(seen, one, sizeof seen - strlen(seen) - 1);
    }
    if (m == WM_QUERYENDSESSION && answer[0]) {
        int id; FILE *f;
        printf("asked\n"); fflush(stdout); id = MessageBoxA(h, "save?", "ask", MB_YESNOCANCEL);
        if (id == IDYES && (f = fopen(file, "w"))) { fprintf(f, "words\n"); fclose(f); }
        return id != IDCANCEL;
    }
    if (m == WM_QUERYENDSESSION && thinks) Sleep(3000);
    if (m == WM_QUERYENDSESSION) return file != NULL;
    if (slow && m == when && (w || m == WM_CLOSE)) write_slowly(h);
    if (m == WM_ENDSESSION && (answer[0] || slow)) return 0;
    if (m == WM_ENDSESSION && w && !file) {
        FILE *f = fopen(IsWindowVisible(h) ? "refused.txt" : "hidden.txt", "w");
        if (f) { fprintf(f, "%s\n", seen); fclose(f); }
        return 0;
    }
    if (m == WM_ENDSESSION && w && file) {
        FILE *f; Sleep(300);
        if ((f = fopen(file, "w"))) { fprintf(f, "%shelper=%d\n", seen, WaitForSingleObject(helper, 0) == WAIT_TIMEOUT); fclose(f); }
        return 0;
    }
    if (m == WM_KEYDOWN && gives) SetForegroundWindow(FindWindowA("leave", "taken"));
    if (m == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcA(h, m, w, l);
}
/* two：另一条线程的窗口，答应以后一秒自己关掉 */
static LRESULT CALLBACK brief(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_QUERYENDSESSION) SetTimer(h, 1, 1000, NULL);
    if (m == WM_TIMER) DestroyWindow(h);
    if (m == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcA(h, m, w, l);
}
static DWORD WINAPI second(void *opened)
{
    MSG m; HWND h = CreateWindowA("leave", "second", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 300, 0, 200, 100, NULL, NULL, NULL, NULL);
    SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)brief); SetEvent(opened);
    while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
    return 0;
}
int main(int argc, char **argv)
{
    WNDCLASSA c; MSG m; STARTUPINFOA si; PROCESS_INFORMATION pi; char me[MAX_PATH], line[600];
    int hidden, two;
    if (argc < 2) return 2;
    hidden = !strcmp(argv[argc - 1], "hidden"); two = !strcmp(argv[argc - 1], "two"); gives = !strcmp(argv[argc - 1], "gives");
    if (!strcmp(argv[1], "quiet")) { printf("ready\n"); fflush(stdout); Sleep(INFINITE); return 1; }
    if (argc > 2 && !strcmp(argv[1], "ask")) { file = argv[2]; snprintf(answer, sizeof answer, "%s.answer", file); CreateThread(NULL, 0, hand, NULL, 0, NULL); }
    else if (argc > 2 && (!strcmp(argv[1], "slow") || !strcmp(argv[1], "busy"))) { file = argv[2]; slow = 8; pumps = *argv[1] == 'b'; }
    else if (argc > 4 && !strcmp(argv[1], "hide")) {
        file = argv[2]; hides = 1; slow = atoi(argv[4]); when = !strcmp(argv[3], "end") ? WM_ENDSESSION : !strcmp(argv[3], "close") ? WM_CLOSE : 0;
    }
    else if (argc > 2 && !strcmp(argv[1], "think")) { file = argv[2]; thinks = 1; }
    else if (argc > 2 && strcmp(argv[1], "save")) return raise_it(argv[1], argv[2]);
    if (!strcmp(argv[1], "save") && argc > 2) {
        file = argv[2]; memset(&si, 0, sizeof si); si.cb = sizeof si;
        GetModuleFileNameA(NULL, me, MAX_PATH); snprintf(line, sizeof line, "\"%s\" quiet", me);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return 3;
        helper = pi.hProcess;
    }
    memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleA(NULL); c.lpszClassName = "leave"; RegisterClassA(&c);
    /* ADR 0324：专考结束会话时用工具窗口，Cmd-Q 直接问。 */
    CreateWindowExA(!strcmp(argv[argc - 1], "tool") ? WS_EX_TOOLWINDOW : 0, "leave", strcmp(argv[argc - 1], "taken") ? "leave" : "taken", WS_OVERLAPPEDWINDOW | (hidden ? 0 : WS_VISIBLE), 0, 0, 200, 100, NULL, NULL, c.hInstance, NULL);
    if (two) { HANDLE opened = CreateEventA(NULL, FALSE, FALSE, NULL); CreateThread(NULL, 0, second, opened, 0, NULL); WaitForSingleObject(opened, INFINITE); }
    printf("ready\n"); fflush(stdout);
    if (file) { FILE *f; snprintf(line, sizeof line, "%s.ready", file); if ((f = fopen(line, "w"))) fclose(f); }
    if (!strcmp(argv[1], "hang")) Sleep(INFINITE);
    while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
    if (slow && !when) write_slowly(NULL);
    return 0;
}
