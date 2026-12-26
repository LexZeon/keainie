/* SPDX-License-Identifier: MIT */
/*
 * leave-states.sh 的帮手：把一个程序摆成任何一种样子，看停它时怎么样（ADR 0320 第 4 条的表）。
 *
 *   leave-state.exe <文件> <词…> [/ <词…>]…
 *
 * 一组词是一条线程照着做的事，斜杠隔开，头一组是主线程。主线程的窗口标题是 main，别的线程的是 other，建的时候藏着的是 helper：
 * - com：CoInitialize(NULL)（ole32 给头一条这样的线程建一扇只收消息的窗口）；message：自己建一扇只收消息的窗口；
 * - show、hidden：建一扇看得见、藏着的顶层窗口；hide、reveal、drop：把刚建的藏起来、显示出来、销毁；bye：以后收到 WM_ENDSESSION 就销毁看得见的窗口；
 * - long：睡 31 秒再往下（藏了很久的）；
 * - no：以后问它结不结束，答不；说「不结束了」时忙 2 秒；
 * - pump：取消息，到窗口销毁；stay：取消息，一直取；poll：隔 50 毫秒看一眼有没有消息，一直看；mwait：取消息，连着一个不会响的句柄一起等；
 * - dlg：开一个对话框当主窗口，没有人答；sleep：一直睡；nap、doze：睡 3 秒、1 秒；glance：过 200 毫秒取一回消息；
 * - box：弹框问用户，8 秒以后有人点「是」；
 * - wait：睡到第一条 pump 完了的线程；join：等别的线程都完；mjoin：同上，一边等一边取消息；
 * - save、psave：花 8 秒一行行写 <文件>，末行 DONE；psave 每写一行取一下消息。
 * 都摆好了（每条线程做到头一个 pump 往后的词）打一行 ready。
 * 收到 WM_ENDSESSION 就建一个 <文件>.told（要结束了）、<文件>.kept（不结束了）。
 */
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <objbase.h>
static const char *file;
static char **words;
static HANDLE set, closed, threads[8];
static int others, bye, no;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_QUERYENDSESSION) return !no;
    if (m == WM_ENDSESSION) {
        char heard[MAX_PATH]; FILE *f;
        snprintf(heard, sizeof heard, "%s.%s", file, w ? "told" : "kept");
        if ((f = fopen(heard, "w"))) fclose(f);
        if (!w && no) Sleep(2000);
        if (w && bye && IsWindowVisible(h)) DestroyWindow(h);
        return 0;
    }
    if (m == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcA(h, m, w, l);
}
static INT_PTR CALLBACK ask(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_ENDSESSION) proc(h, m, w, l);
    return m == WM_INITDIALOG;
}
/* 替用户点「是」 */
static DWORD WINAPI hand(void *box)
{
    HWND h;
    Sleep(8000);
    if ((h = FindWindowA("#32770", box))) PostMessageA(h, WM_COMMAND, IDYES, 0);
    return 0;
}
static DWORD WINAPI act(void *first)
{
    static const struct { DLGTEMPLATE t; WORD menu, class, title; } blank = { { WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 0, 0, 0, 0, 200, 100 }, 0, 0, 0 };
    int i = (int)(INT_PTR)first, ready = 0, n; MSG m; FILE *f; HWND h = NULL; HANDLE never;
    BOOL lead = first == NULL;
    for (;; i++) {
        const char *word = words[i] && *words[i] != '/' ? words[i] : "";
        if (!strcmp(word, "com")) { CoInitialize(NULL); continue; }
        if (!strcmp(word, "message")) { CreateWindowA("state", "", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL); continue; }
        if (!strcmp(word, "show") || !strcmp(word, "hidden")) {
            h = CreateWindowA("state", *word == 'h' ? "helper" : lead ? "main" : "other", WS_OVERLAPPEDWINDOW | (*word == 's' ? WS_VISIBLE : 0), 0, 0, 200, 100, NULL, NULL, NULL, NULL);
            continue;
        }
        if (!strcmp(word, "drop")) { DestroyWindow(h); PeekMessageA(&m, NULL, WM_QUIT, WM_QUIT, PM_REMOVE); continue; }
        if (!strcmp(word, "reveal")) { ShowWindow(h, SW_SHOW); continue; }
        if (!strcmp(word, "hide")) { ShowWindow(h, SW_HIDE); continue; }
        if (!strcmp(word, "bye")) { bye = 1; continue; }
        if (!strcmp(word, "no")) { no = 1; continue; }
        if (!strcmp(word, "long")) { Sleep(31000); continue; }
        if (!ready++) {
            if (!lead) ReleaseSemaphore(set, 1, NULL);
            else { for (n = 0; n < others; n++) WaitForSingleObject(set, INFINITE); printf("ready\n"); fflush(stdout); }
        }
        if (!strcmp(word, "pump")) { while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m); SetEvent(closed); }
        else if (!strcmp(word, "stay")) for (;;) { GetMessageA(&m, NULL, 0, 0); DispatchMessageA(&m); }
        else if (!strcmp(word, "poll")) for (;; Sleep(50)) while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
        else if (!strcmp(word, "mwait")) for (never = CreateEventA(NULL, TRUE, FALSE, NULL);; MsgWaitForMultipleObjects(1, &never, FALSE, INFINITE, QS_ALLINPUT)) while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
        else if (!strcmp(word, "dlg")) DialogBoxIndirectParamA(NULL, &blank.t, NULL, ask, 0);
        else if (!strcmp(word, "sleep")) Sleep(INFINITE);
        else if (!strcmp(word, "nap") || !strcmp(word, "doze")) Sleep(*word == 'n' ? 3000 : 1000);
        else if (!strcmp(word, "glance")) { Sleep(200); while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
        else if (!strcmp(word, "box")) { CloseHandle(CreateThread(NULL, 0, hand, "leave-state", 0, NULL)); MessageBoxA(NULL, "save?", "leave-state", MB_YESNO); }
        else if (!strcmp(word, "wait")) WaitForSingleObject(closed, INFINITE);
        else if (!strcmp(word, "join")) WaitForMultipleObjects(others, threads, TRUE, INFINITE);
        else if (!strcmp(word, "mjoin")) while (MsgWaitForMultipleObjects(others, threads, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + (DWORD)others) while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
        else if (!strcmp(word, "save") || !strcmp(word, "psave")) {
            if (!(f = fopen(file, "w"))) return 1;
            for (n = 0; n < 80; n++) { fprintf(f, "line %d\n", n); fflush(f); Sleep(100); while (*word == 'p' && PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
            fprintf(f, "DONE\n"); fclose(f);
        }
        else return *word ? 2 : 0;
    }
}
int main(int argc, char **argv)
{
    WNDCLASSA c; int i;
    if (argc < 3) return 2;
    file = argv[1]; words = argv + 2;
    memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleA(NULL); c.lpszClassName = "state"; RegisterClassA(&c);
    set = CreateSemaphoreA(NULL, 0, 8, NULL); closed = CreateEventA(NULL, TRUE, FALSE, NULL);
    for (i = 0; words[i] && others < 8; i++) if (*words[i] == '/') { threads[others] = CreateThread(NULL, 0, act, (void *)(INT_PTR)(i + 1), 0, NULL); others++; }
    return (int)act(NULL);
}
