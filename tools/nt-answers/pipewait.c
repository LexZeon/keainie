/* SPDX-License-Identifier: MIT
 * 管道上几条线程碰在一起：一条等着，另一条来撤、来断开、来看一眼；说好不等的碰上大块的；建管道时没说等多久的。
 * 每道题都有上限，等不到的答 stuck，不会卡住。一行一个答案：Wait/<题>\t<答案>。用 tools/nt-answers/one.sh 跑。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define P(x) printf("Wait/" x "\t"
#define OVL FILE_FLAG_OVERLAPPED
#define BOTH (GENERIC_READ | GENERIC_WRITE)
#define MESSAGES (PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE)
static wchar_t name[100];
static int number;
static HANDLE S, C;
static const wchar_t *fresh(void)
{
    swprintf(name, 100, L"\\\\.\\pipe\\keainie-wait-%lu-%d", GetCurrentProcessId(), ++number);
    return name;
}
static void pair_of(DWORD open, DWORD mode, DWORD quota, DWORD client)
{
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX | open, mode, 4, quota, quota, 0, NULL);
    C = CreateFileW(name, BOTH, 0, NULL, OPEN_EXISTING, client, NULL);
}
static void both(void) { CloseHandle(S); CloseHandle(C); }

/* 另一条线程上做的一件事 */
typedef struct { int what; HANDLE h, t; volatile DWORD ok, e, n; OVERLAPPED o; char data[16]; } Job;
static DWORD WINAPI job(void *p)
{
    Job *j = p;
    DWORD n = 0;
    SetLastError(0);
    switch (j->what) {
    case 'r': j->ok = ReadFile(j->h, j->data, 5, &n, NULL); break;
    case 'f': j->ok = FlushFileBuffers(j->h); break;
    case 'c': j->ok = ConnectNamedPipe(j->h, NULL); break;
    case 'd': j->ok = DisconnectNamedPipe(j->h); break;
    case 'p': j->ok = PeekNamedPipe(j->h, NULL, 0, NULL, &n, NULL); break;
    case 'i': j->ok = CancelIo(j->h); break;
    case 'x': j->ok = CancelIoEx(j->h, NULL); break;
    case 'o': j->ok = CancelIoEx(j->h, &j->o); break;
    case 'h': j->ok = WriteFile(j->h, calloc(1, 300000), 300000, &n, NULL); break;
    }
    j->e = GetLastError();
    j->n = n;
    return 0;
}
/* 起一条线程做 what，给它 150 毫秒走到等的地方 */
static Job *go(int what, HANDLE h)
{
    Job *j = calloc(1, sizeof *j);
    j->what = what;
    j->h = h;
    j->t = CreateThread(NULL, 0, job, j, 0, NULL);
    WaitForSingleObject(j->t, 150);
    return j;
}
/* 做完没有：做完了答结果，ms 毫秒还没有的答 stuck（那条线程就留着） */
static const char *done(Job *j, DWORD ms)
{
    static char out[8][80];
    static int at;
    char *o = out[at = (at + 1) & 7];
    if (WaitForSingleObject(j->t, ms)) sprintf(o, "stuck");
    else if (j->what == 'r') sprintf(o, "%lu e%lu n%lu", j->ok, j->e, j->n);
    else sprintf(o, "%lu e%lu", j->ok, j->e);
    return o;
}
static const char *still(Job *j) { return WaitForSingleObject(j->t, 0) ? "waiting" : "over"; }

/* 等着的读，别的线程来撤 */
static void cancels(void)
{
    static const struct { int what; const char *name; } ways[] = {{'i', "cancel_io_other"}, {'o', "cancel_ex_other"}, {'x', "cancel_ex_all"}, {'p', "peek_other"}};
    HANDLE r, w;
    DWORD n;
    size_t i;
    for (i = 0; i < sizeof ways / sizeof ways[0]; i++) {
        Job *a, *b;
        CreatePipe(&r, &w, NULL, 0);
        a = go('r', r);
        b = go(ways[i].what, r);
        printf("Wait/%s\t%s / %s\n", ways[i].name, done(b, 2000), ways[i].what == 'x' ? done(a, 2000) : still(a));
        WriteFile(w, "hello", 5, &n, NULL);
        printf("Wait/%s_after\t%s / %s\n", ways[i].name, done(a, 2000), done(b, 2000));
    }
}

/* 等对面读完的（FlushFileBuffers），别的线程来断开、来撤 */
static void flushes(void)
{
    DWORD n, k;
    Job *a, *b;
    for (k = 0; k < 2; k++) {
        pair_of(k ? 0 : OVL, 0, 4096, 0);
        a = go('w', S);
        WriteFile(S, "ab", 2, &n, k ? NULL : &a->o);
        a = go('f', S);
        b = go('d', S);
        printf("Wait/flush_disconnect%s\t%s / %s\n", k ? "_sync" : "", done(b, 2000), done(a, 2000));
        CloseHandle(C);
        printf("Wait/flush_disconnect%s_after\t%s / %s\n", k ? "_sync" : "", done(b, 2000), done(a, 2000));
    }
    pair_of(OVL, 0, 4096, 0);
    WriteFile(C, "ab", 2, &n, NULL);
    a = go('f', C);
    b = go('d', S);
    P("flush_client_disconnect") "%s / %s\n", done(b, 2000), done(a, 2000));
    pair_of(OVL, 0, 4096, OVL);
    a = go('w', S);
    WriteFile(S, "ab", 2, &n, &a->o);
    a = go('f', S);
    b = go('x', S);
    P("flush_cancel_ex") "%s / %s\n", done(b, 2000), done(a, 1000));
    SetLastError(0);
    k = CancelSynchronousIo(a->t);
    P("flush_cancel_sync") "%lu e%lu / %s\n", k, k ? 0 : GetLastError(), done(a, 1000));
    CloseHandle(C);
    P("flush_closed") "%s\n", done(a, 2000));
}

/* 同步等人来连的，别的线程来撤 */
static void connects(void)
{
    static const struct { int what; const char *name; } ways[] = {{'i', "connect_cancel_io"}, {'o', "connect_cancel_other"}, {'x', "connect_cancel_ex"}};
    size_t i;
    DWORD k;
    for (i = 0; i < 4; i++) {
        Job *a, *b;
        S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, 0, 4, 0, 0, 0, NULL);
        a = go('c', S);
        if (i == 3) {
            SetLastError(0);
            k = CancelSynchronousIo(a->t);
            P("connect_cancel_sync") "%lu e%lu / %s\n", k, k ? 0 : GetLastError(), done(a, 2000));
        } else {
            b = go(ways[i].what, S);
            printf("Wait/%s\t%s / %s\n", ways[i].name, done(b, 2000), ways[i].what == 'x' ? done(a, 2000) : still(a));
        }
        C = CreateFileW(name, BOTH, 0, NULL, OPEN_EXISTING, 0, NULL);
        printf("Wait/%s_after\t%s\n", i == 3 ? "connect_cancel_sync" : ways[i].name, done(a, 2000));
    }
    /* 撤过的，再等照样等得到 */
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, 0, 4, 0, 0, 0, NULL);
    {
        Job *a = go('c', S), *b;
        b = go('x', S);
        done(b, 2000);
        done(a, 2000);
        a = go('c', S);
        C = CreateFileW(name, BOTH, 0, NULL, OPEN_EXISTING, 0, NULL);
        P("connect_again") "%s\n", done(a, 2000));
        both();
    }
    {
        /* 一个实例上等两次 */
        OVERLAPPED one = {0}, two = {0};
        DWORD a, b, n;
        one.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        two.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX | OVL, 0, 4, 0, 0, 0, NULL);
        a = ConnectNamedPipe(S, &one) ? 0 : GetLastError();
        b = ConnectNamedPipe(S, &two) ? 0 : GetLastError();
        C = CreateFileW(name, BOTH, 0, NULL, OPEN_EXISTING, 0, NULL);
        a = a * 10000 + WaitForSingleObject(one.hEvent, 1000);
        b = b * 10000 + WaitForSingleObject(two.hEvent, 1000);
        P("connect_twice") "%lu %lu", a, b);
        printf(" / %d %d\n", GetOverlappedResult(S, &one, &n, FALSE), GetOverlappedResult(S, &two, &n, FALSE));
        both();
    }
}

/* 等、写、等对面读完、断开，一轮轮来；客户端在同一个进程里一直读 */
static volatile LONG rounds;
static HANDLE loop_pipe;
static wchar_t loop_name[100];
static DWORD WINAPI serve(void *p)
{
    int i;
    DWORD n;
    for (i = 0; i < (int)(ULONG_PTR)p; i++) {
        ConnectNamedPipe(loop_pipe, NULL);
        WriteFile(loop_pipe, "hello", 5, &n, NULL);
        FlushFileBuffers(loop_pipe);
        DisconnectNamedPipe(loop_pipe);
        InterlockedIncrement(&rounds);
    }
    return 0;
}
static volatile LONG by_error[3], odd, bytes;
static volatile LONG client_stop;
static DWORD WINAPI client(void *p)
{
    (void)p;
    while (!client_stop) {
        char data[8];
        DWORD n, e;
        HANDLE h = CreateFileW(loop_name, BOTH, 0, NULL, OPEN_EXISTING, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) { WaitNamedPipeW(loop_name, 20); continue; }
        while (ReadFile(h, data, sizeof data, &n, NULL)) InterlockedExchangeAdd(&bytes, n);
        e = GetLastError();
        InterlockedIncrement(e == 233 ? &by_error[0] : e == 109 ? &by_error[1] : &odd);
        CloseHandle(h);
    }
    return 0;
}
static void loops(void)
{
    enum { ROUNDS = 1500 };
    HANDLE t[2];
    DWORD w;
    fresh();
    wcscpy(loop_name, name);
    loop_pipe = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, 0, 1, 512, 512, 0, NULL);
    t[0] = CreateThread(NULL, 0, serve, (void *)ROUNDS, 0, NULL);
    t[1] = CreateThread(NULL, 0, client, NULL, 0, NULL);
    w = WaitForSingleObject(t[0], 20000);
    client_stop = 1;
    if (w) { P("loop") "stuck at %ld\n", rounds); return; }
    CloseHandle(loop_pipe);
    w = WaitForSingleObject(t[1], 3000);
    P("loop") "%s bytes=%d odd=%ld\n", w ? "client stuck" : "done", bytes == ROUNDS * 5, odd);
}

/* 说好不等的，一条条地读很大的消息 */
static DWORD message_size;
static HANDLE writer_end;
static DWORD WINAPI big_writer(void *p)
{
    char *data = malloc(message_size);
    int i;
    DWORD n;
    memset(data, 'm', message_size);
    for (i = 0; i < (int)(ULONG_PTR)p; i++) if (!WriteFile(writer_end, data, message_size, &n, NULL)) break;
    return 0;
}
static void big_messages(const char *id, DWORD size, DWORD quota)
{
    enum { COUNT = 60 };
    char *data = malloc(2 * size);
    DWORD whole = 0, cut = 0, bad = 0, e = 0, n, start = GetTickCount();
    pair_of(0, MESSAGES | PIPE_NOWAIT, quota, 0);
    message_size = size;
    writer_end = C;
    CreateThread(NULL, 0, big_writer, (void *)COUNT, 0, NULL);
    while (whole + cut < COUNT && !bad && GetTickCount() - start < 10000) {
        if (ReadFile(S, data, 2 * size, &n, NULL)) { if (n == size) whole++; else cut++; }
        else if ((e = GetLastError()) != ERROR_NO_DATA) bad++;
    }
    printf("Wait/%s\twhole=%lu cut=%lu bad=%lu\n", id, whole, cut, bad);
    if (whole == COUNT) both();
}

/* 说好不等的写：地方不够 */
static DWORD put(HANDLE h, const void *data, DWORD length)
{
    DWORD n = 0xdead;
    SetLastError(0);
    return WriteFile(h, data, length, &n, NULL) ? n : 100000 + GetLastError();
}
static void nowait_writes(void)
{
    static char big[300000];
    DWORD a, b, c, d, n, wait = PIPE_NOWAIT, all = 0;
    int i;
    pair_of(0, 0, 4096, 0);
    SetNamedPipeHandleState(C, &wait, NULL, NULL);
    a = put(C, big, 4000);
    b = put(C, big, 200);
    c = put(C, big, 96);
    d = put(C, big, 1);
    P("nowait_room") "%lu %lu %lu %lu\n", a, b, c, d);
    ReadFile(S, big, 1000, &n, NULL);
    a = put(C, big, 1001);
    b = put(C, big, 1000);
    P("nowait_room_again") "%lu %lu\n", a, b);
    both();
    /* 对面有人在等着读 */
    pair_of(OVL, 0, 4096, 0);
    SetNamedPipeHandleState(C, &wait, NULL, NULL);
    {
        OVERLAPPED o = {0};
        o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        ReadFile(S, big, 1000, NULL, &o);
        a = put(C, big, 6000);
        b = WaitForSingleObject(o.hEvent, 200);
        P("nowait_reader") "%lu %lu\n", a, b);
    }
    both();
    /* 比配额大得多的一次，回得来吗；一直往里写到写不下，一共进去多少（只记回没回来） */
    pair_of(0, 0, 4096, 0);
    SetNamedPipeHandleState(C, &wait, NULL, NULL);
    P("nowait_huge") "%s\n", strcmp(done(go('h', C), 1000), "stuck") ? "back" : "stuck");
    /* 一块块地写到写不下，读出来的一个不多一个不少 */
    pair_of(0, 0, 4096, 0);
    SetNamedPipeHandleState(C, &wait, NULL, NULL);
    for (i = 0, n = 0; i < 100000 && (a = put(C, big, 1000)) && a <= 1000; i++) n += a;
    CloseHandle(C);
    while (ReadFile(S, big, sizeof big, &a, NULL)) all += a;
    P("nowait_until_full") "%s\n", all == n ? "same" : "differ");
    CloseHandle(S);
    /* 一条条的：比配额大的一条 */
    pair_of(0, MESSAGES, 4096, 0);
    SetNamedPipeHandleState(C, &wait, NULL, NULL);
    a = put(C, big, 100);
    b = put(C, big, 5000);
    P("nowait_message") "%lu %lu\n", a, b);
    both();
}

/* 一条线程一条条地读，另一条一直看还有多少 */
static HANDLE peeked;
static volatile LONG reading;
static DWORD WINAPI small_writer(void *p)
{
    char data[100];
    DWORD n;
    memset(data, 'x', sizeof data);
    (void)p;
    while (reading) if (!WriteFile(writer_end, data, sizeof data, &n, NULL)) break;
    return 0;
}
static DWORD WINAPI reader(void *p)
{
    char data[200];
    OVERLAPPED o = {0};
    DWORD n;
    (void)p;
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    while (reading) {
        ReadFile(peeked, data, sizeof data, NULL, &o);
        if (!GetOverlappedResult(peeked, &o, &n, TRUE)) break;
    }
    return 0;
}
static void peeks(void)
{
    DWORD all, left, start = GetTickCount(), odd_ones = 0, seen = 0;
    HANDLE t;
    pair_of(OVL, MESSAGES, 4096, 0);
    reading = 1;
    peeked = S;
    writer_end = C;
    CreateThread(NULL, 0, small_writer, NULL, 0, NULL);
    t = CreateThread(NULL, 0, reader, NULL, 0, NULL);
    while (GetTickCount() - start < 1500) {
        if (!PeekNamedPipe(S, NULL, 0, NULL, &all, &left)) { odd_ones++; continue; }
        seen++;
        if (all % 100 || left % 100 || left > 100 || all > 10000000) odd_ones++;
    }
    P("peek_while_reading") "%d odd=%lu\n", seen > 100, odd_ones);
    reading = 0;
    CloseHandle(C);
    WaitForSingleObject(t, 2000);
}

/* 建管道时说的默认等多久：0 是文档「CreateNamedPipe」说的 50 毫秒 */
static const char *default_wait(DWORD first, DWORD second)
{
    static char out[8][40];
    static int at;
    char *o = out[at = (at + 1) & 7];
    HANDLE a = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, 0, 4, 0, 0, first, NULL), b = NULL, c, d = NULL;
    DWORD tick, e;
    c = CreateFileW(name, BOTH, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (second != ~0u) {
        b = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, 0, 4, 0, 0, second, NULL);
        d = CreateFileW(name, BOTH, 0, NULL, OPEN_EXISTING, 0, NULL);
    }
    tick = GetTickCount();
    SetLastError(0);
    e = WaitNamedPipeW(name, NMPWAIT_USE_DEFAULT_WAIT) ? 0 : GetLastError();
    tick = GetTickCount() - tick;
    sprintf(o, "e%lu %s", e, tick < 30 ? "at once" : tick < 150 ? "about 50" : tick < 350 ? "about 250" : "long");
    CloseHandle(a);
    if (b) CloseHandle(b);
    CloseHandle(c);
    if (d) CloseHandle(d);
    return o;
}

static void defaults(void)
{
    P("default_0") "%s\n", default_wait(0, ~0u));
    P("default_1") "%s\n", default_wait(1, ~0u));
    P("default_250") "%s\n", default_wait(250, ~0u));
    P("default_250_0") "%s\n", default_wait(250, 0));
    P("default_0_250") "%s\n", default_wait(0, 250));
}
static void bigs(void)
{
    big_messages("big_200000", 200000, 4096);
    big_messages("big_1000000", 1000000, 4096);
    big_messages("big_roomy", 200000, 1000000);
}

/* 不带参数全跑；带一个名字只跑那一组 */
int main(int c, char **v)
{
    static const struct { const char *name; void (*run)(void); } groups[] = {
        {"defaults", defaults}, {"cancels", cancels}, {"flushes", flushes}, {"connects", connects},
        {"nowait", nowait_writes}, {"bigs", bigs}, {"peeks", peeks}, {"loops", loops}};
    size_t i;
    setvbuf(stdout, NULL, _IONBF, 0);
    for (i = 0; i < sizeof groups / sizeof groups[0]; i++) if (c < 2 || !strcmp(v[1], groups[i].name)) groups[i].run();
    P("end") "1\n");
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
