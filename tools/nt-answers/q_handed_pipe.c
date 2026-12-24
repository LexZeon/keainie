/* SPDX-License-Identifier: MIT
 * 建实例的那一端继承给子进程、父进程关掉自己那份以后（文档「CreateNamedPipe」「Handle Inheritance」：实例跟着指它的句柄走，最后一个关了才没）：
 * 名字还在不在、父进程按名字连不连得上、子进程等连接、断开、再等答什么、子进程退了以后名字还在不在、
 * 子进程一边断开头一个一边建第二个行不行。
 * 崩溃报告程序都这样起：父进程建好管道交给它，关掉自己的，再连回去。
 * 单独编、单独跑：x86_64-w64-mingw32-gcc -O1 -o q_handed_pipe.exe q_handed_pipe.c；答案在 handed_pipe/windows-2025.tsv */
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

/* 子进程：一次次等、读、答、断开 */
static int child(int c, char **v)
{
    HANDLE pipe = (HANDLE)(ULONG_PTR)strtoull(v[3], NULL, 16), ready = (HANDLE)(ULONG_PTR)strtoull(v[4], NULL, 16);
    int rounds = atoi(v[5]), i;
    (void)c;
    if (!strcmp(v[2], "both")) {
        /* 一条线程伺候头一个，这条线程同时建第二个：最多两个，建得了 */
        HANDLE t = CreateThread(NULL, 0, serve_once, pipe, 0, NULL), second = CreateNamedPipeA(v[6], PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 2, 512, 512, 0, NULL);
        DWORD e = second == INVALID_HANDLE_VALUE ? GetLastError() : 0;
        WaitForSingleObject(t, 20000); return (int)e;
    }
    if (!strcmp(v[2], "quit")) { SetEvent(ready); WaitForSingleObject((HANDLE)(ULONG_PTR)strtoull(v[6], NULL, 16), 20000); return 0; }
    WaitForSingleObject(ready, 20000);
    for (i = 0; i < rounds; i++) {
        char text[64] = "", back[64], id[40]; DWORD got = 0, e = connect_error(pipe), n; BOOL ok;
        /* 头一回：父进程可能连上了（535）、也可能还没（0）；只记是不是这两个 */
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
static HANDLE start(const char *kind, HANDLE pipe, HANDLE ready, int rounds, HANDLE quit)
{
    char self[MAX_PATH], line_[600]; STARTUPINFOA s = {sizeof s}; PROCESS_INFORMATION p = {0};
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line_, sizeof line_, "\"%s\" child %s %llx %llx %d %llx", self, kind, (unsigned long long)(ULONG_PTR)pipe, (unsigned long long)(ULONG_PTR)ready, rounds, (unsigned long long)(ULONG_PTR)quit);
    if (pipe_name) snprintf(line_, sizeof line_, "\"%s\" child %s %llx 0 0 %s", self, kind, (unsigned long long)(ULONG_PTR)pipe, pipe_name);
    if (!CreateProcessA(NULL, line_, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { word("start", "error", GetLastError()); return NULL; }
    CloseHandle(p.hThread); return p.hProcess;
}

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
    }
    line("end", "1"); return 0;
}
