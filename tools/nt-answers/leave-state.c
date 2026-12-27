/* SPDX-License-Identifier: MIT */
/*
 * leave-states.sh、leave-random.py 的帮手：把一个程序摆成任何一种样子，看停它时怎么样（ADR 0320 第 4 条的表）。
 *
 *   leave-state.exe <文件> <词…> [/ <词…>]… [+ <子进程的词…>]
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
 * - kid：开一个子进程（自己，做 + 后面的词，文件是 <文件>.kid），等它都摆好；shell：同上，中间隔一层 cmd /c；
 *   batch：同上，隔的是一个批处理，子进程没了它的下一行写 <文件>.next；loop：同上，子进程没了就再开一个，每开一个在 <文件>.opened 里加一行；
 *   kwait：睡到 kid、shell、batch、loop、feed 开的那个结束；kmwait：同上，一边等一边取消息；judge：它的退出码是 0 就建一个 <文件>.trusted（当它做成了）；
 * - wait：睡到第一条 pump 完了的线程；join：等别的线程都完；mjoin：同上，一边等一边取消息；
 *   ejoin：同 mjoin，等的不是线程，是它们做完时响的事件；eping：在同一个事件上等 200 毫秒，早先等过它的；
 * - save、psave、rsave、fsave:秒（8）：一行行写 <文件>（第二份起后面加 .2、.3），末行 DONE；psave 每写一行取一下消息，rsave 隔 3 秒取一下，
 *   fsave 每写一行把刚建的窗口收起来、放出来一回；cook 不停地算，每 0.3 秒写 64 KB（压缩、转码的）；drip 每 2.5 秒写 64 KB，中间睡着（等网络的）；
 *   feed 每算 2.5 秒从管道喂 64 KB 给一个没有窗口的子进程，由它写（导出视频的），喂完了等它走；sink：做那个子进程；
 * 下面几个说的是以后这条线程上的窗口怎么答：
 * - no：问它结不结束，答不；说「不结束了」时忙 2 秒；ask:秒（8）：问它时弹框，过这么久有人点「是」，再答应；
 * - bye：头一回收到 WM_ENDSESSION 就销毁那扇看得见的窗口；swap：先另开一扇「正在保存」，再销毁；tuck：藏起来，离开消息循环；
 *   fold：同 bye，销毁的是藏着的窗口；later：看不看得见都给自己投一条 WM_CLOSE；stuck：窗口开着，再也不出来；
 * - hand、pool、grind、relay:秒（10）：头一回有窗口收起来，就交给另一条线程（pool 是线程池里的）去写 <文件>，自己接着做原来的。
 *   前两个隔 200 毫秒写 4 KB，grind 算 1.8 秒写 64 KB，relay 同 grind，八条线程轮着算，一条 40 毫秒；
 *   late:秒（8）：窗口开着，在 WM_ENDSESSION 里面写 <文件>；endfeed:秒（8）：窗口藏着也算，在 WM_ENDSESSION 里做一回 feed；mind：打过字、还没存的，问它结不结束时答不；heavy：窗口画一遍要 200 毫秒。
 * 都摆好了（每条线程做到头一个 pump 往后的词）打一行 ready。
 * 收到 WM_ENDSESSION 就建一个 <文件>.told（要结束了）、<文件>.kept（不结束了）。
 * <文件>.log 在的话不建那两个，每条线程做了什么、窗口怎么开关、问过说过什么，打在标准输出上，一行一件：几点（毫秒）、第几条线程（子进程的
 * 前面有 k）、什么。不写进文件里：近来写过文件的，停环境的当它在存盘。有了 <文件>.ping，给每扇窗口投一条消息，收到的记 pong。
 */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <objbase.h>
#define PING (WM_APP + 1)
static const char *file;
static char **words, **kid_words;
static HANDLE set, closed, over, threads[8], notes, kid;
static BOOL is_kid;
static DWORD ids[9];
static int others;
static LONG files, boxes, finished;
/* 这条线程的 */
static __thread int bye, swap, tuck, fold, later, stuck, no, mind, typed, asks, late, endfeed, heavy, number, lends;
static __thread char lender;
static __thread HWND last;
static void note(const char *format, ...)
{
    char line[200]; FILETIME t; ULARGE_INTEGER at; DWORD n; va_list args;
    if (!notes) return;
    GetSystemTimeAsFileTime(&t); at.LowPart = t.dwLowDateTime; at.HighPart = t.dwHighDateTime;
    n = snprintf(line, 40, "%llu %s%d ", (at.QuadPart - 116444736000000000ULL) / 10000, is_kid ? "k" : "", number);
    va_start(args, format); n += vsnprintf(line + n, sizeof line - n - 1, format, args); va_end(args);
    line[n++] = '\n'; WriteFile(notes, line, n, &n, NULL);
}
static void drain(void) { MSG m; while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
static void compute(DWORD milliseconds) { DWORD from = GetTickCount(); volatile unsigned x = 1; while (GetTickCount() - from < milliseconds) x = x * 3 + 1; }
/* 开一个子进程，做完了等它的句柄 */
static HANDLE start(char *line, HANDLE in, HANDLE out)
{
    STARTUPINFOA s; PROCESS_INFORMATION p;
    memset(&s, 0, sizeof s); s.cb = sizeof s; s.dwFlags = STARTF_USESTDHANDLES; s.hStdInput = in; s.hStdOutput = out;
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { note("no %s", line); return NULL; }
    CloseHandle(p.hThread);
    return p.hProcess;
}
/* 自己算、让子进程写 */
static BOOL feed(const char *name, int seconds)
{
    static char block[65536]; SECURITY_ATTRIBUTES pass = { sizeof pass, NULL, TRUE }; HANDLE from, to, sink; DWORD n; BOOL fed = TRUE;
    char self[MAX_PATH], line[2 * MAX_PATH + 20];
    GetModuleFileNameA(NULL, self, sizeof self); snprintf(line, sizeof line, "\"%s\" %s sink", self, name);
    memset(block, '#', sizeof block);
    if (!CreatePipe(&from, &to, &pass, 0)) return FALSE;
    SetHandleInformation(to, HANDLE_FLAG_INHERIT, 0);
    if (!(sink = start(line, from, NULL))) return FALSE;
    CloseHandle(from);
    if (!kid) kid = sink;
    for (; fed && seconds * 1000 >= 2500; seconds -= 2) { compute(2500); fed = WriteFile(to, block, sizeof block, &n, NULL); }
    CloseHandle(to);
    WaitForSingleObject(sink, INFINITE);
    return fed;
}
static void sink(void)
{
    static char block[65536]; DWORD n; FILE *f = fopen(file, "wb");
    if (!f) return;
    while (ReadFile(GetStdHandle(STD_INPUT_HANDLE), block, sizeof block, &n, NULL) && n) { fwrite(block, 1, n, f); fflush(f); }
    fprintf(f, "\nDONE\n"); fclose(f);
}
/* 八条线程轮着算，算满 1.8 秒的那条写一块 */
static HANDLE turns[8]; static FILE *relayed; static int blocks; static DWORD since;
static DWORD WINAPI takes_turns(void *which)
{
    int i = (int)(INT_PTR)which;
    while (WaitForSingleObject(turns[i], INFINITE), blocks > 0) {
        compute(40);
        if (GetTickCount() - since >= 1800) { fprintf(relayed, "%65535d\n", blocks); fflush(relayed); since = GetTickCount(); blocks--; }
        SetEvent(turns[(i + 1) % 8]);
    }
    SetEvent(turns[(i + 1) % 8]);
    return 0;
}
static void relay(FILE *f, int seconds)
{
    HANDLE all[8]; int i;
    relayed = f; blocks = seconds * 10 / 18; since = GetTickCount();
    for (i = 0; i < 8; i++) turns[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
    for (i = 0; i < 8; i++) all[i] = CreateThread(NULL, 0, takes_turns, (void *)(INT_PTR)i, 0, NULL);
    SetEvent(turns[0]);
    WaitForMultipleObjects(8, all, TRUE, INFINITE);
}
/* how：save、psave、rsave、fsave、cook、drip 的头一个字母，> 是 feed；h、g、t 是交给别的线程的 hand（pool）、grind、relay */
static BOOL write_slowly(char how, int seconds)
{
    BOOL lent = how == 'h' || how == 'g' || how == 't'; char name[MAX_PATH]; const char *begins = lent ? "lend" : "save", *ends = lent ? "lent" : "done"; int n, which = InterlockedIncrement(&files); FILE *f;
    snprintf(name, sizeof name, which > 1 ? "%s.%d" : "%s", file, which);
    if (how == '>') { note("%s %d", begins, which); if (!feed(name, seconds)) return FALSE; note("%s %d", ends, which); return TRUE; }
    if (!(f = fopen(name, "w"))) return FALSE;
    note("%s %d", begins, which);
    if (how == 't') { relay(f, seconds); seconds = 0; }
    for (n = 0; n < seconds * 10; n++) {
        if (how == 'c') { compute(300); fprintf(f, "%65535d\n", n); fflush(f); n += 2; continue; }
        if (how == 'd') { fprintf(f, "%65535d\n", n); fflush(f); Sleep(2500); n += 24; continue; }
        if (how == 'h') { fprintf(f, "%4095d\n", n); fflush(f); Sleep(200); n++; continue; }
        if (how == 'g') { compute(1800); fprintf(f, "%65535d\n", n); fflush(f); n += 17; continue; }
        fprintf(f, "line %d\n", n); fflush(f);
        if (how == 'f' && !n && IsWindow(last) && !IsWindowVisible(last)) note("reveal %p", last);
        if (how == 'f') { ShowWindow(last, SW_HIDE); Sleep(50); ShowWindow(last, SW_SHOW); Sleep(50); } else Sleep(100);
        if (how == 'p' || (how == 'r' && n % 30 == 29)) drain();
    }
    fprintf(f, "DONE\n"); fclose(f);
    note("%s %d", ends, which);
    return TRUE;
}
/* 头一回有窗口收起来：交给另一条线程去存 */
static DWORD WINAPI lent(void *what) { int all = (int)(INT_PTR)what; number = all & 0xff; write_slowly((char)(all >> 8 & 0xff), all >> 16); return 0; }
static void lend(void)
{
    void *what = (void *)(INT_PTR)(lends << 16 | (lender == 'g' ? 'g' : lender == 'r' ? 't' : 'h') << 8 | number);
    if (!lends) return;
    lends = 0;
    if (lender == 'p') QueueUserWorkItem(lent, what, WT_EXECUTELONGFUNCTION); else CloseHandle(CreateThread(NULL, 0, lent, what, 0, NULL));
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
/* ADR 0324：专考 WM_ENDSESSION 的退出题用工具窗口。 */
static DWORD extra;
static HWND open_window(const char *title, BOOL seen)
{
    last = CreateWindowExA(extra, "state", title, WS_OVERLAPPEDWINDOW | (seen ? WS_VISIBLE : 0), 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    note("%s %p", seen ? "open" : "hidden", last);
    return last;
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == PING) { note("pong %p", h); return 0; }
    if (m == WM_QUERYENDSESSION) {
        note("query %p", h);
        if (asks && IsWindowVisible(h)) ask_user(h, asks);
        return !no && !(mind && typed);
    }
    if (m == WM_KEYDOWN) { typed = 1; note("key %p", h); }
    if (m == WM_ENDSESSION) {
        char heard[MAX_PATH]; FILE *f;
        note("%s %p", w ? "told" : "kept", h);
        snprintf(heard, sizeof heard, "%s.%s", file, w ? "told" : "kept");
        if (!notes && (f = fopen(heard, "w"))) fclose(f);
        if (!w && no) Sleep(2000);
        if (w && stuck && IsWindowVisible(h)) Sleep(INFINITE);
        if (w && late) typed = 0;
        if (w && late && IsWindowVisible(h)) write_slowly(0, late);
        if (w && endfeed) { int seconds = endfeed; endfeed = 0; write_slowly('>', seconds); }
        if (w && (bye || swap) && IsWindowVisible(h)) { if (swap) open_window("saving", TRUE); bye = swap = 0; DestroyWindow(h); }
        if (w && tuck && IsWindowVisible(h)) { ShowWindow(h, SW_HIDE); note("hide %p", h); lend(); PostQuitMessage(0); }
        if (w && fold && !IsWindowVisible(h)) { fold = 0; DestroyWindow(h); }
        if (w && later) { later = 0; PostMessageA(h, WM_CLOSE, 0, 0); }
        note("out %p", h);
        return 0;
    }
    if (m == WM_PAINT && heavy) Sleep(200);
    if (m == WM_CLOSE) Sleep(30); /* 收拾一下再关 */
    if (m == WM_DESTROY) { note("gone %p", h); lend(); PostQuitMessage(0); }
    return DefWindowProcA(h, m, w, l);
}
static INT_PTR CALLBACK ask(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_INITDIALOG) note("open %p", h);
    if (m == WM_DESTROY) note("gone %p", h);
    if (m == WM_ENDSESSION || m == PING) proc(h, m, w, l);
    return m == WM_INITDIALOG;
}
/* 开一个子进程：自己，做 what 这些词，文件是 <文件>.<as>。how 是 shell、batch、loop 的，中间隔一层 cmd */
static HANDLE start_kid(const char *how, const char *as, char **what)
{
    char self[MAX_PATH], line[4 * MAX_PATH], script[MAX_PATH + 4]; int n; HANDLE p; FILE *f;
    GetModuleFileNameA(NULL, self, sizeof self);
    n = snprintf(line, sizeof line, "%s%s %s.%s", *how == 's' ? "cmd.exe /c " : "", self, file, as);
    for (; *what; what++) n += snprintf(line + n, sizeof line - n, " %s", *what);
    if (*how == 'b' || *how == 'l') {
        snprintf(script, sizeof script, "%s.bat", file);
        if (!(f = fopen(script, "w"))) return NULL;
        if (*how == 'b') fprintf(f, "@%s\n@echo second> %s.next\n", line, file);
        else fprintf(f, ":again\n@echo one>> %s.opened\n@%s\n@goto again\n", file, line);
        fclose(f); snprintf(line, sizeof line, "cmd.exe /c %s", script);
    }
    if ((p = start(line, NULL, strcmp(as, "kid") ? NULL : notes))) note("%s %lu", as, GetProcessId(p));
    return p;
}
/* 看着一个子进程 */
static void __attribute__((noreturn)) nurse(void)
{
    static char nap[] = "nap", *naps[] = { nap, nap, nap, nap, NULL };
    for (;; Sleep(20)) { HANDLE p = start_kid("", "nap", naps); if (p) { WaitForSingleObject(p, INFINITE); CloseHandle(p); note("lost"); } }
}
/* 子进程都摆好了，告诉开它的 */
static HANDLE kid_is_up(void)
{
    char name[MAX_PATH + 20]; const char *last = strrchr(file, '\\');
    snprintf(name, sizeof name, "leave-state up %s%s", last ? last + 1 : file, is_kid ? "" : ".kid");
    return CreateEventA(NULL, FALSE, FALSE, name);
}
static DWORD WINAPI act(void *first)
{
    struct { DLGTEMPLATE t; WORD menu, class, title; } blank = { { WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 0, 0, 0, 0, 200, 100 }, 0, 0, 0 };
    int i = (int)(INT_PTR)first >> 8, ready = 0, n; MSG m; HANDLE never = CreateEventA(NULL, TRUE, FALSE, NULL);
    blank.t.dwExtendedStyle = extra;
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
        if (IS("kid") || IS("shell") || IS("batch") || IS("loop")) {
            HANDLE up = kid_is_up();
            if ((kid = start_kid(word, "kid", kid_words))) WaitForSingleObject(up, 20000);
            continue;
        }
        if (IS("drop")) { DestroyWindow(last); PeekMessageA(&m, NULL, WM_QUIT, WM_QUIT, PM_REMOVE); continue; }
        if (IS("reveal")) { if (IsWindow(last)) note("reveal %p", last); ShowWindow(last, SW_SHOW); continue; }
        if (IS("hide")) { ShowWindow(last, SW_HIDE); if (IsWindow(last)) { note("hide %p", last); lend(); } continue; }
        if (IS("bye")) { bye = 1; continue; }
        if (IS("swap")) { swap = 1; continue; }
        if (IS("tuck")) { tuck = 1; continue; }
        if (IS("fold")) { fold = 1; continue; }
        if (IS("later")) { later = 1; continue; }
        if (IS("stuck")) { stuck = 1; continue; }
        if (IS("no")) { no = 1; continue; }
        if (IS("mind")) { mind = 1; continue; }
        if (IS("heavy")) { heavy = 1; continue; }
        if (IS("ask")) { asks = seconds; continue; }
        if (IS("hand") || IS("pool") || IS("grind") || IS("relay")) { lends = colon ? seconds : 10; lender = *word; continue; }
        if (IS("late")) { late = seconds; continue; }
        if (IS("endfeed")) { endfeed = seconds; continue; }
        if (IS("long")) { Sleep(31000); continue; }
        if (!ready++) {
            if (number) ReleaseSemaphore(set, 1, NULL);
            else { int o; for (o = 0; o < others; o++) WaitForSingleObject(set, INFINITE); if (is_kid) SetEvent(kid_is_up()); else { printf("ready\n"); fflush(stdout); } note("ready"); }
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
        else if (IS("kwait")) WaitForSingleObject(kid, INFINITE);
        else if (IS("kmwait")) while (kid && MsgWaitForMultipleObjects(1, &kid, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) drain();
        else if (IS("judge")) {
            DWORD code = 1; FILE *f;
            GetExitCodeProcess(kid, &code); note("code %lX", code);
            snprintf(word, sizeof word, "%s.trusted", file);
            if (!code && (f = fopen(word, "w"))) fclose(f);
        }
        else if (IS("wait")) WaitForSingleObject(closed, INFINITE);
        else if (IS("join")) WaitForMultipleObjects(others, threads, TRUE, INFINITE);
        else if (IS("mjoin")) while (MsgWaitForMultipleObjects(others, threads, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + (DWORD)others) drain();
        else if (IS("ejoin")) while (finished < others) { MsgWaitForMultipleObjects(1, &over, FALSE, INFINITE, QS_ALLINPUT); drain(); }
        else if (IS("eping")) { MsgWaitForMultipleObjects(1, &over, FALSE, 200, QS_ALLINPUT); drain(); }
        else if (IS("feed")) { if (!write_slowly('>', seconds)) return 1; }
        else if (IS("sink")) sink();
        else if (IS("save") || IS("psave") || IS("rsave") || IS("fsave") || IS("cook") || IS("drip")) { if (!write_slowly(*word, seconds)) return 1; }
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
    if (!strcmp(*words, "tools")) { extra = WS_EX_TOOLWINDOW; words++; }
    is_kid = strlen(file) > 4 && !strcmp(file + strlen(file) - 4, ".kid");
    for (i = 0; words[i]; i++) if (*words[i] == '+') { words[i] = NULL; kid_words = words + i + 1; break; }
    snprintf(name, sizeof name, "%s.log", file);
    if (GetFileAttributesA(name) != INVALID_FILE_ATTRIBUTES) { notes = GetStdHandle(STD_OUTPUT_HANDLE); SetHandleInformation(notes, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT); CreateThread(NULL, 0, pinger, NULL, 0, NULL); }
    if (is_kid) note("pid %lu", GetCurrentProcessId());
    memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleA(NULL); c.lpszClassName = "state"; RegisterClassA(&c);
    set = CreateSemaphoreA(NULL, 0, 8, NULL); closed = CreateEventA(NULL, TRUE, FALSE, NULL); over = CreateEventA(NULL, FALSE, FALSE, NULL);
    for (i = 0; words[i] && others < 8; i++) if (*words[i] == '/') { others++; threads[others - 1] = CreateThread(NULL, 0, act, (void *)(INT_PTR)((i + 1) << 8 | others), 0, NULL); }
    return (int)act(NULL);
}
