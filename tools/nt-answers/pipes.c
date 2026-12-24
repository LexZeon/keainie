/* SPDX-License-Identifier: MIT
 * 命名管道，像真程序那样用（多进程、JS 引擎的子进程、异步框架都走这一套）：管道的样子（第 23、24 类）、一条一条的消息、
 * 异步的读写和先后、撤掉、关掉、等人来连、写满了要等、收发一起的、跨进程按名字连。
 * 一行一个答案：Pipes/<题>\t<答案>。编：x86_64-w64-mingw32-gcc -O1 -static pipes.c -o pipes.exe */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef LONG NTSTATUS;
typedef struct { union { NTSTATUS Status; void *p; } u; ULONG_PTR Information; } IOSB;
static NTSTATUS (NTAPI *QueryFile)(HANDLE, IOSB *, void *, ULONG, int);
static NTSTATUS (NTAPI *SetFile)(HANDLE, IOSB *, void *, ULONG, int);
static NTSTATUS (NTAPI *ReadF)(HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, LARGE_INTEGER *, ULONG *);
static NTSTATUS (NTAPI *WriteF)(HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, LARGE_INTEGER *, ULONG *);

static wchar_t name[100];
static int number;
static const wchar_t *fresh(void)
{
    swprintf(name, 100, L"\\\\.\\pipe\\keainie-%lu-%d", GetCurrentProcessId(), ++number);
    return name;
}
#define P(x) printf("Pipes/" x "\t"
#define OVL FILE_FLAG_OVERLAPPED
#define MSG (PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE)
static HANDLE S, C;

/* 建一对连着的：open 是建的那端的方式，mode 是管道的种类，quota 两边的配额，client 是打开的那端的标志 */
static void pair_of(DWORD open, DWORD mode, DWORD out, DWORD in, DWORD client)
{
    S = CreateNamedPipeW(fresh(), open, mode, 4, out, in, 0, NULL);
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, client, NULL);
}
static void both(void)
{
    CloseHandle(S);
    CloseHandle(C);
}
static DWORD put(HANDLE h, const void *data, DWORD length)
{
    DWORD n = 0xdead;
    SetLastError(0);
    return WriteFile(h, data, length, &n, NULL) ? n : 100000 + GetLastError();
}
/* 同步读：答 成没成 错误 几个 内容 */
static const char *get(HANDLE h, DWORD length)
{
    static char out[8][300];
    static int at;
    char *o = out[at = (at + 1) & 7], data[200];
    DWORD n = 0xdead, e, ok;
    memset(data, 0, sizeof data);
    SetLastError(0);
    ok = ReadFile(h, data, length, &n, NULL);
    e = GetLastError();
    sprintf(o, "%lu e%lu n%lu %s", ok, e, n, data);
    return o;
}
static const char *peek(HANDLE h)
{
    static char out[8][200];
    static int at;
    char *o = out[at = (at + 1) & 7], data[100];
    DWORD got = 0xdead, all = 0xdead, left = 0xdead, ok, e;
    memset(data, 0, sizeof data);
    SetLastError(0);
    ok = PeekNamedPipe(h, data, 4, &got, &all, &left);
    e = GetLastError();
    sprintf(o, "%lu e%lu got=%lu all=%lu left=%lu %s", ok, e, got, all, left, data);
    return o;
}
typedef struct { OVERLAPPED o; char data[70000]; DWORD ok, e, n; } Io;
static Io *make(void)
{
    Io *io = calloc(1, sizeof *io);
    io->o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    return io;
}
static const char *start(Io *io)
{
    static char out[8][100];
    static int at;
    char *o = out[at = (at + 1) & 7];
    sprintf(o, "%lu e%lu st=%lx set=%d", io->ok, io->e, (DWORD)io->o.Internal, WaitForSingleObject(io->o.hEvent, 0) == 0);
    return o;
}
static Io *aread(HANDLE h, DWORD length)
{
    Io *io = make();
    SetLastError(0);
    io->ok = ReadFile(h, io->data, length, NULL, &io->o);
    io->e = GetLastError();
    return io;
}
static Io *awrite(HANDLE h, const char *data, DWORD length)
{
    Io *io = make();
    if (data) memcpy(io->data, data, length); else memset(io->data, 'z', length);
    SetLastError(0);
    io->ok = WriteFile(h, io->data, length, NULL, &io->o);
    io->e = GetLastError();
    return io;
}
/* 看做完没有，做完了答结果；等最多 ms */
static const char *result(HANDLE h, Io *io, DWORD ms)
{
    static char out[8][400];
    static int at;
    char *o = out[at = (at + 1) & 7];
    DWORD n = 0xdead, ok, e, w = WaitForSingleObject(io->o.hEvent, ms);
    if (w) { sprintf(o, "waiting"); return o; }
    SetLastError(0);
    ok = GetOverlappedResult(h, &io->o, &n, FALSE);
    e = GetLastError();
    sprintf(o, "%lu e%lu n%lu st=%lx %.20s", ok, e, n, (DWORD)io->o.Internal, n < 70000 && n ? io->data : "");
    return o;
}
static const char *shape(HANDLE h)
{
    static char out[8][400];
    static int at;
    char *o = out[at = (at + 1) & 7];
    DWORD a[2] = {99, 99}, b[10];
    IOSB i = {{0}, 0x77}, j = {{0}, 0x77};
    NTSTATUS s, t;
    memset(b, 0x55, sizeof b);
    s = QueryFile(h, &i, a, sizeof a, 23);
    t = QueryFile(h, &j, b, sizeof b, 24);
    sprintf(o, "23:%lx i%lu %lu,%lu 24:%lx i%lu type=%lu way=%lu most=%lu now=%lu in=%lu can=%lu out=%lu room=%lu state=%lu end=%lu",
        s, (DWORD)i.Information, a[0], a[1], t, (DWORD)j.Information, b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]);
    return o;
}
static const char *state(HANDLE h)
{
    static char out[8][200];
    static int at;
    char *o = out[at = (at + 1) & 7];
    DWORD m = 0xdead, n = 0xdead, ok, e, f = 0xdead, a = 0xdead, b = 0xdead, c = 0xdead, ok2, e2;
    SetLastError(0);
    ok = GetNamedPipeHandleStateW(h, &m, &n, NULL, NULL, NULL, 0);
    e = GetLastError();
    SetLastError(0);
    ok2 = GetNamedPipeInfo(h, &f, &a, &b, &c);
    e2 = GetLastError();
    sprintf(o, "%lu e%lu %lx %lu | %lu e%lu %lx %lu %lu %lu", ok, e, m, n, ok2, e2, f, a, b, c);
    return o;
}
static int set(HANDLE h, DWORD mode)
{
    SetLastError(0);
    return SetNamedPipeHandleState(h, &mode, NULL, NULL) ? 0 : (int)GetLastError();
}

static void shapes(void)
{
    HANDLE r, w;
    DWORD n;
    IOSB i;
    NTSTATUS s;
    CreatePipe(&r, &w, NULL, 0);
    P("anon_read") "%s\n", shape(r));
    P("anon_write") "%s\n", shape(w));
    P("anon_read_state") "%s\n", state(r));
    P("anon_write_state") "%s\n", state(w));
    put(w, "abc", 3);
    P("anon_read_3") "%s\n", shape(r));
    P("anon_write_3") "%s\n", shape(w));
    P("anon_set_message") "%d\n", set(r, PIPE_READMODE_MESSAGE));
    P("anon_set_nowait") "%d\n", set(r, PIPE_NOWAIT));
    P("anon_set_nowait_write") "%d\n", set(w, PIPE_NOWAIT));
    P("nowait_read") "%s\n", get(r, 10));
    P("nowait_read_empty") "%s\n", get(r, 10));
    P("nowait_state") "%s\n", state(r));
    P("anon_set_nowait_write_empty") "%d\n", set(w, PIPE_NOWAIT));
    if (set(w, PIPE_NOWAIT) == 0) {
        static char big[20000];
        DWORD k = put(w, big, sizeof big);
        P("nowait_write_big") "%lu\n", k);
        k = put(w, big, 100);
        P("nowait_write_full") "%lu\n", k);
        P("nowait_peek") "%s\n", peek(r));
    }
    CloseHandle(w);
    P("anon_read_closed") "%s\n", shape(r));
    CloseHandle(r);
    CreatePipe(&r, &w, NULL, 0);
    CloseHandle(r);
    P("anon_write_closed") "%s\n", shape(w));
    CloseHandle(w);
    CreatePipe(&r, &w, NULL, 0);
    CloseHandle(w);
    P("anon_read_closed_empty") "%s\n", shape(r));
    P("closed_empty_state") "%s\n", state(r));
    CloseHandle(r);

    pair_of(PIPE_ACCESS_DUPLEX, MSG, 512, 1024, 0);
    P("msg_server") "%s\n", shape(S));
    P("msg_client") "%s\n", shape(C));
    P("msg_server_state") "%s\n", state(S));
    P("msg_client_state") "%s\n", state(C));
    P("msg_client_set_message") "%d\n", set(C, PIPE_READMODE_MESSAGE));
    P("msg_client_state_2") "%s\n", state(C));
    P("msg_set_bad") "%d\n", set(C, 0x10));
    P("msg_set_type") "%d\n", set(C, PIPE_TYPE_MESSAGE));
    P("msg_client_state_3") "%s\n", state(C));
    n = 9;
    { DWORD v[2] = {2, 0}; s = SetFile(C, &i, v, 8, 23); P("set_23_bad") "%lx\n", s); }
    { DWORD v[2] = {0, 2}; s = SetFile(C, &i, v, 8, 23); P("set_23_bad_wait") "%lx\n", s); }
    { DWORD v[2] = {0, 0}; s = SetFile(C, &i, v, 4, 23); P("set_23_short") "%lx\n", s); }
    { DWORD v[2]; s = QueryFile(C, &i, v, 4, 23); P("get_23_short") "%lx\n", s); }
    { DWORD v[10]; s = QueryFile(C, &i, v, 36, 24); P("get_24_short") "%lx\n", s); }
    both();
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_INBOUND, PIPE_TYPE_MESSAGE, PIPE_UNLIMITED_INSTANCES, 0, 0, 0, NULL);
    P("listening") "%s\n", shape(S));
    P("listening_state") "%s\n", state(S));
    C = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND, PIPE_TYPE_MESSAGE, PIPE_UNLIMITED_INSTANCES, 0, 0, 0, NULL);
    P("two_instances") "%s\n", shape(S));
    P("listening_peek") "%s\n", peek(S));
    both();
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_INBOUND, 0, 1, 0, 0, 0, NULL);
    C = CreateFileW(name, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("write_only_state") "%s\n", state(C));
    P("write_only") "%s\n", shape(C));
    P("write_only_set") "%d\n", set(C, PIPE_NOWAIT));
    both();
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_INBOUND, MSG, 1, 0, 0, 0, NULL);
    C = CreateFileW(name, GENERIC_WRITE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("write_attr_state") "%s\n", state(C));
    P("write_attr_set") "%d\n", set(C, PIPE_NOWAIT));
    DisconnectNamedPipe(S);
    P("disconnected_server") "%s\n", shape(S));
    P("disconnected_client") "%s\n", shape(C));
    P("disconnected_client_state") "%s\n", state(C));
    P("disconnected_peek") "%s\n", peek(S));
    both();
}

static void messages(void)
{
    char big[3000];
    Io *a, *b;
    pair_of(PIPE_ACCESS_DUPLEX | OVL, MSG, 4096, 4096, 0);
    set(C, PIPE_READMODE_MESSAGE);
    a = awrite(S, "abc", 3);
    P("send_3") "%s\n", start(a));
    awrite(S, "defgh", 5);
    P("peek_two") "%s\n", peek(C));
    P("info_two") "%s\n", shape(C));
    P("read_2") "%s\n", get(C, 2));
    P("peek_rest") "%s\n", peek(C));
    P("info_rest") "%s\n", shape(C));
    P("read_0_rest") "%s\n", get(C, 0));
    P("read_rest") "%s\n", get(C, 10));
    P("read_next") "%s\n", get(C, 10));
    awrite(S, "", 0);
    awrite(S, "xy", 2);
    P("peek_empty_message") "%s\n", peek(C));
    P("info_empty_message") "%s\n", shape(C));
    P("read_empty_message") "%s\n", get(C, 10));
    P("read_0_of_message") "%s\n", get(C, 0));
    P("read_exact") "%s\n", get(C, 2));
    awrite(S, "123", 3);
    awrite(S, "", 0);
    awrite(S, "45", 2);
    awrite(S, "6", 1);
    set(C, PIPE_READMODE_BYTE);
    P("as_bytes_peek") "%s\n", peek(C));
    P("as_bytes_2") "%s\n", get(C, 2));
    P("as_bytes_10") "%s\n", get(C, 10));
    P("as_bytes_next") "%s\n", peek(C));
    set(C, PIPE_READMODE_BYTE | PIPE_NOWAIT);
    P("as_bytes_left") "%s\n", get(C, 10));
    set(C, PIPE_READMODE_MESSAGE | PIPE_NOWAIT);
    P("message_nowait_empty") "%s\n", get(C, 10));
    set(C, PIPE_READMODE_MESSAGE);
    /* 异步读一条比地方大的 */
    a = aread(S, 4);
    P("async_read") "%s\n", start(a));
    put(C, "longer", 6);
    P("async_read_more") "%s\n", result(S, a, 1000));
    a = aread(S, 10);
    P("async_read_now") "%s | %s\n", start(a), result(S, a, 1000));
    put(C, "longer", 6);
    a = aread(S, 4);
    P("async_read_now_more") "%s | %s\n", start(a), result(S, a, 1000));
    b = aread(S, 10);
    P("async_read_now_end") "%s | %s\n", start(b), result(S, b, 1000));
    /* 零个字节的读，等得到有东西吗 */
    a = aread(S, 0);
    P("async_zero_read") "%s\n", start(a));
    put(C, "zz", 2);
    P("async_zero_read_done") "%s\n", result(S, a, 1000));
    P("async_zero_read_left") "%s\n", peek(S));
    a = aread(S, 10);
    P("async_after_zero") "%s\n", result(S, a, 1000));
    a = aread(S, 10);
    put(C, "", 0);
    P("async_empty_message") "%s\n", result(S, a, 1000));
    /* 写着、对面走了，剩下的还读得到 */
    memset(big, 'q', sizeof big);
    put(C, "one", 3);
    put(C, "two", 3);
    CloseHandle(C);
    P("closed_peek") "%s\n", peek(S));
    a = aread(S, 1);
    P("closed_read_1") "%s | %s\n", start(a), result(S, a, 1000));
    a = aread(S, 10);
    P("closed_read_2") "%s\n", result(S, a, 1000));
    a = aread(S, 10);
    P("closed_read_3") "%s\n", result(S, a, 1000));
    a = aread(S, 10);
    P("closed_read_4") "%s | %s\n", start(a), result(S, a, 0));
    P("closed_peek_end") "%s\n", peek(S));
    CloseHandle(S);
}

static void bytes(void)
{
    Io *a, *b, *c;
    DWORD k;
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 4096, 4096, OVL);
    a = aread(S, 10);
    b = aread(S, 10);
    c = aread(S, 10);
    P("bytes_read") "%s\n", start(a));
    put(C, "ab", 2);
    P("bytes_first") "%s / %s\n", result(S, a, 1000), result(S, b, 50));
    put(C, "", 0);
    P("bytes_empty_write") "%s / %s\n", result(S, b, 300), result(S, c, 50));
    put(C, "cd", 2);
    P("bytes_after_empty") "%s / %s\n", result(S, b, 300), result(S, c, 50));
    CancelIo(S);
    put(C, "", 0);
    P("bytes_empty_first_peek") "%s\n", peek(S));
    put(C, "ef", 2);
    a = aread(S, 10);
    P("bytes_empty_first") "%s\n", result(S, a, 300));
    CancelIo(S);
    a = aread(S, 10);
    P("bytes_empty_second") "%s\n", result(S, a, 100));
    CancelIo(S);
    a = aread(S, 0);
    P("bytes_zero_read") "%s\n", start(a));
    put(C, "gh", 2);
    P("bytes_zero_read_done") "%s\n", result(S, a, 300));
    b = aread(S, 0);
    P("bytes_zero_read_ready") "%s | %s\n", start(b), result(S, b, 300));
    b = aread(S, 10);
    P("bytes_zero_read_left") "%s | %s\n", start(b), result(S, b, 300));
    /* 一次写给两个读 */
    a = aread(S, 2);
    b = aread(S, 2);
    c = aread(S, 2);
    put(C, "12345", 5);
    k = GetTickCount();
    P("bytes_split") "%s / %s / %s\n", result(S, a, 300), result(S, b, 300), result(S, c, 300));
    (void)k;
    /* 写满：配额 4096 */
    a = awrite(S, NULL, 4000);
    P("full_fits") "%s\n", start(a));
    b = awrite(S, NULL, 4000);
    P("full_waits") "%s\n", start(b));
    P("full_shape") "%s\n", shape(S));
    P("full_shape_other") "%s\n", shape(C));
    P("full_peek") "%s\n", peek(C));
    c = aread(C, 1000);
    P("full_read_1000") "%s / %s\n", result(C, c, 300), result(S, b, 100));
    c = aread(C, 3500);
    P("full_read_3500") "%s / %s\n", result(C, c, 300), result(S, b, 100));
    c = aread(C, 60000);
    P("full_read_rest") "%s / %s\n", result(C, c, 300), result(S, b, 100));
    a = awrite(S, NULL, 60000);
    P("big_write") "%s\n", start(a));
    P("big_peek") "%s\n", peek(C));
    c = aread(C, 50000);
    P("big_read") "%s / %s\n", result(C, c, 1000), result(S, a, 100));
    CancelIo(S);
    P("big_cancel") "%s\n", result(S, a, 300));
    P("big_cancel_peek") "%s\n", peek(C));
    c = aread(C, 60000);
    P("big_cancel_read") "%s\n", result(C, c, 100));
    CancelIo(C);
    both();
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 0, 0, OVL);
    a = awrite(S, "hello", 5);
    P("no_quota_write") "%s\n", start(a));
    P("no_quota_peek") "%s\n", peek(C));
    c = aread(C, 3);
    P("no_quota_read") "%s / %s\n", result(C, c, 300), result(S, a, 100));
    c = aread(C, 3);
    P("no_quota_read_2") "%s / %s\n", result(C, c, 300), result(S, a, 100));
    both();
}

static VOID CALLBACK routine(DWORD error, DWORD n, OVERLAPPED *o)
{
    P("routine") "e%lu n%lu %.10s\n", error, n, ((Io *)o)->data);
}
static void cancels(void)
{
    Io *a, *b, *c;
    HANDLE port, other;
    DWORD n, k, ok;
    ULONG_PTR key;
    OVERLAPPED *o;
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 4096, 4096, OVL);
    a = aread(S, 10);
    b = aread(S, 10);
    SetLastError(0);
    ok = CancelIoEx(S, &a->o);
    k = GetLastError();
    P("cancel_one") "%lu e%lu %s / %s\n", ok, k, result(S, a, 300), result(S, b, 0));
    SetLastError(0);
    ok = CancelIoEx(S, &a->o);
    k = GetLastError();
    P("cancel_gone") "%lu e%lu\n", ok, k);
    ok = CancelIoEx(S, NULL);
    P("cancel_all") "%lu %s\n", ok, result(S, b, 300));
    SetLastError(0);
    ok = CancelIoEx(S, NULL);
    k = GetLastError();
    P("cancel_none") "%lu e%lu\n", ok, k);
    SetLastError(0);
    ok = CancelIo(S);
    k = GetLastError();
    P("cancel_io_none") "%lu e%lu\n", ok, k);
    /* 复制出来的句柄撤得到吗 */
    a = aread(S, 10);
    DuplicateHandle(GetCurrentProcess(), S, GetCurrentProcess(), &other, 0, FALSE, DUPLICATE_SAME_ACCESS);
    ok = CancelIoEx(other, NULL);
    P("cancel_by_copy") "%lu %s\n", ok, result(S, a, 300));
    /* 关一个句柄，另一个还在：不撤 */
    a = aread(S, 10);
    CloseHandle(other);
    P("close_copy") "%s\n", result(S, a, 50));
    CloseHandle(S);
    P("close_last") "%s st=%lx\n", result(C, a, 300), (DWORD)a->o.Internal);
    CloseHandle(C);
    /* 对面关了 */
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 4096, 4096, OVL);
    a = aread(S, 10);
    b = awrite(S, NULL, 20000);
    CloseHandle(C);
    P("other_closed_read") "%s\n", result(S, a, 300));
    P("other_closed_write") "%s\n", result(S, b, 300));
    c = awrite(S, "x", 1);
    P("other_closed_write_now") "%s\n", start(c));
    c = aread(S, 1);
    P("other_closed_read_now") "%s\n", start(c));
    CloseHandle(S);
    /* 断开 */
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 4096, 4096, OVL);
    a = aread(S, 10);
    b = aread(C, 10);
    ok = DisconnectNamedPipe(S);
    P("disconnect_reads") "%lu %s / %s\n", ok, result(S, a, 300), result(C, b, 300));
    c = aread(S, 10);
    P("disconnected_server_read") "%s\n", start(c));
    c = awrite(S, "x", 1);
    P("disconnected_server_write") "%s\n", start(c));
    c = aread(C, 10);
    P("disconnected_client_read") "%s\n", start(c));
    c = awrite(C, "x", 1);
    P("disconnected_client_write") "%s\n", start(c));
    both();
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 4096, 4096, OVL);
    a = awrite(S, "lost", 4);
    b = awrite(S, NULL, 20000);
    DisconnectNamedPipe(S);
    P("disconnect_write") "%s\n", result(S, b, 300));
    c = aread(C, 10);
    P("disconnect_loses_data") "%s\n", start(c));
    both();
    /* 完成端口、成功了不来包 */
    pair_of(PIPE_ACCESS_DUPLEX | OVL, MSG, 4096, 4096, OVL);
    port = CreateIoCompletionPort(S, NULL, 7, 0);
    put(C, "abcdef", 6);
    a = calloc(1, sizeof *a);
    SetLastError(0);
    a->ok = ReadFile(S, a->data, 3, NULL, &a->o);
    a->e = GetLastError();
    ok = GetQueuedCompletionStatus(port, &n, &key, &o, 100);
    k = ok ? 0 : GetLastError();
    P("port_more") "%lu e%lu | %lu e%lu n%lu key%lu %d\n", a->ok, a->e, ok, k, n, (DWORD)key, o == &a->o);
    SetFileCompletionNotificationModes(S, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
    a->ok = ReadFile(S, a->data, 2, NULL, &a->o);
    a->e = GetLastError();
    o = NULL;
    ok = GetQueuedCompletionStatus(port, &n, &key, &o, 100);
    k = ok ? 0 : GetLastError();
    P("port_skip_more") "%lu e%lu | %lu e%lu %d\n", a->ok, a->e, ok, k, o == &a->o);
    a->ok = ReadFile(S, a->data, 9, NULL, &a->o);
    a->e = a->ok ? 0 : GetLastError();
    o = NULL;
    ok = GetQueuedCompletionStatus(port, &n, &key, &o, 100);
    k = ok ? 0 : GetLastError();
    P("port_skip") "%lu e%lu | %lu e%lu %d\n", a->ok, a->e, ok, k, o == &a->o);
    a->ok = ReadFile(S, a->data, 9, NULL, &a->o);
    a->e = GetLastError();
    CancelIo(S);
    ok = GetQueuedCompletionStatus(port, &n, &key, &o, 300);
    k = ok ? 0 : GetLastError();
    P("port_cancel") "%lu e%lu | %lu e%lu n%lu %d\n", a->ok, a->e, ok, k, n, o == &a->o);
    CloseHandle(port);
    both();
    /* 完成例程 */
    pair_of(PIPE_ACCESS_DUPLEX | OVL, 0, 4096, 4096, OVL);
    a = make();
    SetLastError(0);
    ok = ReadFileEx(S, a->data, 10, &a->o, routine);
    k = GetLastError();
    P("read_ex") "%lu e%lu\n", ok, k);
    put(C, "apc", 3);
    P("read_ex_sleep") "%lu\n", SleepEx(300, TRUE));
    put(C, "now", 3);
    ok = ReadFileEx(S, a->data, 10, &a->o, routine);
    P("read_ex_now") "%lu\n", ok);
    P("read_ex_now_sleep") "%lu\n", SleepEx(300, TRUE));
    b = make();
    strcpy(b->data, "out");
    ok = WriteFileEx(S, b->data, 3, &b->o, routine);
    P("write_ex") "%lu\n", ok);
    P("write_ex_sleep") "%lu\n", SleepEx(300, TRUE));
    ok = ReadFileEx(S, a->data, 10, &a->o, routine);
    CancelIo(S);
    P("read_ex_cancel_sleep") "%lu\n", SleepEx(300, TRUE));
    /* 没给事件：等文件自己 */
    memset(&a->o, 0, sizeof a->o);
    ReadFile(S, a->data, 10, NULL, &a->o);
    P("wait_handle_pending") "%lu\n", WaitForSingleObject(S, 0));
    put(C, "self", 4);
    {
        DWORD w = WaitForSingleObject(S, 300);
        P("wait_handle_done") "%lu st=%lx\n", w, (DWORD)a->o.Internal);
    }
    both();
}

static HANDLE go;
static DWORD WINAPI later(void *arg)
{
    WaitForSingleObject(go, INFINITE);
    Sleep(60);
    switch ((int)(INT_PTR)arg) {
    case 1: C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); break;
    case 2: CancelIoEx(S, NULL); break;
    case 3: get(C, 100); break;
    case 4: S = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, 0, 4, 0, 0, 0, NULL); break;
    case 5: DisconnectNamedPipe(S); ConnectNamedPipe(S, NULL); break;
    case 6: put(C, "late", 4); break;
    case 7: CloseHandle(C); break;
    }
    return 0;
}
static HANDLE run(int what)
{
    return CreateThread(NULL, 0, later, (void *)(INT_PTR)what, 0, NULL);
}
static void connects(void)
{
    Io *a;
    HANDLE t;
    DWORD ok, e, tick;
    go = CreateEventW(NULL, FALSE, FALSE, NULL);
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX | OVL, 0, 1, 0, 0, 0, NULL);
    a = make();
    SetLastError(0);
    a->ok = ConnectNamedPipe(S, &a->o);
    a->e = GetLastError();
    P("connect_waits") "%s\n", start(a));
    CancelIoEx(S, &a->o);
    P("connect_cancel") "%s\n", result(S, a, 300));
    /* 等着连接的时候把这一端关了 */
    t = CreateNamedPipeW(L"\\\\.\\pipe\\ask-closing", PIPE_ACCESS_DUPLEX | OVL, 0, 1, 0, 0, 0, NULL);
    a = make();
    ConnectNamedPipe(t, &a->o);
    CloseHandle(t);
    WaitForSingleObject(a->o.hEvent, 300);
    P("connect_close") "st=%lx\n", (DWORD)a->o.Internal);
    a = make();
    ConnectNamedPipe(S, &a->o);
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("connect_done") "%s\n", result(S, a, 300));
    a = make();
    SetLastError(0);
    ok = ConnectNamedPipe(S, &a->o);
    e = GetLastError();
    P("connect_again") "%lu e%lu\n", ok, e);
    SetLastError(0);
    t = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("open_busy") "%d e%lu\n", t != INVALID_HANDLE_VALUE, GetLastError());
    tick = GetTickCount();
    SetLastError(0);
    ok = WaitNamedPipeW(name, 80);
    e = GetLastError();
    tick = GetTickCount() - tick;
    P("wait_busy") "%lu e%lu %d\n", ok, e, tick >= 70 && tick < 1000);
    CloseHandle(C);
    a = make();
    SetLastError(0);
    ok = ConnectNamedPipe(S, &a->o);
    e = GetLastError();
    P("connect_closed") "%lu e%lu\n", ok, e);
    CloseHandle(S);
    SetLastError(0);
    ok = WaitNamedPipeW(name, 80);
    P("wait_missing") "%lu e%lu\n", ok, GetLastError());
    SetLastError(0);
    ok = WaitNamedPipeW(L"\\\\.\\pipe\\", 80);
    P("wait_no_name") "%lu e%lu\n", ok, GetLastError());
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, 0, 4, 0, 0, 100, NULL);
    SetLastError(0);
    ok = WaitNamedPipeW(name, 80);
    P("wait_free") "%lu e%lu\n", ok, GetLastError());
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    tick = GetTickCount();
    SetLastError(0);
    ok = WaitNamedPipeW(name, NMPWAIT_USE_DEFAULT_WAIT);
    e = GetLastError();
    tick = GetTickCount() - tick;
    P("wait_default") "%lu e%lu %d\n", ok, e, tick >= 90 && tick < 1000);
    {
        HANDLE one = S, two;
        t = run(4);
        SetEvent(go);
        SetLastError(0);
        ok = WaitNamedPipeW(name, 3000);
        e = GetLastError();
        WaitForSingleObject(t, 3000);
        P("wait_new_instance") "%lu e%lu\n", ok, e);
        two = S;
        CloseHandle(two);
        S = one;
        /* 断开再等：等着的那个醒吗 */
        t = run(5);
        SetEvent(go);
        SetLastError(0);
        ok = WaitNamedPipeW(name, 3000);
        e = GetLastError();
        P("wait_reconnect") "%lu e%lu\n", ok, e);
        CloseHandle(C);
        C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
        WaitForSingleObject(t, 3000);
        both();
    }
    /* 不等的 */
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, PIPE_NOWAIT, 4, 0, 0, 0, NULL);
    SetLastError(0);
    ok = ConnectNamedPipe(S, NULL);
    P("nowait_connect") "%lu e%lu\n", ok, GetLastError());
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    SetLastError(0);
    ok = ConnectNamedPipe(S, NULL);
    P("nowait_connected") "%lu e%lu\n", ok, GetLastError());
    CloseHandle(C);
    SetLastError(0);
    ok = ConnectNamedPipe(S, NULL);
    P("nowait_connect_closed") "%lu e%lu\n", ok, GetLastError());
    DisconnectNamedPipe(S);
    SetLastError(0);
    ok = DisconnectNamedPipe(S);
    P("disconnect_again") "%lu e%lu\n", ok, GetLastError());
    SetLastError(0);
    ok = ConnectNamedPipe(S, NULL);
    P("nowait_connect_after") "%lu e%lu\n", ok, GetLastError());
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("nowait_open_after") "%d\n", C != INVALID_HANDLE_VALUE);
    both();
    /* 同步读着，别的线程撤 */
    pair_of(PIPE_ACCESS_DUPLEX, 0, 4096, 4096, 0);
    {
        t = run(6);
        SetEvent(go);
        P("sync_read_late") "%s\n", get(S, 10));
        WaitForSingleObject(t, 3000);
        t = run(7);
        SetEvent(go);
        P("sync_read_closed") "%s\n", get(S, 10));
        WaitForSingleObject(t, 3000);
    }
    CloseHandle(S);
    /* 写满时同步写等着，读了才走 */
    pair_of(PIPE_ACCESS_DUPLEX, 0, 4096, 4096, 0);
    {
        static char big[5000];
        put(S, big, 4090);
        t = run(3);
        SetEvent(go);
        tick = GetTickCount();
        ok = put(S, big, 50);
        tick = GetTickCount() - tick;
        P("sync_write_full") "%lu %d\n", ok, tick >= 50);
        WaitForSingleObject(t, 3000);
        get(C, 100);
    }
    both();
    /* FlushFileBuffers 等到读完 */
    pair_of(PIPE_ACCESS_DUPLEX, 0, 4096, 4096, 0);
    P("flush_empty") "%d\n", FlushFileBuffers(S));
    put(S, "abc", 3);
    t = run(3);
    SetEvent(go);
    tick = GetTickCount();
    SetLastError(0);
    ok = FlushFileBuffers(S);
    e = GetLastError();
    tick = GetTickCount() - tick;
    P("flush_waits") "%lu e%lu %d\n", ok, e, tick >= 50);
    WaitForSingleObject(t, 3000);
    put(S, "abc", 3);
    t = run(7);
    SetEvent(go);
    SetLastError(0);
    ok = FlushFileBuffers(S);
    e = GetLastError();
    P("flush_closed") "%lu e%lu\n", ok, e);
    WaitForSingleObject(t, 3000);
    CloseHandle(S);
}

static DWORD WINAPI echo(void *arg)
{
    char data[100];
    DWORD n;
    (void)arg;
    ConnectNamedPipe(S, NULL);
    while (ReadFile(S, data, sizeof data, &n, NULL)) {
        data[0] = 'R';
        WriteFile(S, data, n, &n, NULL);
    }
    DisconnectNamedPipe(S);
    return 0;
}
static void both_ways(void)
{
    char in[100];
    DWORD n = 0xdead, ok, e;
    ULONG id = 0xdead;
    HANDLE t;
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, MSG, 1, 512, 512, 0, NULL);
    t = CreateThread(NULL, 0, echo, NULL, 0, NULL);
    memset(in, 0, sizeof in);
    SetLastError(0);
    ok = CallNamedPipeW(name, "ask", 3, in, sizeof in, &n, 1000);
    e = GetLastError();
    P("call") "%lu e%lu n%lu %s\n", ok, e, n, in);
    WaitForSingleObject(t, 3000);
    CloseHandle(S);
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, MSG, 1, 512, 512, 0, NULL);
    t = CreateThread(NULL, 0, echo, NULL, 0, NULL);
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    SetLastError(0);
    ok = TransactNamedPipe(C, "first", 5, in, sizeof in, &n, NULL);
    e = GetLastError();
    P("transact_byte_mode") "%lu e%lu\n", ok, e);
    set(C, PIPE_READMODE_MESSAGE);
    memset(in, 0, sizeof in);
    SetLastError(0);
    ok = TransactNamedPipe(C, "first", 5, in, sizeof in, &n, NULL);
    e = GetLastError();
    P("transact") "%lu e%lu n%lu %s\n", ok, e, n, in);
    memset(in, 0, sizeof in);
    SetLastError(0);
    ok = TransactNamedPipe(C, "second", 6, in, 3, &n, NULL);
    e = GetLastError();
    P("transact_more") "%lu e%lu n%lu %s\n", ok, e, n, in);
    SetLastError(0);
    ok = TransactNamedPipe(C, "third", 5, in, 3, &n, NULL);
    e = GetLastError();
    P("transact_unread") "%lu e%lu\n", ok, e);
    P("transact_rest") "%s\n", get(C, 50));
    SetLastError(0);
    ok = GetNamedPipeServerProcessId(C, &id);
    e = GetLastError();
    P("server_id") "%lu e%lu %d\n", ok, e, id == GetCurrentProcessId());
    id = 0xdead;
    SetLastError(0);
    ok = GetNamedPipeClientProcessId(C, &id);
    e = GetLastError();
    P("client_id") "%lu e%lu %d\n", ok, e, id == GetCurrentProcessId());
    CloseHandle(C);
    WaitForSingleObject(t, 3000);
    CloseHandle(S);
}

/* 跨进程 */
static PROCESS_INFORMATION child;
static void spawn(const char *what, const wchar_t *extra, HANDLE give)
{
    wchar_t line[600], me[300];
    STARTUPINFOW si = {sizeof si};
    GetModuleFileNameW(NULL, me, 300);
    swprintf(line, 600, L"\"%ls\" %hs %ls %llu", me, what, extra, (unsigned long long)(ULONG_PTR)give);
    fflush(stdout);
    CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &child);
}
static void reap(void)
{
    WaitForSingleObject(child.hProcess, 10000);
    CloseHandle(child.hProcess);
    CloseHandle(child.hThread);
}
static void across(void)
{
    Io *a;
    HANDLE two, copy = NULL, other;
    DWORD ok, e;
    int i;
    /* 孩子按名字连过来 */
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX | OVL, MSG, 4, 4096, 4096, 0, NULL);
    a = make();
    ConnectNamedPipe(S, &a->o);
    spawn("client", name, NULL);
    P("child_connects") "%s\n", result(S, a, 5000));
    a = aread(S, 100);
    P("child_says") "%s\n", result(S, a, 5000));
    awrite(S, "first", 5);
    awrite(S, "second", 6);
    a = aread(S, 100);
    P("child_answers") "%s\n", result(S, a, 5000));
    {
        ULONG id = 0;
        GetNamedPipeClientProcessId(S, &id);
        P("child_id") "%d\n", id == child.dwProcessId);
    }
    a = aread(S, 100);
    TerminateProcess(child.hProcess, 3);
    P("child_killed") "%s\n", result(S, a, 5000));
    reap();
    CloseHandle(S);
    /* 孩子建，这边连；同名再建一个 */
    fresh();
    go = CreateEventW(NULL, TRUE, FALSE, L"keainie-pipe-ready");
    spawn("server", name, NULL);
    WaitForSingleObject(go, 5000);
    SetLastError(0);
    two = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, MSG, 3, 4096, 4096, 0, NULL);
    e = GetLastError();
    P("their_name_first") "%d e%lu\n", two != INVALID_HANDLE_VALUE, e);
    if (two != INVALID_HANDLE_VALUE) CloseHandle(two);
    SetLastError(0);
    two = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND, MSG, 3, 4096, 4096, 0, NULL);
    e = GetLastError();
    P("their_name_other_way") "%d e%lu\n", two != INVALID_HANDLE_VALUE, e);
    if (two != INVALID_HANDLE_VALUE) CloseHandle(two);
    SetLastError(0);
    two = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, MSG, 9, 4096, 4096, 0, NULL);
    e = GetLastError();
    P("their_name_join") "%d e%lu %s\n", two != INVALID_HANDLE_VALUE, e, shape(two));
    SetLastError(0);
    other = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, MSG, 9, 4096, 4096, 0, NULL);
    e = GetLastError();
    P("their_name_full") "%d e%lu\n", other != INVALID_HANDLE_VALUE, e);
    if (other != INVALID_HANDLE_VALUE) CloseHandle(other);
    CloseHandle(two);
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    e = GetLastError();
    P("open_theirs") "%d e%lu\n", C != INVALID_HANDLE_VALUE, C != INVALID_HANDLE_VALUE ? 0 : e);
    set(C, PIPE_READMODE_MESSAGE);
    P("their_message") "%s\n", get(C, 100));
    {
        ULONG id = 0;
        GetNamedPipeServerProcessId(C, &id);
        P("their_id") "%d\n", id == child.dwProcessId);
    }
    P("their_shape") "%s\n", shape(C));
    put(C, "bye", 3);
    P("their_end") "%s\n", get(C, 100));
    CloseHandle(C);
    reap();
    SetLastError(0);
    C = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    e = GetLastError();
    P("open_after_exit") "%d e%lu\n", C != INVALID_HANDLE_VALUE, e);
    /* 交过去的一头：先读了半条 */
    pair_of(PIPE_ACCESS_DUPLEX, MSG, 4096, 4096, 0);
    set(C, PIPE_READMODE_MESSAGE);
    put(S, "halfway", 7);
    put(S, "after", 5);
    P("half_first") "%s\n", get(C, 4));
    SetHandleInformation(C, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    spawn("half", L"-", C);
    CloseHandle(C);
    P("half_answer") "%s\n", get(S, 100));
    P("half_answer_2") "%s\n", get(S, 100));
    reap();
    P("half_end") "%s\n", get(S, 100));
    CloseHandle(S);
    /* 四个孩子往同一头写，一条不断 */
    pair_of(PIPE_ACCESS_INBOUND, MSG, 0, 8192, 0);
    C = CreateFileW(name, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    SetHandleInformation(C, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    {
        PROCESS_INFORMATION all[4];
        int bad = 0, count = 0;
        static char data[40000];
        for (i = 0; i < 4; i++) { spawn("many", L"-", C); all[i] = child; }
        CloseHandle(C);
        for (;;) {
            DWORD n = 0, j;
            if (!ReadFile(S, data, sizeof data, &n, NULL)) break;
            for (j = 1; j < n; j++) if (data[j] != data[0]) { bad++; break; }
            if (n != (DWORD)(data[0] - 'a' + 1) * 1000 + 17) bad++;
            count++;
        }
        ok = GetLastError();
        P("many_writers") "count=%d bad=%d e%lu\n", count, bad, ok);
        for (i = 0; i < 4; i++) { child = all[i]; reap(); }
    }
    CloseHandle(S);
    (void)copy;
}
static int as_child(int argc, char **argv, wchar_t **w)
{
    HANDLE h;
    DWORD n;
    char data[40000];
    (void)argc;
    if (!strcmp(argv[1], "client")) {
        h = CreateFileW(w[2], GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
        set(h, PIPE_READMODE_MESSAGE);
        put(h, "hello", 5);
        strcpy(data, get(h, 100));
        strcat(data, "+");
        strcat(data, get(h, 100));
        put(h, data, (DWORD)strlen(data));
        Sleep(20000);
        return 0;
    }
    if (!strcmp(argv[1], "server")) {
        h = CreateNamedPipeW(w[2], PIPE_ACCESS_DUPLEX, MSG, 2, 4096, 4096, 0, NULL);
        SetEvent(OpenEventW(EVENT_MODIFY_STATE, FALSE, L"keainie-pipe-ready"));
        ConnectNamedPipe(h, NULL);
        put(h, "welcome", 7);
        ReadFile(h, data, 100, &n, NULL);
        return 0;
    }
    h = (HANDLE)(ULONG_PTR)strtoull(argv[3], NULL, 10);
    if (!strcmp(argv[1], "half")) {
        strcpy(data, get(h, 100));
        put(h, data, (DWORD)strlen(data));
        strcpy(data, get(h, 100));
        put(h, data, (DWORD)strlen(data));
        return 0;
    }
    {
        int i, k = GetCurrentProcessId() / 4 % 20;
        for (i = 0; i < 200; i++) {
            int size = (k + i) % 26;
            memset(data, 'a' + size, (size + 1) * 1000 + 17);
            if (!WriteFile(h, data, (size + 1) * 1000 + 17, &n, NULL)) return 1;
        }
    }
    return 0;
}

/* PeekNamedPipe 看不到的：几条消息、头一条多长；端口和事件都给、答警告时；写零个字节的先后 */
static const char *raw_peek(HANDLE h, DWORD room)
{
    static char out[8][200];
    static int at;
    char *o = out[at = (at + 1) & 7];
    static NTSTATUS (NTAPI *control)(HANDLE, HANDLE, void *, void *, IOSB *, ULONG, void *, ULONG, void *, ULONG);
    struct { ULONG state, all, count, length; char data[64]; } b;
    IOSB i = {{0}, 0x77};
    NTSTATUS s;
    control = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtFsControlFile");
    memset(&b, 0, sizeof b);
    s = control(h, NULL, NULL, NULL, &i, 0x11400C, NULL, 0, &b, 16 + room);
    sprintf(o, "%lx st%lx i%lu state=%lu all=%lu count=%lu length=%lu %s", s, i.u.Status, (DWORD)i.Information, b.state, b.all, b.count, b.length, b.data);
    return o;
}
static void rest(void)
{
    Io *a, *b;
    HANDLE port, two;
    DWORD n, ok, k;
    ULONG_PTR key;
    OVERLAPPED *o = NULL;
    IOSB i = {{0x55}, 0x77};
    NTSTATUS s;
    char data[50];
    pair_of(PIPE_ACCESS_DUPLEX | OVL, MSG, 4096, 4096, OVL);
    P("raw_peek_none") "%s\n", raw_peek(C, 20));
    awrite(S, "", 0);
    P("raw_peek_empty") "%s\n", raw_peek(C, 20));
    awrite(S, "abc", 3);
    awrite(S, "de", 2);
    P("raw_peek_three") "%s\n", raw_peek(C, 20));
    aread(C, 1);
    P("raw_peek_two") "%s\n", raw_peek(C, 2));
    aread(C, 1);
    P("raw_peek_half") "%s\n", raw_peek(C, 1));
    P("raw_peek_no_room") "%s\n", raw_peek(C, 0));
    aread(C, 3);
    awrite(S, "ghijk", 5);
    P("raw_peek_part") "%s\n", raw_peek(C, 3));
    aread(C, 9);
    /* 事件和端口都有，当场答警告 */
    port = CreateIoCompletionPort(S, NULL, 7, 0);
    put(C, "abcdef", 6);
    a = aread(S, 3);
    P("both_more") "%s\n", start(a));
    ok = GetQueuedCompletionStatus(port, &n, &key, &o, 100);
    k = ok ? 0 : GetLastError();
    P("both_more_packet") "%lu e%lu n%lu %d\n", ok, k, n, o == &a->o);
    /* 直接叫系统调用：没有事件、没有端口的值 */
    s = ReadF(S, NULL, NULL, NULL, &i, data, 1, NULL, NULL);
    P("port_no_value") "%lx st%lx i%lu\n", s, i.u.Status, (DWORD)i.Information);
    i.u.Status = 0x55;
    s = ReadF(S, NULL, NULL, &i, &i, data, 1, NULL, NULL);
    P("port_with_value") "%lx st%lx i%lu\n", s, i.u.Status, (DWORD)i.Information);
    s = ReadF(S, NULL, NULL, &i, &i, data, 9, NULL, NULL);
    P("port_last") "%lx st%lx i%lu\n", s, i.u.Status, (DWORD)i.Information);
    s = ReadF(S, NULL, NULL, &i, &i, data, 9, NULL, NULL);
    P("port_nothing") "%lx\n", s);
    CancelIo(S);
    both();
    pair_of(PIPE_ACCESS_DUPLEX | OVL, MSG, 4096, 4096, OVL);
    put(C, "abcdef", 6);
    i.u.Status = 0x55;
    s = ReadF(S, NULL, NULL, &i, &i, data, 1, NULL, NULL);
    P("no_port_more") "%lx st%lx i%lu wait=%lu\n", s, i.u.Status, (DWORD)i.Information, WaitForSingleObject(S, 0));
    both();
    /* 建实例的都关了、打开的还在：名字还在不在 */
    pair_of(PIPE_ACCESS_DUPLEX, 0, 0, 0, 0);
    CloseHandle(S);
    SetLastError(0);
    two = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("open_after_server") "%d e%lu\n", two != INVALID_HANDLE_VALUE, GetLastError());
    SetLastError(0);
    two = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, MSG, 7, 0, 0, 0, NULL);
    P("make_after_server") "%d e%lu %s\n", two != INVALID_HANDLE_VALUE, GetLastError(), shape(C));
    CloseHandle(C);
    CloseHandle(two);
    /* 写零个字节：没人连、对面走了 */
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_DUPLEX, 0, 1, 0, 0, 0, NULL);
    P("write_0_listening") "%lu\n", put(S, "", 0));
    C = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    P("write_0") "%lu\n", put(S, "", 0));
    CloseHandle(C);
    P("write_0_closed") "%lu\n", put(S, "", 0));
    P("read_0_closed") "%s\n", get(S, 0));
    CloseHandle(S);
    /* 只读的一端写零个、只写的读零个 */
    S = CreateNamedPipeW(fresh(), PIPE_ACCESS_INBOUND, 0, 1, 0, 0, 0, NULL);
    C = CreateFileW(name, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    SetLastError(0);
    ok = FlushFileBuffers(S);
    P("flush_reader") "%lu e%lu\n", ok, GetLastError());
    SetLastError(0);
    ok = GetFileSize(S, NULL);
    P("size_of_pipe") "%lu e%lu\n", ok, GetLastError());
    both();
    /* 一个字节读模式的读，跨两条消息、第二条只读一半 */
    pair_of(PIPE_ACCESS_DUPLEX, MSG, 4096, 4096, 0);
    put(S, "abc", 3);
    put(S, "defg", 4);
    P("bytes_across") "%s\n", get(C, 5));
    P("bytes_across_peek") "%s\n", raw_peek(C, 20));
    set(C, PIPE_READMODE_MESSAGE);
    P("bytes_across_rest") "%s\n", get(C, 5));
    both();
    b = make();
    (void)b;
}

int main(int argc, char **argv)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    int n;
    QueryFile = (void *)GetProcAddress(nt, "NtQueryInformationFile");
    SetFile = (void *)GetProcAddress(nt, "NtSetInformationFile");
    ReadF = (void *)GetProcAddress(nt, "NtReadFile");
    WriteF = (void *)GetProcAddress(nt, "NtWriteFile");
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1) return as_child(argc, argv, CommandLineToArgvW(GetCommandLineW(), &n));
    shapes();
    messages();
    bytes();
    cancels();
    connects();
    both_ways();
    rest();
    across();
    return 0;
}
