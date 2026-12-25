/* SPDX-License-Identifier: MIT
 * 建实例的那一端继承给子进程，父进程那一份还留着（keep），或者马上关了（left）、有人连上以后才关（late）。文档「CreateNamedPipe」
 * 「Handle Inheritance」：两份句柄指的是同一个实例，谁断开、谁等连接都算数。
 * cut：子进程等一会儿、撤掉，断开，再等（wait），不等就断开（never），撤了不断开（not），断开了不再等（only），父进程照样去连；
 * count：断开过的还是一个，不是两个；both、takeover：父进程自己也等着、子进程伺候完一个退了，父进程接着用；
 * relay：一起继承了的两个子进程，头一个伺候完、断开、退了，第二个才头一回等连接；
 * pair：建管道的进程交给下一个就退，那边一个句柄上同时等着两个，断开（cut）、有人连上（open），两个都收场；
 * third：第三个进程连上，子进程没等过（never）、连上以后才等（after）、它又走了才等（gone），连着的是谁、等连接答什么。
 * 跑：one.sh … lent_pipe；答案在 lent_pipe/windows-2025.tsv */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static void line(const char *id, const char *text) { printf("Lent/%s\t%s\n", id, text); fflush(stdout); }
static void word(const char *id, const char *what, DWORD n) { char b[80]; snprintf(b, sizeof b, "%s=%lu", what, n); line(id, b); }
static HANDLE handle_in(const char *text) { return (HANDLE)(ULONG_PTR)strtoull(text, NULL, 16); }
static void waited(const char *id, const char *name, DWORD most)
{
    ULONGLONG from = GetTickCount64(); DWORD e; char b[80]; SetLastError(0);
    e = WaitNamedPipeA(name, most) ? 0 : GetLastError(); from = GetTickCount64() - from;
    snprintf(b, sizeof b, "wait=%lu %s", e, from < 300 ? "now" : from < 3000 ? "later" : "late"); line(id, b);
}
static HANDLE start(const char *kind, HANDLE a, HANDLE b, HANDLE c, const char *name)
{
    char self[MAX_PATH], l[600]; STARTUPINFOA s = {sizeof s}; PROCESS_INFORMATION p = {0}; GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(l, sizeof l, "\"%s\" child %s %llx %llx %llx %s", self, kind, (unsigned long long)(ULONG_PTR)a, (unsigned long long)(ULONG_PTR)b, (unsigned long long)(ULONG_PTR)c, name);
    if (!CreateProcessA(NULL, l, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { word("start", "error", GetLastError()); return NULL; }
    CloseHandle(p.hThread); return p.hProcess;
}
static void over(HANDLE process) { WaitForSingleObject(process, 20000); CloseHandle(process); }
static HANDLE event(void) { SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; return CreateEventA(&sa, FALSE, FALSE, NULL); }
/* 重叠的管道：提一个等连接的，答它当场答的 */
static DWORD ask(HANDLE pipe, OVERLAPPED *o) { memset(o, 0, sizeof *o); o->hEvent = CreateEventA(NULL, TRUE, FALSE, NULL); SetLastError(0); return ConnectNamedPipe(pipe, o) ? 0 : GetLastError(); }
/* 重叠的管道上读一次，读到的放 t，答错误 */
static DWORD get(HANDLE pipe, char *t, DWORD most)
{
    OVERLAPPED o = {0}; DWORD n = 0; BOOL ok; o.hEvent = CreateEventA(NULL, TRUE, FALSE, NULL); memset(t, 0, most + 1);
    ok = ReadFile(pipe, t, most, &n, &o); if (!ok && GetLastError() == ERROR_IO_PENDING) ok = GetOverlappedResult(pipe, &o, &n, TRUE); return ok ? 0 : GetLastError();
}
static void put(HANDLE pipe, const char *t) { OVERLAPPED o = {0}; DWORD n; o.hEvent = CreateEventA(NULL, TRUE, FALSE, NULL); if (!WriteFile(pipe, t, (DWORD)strlen(t), &n, &o)) GetOverlappedResult(pipe, &o, &n, TRUE); FlushFileBuffers(pipe); }
static void talk(const char *id, const char *name, const char *text)
{
    char t[40] = "", b[80]; DWORD n, w = 0, r = 0; HANDLE h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { word(id, "open", GetLastError()); return; }
    if (!WriteFile(h, text, (DWORD)strlen(text), &n, NULL)) w = GetLastError();
    if (!ReadFile(h, t, 39, &n, NULL)) r = GetLastError();
    snprintf(b, sizeof b, "open=0 write=%lu read=%lu %s", w, r, t); line(id, b); CloseHandle(h);
}
static int child(char **v)
{
    const char *k = v[2], *name = v[6]; HANDLE a = handle_in(v[3]), b = handle_in(v[4]), c = handle_in(v[5]); char id[60], t[64], s[160]; OVERLAPPED o; DWORD e, w, n;
    if (!strncmp(k, "cut", 3)) {
        /* 等一会儿、撤掉，断开，再等 */
        s[0] = 0;
        if (!strstr(k, "never")) { e = ask(a, &o); w = WaitForSingleObject(o.hEvent, 100); n = CancelIoEx(a, &o); snprintf(s, sizeof s, " listen=%lu wait=%lu cancel=%lu", e, w, n); if (GetOverlappedResult(a, &o, &n, TRUE)) strcat(s, " came"); }
        if (!strstr(k, "not")) { e = DisconnectNamedPipe(a) ? 0 : GetLastError(); snprintf(s + strlen(s), 40, " cut=%lu", e); }
        if (strstr(k, "only")) { snprintf(id, sizeof id, "%s_child", k); line(id, s + 1); SetEvent(b); WaitForSingleObject(c, 20000); return 0; }
        e = ask(a, &o); snprintf(s + strlen(s), 40, " again=%lu", e); snprintf(id, sizeof id, "%s_child", k); line(id, s + 1); SetEvent(b);
        w = WaitForSingleObject(o.hEvent, 3000); e = w ? 0 : get(a, t, 20); snprintf(s, sizeof s, "came=%lu read=%lu %s", w, e, w ? "" : t); snprintf(id, sizeof id, "%s_heard", k); line(id, s);
        if (!w) put(a, "ok");
        return 0;
    }
    if (!strncmp(k, "count", 5)) {
        if (!strcmp(k, "count_served")) { ask(a, &o); WaitForSingleObject(o.hEvent, 5000); get(a, t, 20); put(a, "ok"); }
        DisconnectNamedPipe(a); ask(a, &o); SetEvent(b); WaitForSingleObject(c, 20000); return 0;
    }
    if (!strcmp(k, "both") || !strcmp(k, "takeover")) {
        if (*k == 't') { ask(a, &o); SetEvent(b); WaitForSingleObject(o.hEvent, 5000); get(a, t, 20); put(a, "ok"); }
        DisconnectNamedPipe(a); return 0;
    }
    if (!strcmp(k, "client")) {
        /* 第三个进程：连上，写自己的进程号；b 是连上了说一声，c 有的话马上走 */
        HANDLE h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); if (h == INVALID_HANDLE_VALUE) word("client", "error", GetLastError());
        if (c) return 0;
        snprintf(t, sizeof t, "%lu", GetCurrentProcessId()); WriteFile(h, t, (DWORD)strlen(t), &n, NULL); SetEvent(b); ReadFile(h, t, 20, &n, NULL); return 0;
    }
    if (!strncmp(k, "relay", 5)) {
        BOOL second = strstr(k, "two") != NULL; if (second) WaitForSingleObject(c, 20000);
        e = ask(a, &o); SetEvent(b); w = WaitForSingleObject(o.hEvent, 3000); n = w ? 0 : get(a, t, 20); snprintf(s, sizeof s, "listen=%lu came=%lu read=%lu %s", e, w, n, w ? "-" : t); line(k, s);
        if (!w) put(a, "ok");
        if (!second) DisconnectNamedPipe(a);
        return 0;
    }
    if (!strcmp(k, "maker")) {
        /* 建好管道交给下一个，它等上了就退 */
        SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; a = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 1, 512, 512, 0, &sa);
        start(strstr(name, "cut") ? "pair_cut" : "pair_open", a, b, c, name); WaitForSingleObject(b, 20000); return 0;
    }
    if (!strncmp(k, "pair", 4)) {
        OVERLAPPED p; DWORD first = ask(a, &o), second = ask(a, &p), x, y; SetEvent(b); WaitForSingleObject(c, 20000); if (strstr(k, "cut")) DisconnectNamedPipe(a);
        w = WaitForSingleObject(o.hEvent, 2000); e = WaitForSingleObject(p.hEvent, 2000); x = GetOverlappedResult(a, &o, &n, FALSE) ? 0 : GetLastError(); y = GetOverlappedResult(a, &p, &n, FALSE) ? 0 : GetLastError();
        snprintf(s, sizeof s, "listen=%lu,%lu wait=%lu,%lu result=%lu,%lu", first, second, w, e, x, y); line(k, s); SetEvent(b); return 0;
    }
    if (!strncmp(k, "third", 5)) {
        ULONG who = 0; WaitForSingleObject(b, 20000); s[0] = 0;
        if (strstr(k, "gone")) { e = ask(a, &o); snprintf(s, sizeof s, "listen=%lu came=%lu", e, e == ERROR_IO_PENDING ? WaitForSingleObject(o.hEvent, 300) : 0); line(k, s); return 0; }
        if (strstr(k, "after")) { e = ask(a, &o); snprintf(s, sizeof s, "listen=%lu ", e); }
        e = GetNamedPipeClientProcessId(a, &who) ? 0 : GetLastError(); n = get(a, t, 20);
        snprintf(s + strlen(s), 60, "error=%lu client=%s read=%lu", e, !who ? "zero" : who == strtoul(t, NULL, 10) ? "right" : "other", n); line(k, s); put(a, "ok"); return 0;
    }
    return 0;
}
int main(int c, char **v)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; char name[100], id[80], b[120], t[64]; HANDLE pipe, one, two, at = event(), go = event(); int i, k; OVERLAPPED o; DWORD e, w, n;
    if (c > 6 && !strcmp(v[1], "child")) return child(v);
#define MAKE_LATER(most) CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, most, 512, 512, 0, &sa)
    static const char *kinds[] = {"wait", "never", "not", "only"}, *keeps[] = {"keep", "left", "late"};
    for (i = 0; i < 8; i++) {
        snprintf(name, sizeof name, "\\\\.\\pipe\\lent1-%lu-%d", GetCurrentProcessId(), i); snprintf(b, sizeof b, "cut_%s_%s", kinds[i % 4], keeps[i / 4]);
        pipe = MAKE_LATER(1); one = start(b, pipe, at, go, name); if (i / 4) CloseHandle(pipe);
        WaitForSingleObject(at, 20000); snprintf(id, sizeof id, "%s_free", b); waited(id, name, 200); snprintf(id, sizeof id, "%s_talk", b); talk(id, name, "hello");
        SetEvent(go); over(one); ResetEvent(go); if (!(i / 4)) CloseHandle(pipe);
    }
    for (i = 0; i < 2; i++) {
        const char *kind = i ? "count_served" : "count_cut"; snprintf(name, sizeof name, "\\\\.\\pipe\\lent2-%lu-%d", GetCurrentProcessId(), i);
        pipe = MAKE_LATER(2); one = start(kind, pipe, at, go, name); if (i) { while (!WaitNamedPipeA(name, 100)); talk("count_served_talk", name, "hello"); } WaitForSingleObject(at, 20000);
        two = MAKE_LATER(2); snprintf(id, sizeof id, "%s_second", kind); word(id, "error", two == INVALID_HANDLE_VALUE ? GetLastError() : 0);
        { HANDLE three = MAKE_LATER(2); snprintf(id, sizeof id, "%s_third", kind); word(id, "error", three == INVALID_HANDLE_VALUE ? GetLastError() : 0); if (three != INVALID_HANDLE_VALUE) CloseHandle(three); }
        SetEvent(go); over(one); ResetEvent(go); CloseHandle(two); CloseHandle(pipe);
    }
    for (i = 0; i < 2; i++) {
        const char *kind = i ? "takeover" : "both"; HANDLE h; snprintf(name, sizeof name, "\\\\.\\pipe\\lent3-%lu-%d", GetCurrentProcessId(), i); pipe = MAKE_LATER(1);
        if (!i) { e = ask(pipe, &o); } one = start(kind, pipe, at, go, name); if (i) { WaitForSingleObject(at, 20000); talk("takeover_talk", name, "hello"); } over(one);
        if (!i) { w = WaitForSingleObject(o.hEvent, 1000); SetLastError(0); k = w ? 0 : GetOverlappedResult(pipe, &o, &n, FALSE); snprintf(b, sizeof b, "listen=%lu wait=%lu result=%d e%lu", e, w, k, GetLastError()); line("both_parent", b); }
        e = get(pipe, t, 4); snprintf(id, sizeof id, "%s_read", kind); word(id, "error", e);
        e = ask(pipe, &o); snprintf(id, sizeof id, "%s_again", kind); word(id, "error", e);
        h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); e = h == INVALID_HANDLE_VALUE ? GetLastError() : 0; WriteFile(h, "hello", 5, &n, NULL);
        w = e == 0 ? WaitForSingleObject(o.hEvent, 1000) : 258; e |= w ? 0 : get(pipe, t, 20); snprintf(b, sizeof b, "open=%lu came=%lu %s", e, w, w ? "" : t); snprintf(id, sizeof id, "%s_open", kind); line(id, b); CloseHandle(h); CloseHandle(pipe);
    }
    for (i = 0; i < 2; i++) {
        snprintf(name, sizeof name, "\\\\.\\pipe\\lent6-%lu-%d", GetCurrentProcessId(), i); pipe = MAKE_LATER(1); ResetEvent(at); ResetEvent(go);
        snprintf(b, sizeof b, "relay_one_%s", keeps[i]); one = start(b, pipe, at, go, name); snprintf(b, sizeof b, "relay_two_%s", keeps[i]); two = start(b, pipe, at, go, name); if (i) CloseHandle(pipe);
        WaitForSingleObject(at, 20000); snprintf(b, sizeof b, "relay_first_%s", keeps[i]); talk(b, name, "one"); over(one);
        SetEvent(go); WaitForSingleObject(at, 20000); snprintf(b, sizeof b, "relay_second_%s", keeps[i]); talk(b, name, "two"); over(two); if (!i) CloseHandle(pipe);
    }
    for (i = 0; i < 2; i++) {
        HANDLE h = NULL; snprintf(name, sizeof name, "\\\\.\\pipe\\lent5-%lu-%s", GetCurrentProcessId(), i ? "open" : "cut"); over(start("maker", NULL, at, go, name)); Sleep(100);
        if (i) h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
        SetEvent(go); WaitForSingleObject(at, 20000); CloseHandle(h);
    }
    for (i = 0; i < 9; i++) {
        static const char *asks[] = {"never", "after", "gone"}; char kind[40]; snprintf(kind, sizeof kind, "third_%s_%s", asks[i % 3], keeps[i / 3]); snprintf(name, sizeof name, "\\\\.\\pipe\\lent4-%lu-%d", GetCurrentProcessId(), i);
        pipe = MAKE_LATER(1); one = start(kind, pipe, go, NULL, name); if (i / 3 == 1) CloseHandle(pipe);
        two = start("client", NULL, at, i % 3 == 2 ? at : NULL, name); if (i % 3 == 2) WaitForSingleObject(two, 20000); else WaitForSingleObject(at, 20000);
        if (i / 3 == 2) CloseHandle(pipe);
        SetEvent(go); over(one); over(two); if (!(i / 3)) CloseHandle(pipe);
    }
    line("end", "1"); return 0;
}
