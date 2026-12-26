/* SPDX-License-Identifier: MIT */
/*
 * leave-states.sh、leave-random.py 的帮手：把一个程序摆成任何一种样子，看停它时怎么样（ADR 0320 第 4 条的表）。
 *
 *   leave-state.exe <文件> <词…> [/ <词…>]…
 *
 * 一组词是一条线程照着做的事，斜杠隔开，头一组是主线程。主线程的窗口标题是 main，别的线程的是 other，建的时候藏着的是 helper。
 * 带冒号的后面是几秒，不写照括号里的：
 * - com：CoInitialize(NULL)（ole32 给头一条这样的线程建一扇只收消息的窗口）；message：自己建一扇只收消息的窗口；
 * - show、hidden：建一扇看得见、藏着的顶层窗口；hide、reveal、drop：把刚建的藏起来、显示出来、销毁；
 * - long：睡 31 秒再往下（藏了很久的）；nap、doze：睡 3 秒、1 秒；glance：过 200 毫秒取一回消息；events：马上取一回；
 * - pump：取消息，到窗口销毁；epump：同上，一直带着自己的一个事件等（Chromium 的主循环这样写）；stay：取消息，一直取；poll：隔 50 毫秒看一眼有没有消息，一直看；mwait：取消息，连着一个不会响的句柄一起等；
 *   cwait：取消息，一个句柄也不带，等半秒看一眼；sleep：一直睡；
 * - dlg：开一个对话框当主窗口，没有人答；box:秒（8）：弹框问用户，过这么久有人点「是」；
 * - nurse：开一个子进程（自己，睡 12 秒），看着它，没了就再开一个（Chromium 这样看着它的帮手）；
 * - wait：睡到第一条 pump 完了的线程；join：等别的线程都完；mjoin：同上，一边等一边取消息；
 *   ejoin：同 mjoin，等的不是线程，是它们做完时响的事件；eping：在同一个事件上等 200 毫秒，早先等过它的；
 * - save、psave、rsave、fsave:秒（8）：一行行写 <文件>（第二份起后面加 .2、.3），末行 DONE；psave 每写一行取一下消息，rsave 隔 3 秒取一下，
 *   fsave 每写一行把刚建的窗口收起来、放出来一回；
 * 下面几个说的是以后这条线程上的窗口怎么答：
 * - no：问它结不结束，答不；说「不结束了」时忙 2 秒；ask:秒（8）：问它时弹框，过这么久有人点「是」，再答应；
 * - bye：头一回收到 WM_ENDSESSION 就销毁那扇看得见的窗口；swap：先另开一扇「正在保存」，再销毁；tuck：藏起来，离开消息循环；
 * - hand、pool:秒（10）：头一回有窗口收起来，就交给另一条线程（pool 是线程池里的）去写 <文件>，隔 200 毫秒写 4 KB，自己接着做原来的；
 *   late:秒（8）：窗口开着，在 WM_ENDSESSION 里面写 <文件>；heavy：窗口画一遍要 200 毫秒。
 * 都摆好了（每条线程做到头一个 pump 往后的词）打一行 ready。
 * 收到 WM_ENDSESSION 就建一个 <文件>.told（要结束了）、<文件>.kept（不结束了）。
 * <文件>.log 在的话，每条线程做了什么、窗口怎么开关、问过说过什么，记在里面，一行一件：几点（毫秒）、第几条线程、什么。
 * 有了 <文件>.ping，给每扇窗口投一条消息，收到的记 pong。
 */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <objbase.h>
#define PING (WM_APP + 1)
static const char *file;
static char **words;
static HANDLE set, closed, over, threads[8], notes;
static DWORD ids[9];
static int others;
static LONG files, boxes, finished;
/* 这条线程的 */
static __thread int bye, swap, tuck, no, asks, late, heavy, number, lends, pooled;
static __thread HWND last;
static void note(const char *format, ...)
{
    char line[200]; FILETIME t; ULARGE_INTEGER at; DWORD n; va_list args;
    if (!notes) return;
    GetSystemTimeAsFileTime(&t); at.LowPart = t.dwLowDateTime; at.HighPart = t.dwHighDateTime;
    n = snprintf(line, 40, "%llu %d ", (at.QuadPart - 116444736000000000ULL) / 10000, number);
    va_start(args, format); n += vsnprintf(line + n, sizeof line - n - 1, format, args); va_end(args);
    line[n++] = '\n'; WriteFile(notes, line, n, &n, NULL);
}
static void drain(void) { MSG m; while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
static BOOL write_slowly(char how, int seconds)
{
    char name[MAX_PATH]; const char *begins = how == 'k' ? "lend" : "save", *ends = how == 'k' ? "lent" : "done"; int n, which = InterlockedIncrement(&files); FILE *f;
    snprintf(name, sizeof name, which > 1 ? "%s.%d" : "%s", file, which);
    if (!(f = fopen(name, "w"))) return FALSE;
    note("%s %d", begins, which);
    for (n = 0; n < seconds * 10; n++) {
        if (how == 'k') { fprintf(f, "%4095d\n", n); fflush(f); Sleep(200); n++; continue; }
        fprintf(f, "line %d\n", n); fflush(f);
        if (how == 'f') { ShowWindow(last, SW_HIDE); Sleep(50); ShowWindow(last, SW_SHOW); Sleep(50); } else Sleep(100);
        if (how == 'p' || (how == 'r' && n % 30 == 29)) drain();
    }
    fprintf(f, "DONE\n"); fclose(f);
    note("%s %d", ends, which);
    return TRUE;
}
/* 头一回有窗口收起来：交给另一条线程去存 */
static DWORD WINAPI lent(void *what) { number = (int)((INT_PTR)what & 0xff); write_slowly('k', (int)((INT_PTR)what >> 8)); return 0; }
static void lend(void)
{
    void *what = (void *)(INT_PTR)(lends << 8 | number);
    if (!lends) return;
    lends = 0;
    if (pooled) QueueUserWorkItem(lent, what, WT_EXECUTELONGFUNCTION); else CloseHandle(CreateThread(NULL, 0, lent, what, 0, NULL));
}
/* 替用户点「是」：标题里有第几个框、过几秒点 */
static DWORD WINAPI hand(void *box)
{
    char title[40]; HWND h; int seconds = (int)((INT_PTR)box & 0xffff);
    snprintf(title, sizeof title, "leave-state %d", (int)((INT_PTR)box >> 16));
    Sleep(seconds * 1000);
    if ((h = FindWindowA("#32770", title))) PostMessageA(h, WM_COMMAND, IDYES, 0);
    return 0;
}
static void ask_user(HWND owner, int seconds)
{
    char title[40]; int which = InterlockedIncrement(&boxes);
    snprintf(title, sizeof title, "leave-state %d", which);
    CloseHandle(CreateThread(NULL, 0, hand, (void *)(INT_PTR)(which << 16 | seconds), 0, NULL));
    note("box"); MessageBoxA(owner, "save?", title, MB_YESNO); note("answered");
}
static HWND open_window(const char *title, BOOL seen)
{
    last = CreateWindowA("state", title, WS_OVERLAPPEDWINDOW | (seen ? WS_VISIBLE : 0), 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    note("%s %p", seen ? "open" : "hidden", last);
    return last;
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == PING) { note("pong %p", h); return 0; }
    if (m == WM_QUERYENDSESSION) {
        note("query %p", h);
        if (asks && IsWindowVisible(h)) ask_user(h, asks);
        return !no;
    }
    if (m == WM_ENDSESSION) {
        char heard[MAX_PATH]; FILE *f;
        note("%s %p", w ? "told" : "kept", h);
        snprintf(heard, sizeof heard, "%s.%s", file, w ? "told" : "kept");
        if ((f = fopen(heard, "w"))) fclose(f);
        if (!w && no) Sleep(2000);
        if (w && late && IsWindowVisible(h)) write_slowly(0, late);
        if (w && (bye || swap) && IsWindowVisible(h)) { if (swap) open_window("saving", TRUE); bye = swap = 0; DestroyWindow(h); }
        if (w && tuck && IsWindowVisible(h)) { ShowWindow(h, SW_HIDE); note("hide %p", h); lend(); PostQuitMessage(0); }
        note("out %p", h);
        return 0;
    }
    if (m == WM_PAINT && heavy) Sleep(200);
    if (m == WM_DESTROY) { note("gone %p", h); lend(); PostQuitMessage(0); }
    return DefWindowProcA(h, m, w, l);
}
static INT_PTR CALLBACK ask(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_INITDIALOG) note("open %p", h);
    if (m == WM_ENDSESSION || m == PING) proc(h, m, w, l);
    return m == WM_INITDIALOG;
}
/* 看着一个子进程 */
static void __attribute__((noreturn)) nurse(void)
{
    char self[MAX_PATH], line[2 * MAX_PATH + 40]; STARTUPINFOA s; PROCESS_INFORMATION p;
    GetModuleFileNameA(NULL, self, sizeof self);
    for (;; Sleep(20)) {
        memset(&s, 0, sizeof s); s.cb = sizeof s; s.dwFlags = STARTF_USESTDHANDLES;
        snprintf(line, sizeof line, "\"%s\" %s.kid nap nap nap nap", self, file);
        if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &p)) { note("no kid"); continue; }
        note("kid %lu", p.dwProcessId); CloseHandle(p.hThread);
        WaitForSingleObject(p.hProcess, INFINITE); CloseHandle(p.hProcess); note("lost");
    }
}
static DWORD WINAPI act(void *first)
{
    static const struct { DLGTEMPLATE t; WORD menu, class, title; } blank = { { WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 0, 0, 0, 0, 200, 100 }, 0, 0, 0 };
    int i = (int)(INT_PTR)first >> 8, ready = 0, n; MSG m; HANDLE never = CreateEventA(NULL, TRUE, FALSE, NULL);
    number = (int)(INT_PTR)first & 0xff; ids[number] = GetCurrentThreadId();
    for (n = 0; ; i++, n++) {
        char word[40]; char *colon; int seconds;
#define IS(name) !strcmp(word, name)
        snprintf(word, sizeof word, "%s", words[i] && *words[i] != '/' ? words[i] : "");
        note("word %d %s", n, word);
        colon = strchr(word, ':'); seconds = colon ? atoi(colon + 1) : 8; if (colon) *colon = 0;
        if (IS("com")) { CoInitialize(NULL); continue; }
        if (IS("message")) { CreateWindowA("state", "", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL); continue; }
        if (IS("show")) { open_window(number ? "other" : "main", TRUE); continue; }
        if (IS("hidden")) { open_window("helper", FALSE); continue; }
        if (IS("drop")) { DestroyWindow(last); PeekMessageA(&m, NULL, WM_QUIT, WM_QUIT, PM_REMOVE); continue; }
        if (IS("reveal")) { if (last) note("reveal %p", last); ShowWindow(last, SW_SHOW); continue; }
        if (IS("hide")) { ShowWindow(last, SW_HIDE); if (last) { note("hide %p", last); lend(); } continue; }
        if (IS("bye")) { bye = 1; continue; }
        if (IS("swap")) { swap = 1; continue; }
        if (IS("tuck")) { tuck = 1; continue; }
        if (IS("no")) { no = 1; continue; }
        if (IS("heavy")) { heavy = 1; continue; }
        if (IS("ask")) { asks = seconds; continue; }
        if (IS("hand") || IS("pool")) { lends = colon ? seconds : 10; pooled = *word == 'p'; continue; }
        if (IS("late")) { late = seconds; continue; }
        if (IS("long")) { Sleep(31000); continue; }
        if (!ready++) {
            if (number) ReleaseSemaphore(set, 1, NULL);
            else { int o; for (o = 0; o < others; o++) WaitForSingleObject(set, INFINITE); printf("ready\n"); fflush(stdout); note("ready"); }
        }
        if (IS("pump")) { while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m); SetEvent(closed); }
        else if (IS("epump")) {
            for (m.message = 0; m.message != WM_QUIT; ) {
                MsgWaitForMultipleObjects(1, &never, FALSE, INFINITE, QS_ALLINPUT);
                while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE) && m.message != WM_QUIT) DispatchMessageA(&m);
            }
            SetEvent(closed);
        }
        else if (IS("stay")) for (;;) { GetMessageA(&m, NULL, 0, 0); DispatchMessageA(&m); }
        else if (IS("poll")) for (;; Sleep(50)) drain();
        else if (IS("mwait")) for (;; MsgWaitForMultipleObjects(1, &never, FALSE, INFINITE, QS_ALLINPUT)) drain();
        else if (IS("cwait")) for (;; MsgWaitForMultipleObjectsEx(0, NULL, 500, QS_ALLINPUT, MWMO_INPUTAVAILABLE)) drain();
        else if (IS("dlg")) DialogBoxIndirectParamA(NULL, &blank.t, NULL, ask, 0);
        else if (IS("sleep")) Sleep(INFINITE);
        else if (IS("nurse")) nurse();
        else if (IS("nap")) Sleep(3000);
        else if (IS("doze")) Sleep(1000);
        else if (IS("glance")) { Sleep(200); drain(); }
        else if (IS("events")) drain();
        else if (IS("box")) ask_user(NULL, seconds);
        else if (IS("wait")) WaitForSingleObject(closed, INFINITE);
        else if (IS("join")) WaitForMultipleObjects(others, threads, TRUE, INFINITE);
        else if (IS("mjoin")) while (MsgWaitForMultipleObjects(others, threads, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + (DWORD)others) drain();
        else if (IS("ejoin")) while (finished < others) { MsgWaitForMultipleObjects(1, &over, FALSE, INFINITE, QS_ALLINPUT); drain(); }
        else if (IS("eping")) { MsgWaitForMultipleObjects(1, &over, FALSE, 200, QS_ALLINPUT); drain(); }
        else if (IS("save") || IS("psave") || IS("rsave") || IS("fsave")) { if (!write_slowly(*word, seconds)) return 1; }
        else { note(number ? "over" : "quits"); if (number) { InterlockedIncrement(&finished); SetEvent(over); } return *word ? 2 : 0; }
    }
}
static BOOL CALLBACK ping(HWND h, LPARAM unused) { (void)unused; PostMessageA(h, PING, 0, 0); return TRUE; }
static DWORD WINAPI __attribute__((noreturn)) pinger(void *unused)
{
    char name[MAX_PATH]; int i; (void)unused;
    snprintf(name, sizeof name, "%s.ping", file);
    for (;; Sleep(200)) if (GetFileAttributesA(name) != INVALID_FILE_ATTRIBUTES) { DeleteFileA(name); for (i = 0; i <= others; i++) EnumThreadWindows(ids[i], ping, 0); }
}
int main(int argc, char **argv)
{
    WNDCLASSA c; int i; char name[MAX_PATH];
    if (argc < 3) return 2;
    file = argv[1]; words = argv + 2;
    snprintf(name, sizeof name, "%s.log", file);
    notes = CreateFileA(name, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (notes == INVALID_HANDLE_VALUE) notes = NULL; else CreateThread(NULL, 0, pinger, NULL, 0, NULL);
    memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleA(NULL); c.lpszClassName = "state"; RegisterClassA(&c);
    set = CreateSemaphoreA(NULL, 0, 8, NULL); closed = CreateEventA(NULL, TRUE, FALSE, NULL); over = CreateEventA(NULL, FALSE, FALSE, NULL);
    for (i = 0; words[i] && others < 8; i++) if (*words[i] == '/') { others++; threads[others - 1] = CreateThread(NULL, 0, act, (void *)(INT_PTR)((i + 1) << 8 | others), 0, NULL); }
    return (int)act(NULL);
}
