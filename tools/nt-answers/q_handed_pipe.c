/* SPDX-License-Identifier: MIT
 * 建实例的那一端继承给子进程、父进程关掉自己那份以后（文档「CreateNamedPipe」「Handle Inheritance」：实例跟着指它的句柄走，最后一个关了才没）：
 * 名字还在不在、父进程按名字连不连得上、子进程等连接、断开、再等答什么、子进程退了以后名字还在不在、
 * 子进程一边断开头一个一边建第二个行不行；还没人连的时候子进程等连接是真的等着，父进程留着自己那份、关了、整个退了都一样。
 * 崩溃报告程序都这样起：父进程建好管道交给它，关掉自己的，再连回去。
 * 三个别的进程各连 300 次，一次也不断。交过来的那一端问连着的是哪个进程；实例分在几个进程里的时候等空位（WaitNamedPipe）；
 * 建管道的进程开着很多文件退出，子进程照样接着等。跑：one.sh … handed_pipe；答案在 handed_pipe/windows-2025.tsv */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HANDLE gate;

static void line(const char *id, const char *text) { printf("Handed/%s\t%s\n", id, text); fflush(stdout); }
static void word(const char *id, const char *what, DWORD n) { char b[80]; snprintf(b, sizeof b, "%s=%lu", what, n); line(id, b); }

static DWORD connect_error(HANDLE pipe) { SetLastError(0); return ConnectNamedPipe(pipe, NULL) ? 0 : GetLastError(); }

static DWORD WINAPI serve_once(void *pipe)
{
    char text[8]; DWORD got;
    connect_error(pipe); ReadFile(pipe, text, sizeof text, &got, NULL); WriteFile(pipe, "ok", 2, &got, NULL); DisconnectNamedPipe(pipe);
    return 0;
}

/* 连着的是不是头一个进程（它的进程号在环境变量里） */
static void who(const char *kind, int round, HANDLE pipe)
{
    ULONG id = 0; char t[16] = "", name[60]; const char *is;
    GetEnvironmentVariableA("HANDED_MAIN", t, sizeof t); snprintf(name, sizeof name, "%s_who_%d", kind, round); SetLastError(0);
    if (!GetNamedPipeClientProcessId(pipe, &id)) { word(name, "error", GetLastError()); return; }
    is = !id ? "zero" : id == strtoul(t, NULL, 10) ? "right" : "other"; line(name, is);
}
/* 等空位：答什么、马上（now）、过一会儿（later）、很久（late）才答 */
static void waited(const char *id, const char *name, DWORD most)
{
    ULONGLONG from = GetTickCount64(); DWORD e; char b[80]; SetLastError(0);
    e = WaitNamedPipeA(name, most) ? 0 : GetLastError(); from = GetTickCount64() - from;
    snprintf(b, sizeof b, "wait=%lu %s", e, from < 300 ? "now" : from < 3000 ? "later" : "late"); line(id, b);
}

static HANDLE start_with(const char *kind, HANDLE pipe, HANDLE ready, int rounds, HANDLE quit, const char *pipe_name)
{
    char self[MAX_PATH], line_[600]; STARTUPINFOA s = {sizeof s}; PROCESS_INFORMATION p = {0};
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line_, sizeof line_, "\"%s\" child %s %llx %llx %d %llx", self, kind, (unsigned long long)(ULONG_PTR)pipe, (unsigned long long)(ULONG_PTR)ready, rounds, (unsigned long long)(ULONG_PTR)quit);
    if (pipe_name) snprintf(line_, sizeof line_, "\"%s\" child %s %llx %llx 0 %s", self, kind, (unsigned long long)(ULONG_PTR)pipe, (unsigned long long)(ULONG_PTR)ready, pipe_name);
    if (!CreateProcessA(NULL, line_, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { word("start", "error", GetLastError()); return NULL; }
    CloseHandle(p.hThread); return p.hProcess;
}

/* 子进程：说一声要等了，等连接，等到了说一声；读、答、断开。came 是等到了的事件，overlapped 的管道另等 */
static HANDLE handle_in(const char *text) { return (HANDLE)(ULONG_PTR)strtoull(text, NULL, 16); }
static int listener(char **v)
{
    HANDLE pipe = handle_in(v[3]), ready = handle_in(v[4]), came = handle_in(v[6]);
    int rounds = atoi(v[5]), i;
    for (i = 0; i < rounds; i++) {
        char text[64] = "", back[64], id[40], b[120]; DWORD got = 0, e, n; BOOL ok;
        if (i && !strcmp(v[2], "wait_slow")) Sleep(700);
        SetEvent(ready); e = connect_error(pipe); SetEvent(came); who(v[2], i, pipe);
        /* 父进程不等这边等上就连，先连上了（535）也对 */
        if (!strcmp(v[2], "wait_slow") && e == ERROR_PIPE_CONNECTED) e = 0;
        ok = ReadFile(pipe, text, sizeof text - 1, &got, NULL); n = ok ? 0 : GetLastError();
        snprintf(id, sizeof id, "%s_listen_%d", v[2], i); snprintf(b, sizeof b, "listen=%lu read=%lu %.*s", e, n, (int)got, text); line(id, b);
        snprintf(back, sizeof back, "back:%.*s", (int)got, text); WriteFile(pipe, back, (DWORD)strlen(back), &got, NULL);
        FlushFileBuffers(pipe); DisconnectNamedPipe(pipe);
    }
    return 0;
}
/* 按名字连 300 次，每次收五个字节、答两个就关。收不到的个数当退出码 */
static int many_client(char **v)
{
    int i, bad = 0;
    for (i = 0; i < 300; i++) {
        HANDLE h; DWORD got = 0, e; char t[8]; ULONGLONG from = GetTickCount64();
        while ((h = CreateFileA(v[6], GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL)) == INVALID_HANDLE_VALUE) {
            e = GetLastError();
            if ((e != ERROR_PIPE_BUSY && e != ERROR_FILE_NOT_FOUND) || GetTickCount64() - from > 5000) break;
            if (!WaitNamedPipeA(v[6], 20)) Sleep(1);
        }
        if (h == INVALID_HANDLE_VALUE || !ReadFile(h, t, 5, &got, NULL) || got != 5 || !WriteFile(h, "ok", 2, &got, NULL)) bad++;
        CloseHandle(h);
    }
    return bad;
}
static int later_listener(char **v)
{
    HANDLE pipe = handle_in(v[3]), ready = handle_in(v[4]); OVERLAPPED o = {0}; DWORD e, w, got; char id[40], b[120];
    o.hEvent = CreateEventA(NULL, TRUE, FALSE, NULL); SetLastError(0);
    e = ConnectNamedPipe(pipe, &o) ? 0 : GetLastError(); SetEvent(ready);
    w = WaitForSingleObject(o.hEvent, 5000); SetLastError(0);
    snprintf(b, sizeof b, "listen=%lu wait=%lu result=%d e%lu", e, w, w ? 0 : GetOverlappedResult(pipe, &o, &got, FALSE), GetLastError());
    snprintf(id, sizeof id, "%s_later", v[2]); line(id, b);
    WaitForSingleObject(handle_in(v[6]), 5000);
    return 0;
}

/* 同名的第二个实例在这个进程里：等一声，建，说一声；再等一声，断开、再等人来连 */
static int twin(char **v)
{
    char name[100]; HANDLE pipe, gate_ = handle_in(v[3]), ready = handle_in(v[4]);
    GetEnvironmentVariableA("HANDED_NAME", name, sizeof name); WaitForSingleObject(gate_, 20000);
    pipe = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, NULL); SetEvent(ready);
    WaitForSingleObject(gate_, 20000); DisconnectNamedPipe(pipe); connect_error(pipe); SetEvent(ready);
    WaitForSingleObject(gate_, 20000); return 0;
}
/* 第三个进程等空位 */
static int asker(char **v)
{
    char name[100]; GetEnvironmentVariableA("HANDED_NAME", name, sizeof name); SetEvent(handle_in(v[4])); waited(v[2], name, 8000); return 0;
}
/* 建管道的那个开着很多文件：交给下一个，等它真的等上了再退，或者马上退、它看到这边退了才等 */
static int crowded(char **v)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; char name[100], self[MAX_PATH], t[32]; int i; HANDLE pipe, me = NULL;
    GetEnvironmentVariableA("HANDED_NAME", name, sizeof name); GetModuleFileNameA(NULL, self, sizeof self);
    pipe = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, &sa);
    for (i = 0; i < 200; i++) CreateFileA(self, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (!strcmp(v[2], "crowded_after")) DuplicateHandle(GetCurrentProcess(), GetCurrentProcess(), GetCurrentProcess(), &me, SYNCHRONIZE, TRUE, 0);
    snprintf(t, sizeof t, "%llx", (unsigned long long)(ULONG_PTR)me); SetEnvironmentVariableA("HANDED_BEFORE", t);
    start_with("orphan", pipe, handle_in(v[4]), 0, handle_in(v[3]), NULL);
    if (!me) { WaitForSingleObject(handle_in(v[4]), 20000); Sleep(150); }
    return 0;
}
static int orphan(char **v)
{
    char t[32] = ""; HANDLE before; GetEnvironmentVariableA("HANDED_BEFORE", t, sizeof t); before = handle_in(t);
    if (before) WaitForSingleObject(before, 20000);
    SetEvent(handle_in(v[4])); connect_error(handle_in(v[3])); SetEvent(handle_in(v[6])); return 0;
}

/* 子进程：一次次等、读、答、断开 */
static int child(int c, char **v)
{
    HANDLE pipe = (HANDLE)(ULONG_PTR)strtoull(v[3], NULL, 16), ready = (HANDLE)(ULONG_PTR)strtoull(v[4], NULL, 16);
    int rounds = atoi(v[5]), i;
    (void)c;
    if (!strncmp(v[2], "wait", 4)) return listener(v);
    if (!strncmp(v[2], "later", 5)) return later_listener(v);
    if (!strcmp(v[2], "many")) return many_client(v);
    if (!strcmp(v[2], "twin")) return twin(v);
    if (!strncmp(v[2], "asker", 5)) return asker(v);
    if (!strncmp(v[2], "crowded", 7)) return crowded(v);
    if (!strcmp(v[2], "orphan")) return orphan(v);
    if (!strcmp(v[2], "middle")) {
        /* 建好管道交给下一个，自己退 */
        SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
        pipe = CreateNamedPipeA(v[6], PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, &sa);
        start_with("wait_orphan", pipe, handle_in(v[4]), 2, handle_in(v[3]), NULL); return 0;
    }
    if (!strcmp(v[2], "both")) {
        /* 一条线程伺候头一个，这条线程同时建第二个：最多两个，建得了 */
        HANDLE t = CreateThread(NULL, 0, serve_once, pipe, 0, NULL), second = CreateNamedPipeA(v[6], PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, NULL);
        DWORD e = second == INVALID_HANDLE_VALUE ? GetLastError() : 0;
        WaitForSingleObject(t, 20000); return (int)e;
    }
    if (!strcmp(v[2], "quit")) { SetEvent(ready); WaitForSingleObject((HANDLE)(ULONG_PTR)strtoull(v[6], NULL, 16), 20000); return 0; }
    WaitForSingleObject(ready, 20000);
    if (!strncmp(v[2], "never", 5)) { who(v[2], 0, pipe); return 0; }
    for (i = 0; i < rounds; i++) {
        char text[64] = "", back[64], id[40]; DWORD got = 0, e = connect_error(pipe), n; BOOL ok;
        /* 头一回：父进程可能连上了（535）、也可能还没（0）；只记是不是这两个 */
        who(v[2], i, pipe);
        ok = ReadFile(pipe, text, sizeof text - 1, &got, NULL); n = ok ? 0 : GetLastError();
        snprintf(id, sizeof id, "%s_child_%d", v[2], i);
        { char b[120]; snprintf(b, sizeof b, "listen=%s read=%lu %.*s", e == 0 || e == 535 ? "fine" : "bad", n, (int)got, text); line(id, b); }
        snprintf(back, sizeof back, "back:%.*s", (int)got, text); WriteFile(pipe, back, (DWORD)strlen(back), &got, NULL);
        FlushFileBuffers(pipe);
        { char b[80]; BOOL d = DisconnectNamedPipe(pipe); snprintf(b, sizeof b, "disconnect=%d again=%d", d, DisconnectNamedPipe(pipe)); snprintf(id, sizeof id, "%s_child_%d_cut", v[2], i); line(id, b); }
    }
    return 0;
}

static const char *pipe_name;
static HANDLE start(const char *kind, HANDLE pipe, HANDLE ready, int rounds, HANDLE quit) { return start_with(kind, pipe, ready, rounds, quit, pipe_name); }

/* 连上去、写一句、读回答 */
static void talk(const char *id, const char *name, const char *text)
{
    HANDLE h; char back[64] = "", b[200]; DWORD got = 0, e, n; int tries;
    for (tries = 0;; tries++) {
        h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); e = h == INVALID_HANDLE_VALUE ? GetLastError() : 0;
        if (e != ERROR_PIPE_BUSY || tries == 400) break;
        Sleep(10);
    }
    if (e) { word(id, "open", e); return; }
    WriteFile(h, text, (DWORD)strlen(text), &got, NULL); got = 0;
    n = ReadFile(h, back, sizeof back - 1, &got, NULL) ? 0 : GetLastError();
    snprintf(b, sizeof b, "open=0 read=%lu %.*s", n, (int)got, back); line(id, b); CloseHandle(h);
}

int main(int c, char **v)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; char name[100]; HANDLE pipe, child_, quit; DWORD n;
    if (c > 5 && !strcmp(v[1], "child")) return child(c, v);
    { char me[16]; snprintf(me, sizeof me, "%lu", GetCurrentProcessId()); SetEnvironmentVariableA("HANDED_MAIN", me); }
    snprintf(name, sizeof name, "\\\\.\\pipe\\handed-%lu", GetCurrentProcessId());
    gate = CreateEventA(&sa, TRUE, FALSE, NULL); quit = CreateEventA(&sa, TRUE, FALSE, NULL);
#define MAKE() CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, &sa)
    /* 子进程还没开始用，父进程就关掉自己的、连上去；以后每次断开再等都连得上 */
    pipe = MAKE(); word("make", "error", pipe == INVALID_HANDLE_VALUE ? GetLastError() : 0);
    child_ = start("serve", pipe, gate, 3, quit); CloseHandle(pipe);
    SetEvent(gate);
    talk("serve_first", name, "one"); talk("serve_second", name, "two"); talk("serve_third", name, "three");
    WaitForSingleObject(child_, 20000); CloseHandle(child_);
    SetLastError(0); n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); word("after_child", "wait", n); talk("after_child_open", name, "x");
    /* 子进程一下也不碰，父进程关了以后：名字还在，连得上；子进程退了就没了 */
    ResetEvent(gate); snprintf(name, sizeof name, "\\\\.\\pipe\\handed2-%lu", GetCurrentProcessId());
    pipe = MAKE(); child_ = start("quit", pipe, gate, 0, quit); WaitForSingleObject(gate, 20000); CloseHandle(pipe);
    n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); word("idle_wait", "wait", n);
    { HANDLE second = MAKE(); HANDLE third; word("idle_second", "error", second == INVALID_HANDLE_VALUE ? GetLastError() : 0); third = MAKE(); word("idle_third", "error", third == INVALID_HANDLE_VALUE ? GetLastError() : 0); if (third != INVALID_HANDLE_VALUE) CloseHandle(third); CloseHandle(second); }
    { HANDLE h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); word("idle_open", "error", h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
      n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); word("idle_wait_busy", "wait", n);
      SetEvent(quit); WaitForSingleObject(child_, 20000);
      if (h != INVALID_HANDLE_VALUE) { char b[8]; DWORD got; n = ReadFile(h, b, 1, &got, NULL) ? 0 : GetLastError(); word("idle_read_after", "error", n); CloseHandle(h); } }
    n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); word("idle_gone", "wait", n);
    /* 从来没有人连过，子进程就退了：也没了 */
    ResetEvent(gate); ResetEvent(quit); snprintf(name, sizeof name, "\\\\.\\pipe\\handed2-%lu-b", GetCurrentProcessId());
    pipe = MAKE(); child_ = start("quit", pipe, gate, 0, quit); WaitForSingleObject(gate, 20000); CloseHandle(pipe);
    n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); word("untouched_wait", "wait", n);
    SetEvent(quit); WaitForSingleObject(child_, 20000); CloseHandle(child_);
    n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); word("untouched_gone", "wait", n);
    {   /* 一边断开、一边建第二个，来 30 回，记几回建不了 */
        int i; DWORD bad = 0, code, got; char back[8];
        for (i = 0; i < 30; i++) {
            HANDLE h; snprintf(name, sizeof name, "\\\\.\\pipe\\handed3-%lu-%d", GetCurrentProcessId(), i); pipe_name = name;
            pipe = MAKE(); child_ = start("both", pipe, NULL, 0, NULL); CloseHandle(pipe);
            h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE) { bad += 100; TerminateProcess(child_, 0); }
            else { WriteFile(h, "hi", 2, &got, NULL); ReadFile(h, back, sizeof back, &got, NULL); }
            WaitForSingleObject(child_, 20000); GetExitCodeProcess(child_, &code); CloseHandle(child_); bad += code != 0;
            if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
        }
        word("second_while_moving", "bad", bad);
        pipe_name = NULL;
    }
    {   /* 还没人连，子进程就等：真的等着，有人连上才回来；断开了再等也是。父进程留着自己那份、关了、建管道的整个退了 */
        static const char *kinds[] = {"wait_keep", "wait_left", "wait_orphan"};
        int i, k; HANDLE came = CreateEventA(&sa, FALSE, FALSE, NULL), at = CreateEventA(&sa, FALSE, FALSE, NULL);
        for (i = 0; i < 3; i++) {
            char id[60]; snprintf(name, sizeof name, "\\\\.\\pipe\\handed4-%lu-%d", GetCurrentProcessId(), i);
            if (i == 2) { child_ = start_with("middle", came, at, 0, NULL, name); WaitForSingleObject(child_, 20000); pipe = NULL; }
            else { pipe = MAKE(); child_ = start(kinds[i], pipe, at, 2, came); }
            if (i == 1) CloseHandle(pipe);
            for (k = 0; k < 2; k++) {
                DWORD w = WaitForSingleObject(at, 20000);
                n = WaitForSingleObject(came, 300);
                { char b[80]; snprintf(b, sizeof b, "ready=%lu came=%lu", w, n); snprintf(id, sizeof id, "%s_%d", kinds[i], k); line(id, b); }
                snprintf(id, sizeof id, "%s_talk_%d", kinds[i], k); talk(id, name, k ? "two" : "one");
                if (n) WaitForSingleObject(came, 5000);
            }
            if (i < 2) WaitForSingleObject(child_, 20000); else Sleep(300);
            n = WaitNamedPipeA(name, 10) ? 0 : GetLastError(); snprintf(id, sizeof id, "%s_gone", kinds[i]); word(id, "wait", n);
            if (i == 0) {
                /* 父进程留着的那一份：断开着；自己再等，照样连得上 */
                HANDLE h; DWORD got; char t[8]; n = ReadFile(pipe, t, 1, &got, NULL) ? 0 : GetLastError(); word("keep_read", "error", n); CloseHandle(pipe); (void)h;
            }
            CloseHandle(child_);
        }
    }
    {   /* 异步等的：子进程等；父进程先等着、子进程也等 */
        int i; HANDLE at = CreateEventA(&sa, FALSE, FALSE, NULL), over = CreateEventA(&sa, TRUE, FALSE, NULL);
        for (i = 0; i < 2; i++) {
            OVERLAPPED o = {0}; HANDLE h; DWORD e = 0, w = 0, got; BOOL ok = 0;
            snprintf(name, sizeof name, "\\\\.\\pipe\\handed5-%lu-%d", GetCurrentProcessId(), i);
            pipe = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, &sa);
            o.hEvent = CreateEventA(NULL, TRUE, FALSE, NULL); ResetEvent(over);
            if (i) { SetLastError(0); e = ConnectNamedPipe(pipe, &o) ? 0 : GetLastError(); }
            child_ = start(i ? "later_two" : "later_one", pipe, at, 0, over); WaitForSingleObject(at, 20000);
            h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); word(i ? "later_two_open" : "later_one_open", "error", h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
            if (i) { char b[80]; w = WaitForSingleObject(o.hEvent, 3000); if (!w) ok = GetOverlappedResult(pipe, &o, &got, FALSE); snprintf(b, sizeof b, "listen=%lu wait=%lu result=%d", e, w, ok); line("later_two_parent", b); }
            SetLastError(0); { OVERLAPPED again = {0}; again.hEvent = o.hEvent; e = ConnectNamedPipe(pipe, &again) ? 0 : GetLastError(); word(i ? "later_two_again" : "later_one_again", "error", e); }
            Sleep(200); SetEvent(over); WaitForSingleObject(child_, 20000); CloseHandle(child_); CloseHandle(pipe); CloseHandle(h);
        }
    }
    {   /* 三个别的进程各连 300 次，一次也不许断：一个用完关掉以前先建好下一个 */
        HANDLE next, clients[3]; int i, bad = 0; DWORD n; char t[8], b[80];
        snprintf(name, sizeof name, "\\\\.\\pipe\\handed6-%lu", GetCurrentProcessId());
        pipe = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX, 0, PIPE_UNLIMITED_INSTANCES, 512, 512, 0, NULL);
        for (i = 0; i < 3; i++) clients[i] = start_with("many", NULL, NULL, 0, NULL, name);
        for (i = 0; i < 900; i++, pipe = next) {
            DWORD e = connect_error(pipe);
            next = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX, 0, PIPE_UNLIMITED_INSTANCES, 512, 512, 0, NULL);
            if ((e && e != ERROR_PIPE_CONNECTED) || !WriteFile(pipe, "hello", 5, &n, NULL) || !ReadFile(pipe, t, 2, &n, NULL)) bad++;
            CloseHandle(pipe);
        }
        n = 0;
        for (i = 0; i < 3; i++) { DWORD code = 1000; WaitForSingleObject(clients[i], 20000); GetExitCodeProcess(clients[i], &code); n += code; CloseHandle(clients[i]); }
        CloseHandle(pipe); snprintf(b, sizeof b, "bad=%d bad=%lu", bad, n); line("many", b);
    }
    {   /* 子进程从没等过连接就问连着的是谁：父进程留着自己那份、有人连上以前关了 */
        int i;
        for (i = 0; i < 2; i++) {
            HANDLE h; ResetEvent(gate); snprintf(name, sizeof name, "\\\\.\\pipe\\handed7-%lu-%d", GetCurrentProcessId(), i);
            pipe = MAKE(); child_ = start(i ? "never_left" : "never_keep", pipe, gate, 0, quit); if (i) CloseHandle(pipe);
            h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); SetEvent(gate);
            WaitForSingleObject(child_, 20000); CloseHandle(child_); CloseHandle(h); if (!i) CloseHandle(pipe);
        }
    }
    {   /* 父进程留着自己那份，子进程伺候，隔一会儿才再等：父进程用 WaitNamedPipe 等空位 */
        HANDLE at = CreateEventA(&sa, FALSE, FALSE, NULL), came = CreateEventA(&sa, FALSE, FALSE, NULL);
        snprintf(name, sizeof name, "\\\\.\\pipe\\handed8-%lu", GetCurrentProcessId());
        pipe = MAKE(); child_ = start("wait_slow", pipe, at, 3, came); WaitForSingleObject(at, 20000);
        waited("slow_first", name, 5000); talk("slow_talk_0", name, "one");
        waited("slow_later", name, 5000); WaitForSingleObject(at, 20000); waited("slow_now", name, 5000); talk("slow_talk_1", name, "two");
        waited("slow_default", name, NMPWAIT_USE_DEFAULT_WAIT); waited("slow_forever", name, NMPWAIT_WAIT_FOREVER); talk("slow_talk_2", name, "three");
        WaitForSingleObject(child_, 20000); CloseHandle(child_); waited("slow_gone", name, 100); CloseHandle(pipe); waited("slow_nobody", name, 100);
    }
    {   /* 两个进程各有一个实例，忙的那个在哪边都不挡着空的 */
        HANDLE go = CreateEventA(&sa, FALSE, FALSE, NULL), at = CreateEventA(&sa, FALSE, FALSE, NULL), on = CreateEventA(&sa, FALSE, FALSE, NULL), one, two, asks;
        snprintf(name, sizeof name, "\\\\.\\pipe\\handed9-%lu", GetCurrentProcessId()); SetEnvironmentVariableA("HANDED_NAME", name);
        pipe = MAKE(); one = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); child_ = start("twin", go, at, 0, quit);
        asks = start("asker_joined", NULL, on, 0, quit); WaitForSingleObject(on, 20000); Sleep(700); SetEvent(go); WaitForSingleObject(at, 20000);
        WaitForSingleObject(asks, 20000); CloseHandle(asks); waited("twin_free", name, 5000);
        asks = start("asker_free", NULL, on, 0, quit); WaitForSingleObject(asks, 20000); CloseHandle(asks);
        two = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); word("twin_open", "error", two == INVALID_HANDLE_VALUE ? GetLastError() : 0);
        waited("twin_busy", name, 100); ResetEvent(on); asks = start("asker_again", NULL, on, 0, quit); WaitForSingleObject(on, 20000); Sleep(700); SetEvent(go);
        WaitForSingleObject(asks, 20000); CloseHandle(asks); CloseHandle(two);
        two = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); WaitForSingleObject(at, 20000);
        SetEvent(go); WaitForSingleObject(child_, 20000); CloseHandle(child_); CloseHandle(two); CloseHandle(one); CloseHandle(pipe);
    }
    {   /* 建管道的开着两百个文件退出，各来 12 回：没有人连，一回也不许说连上了；连上去以后都等到了 */
        int k, i;
        for (k = 0; k < 2; k++) {
            HANDLE came[12]; char names[12][100], b[80]; int early = 0, open = 0, late = 0; HANDLE h;
            for (i = 0; i < 12; i++) {
                HANDLE at = CreateEventA(&sa, FALSE, FALSE, NULL); came[i] = CreateEventA(&sa, TRUE, FALSE, NULL);
                snprintf(names[i], sizeof names[i], "\\\\.\\pipe\\handed10-%lu-%d-%d", GetCurrentProcessId(), k, i); SetEnvironmentVariableA("HANDED_NAME", names[i]);
                child_ = start_with(k ? "crowded_after" : "crowded_before", came[i], at, 0, quit, NULL); WaitForSingleObject(child_, 20000); CloseHandle(child_);
                if (k) WaitForSingleObject(at, 20000);
                CloseHandle(at);
            }
            Sleep(500);
            for (i = 0; i < 12; i++) early += WaitForSingleObject(came[i], 0) == 0;
            for (i = 0; i < 12; i++) {
                h = CreateFileA(names[i], GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); open += h != INVALID_HANDLE_VALUE;
                late += WaitForSingleObject(came[i], 5000) != 0; CloseHandle(h);
            }
            snprintf(b, sizeof b, "early=%d open=%d late=%d", early, open, late); line(k ? "crowded_after" : "crowded_before", b);
        }
    }
    line("end", "1"); return 0;
}
