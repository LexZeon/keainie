/* SPDX-License-Identifier: MIT
 * 套接字（Windows Sockets 2）：Python 的 asyncio、Node.js（libuv）、浏览器、git 都要。一行一个答案：Net/<题>\t<答案>。
 * 文档「Windows Sockets 2」各函数、「Windows Sockets Error Codes」「WSAEventSelect」「I/O Completion Ports」；
 * 直接叫 NtDeviceIoControlFile 问 \Device\Afd 的那几题，接口照公开的开源库（libuv、wepoll）的用法。
 * 只连本机（127.0.0.1、::1）。 */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#include <windows.h>
#include <winternl.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

static int err(int r) { return r == SOCKET_ERROR ? WSAGetLastError() : 0; }
#define ANS(name, ...) (printf("Net/" name "\t" __VA_ARGS__), printf("\n"), fflush(stdout))

static LPFN_ACCEPTEX accept_ex;
static LPFN_CONNECTEX connect_ex;
static LPFN_DISCONNECTEX disconnect_ex;
static LPFN_TRANSMITFILE transmit_file;
static LPFN_GETACCEPTEXSOCKADDRS accept_addrs;

static struct sockaddr_in loop4(unsigned short port)
{
    struct sockaddr_in a;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = htons(port);
    return a;
}
static SOCKET tcp(void) { return socket(AF_INET, SOCK_STREAM, 0); }
static SOCKET udp(void) { return socket(AF_INET, SOCK_DGRAM, 0); }
static void nonblock(SOCKET s, u_long on) { ioctlsocket(s, FIONBIO, &on); }
static struct sockaddr_in name_of(SOCKET s)
{
    struct sockaddr_in a = {0};
    int n = sizeof a;
    getsockname(s, (struct sockaddr *)&a, &n);
    return a;
}
static SOCKET listening(struct sockaddr_in *at)
{
    SOCKET s = tcp();
    struct sockaddr_in a = loop4(0);
    bind(s, (struct sockaddr *)&a, sizeof a);
    listen(s, 5);
    *at = name_of(s);
    return s;
}
/* 连着的一对 */
static void pair(SOCKET *c, SOCKET *d)
{
    struct sockaddr_in at;
    SOCKET l = listening(&at);
    *c = tcp();
    connect(*c, (struct sockaddr *)&at, sizeof at);
    *d = accept(l, NULL, NULL);
    closesocket(l);
}
/* 没人听的端口 */
static struct sockaddr_in nobody(void)
{
    SOCKET s = tcp();
    struct sockaddr_in a = loop4(0);
    bind(s, (struct sockaddr *)&a, sizeof a);
    a = name_of(s);
    closesocket(s);
    return a;
}
static void hard_close(SOCKET s)
{
    LINGER l = {1, 0};
    setsockopt(s, SOL_SOCKET, SO_LINGER, (char *)&l, sizeof l);
    closesocket(s);
}
/* select 看得到什么：r w e */
static const char *look(SOCKET s, int ms)
{
    static char out[8][32];
    static int at;
    char *o = out[at = (at + 1) & 7];
    struct timeval t = {ms / 1000, ms % 1000 * 1000};
    fd_set r, w, e;
    int n;
    FD_ZERO(&r); FD_ZERO(&w); FD_ZERO(&e);
    FD_SET(s, &r); FD_SET(s, &w); FD_SET(s, &e);
    n = select(0, &r, &w, &e, &t);
    if (n < 0) sprintf(o, "e%d", WSAGetLastError());
    else sprintf(o, "%d%s%s%s", n, FD_ISSET(s, &r) ? "r" : "", FD_ISSET(s, &w) ? "w" : "", FD_ISSET(s, &e) ? "e" : "");
    return o;
}
static const char *polled(SOCKET s, short events, int ms)
{
    static char out[8][32];
    static int at;
    char *o = out[at = (at + 1) & 7];
    WSAPOLLFD p = {s, events, 0};
    int n = WSAPoll(&p, 1, ms);
    sprintf(o, "%d:%x,e%d", n, (unsigned short)p.revents, n < 0 ? WSAGetLastError() : 0);
    return o;
}

static void creating(void)
{
    static const struct { int f, t, p; } one[] = {
        {AF_INET, SOCK_STREAM, 0}, {AF_INET, SOCK_STREAM, IPPROTO_TCP}, {AF_INET, SOCK_DGRAM, IPPROTO_UDP}, {AF_INET6, SOCK_STREAM, 0},
        {AF_INET6, SOCK_DGRAM, 0}, {AF_INET, SOCK_STREAM, IPPROTO_UDP}, {AF_INET, SOCK_DGRAM, IPPROTO_TCP}, {99, SOCK_STREAM, 0},
        {AF_INET, 99, 0}, {AF_INET, SOCK_STREAM, 99}, {0, SOCK_STREAM, 0}, {0, SOCK_STREAM, IPPROTO_TCP}, {AF_INET, 0, 0}, {AF_INET, 0, IPPROTO_UDP}, {0, 0, 0},
    };
    size_t i;
    for (i = 0; i < sizeof one / sizeof *one; i++) {
        SOCKET s = socket(one[i].f, one[i].t, one[i].p);
        if (s == INVALID_SOCKET) printf("Net/create_%d_%d_%d\te%d\n", one[i].f, one[i].t, one[i].p, WSAGetLastError());
        else {
            WSAPROTOCOL_INFOW info;
            int n = sizeof info, type = -1, tn = sizeof type;
            getsockopt(s, SOL_SOCKET, SO_PROTOCOL_INFOW, (char *)&info, &n);
            getsockopt(s, SOL_SOCKET, SO_TYPE, (char *)&type, &tn);
            printf("Net/create_%d_%d_%d\tok family=%d type=%d,%d protocol=%d\n", one[i].f, one[i].t, one[i].p, info.iAddressFamily, info.iSocketType, type, info.iProtocol);
            closesocket(s);
        }
    }
    {
        SOCKET s = tcp();
        DWORD flags = 0;
        GetHandleInformation((HANDLE)s, &flags);
        ANS("handle", "type=%lu flags=%lx wait=%lx", GetFileType((HANDLE)s), flags, WaitForSingleObject((HANDLE)s, 0));
        closesocket(s);
        ANS("closed_twice", "e%d", err(closesocket(s)));
        s = WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
        GetHandleInformation((HANDLE)s, &flags);
        ANS("no_inherit", "flags=%lx", flags);
        closesocket(s);
        ANS("bad_handle", "send=e%d recv=e%d ioctl=e%d", err(send(0x1230, "a", 1, 0)), err(recv(0x1230, (char *)&flags, 1, 0)), err(shutdown(0x1230, 1)));
    }
}

static void binding(void)
{
    SOCKET s = tcp(), t = tcp();
    struct sockaddr_in a = loop4(0), b;
    int n = sizeof b;
    ANS("name_unbound", "e%d", err(getsockname(s, (struct sockaddr *)&b, &n)));
    ANS("peer_unconnected", "e%d", err(getpeername(s, (struct sockaddr *)&b, &n)));
    ANS("listen_unbound", "e%d", err(listen(s, 5)));
    ANS("accept_not_listening", "e%d", accept(s, NULL, NULL) == INVALID_SOCKET ? WSAGetLastError() : 0);
    ANS("bind_short", "e%d", err(bind(s, (struct sockaddr *)&a, 8)));
    ANS("bind", "e%d", err(bind(s, (struct sockaddr *)&a, sizeof a)));
    ANS("bind_again", "e%d", err(bind(s, (struct sockaddr *)&a, sizeof a)));
    n = sizeof b;
    memset(&b, 0x55, sizeof b);
    getsockname(s, (struct sockaddr *)&b, &n);
    ANS("name_bound", "len=%d family=%d addr=%08lx port=%d zero=%d", n, b.sin_family, ntohl(b.sin_addr.s_addr), b.sin_port != 0, b.sin_zero[0]);
    n = 8;
    ANS("name_short", "e%d len=%d", err(getsockname(s, (struct sockaddr *)&a, &n)), n);
    ANS("bind_in_use", "e%d", err(bind(t, (struct sockaddr *)&b, sizeof b)));
    a = loop4(0);
    a.sin_addr.s_addr = htonl(0x01020304);
    ANS("bind_not_ours", "e%d", err(bind(t, (struct sockaddr *)&a, sizeof a)));
    a = loop4(0);
    a.sin_family = AF_INET6;
    ANS("bind_other_family", "e%d", err(bind(t, (struct sockaddr *)&a, sizeof a)));
    ANS("accept_bound_only", "e%d", accept(s, NULL, NULL) == INVALID_SOCKET ? WSAGetLastError() : 0);
    ANS("listen", "e%d again=e%d", err(listen(s, 5)), err(listen(s, 10)));
    {
        int on = -1;
        n = sizeof on;
        getsockopt(s, SOL_SOCKET, SO_ACCEPTCONN, (char *)&on, &n);
        ANS("acceptconn", "%d len=%d", on, n);
    }
    ANS("connect_listening", "e%d", err(connect(s, (struct sockaddr *)&b, sizeof b)));
    nonblock(s, 1);
    ANS("accept_nothing", "e%d", accept(s, NULL, NULL) == INVALID_SOCKET ? WSAGetLastError() : 0);
    closesocket(s);
    closesocket(t);
    /* 重用：两边都要 SO_REUSEADDR；独占的谁也进不来 */
    {
        SOCKET x = tcp(), y = tcp();
        int on = 1;
        struct sockaddr_in at = loop4(0);
        bind(x, (struct sockaddr *)&at, sizeof at);
        at = name_of(x);
        setsockopt(y, SOL_SOCKET, SO_REUSEADDR, (char *)&on, sizeof on);
        ANS("reuse_over_plain", "e%d", err(bind(y, (struct sockaddr *)&at, sizeof at)));
        closesocket(x);
        closesocket(y);
        x = tcp(), y = tcp();
        at = loop4(0);
        setsockopt(x, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (char *)&on, sizeof on);
        bind(x, (struct sockaddr *)&at, sizeof at);
        at = name_of(x);
        setsockopt(y, SOL_SOCKET, SO_REUSEADDR, (char *)&on, sizeof on);
        ANS("reuse_over_exclusive", "e%d", err(bind(y, (struct sockaddr *)&at, sizeof at)));
        closesocket(x);
        closesocket(y);
        x = tcp(), y = tcp();
        at = loop4(0);
        setsockopt(x, SOL_SOCKET, SO_REUSEADDR, (char *)&on, sizeof on);
        setsockopt(y, SOL_SOCKET, SO_REUSEADDR, (char *)&on, sizeof on);
        bind(x, (struct sockaddr *)&at, sizeof at);
        at = name_of(x);
        ANS("reuse_both", "e%d", err(bind(y, (struct sockaddr *)&at, sizeof at)));
        ANS("reuse_then_exclusive", "e%d", err(setsockopt(y, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (char *)&on, sizeof on)));
        closesocket(x);
        closesocket(y);
    }
}

static void unconnected(void)
{
    SOCKET s = tcp();
    char b[8];
    u_long n = 77;
    ioctlsocket(s, FIONREAD, &n);
    ANS("fresh_fionread", "n=%lu", n);
    ANS("fresh", "recv=e%d send=e%d shut=e%d select=%s poll=%s", err(recv(s, b, 8, 0)), err(send(s, "a", 1, 0)), err(shutdown(s, SD_SEND)), look(s, 20), polled(s, POLLIN | POLLOUT, 20));
    ANS("select_nothing", "e%d", err(select(0, NULL, NULL, NULL, NULL)));
    closesocket(s);
}

static void connecting(void)
{
    struct sockaddr_in at, a;
    SOCKET l = listening(&at), c = tcp(), d;
    int n = sizeof a, e, en = sizeof e;
    char b[16];
    fd_set w;
    struct timeval five = {5, 0};
    nonblock(c, 1);
    e = err(connect(c, (struct sockaddr *)&at, sizeof at));
    FD_ZERO(&w); FD_SET(c, &w);
    select(0, NULL, &w, NULL, &five);
    ANS("connect_nonblock", "e%d then=%s again=e%d", e, look(c, 100), err(connect(c, (struct sockaddr *)&at, sizeof at)));
    d = accept(l, (struct sockaddr *)&a, &n);
    ANS("accept", "ok=%d len=%d family=%d same_port=%d", d != INVALID_SOCKET, n, a.sin_family, a.sin_port == name_of(c).sin_port);
    n = sizeof a;
    getpeername(c, (struct sockaddr *)&a, &n);
    ANS("peer", "len=%d same=%d", n, a.sin_port == at.sin_port);
    ANS("nothing_yet", "recv=e%d", err(recv(c, b, 8, 0)));
    send(d, "hello", 5, 0);
    Sleep(50);
    ANS("ready", "%s poll=%s", look(c, 1000), polled(c, POLLIN | POLLOUT, 0));
    {
        u_long k = 0;
        ioctlsocket(c, FIONREAD, &k);
        ANS("fionread", "%lu", k);
    }
    memset(b, 0, sizeof b);
    n = recv(c, b, 3, MSG_PEEK);
    ANS("peek", "%d %.5s", n, b);
    ANS("recv_part", "%d", recv(c, b, 3, 0));
    ANS("recv_rest", "%d", recv(c, b, 16, 0));
    ANS("bad_buffer_nothing", "recv=e%d", err(recv(c, NULL, 8, 0)));
    ANS("bad_buffer", "send=e%d", err(send(c, (char *)16, 8, 0)));
    ANS("zero", "send=%d", send(c, b, 0, 0));
    shutdown(d, SD_SEND);
    send(d, "", 0, 0);
    Sleep(50);
    ANS("peer_shut", "%s poll=%s", look(c, 1000), polled(c, POLLIN | POLLOUT, 0));
    n = recv(c, b, 8, 0);
    ANS("peer_shut_recv", "recv=%d again=%d", n, recv(c, b, 8, 0));
    ANS("send_after_peer_shut", "%d", send(c, "x", 1, 0));
    n = err(shutdown(c, SD_SEND));
    e = err(send(c, "x", 1, 0));
    ANS("own_shut", "e%d send=e%d again=e%d", n, e, err(shutdown(c, SD_SEND)));
    ANS("both_shut", "%s poll=%s", look(c, 100), polled(c, POLLIN | POLLOUT, 0));
    closesocket(c);
    closesocket(d);
    /* 自己关了收 */
    pair(&c, &d);
    nonblock(c, 1);
    n = err(shutdown(c, SD_RECEIVE));
    e = err(recv(c, b, 8, 0));
    ANS("shut_receive", "e%d recv=e%d send=%d", n, e, send(c, "x", 1, 0));
    ANS("shut_receive_look", "%s poll=%s", look(c, 50), polled(c, POLLIN | POLLOUT, 0));
    closesocket(c);
    closesocket(d);
    /* 对面硬关 */
    pair(&c, &d);
    hard_close(d);
    Sleep(50);
    ANS("reset", "%s poll=%s", look(c, 1000), polled(c, POLLIN | POLLOUT, 0));
    n = err(recv(c, b, 8, 0));
    e = err(recv(c, b, 8, 0));
    ANS("reset_recv", "recv=e%d again=e%d send=e%d", n, e, err(send(c, "x", 1, 0)));
    getsockopt(c, SOL_SOCKET, SO_ERROR, (char *)&e, &en);
    ANS("reset_so_error", "%d", e);
    closesocket(c);
    /* 硬关以前发来的还在不在 */
    pair(&c, &d);
    nonblock(c, 1);
    send(d, "left", 4, 0);
    Sleep(50);
    hard_close(d);
    Sleep(50);
    ANS("reset_with_data", "%s recv=e%d", look(c, 1000), err(recv(c, b, 8, 0)));
    closesocket(c);
    /* 发、对面已经关了（没读我们的） */
    pair(&c, &d);
    nonblock(c, 1);
    closesocket(d);
    Sleep(50);
    n = send(c, "x", 1, 0);
    Sleep(50);
    e = err(send(c, "x", 1, 0));
    ANS("send_to_closed", "%d then=e%d recv=e%d", n, e, err(recv(c, b, 8, 0)));
    closesocket(c);
    closesocket(l);
    /* 没人听 */
    at = nobody();
    c = tcp();
    ANS("refused", "e%d", err(connect(c, (struct sockaddr *)&at, sizeof at)));
    closesocket(c);
    c = tcp();
    nonblock(c, 1);
    e = err(connect(c, (struct sockaddr *)&at, sizeof at));
    {
        fd_set x;
        int r;
        FD_ZERO(&x); FD_SET(c, &x);
        r = select(0, NULL, NULL, &x, &five);
        ANS("refused_nonblock", "e%d select=%d %s poll=%s", e, r, look(c, 20), polled(c, POLLIN | POLLOUT, 20));
    }
    e = -1;
    getsockopt(c, SOL_SOCKET, SO_ERROR, (char *)&e, &en);
    ANS("refused_so_error", "%d", e);
    e = -1;
    getsockopt(c, SOL_SOCKET, SO_ERROR, (char *)&e, &en);
    ANS("refused_so_error_again", "%d", e);
    closesocket(c);
    /* 不成以后同一个套接字再连 */
    c = tcp();
    connect(c, (struct sockaddr *)&at, sizeof at);
    l = listening(&a);
    ANS("reconnect_after_refused", "e%d", err(connect(c, (struct sockaddr *)&a, sizeof a)));
    ANS("connect_connected", "e%d", err(connect(c, (struct sockaddr *)&a, sizeof a)));
    closesocket(c);
    c = tcp();
    a.sin_addr.s_addr = 0;
    ANS("connect_any", "e%d", err(connect(c, (struct sockaddr *)&a, sizeof a)));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = 0;
    ANS("connect_port_0", "e%d", err(connect(c, (struct sockaddr *)&a, sizeof a)));
    closesocket(c);
    closesocket(l);
}

struct blocked { SOCKET s; int what; int e; HANDLE in; };
static DWORD CALLBACK blocked_thread(void *p)
{
    struct blocked *b = p;
    char x[8];
    struct sockaddr_in from;
    int n = sizeof from;
    fd_set r;
    SetEvent(b->in);
    switch (b->what) {
    case 0: b->e = err(recv(b->s, x, 8, 0)); break;
    case 1: b->e = accept(b->s, NULL, NULL) == INVALID_SOCKET ? WSAGetLastError() : 0; break;
    case 2: b->e = err(recvfrom(b->s, x, 8, 0, (struct sockaddr *)&from, &n)); break;
    case 3: FD_ZERO(&r); FD_SET(b->s, &r); n = select(0, &r, NULL, NULL, NULL); b->e = n < 0 ? WSAGetLastError() : 1000 + n; break;
    }
    return 0;
}
static int close_under(SOCKET s, int what, int how)
{
    struct blocked b = {s, what, -1, CreateEventW(NULL, 0, 0, NULL)};
    HANDLE t = CreateThread(NULL, 0, blocked_thread, &b, 0, NULL);
    WaitForSingleObject(b.in, 5000);
    Sleep(100);
    if (how) shutdown(s, SD_BOTH); else closesocket(s);
    if (WaitForSingleObject(t, 3000)) b.e = -2;

    CloseHandle(t);
    if (how) closesocket(s);
    return b.e;
}
static void blocking(void)
{
    SOCKET c, d;
    struct sockaddr_in at;
    DWORD ms = 100, t0;
    int e, n;
    char b[8];
    pair(&c, &d);
    ANS("close_under_recv", "e%d", close_under(c, 0, 0));
    closesocket(d);
    pair(&c, &d);
    ANS("shutdown_under_recv", "e%d", close_under(c, 0, 1));
    closesocket(d);
    c = listening(&at);
    ANS("close_under_accept", "e%d", close_under(c, 1, 0));
    c = udp();
    at = loop4(0);
    bind(c, (struct sockaddr *)&at, sizeof at);
    ANS("close_under_recvfrom", "e%d", close_under(c, 2, 0));
    pair(&c, &d);
    ANS("close_under_select", "e%d", close_under(c, 3, 0));
    closesocket(d);
    pair(&c, &d);
    ANS("set_rcvtimeo", "e%d", err(setsockopt(c, SOL_SOCKET, SO_RCVTIMEO, (char *)&ms, sizeof ms)));
    t0 = GetTickCount();
    e = err(recv(c, b, 8, 0));
    t0 = GetTickCount() - t0;
    n = sizeof ms;
    ms = 0;
    getsockopt(c, SOL_SOCKET, SO_RCVTIMEO, (char *)&ms, &n);
    ANS("rcvtimeo", "e%d waited=%d get=%lu len=%d", e, t0 >= 90 && t0 < 1500, ms, n);
    closesocket(c);
    closesocket(d);
}

static void events(void)
{
    struct sockaddr_in at;
    SOCKET l = listening(&at), c = tcp(), d;
    HANDLE ev = WSACreateEvent();
    WSANETWORKEVENTS ne;
    char b[16];
    int e, i;
#define ENUM(name) (memset(&ne, 0, sizeof ne), i = (int)WaitForSingleObject(ev, 1000), e = err(WSAEnumNetworkEvents(c, ev, &ne)), \
    ANS(name, "wait=%x e%d events=%lx codes=%d,%d,%d,%d after=%lx", i, e, ne.lNetworkEvents, ne.iErrorCode[FD_READ_BIT], ne.iErrorCode[FD_WRITE_BIT], ne.iErrorCode[FD_CONNECT_BIT], ne.iErrorCode[FD_CLOSE_BIT], WaitForSingleObject(ev, 0)))
    ANS("event_select", "e%d", err(WSAEventSelect(c, ev, FD_READ | FD_WRITE | FD_CONNECT | FD_CLOSE)));
    ANS("event_fresh", "%lx", WaitForSingleObject(ev, 20));
    {
        u_long off = 0;
        ANS("event_block_again", "e%d", err(ioctlsocket(c, FIONBIO, &off)));
    }
    ANS("event_connect", "e%d", err(connect(c, (struct sockaddr *)&at, sizeof at)));
    d = accept(l, NULL, NULL);
    Sleep(50);
    ENUM("event_connected");
    ENUM("event_quiet");
    send(d, "abcd", 4, 0);
    Sleep(50);
    ENUM("event_read");
    ANS("event_read_kept", "%lx", WaitForSingleObject(ev, 20));
    i = recv(c, b, 2, 0);
    ANS("event_read_part", "%d now=%lx", i, WaitForSingleObject(ev, 100));
    ENUM("event_read_more");
    i = recv(c, b, 16, 0);
    ANS("event_read_rest", "%d now=%lx", i, WaitForSingleObject(ev, 20));
    ANS("event_would_block", "e%d", err(recv(c, b, 16, 0)));
    send(d, "z", 1, 0);
    closesocket(d);
    Sleep(50);
    ENUM("event_read_then_close");
    i = recv(c, b, 16, 0);
    ANS("event_last", "%d now=%lx", i, WaitForSingleObject(ev, 100));
    ENUM("event_close");
    closesocket(c);
    /* 不成的连接 */
    at = nobody();
    c = tcp();
    WSAResetEvent(ev);
    WSAEventSelect(c, ev, FD_CONNECT | FD_WRITE | FD_CLOSE);
    connect(c, (struct sockaddr *)&at, sizeof at);
    WaitForSingleObject(ev, 5000);
    ENUM("event_refused");
    closesocket(c);
    /* 收到的连接照着听的那个 */
    at = name_of(l);
    WSAResetEvent(ev);
    WSAEventSelect(l, ev, FD_ACCEPT | FD_READ | FD_CLOSE);
    c = tcp();
    connect(c, (struct sockaddr *)&at, sizeof at);
    WaitForSingleObject(ev, 1000);
    memset(&ne, 0, sizeof ne);
    WSAEnumNetworkEvents(l, ev, &ne);
    ANS("event_accept", "%lx", ne.lNetworkEvents);
    d = accept(l, NULL, NULL);
    send(c, "q", 1, 0);
    i = WaitForSingleObject(ev, 1000);
    memset(&ne, 0, sizeof ne);
    WSAEnumNetworkEvents(d, ev, &ne);
    e = recv(d, b, 4, 0);
    ANS("event_inherited", "wait=%x %lx recv=%d then=e%d", i, ne.lNetworkEvents, e, err(recv(d, b, 4, 0)));
    closesocket(d);
    closesocket(c);
    closesocket(l);
    /* 已经有数据了才要 */
    pair(&c, &d);
    send(d, "1", 1, 0);
    Sleep(50);
    WSAResetEvent(ev);
    WSAEventSelect(c, ev, FD_READ | FD_WRITE | FD_CLOSE);
    ENUM("event_late");
    WSAEventSelect(c, NULL, 0);
    e = recv(c, b, 4, 0);
    ANS("event_off", "recv=%d then=e%d", e, err(recv(c, b, 4, 0)));
    closesocket(c);
    closesocket(d);
    WSACloseEvent(ev);
}

static HANDLE port;
static const char *packet(DWORD ms)
{
    static char out[8][96];
    static int at;
    char *o = out[at = (at + 1) & 7];
    DWORD n = 99;
    ULONG_PTR key = 99;
    OVERLAPPED *ov = NULL;
    BOOL ok = GetQueuedCompletionStatus(port, &n, &key, &ov, ms);
    DWORD e = ok ? 0 : GetLastError();
    if (!ok && !ov) sprintf(o, "none,e%lu", e);
    else sprintf(o, "ok=%d,e%lu,n=%lu,key=%d,st=%lx", ok, e, n, (int)key, (unsigned long)ov->Internal);
    return o;
}
static int over(int r) { return r == SOCKET_ERROR ? WSAGetLastError() : 0; }
static void overlapped(void)
{
    SOCKET c, d;
    OVERLAPPED ov, o2;
    char b[64], b2[8];
    WSABUF w = {sizeof b, b}, w0 = {0, b}, two[2] = {{3, b2}, {4, b}};
    DWORD n = 77, flags = 0;
    int e;
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    pair(&c, &d);
    CreateIoCompletionPort((HANDLE)c, port, 5, 0);
    memset(&ov, 0, sizeof ov);
    e = over(WSARecv(c, &w, 1, &n, &flags, &ov, NULL));
    ANS("over_pending", "e%d st=%lx none=%s", e, (unsigned long)ov.Internal, packet(20));
    send(d, "hello", 5, 0);
    {
        const char *p = packet(2000);
        ANS("over_done", "%s data=%.5s", p, b);
    }
    {
        BOOL r = WSAGetOverlappedResult(c, &ov, &n, FALSE, &flags);
        ANS("over_result", "%d n=%lu flags=%lx", r, n, flags);
    }
    send(d, "abcdef", 6, 0);
    Sleep(50);
    memset(&ov, 0, sizeof ov);
    flags = 0;
    n = 77;
    e = over(WSARecv(c, two, 2, &n, &flags, &ov, NULL));
    {
        const char *p = packet(1000);
        ANS("over_at_once", "e%d n=%lu %s data=%.3s,%.3s", e, n, p, b2, b);
    }
    /* 0 字节的收：有数据了才成 */
    memset(&ov, 0, sizeof ov);
    flags = 0;
    e = over(WSARecv(c, &w0, 1, NULL, &flags, &ov, NULL));
    ANS("over_zero", "e%d none=%s", e, packet(20));
    send(d, "zz", 2, 0);
    {
        const char *p = packet(2000);
        ANS("over_zero_done", "%s left=%d", p, recv(c, b, 64, 0));
    }
    /* 撤 */
    memset(&ov, 0, sizeof ov);
    memset(&o2, 0, sizeof o2);
    flags = 0;
    WSARecv(c, &w, 1, NULL, &flags, &ov, NULL);
    e = CancelIoEx((HANDLE)c, &o2);
    ANS("cancel_other", "%d e%lu", e, GetLastError());
    e = CancelIoEx((HANDLE)c, &ov);
    ANS("cancel", "%d %s", e, packet(2000));
    e = CancelIoEx((HANDLE)c, NULL);
    ANS("cancel_nothing", "%d e%lu", e, GetLastError());
    memset(&ov, 0, sizeof ov);
    WSARecv(c, &w, 1, NULL, &flags, &ov, NULL);
    e = CancelIo((HANDLE)c);
    ANS("cancel_io", "%d %s", e, packet(2000));
    /* 两个排着，按先后 */
    memset(&ov, 0, sizeof ov);
    memset(&o2, 0, sizeof o2);
    WSARecv(c, &two[0], 1, NULL, &flags, &ov, NULL);
    WSARecv(c, &two[1], 1, NULL, &flags, &o2, NULL);
    send(d, "1234567", 7, 0);
    {
        const char *p1 = packet(1000), *p2 = packet(1000);
        ANS("over_two", "%s %s data=%.3s,%.4s", p1, p2, b2, b);
    }
    /* 发 */
    memset(&ov, 0, sizeof ov);
    w.len = 5;
    e = over(WSASend(c, &w, 1, &n, 0, &ov, NULL));
    ANS("over_send", "e%d %s", e == WSA_IO_PENDING ? 0 : e, packet(1000));
    /* 对面关了 */
    memset(&ov, 0, sizeof ov);
    w.len = sizeof b;
    WSARecv(c, &w, 1, NULL, &flags, &ov, NULL);
    shutdown(d, SD_SEND);
    ANS("over_eof", "%s", packet(1000));
    memset(&ov, 0, sizeof ov);
    hard_close(d);
    Sleep(50);
    e = over(WSARecv(c, &w, 1, NULL, &flags, &ov, NULL));
    ANS("over_after_reset", "e%d %s", e, packet(50));
    closesocket(c);
    /* 等着的时候对面硬关 */
    pair(&c, &d);
    CreateIoCompletionPort((HANDLE)c, port, 6, 0);
    memset(&ov, 0, sizeof ov);
    WSARecv(c, &w, 1, NULL, &flags, &ov, NULL);
    hard_close(d);
    ANS("over_reset", "%s", packet(1000));
    closesocket(c);
    /* 等着的时候自己关 */
    pair(&c, &d);
    CreateIoCompletionPort((HANDLE)c, port, 7, 0);
    memset(&ov, 0, sizeof ov);
    WSARecv(c, &w, 1, NULL, &flags, &ov, NULL);
    closesocket(c);
    ANS("over_own_close", "%s", packet(1000));
    closesocket(d);
    /* 成了不要包 */
    pair(&c, &d);
    CreateIoCompletionPort((HANDLE)c, port, 8, 0);
    SetFileCompletionNotificationModes((HANDLE)c, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
    send(d, "k", 1, 0);
    Sleep(50);
    memset(&ov, 0, sizeof ov);
    e = over(WSARecv(c, &w, 1, &n, &flags, &ov, NULL));
    ANS("over_skip", "e%d n=%lu %s", e, n, packet(50));
    /* 不阻塞的照样等 */
    nonblock(c, 1);
    memset(&ov, 0, sizeof ov);
    e = over(WSARecv(c, &w, 1, &n, &flags, &ov, NULL));
    ANS("over_nonblock", "e%d", e);
    send(d, "k", 1, 0);
    ANS("over_nonblock_done", "%s", packet(1000));
    /* 事件，没有端口 */
    closesocket(c);
    closesocket(d);
    pair(&c, &d);
    memset(&ov, 0, sizeof ov);
    ov.hEvent = CreateEventW(NULL, TRUE, TRUE, NULL);
    e = over(WSARecv(c, &w, 1, NULL, &flags, &ov, NULL));
    {
        DWORD wait = WaitForSingleObject(ov.hEvent, 0);
        BOOL r = WSAGetOverlappedResult(c, &ov, &n, FALSE, &flags);
        ANS("over_event", "e%d wait=%lx result=%d,e%d", e, wait, r, WSAGetLastError());
    }
    send(d, "ev", 2, 0);
    {
        DWORD wait = WaitForSingleObject(ov.hEvent, 1000);
        BOOL r = WSAGetOverlappedResult(c, &ov, &n, TRUE, &flags);
        ANS("over_event_done", "wait=%lx result=%d n=%lu", wait, r, n);
    }
    CloseHandle(ov.hEvent);
    /* 没有事件：等套接字自己 */
    memset(&ov, 0, sizeof ov);
    WSARecv(c, &w, 1, NULL, &flags, &ov, NULL);
    ANS("over_handle", "wait=%lx", WaitForSingleObject((HANDLE)c, 20));
    send(d, "ev", 2, 0);
    {
        BOOL r = WSAGetOverlappedResult(c, &ov, &n, TRUE, &flags);
        ANS("over_handle_done", "result=%d n=%lu wait=%lx", r, n, WaitForSingleObject((HANDLE)c, 0));
    }
    send(d, "ev", 2, 0);
    Sleep(50);
    memset(&ov, 0, sizeof ov);
    e = over(WSARecv(c, &w, 1, NULL, &flags, &ov, NULL));
    ANS("over_handle_at_once", "e%d wait=%lx", e, WaitForSingleObject((HANDLE)c, 0));
    closesocket(c);
    closesocket(d);
}

static volatile LONG called;
static DWORD called_e, called_n;
static void CALLBACK routine(DWORD e, DWORD n, LPWSAOVERLAPPED o, DWORD f) { (void)o; (void)f; called++; called_e = e; called_n = n; }
static void routines(void)
{
    SOCKET c, d;
    OVERLAPPED ov;
    char b[8];
    WSABUF w = {sizeof b, b};
    DWORD n = 0, flags = 0, r;
    int e;
    pair(&c, &d);
    memset(&ov, 0, sizeof ov);
    e = over(WSARecv(c, &w, 1, &n, &flags, &ov, routine));
    send(d, "abc", 3, 0);
    Sleep(50);
    ANS("routine", "e%d before=%ld", e, called);
    r = SleepEx(1000, TRUE);
    ANS("routine_ran", "sleep=%lx ran=%ld e%lu n=%lu", r, called, called_e, called_n);
    send(d, "de", 2, 0);
    Sleep(50);
    called = 0;
    memset(&ov, 0, sizeof ov);
    e = over(WSARecv(c, &w, 1, &n, &flags, &ov, routine));
    r = SleepEx(0, TRUE);
    ANS("routine_at_once", "e%d n=%lu sleep=%lx ran=%ld", e, n, r, called);
    called = 0;
    memset(&ov, 0, sizeof ov);
    WSARecv(c, &w, 1, &n, &flags, &ov, routine);
    CancelIoEx((HANDLE)c, &ov);
    r = SleepEx(1000, TRUE);
    ANS("routine_cancel", "sleep=%lx ran=%ld e%lu", r, called, called_e);
    closesocket(c);
    closesocket(d);
}

static void extended(void)
{
    struct sockaddr_in at, any = loop4(0), *la, *ra;
    SOCKET l = listening(&at), c = tcp(), d = tcp();
    OVERLAPPED ov, o2;
    char b[256];
    DWORD n = 0, flags = 0;
    int e, ln, rn;
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    CreateIoCompletionPort((HANDLE)l, port, 1, 0);
    CreateIoCompletionPort((HANDLE)c, port, 2, 0);
    memset(&ov, 0, sizeof ov);
    memset(&o2, 0, sizeof o2);
    e = accept_ex(l, d, b, 0, sizeof any + 16, sizeof any + 16, &n, &ov) ? 0 : WSAGetLastError();
    ANS("acceptex", "e%d", e);
    e = connect_ex(c, (struct sockaddr *)&at, sizeof at, NULL, 0, &n, &o2) ? 0 : WSAGetLastError();
    ANS("connectex_unbound", "e%d", e);
    bind(c, (struct sockaddr *)&any, sizeof any);
    memset(&o2, 0, sizeof o2);
    e = connect_ex(c, (struct sockaddr *)&at, sizeof at, (void *)"hi", 2, &n, &o2) ? 0 : WSAGetLastError();
    {
        char s1[96], s2[96];
        strcpy(s1, packet(2000));
        strcpy(s2, packet(2000));
        if (strstr(s1, "key=2")) { char t[96]; strcpy(t, s1); strcpy(s1, s2); strcpy(s2, t); }
        ANS("connectex", "e%d accept=%s connect=%s", e, s1, s2);
    }
    accept_addrs(b, 0, sizeof any + 16, sizeof any + 16, (struct sockaddr **)&la, &ln, (struct sockaddr **)&ra, &rn);
    ANS("acceptex_addrs", "local=%d,%d remote=%d,%d", ln, la->sin_port == at.sin_port, rn, ra->sin_port == name_of(c).sin_port);
    ANS("update_accept", "e%d", err(setsockopt(d, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&l, sizeof l)));
    ANS("update_connect", "e%d", err(setsockopt(c, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0)));
    n = 0;
    e = recv(d, b, sizeof b, 0);
    ANS("connectex_data", "%d %.2s", e, b);
    {
        int secs = -5, sn = sizeof secs;
        SOCKET f = tcp();
        getsockopt(d, SOL_SOCKET, SO_CONNECT_TIME, (char *)&secs, &sn);
        n = 0;
        sn = sizeof n;
        getsockopt(f, SOL_SOCKET, SO_CONNECT_TIME, (char *)&n, &sn);
        ANS("connect_time", "%d fresh=%lx", secs >= 0 && secs < 5, n);
        closesocket(f);
    }
    memset(&ov, 0, sizeof ov);
    e = disconnect_ex(c, &ov, 0, 0) ? 0 : WSAGetLastError();
    ANS("disconnectex", "e%d peer=%d", e == WSA_IO_PENDING ? 0 : e, recv(d, b, 8, 0));
    packet(1000);
    closesocket(c);
    closesocket(d);
    /* 带头一批数据的 */
    d = tcp();
    c = tcp();
    memset(&ov, 0, sizeof ov);
    accept_ex(l, d, b, 100, sizeof any + 16, sizeof any + 16, &n, &ov);
    connect(c, (struct sockaddr *)&at, sizeof at);
    ANS("acceptex_waits_data", "%s", packet(100));
    send(c, "first", 5, 0);
    {
        const char *p = packet(1000);
        ANS("acceptex_data", "%s %.5s", p, b);
    }
    closesocket(c);
    closesocket(d);
    /* 连不上 */
    c = tcp();
    CreateIoCompletionPort((HANDLE)c, port, 3, 0);
    bind(c, (struct sockaddr *)&any, sizeof any);
    any = nobody();
    memset(&ov, 0, sizeof ov);
    connect_ex(c, (struct sockaddr *)&any, sizeof any, NULL, 0, &n, &ov);
    ANS("connectex_refused", "%s", packet(5000));
    closesocket(c);
    /* 等着接的时候关 */
    d = tcp();
    memset(&ov, 0, sizeof ov);
    accept_ex(l, d, b, 0, sizeof any + 16, sizeof any + 16, &n, &ov);
    closesocket(l);
    ANS("acceptex_close", "%s", packet(1000));
    closesocket(d);
    (void)flags;
    /* TransmitFile */
    {
        char path[MAX_PATH], tail[] = "tail";
        HANDLE f;
        TRANSMIT_FILE_BUFFERS tf = {(void *)"head", 4, tail, 4};
        int got = 0, r;
        GetTempPathA(MAX_PATH, path);
        strcat(path, "keainie-net.bin");
        f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
        WriteFile(f, "0123456789", 10, &n, NULL);
        SetFilePointer(f, 2, NULL, FILE_BEGIN);
        pair(&c, &d);
        e = transmit_file(c, f, 0, 0, NULL, &tf, 0) ? 0 : WSAGetLastError();
        shutdown(c, SD_SEND);
        memset(b, 0, sizeof b);
        while ((r = recv(d, b + got, sizeof b - got, 0)) > 0) got += r;
        ANS("transmit", "e%d got=%d %s", e, got, b);
        CloseHandle(f);
        closesocket(c);
        closesocket(d);
    }
}

static void datagrams(void)
{
    SOCKET a = udp(), b = udp();
    struct sockaddr_in at = loop4(0), from;
    int n = sizeof from, r;
    char buf[16];
    u_long k = 99;
    DWORD flags = 0, got = 0;
    WSABUF w = {3, buf};
    ANS("udp_recv_unbound", "e%d", err(recvfrom(a, buf, 8, 0, (struct sockaddr *)&from, &n)));
    ANS("udp_fresh_select", "%s", look(a, 20));
    bind(a, (struct sockaddr *)&at, sizeof at);
    at = name_of(a);
    ANS("udp_send", "%d", sendto(b, "12345", 5, 0, (struct sockaddr *)&at, sizeof at));
    ANS("udp_bound_by_send", "%d", name_of(b).sin_port != 0);
    sendto(b, "", 0, 0, (struct sockaddr *)&at, sizeof at);
    sendto(b, "xy", 2, 0, (struct sockaddr *)&at, sizeof at);
    ANS("udp_select", "%s", look(a, 1000));
    ioctlsocket(a, FIONREAD, &k);
    ANS("udp_fionread", "%lu", k);
    n = sizeof from;
    r = WSARecvFrom(a, &w, 1, &got, &flags, (struct sockaddr *)&from, &n, NULL, NULL);
    ANS("udp_too_long", "e%d got=%lu flags=%lx %.3s", err(r), got, flags, buf);
    ANS("udp_empty", "%d", recvfrom(a, buf, 8, 0, (struct sockaddr *)&from, &n));
    r = recvfrom(a, buf, 8, 0, (struct sockaddr *)&from, &n);
    ANS("udp_next", "%d from=%d len=%d", r, from.sin_port != 0, n);
    r = err(connect(b, (struct sockaddr *)&at, sizeof at));
    ANS("udp_connect", "e%d send=%d", r, send(b, "c", 1, 0));
    recv(a, buf, 8, 0);
    /* 定了对面的：别人发来的收不到；连到全 0 就不要对面了 */
    {
        SOCKET other = udp();
        struct sockaddr_in to = loop4(0), none;
        memset(&none, 0, sizeof none);
        none.sin_family = AF_INET;
        to.sin_port = name_of(b).sin_port;
        sendto(other, "no", 2, 0, (struct sockaddr *)&to, sizeof to);
        ANS("udp_only_peer", "%s", look(b, 100));
        r = err(connect(b, (struct sockaddr *)&none, sizeof none));
        ANS("udp_disconnect", "e%d send=e%d", r, err(send(b, "c", 1, 0)));
        connect(b, (struct sockaddr *)&at, sizeof at);
        closesocket(other);
    }
    /* 等着的时候关：重叠的 */
    {
        SOCKET o = udp();
        OVERLAPPED ov;
        struct sockaddr_in l0 = loop4(0);
        port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
        bind(o, (struct sockaddr *)&l0, sizeof l0);
        CreateIoCompletionPort((HANDLE)o, port, 1, 0);
        memset(&ov, 0, sizeof ov);
        flags = 0;
        WSARecv(o, &w, 1, NULL, &flags, &ov, NULL);
        closesocket(o);
        ANS("udp_over_close", "%s", packet(1000));
        o = udp();
        bind(o, (struct sockaddr *)&l0, sizeof l0);
        CreateIoCompletionPort((HANDLE)o, port, 2, 0);
        l0 = name_of(o);
        memset(&ov, 0, sizeof ov);
        WSARecv(o, &w, 1, NULL, &flags, &ov, NULL);
        sendto(b, "12345", 5, 0, (struct sockaddr *)&l0, sizeof l0);
        ANS("udp_over_not_peer", "%s", packet(100));
        sendto(a, "12345", 5, 0, (struct sockaddr *)&l0, sizeof l0);
        ANS("udp_over_too_long", "%s flags=%lx", packet(1000), ov.Offset);
        closesocket(o);
    }
    /* WSARecvMsg：到哪个地址、哪块网卡；放不下的 */
    {
        LPFN_WSARECVMSG recvmsg;
        GUID id = WSAID_WSARECVMSG;
        char control[128];
        WSAMSG m;
        WSACMSGHDR *h;
        int on = 1;
        DWORD got = 0;
        SOCKET o = udp();
        struct sockaddr_in l0 = loop4(0);
        bind(o, (struct sockaddr *)&l0, sizeof l0);
        l0 = name_of(o);
        r = err(setsockopt(o, IPPROTO_IP, IP_PKTINFO, (char *)&on, sizeof on));
        WSAIoctl(o, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &recvmsg, sizeof recvmsg, &got, NULL, NULL);
        sendto(a, "12345", 5, 0, (struct sockaddr *)&l0, sizeof l0);
        memset(&m, 0, sizeof m);
        m.name = (struct sockaddr *)&from;
        m.namelen = sizeof from;
        m.lpBuffers = &w;
        m.dwBufferCount = 1;
        m.Control.buf = control;
        m.Control.len = sizeof control;
        w.len = 8;
        {
            int e = err(recvmsg(o, &m, &got, NULL, NULL));
            h = WSA_CMSG_FIRSTHDR(&m);
            ANS("recvmsg", "opt=e%d e%d n=%lu flags=%lx control=%lu namelen=%d", r, e, got, m.dwFlags, m.Control.len, m.namelen);
            if (h) ANS("recvmsg_control", "len=%d level=%d type=%d addr=%08lx if=%d", (int)h->cmsg_len, h->cmsg_level, h->cmsg_type, ntohl(*(u_long *)WSA_CMSG_DATA(h)), ((int *)WSA_CMSG_DATA(h))[1] != 0);
        }
        sendto(a, "12345", 5, 0, (struct sockaddr *)&l0, sizeof l0);
        w.len = 3;
        m.Control.len = 8;
        m.dwFlags = 0;
        {
            int e = err(recvmsg(o, &m, &got, NULL, NULL));
            ANS("recvmsg_cut", "e%d n=%lu flags=%lx control=%lu", e, got, m.dwFlags, m.Control.len);
        }
        closesocket(o);
    }
    ANS("udp_send_unconnected", "e%d", err(send(a, "c", 1, 0)));
    ANS("udp_listen", "e%d", err(listen(a, 5)));
    {
        char *big = calloc(1, 70000);
        ANS("udp_big", "%d", sendto(b, big, 65507, 0, (struct sockaddr *)&at, sizeof at));
        ANS("udp_big_got", "%d", recv(a, big, 70000, 0));
        ANS("udp_bigger", "e%d", err(sendto(b, big, 65508, 0, (struct sockaddr *)&at, sizeof at)));
        free(big);
    }
    closesocket(a);
    /* 没人收的端口：下一次收答 10054 */
    a = udp();
    at = loop4(0);
    bind(a, (struct sockaddr *)&at, sizeof at);
    at = nobody();
    sendto(a, "x", 1, 0, (struct sockaddr *)&at, sizeof at);
    Sleep(50);
    nonblock(a, 1);
    r = err(recvfrom(a, buf, 8, 0, NULL, NULL));
    ANS("udp_unreachable", "e%d then=e%d", r, err(recvfrom(a, buf, 8, 0, NULL, NULL)));
    closesocket(a);
    closesocket(b);
}

static void options(void)
{
    static const struct { const char *name; int level, opt; } one[] = {
        {"SO_RCVBUF", SOL_SOCKET, SO_RCVBUF}, {"SO_SNDBUF", SOL_SOCKET, SO_SNDBUF}, {"SO_KEEPALIVE", SOL_SOCKET, SO_KEEPALIVE},
        {"SO_LINGER", SOL_SOCKET, SO_LINGER}, {"SO_DONTLINGER", SOL_SOCKET, SO_DONTLINGER}, {"SO_REUSEADDR", SOL_SOCKET, SO_REUSEADDR},
        {"SO_EXCLUSIVEADDRUSE", SOL_SOCKET, SO_EXCLUSIVEADDRUSE}, {"SO_BROADCAST", SOL_SOCKET, SO_BROADCAST}, {"SO_ERROR", SOL_SOCKET, SO_ERROR},
        {"SO_RCVTIMEO", SOL_SOCKET, SO_RCVTIMEO}, {"SO_SNDTIMEO", SOL_SOCKET, SO_SNDTIMEO}, {"SO_ACCEPTCONN", SOL_SOCKET, SO_ACCEPTCONN},
        {"SO_OOBINLINE", SOL_SOCKET, SO_OOBINLINE}, {"TCP_NODELAY", IPPROTO_TCP, TCP_NODELAY}, {"IP_TTL", IPPROTO_IP, IP_TTL},
        {"IP_MULTICAST_TTL", IPPROTO_IP, IP_MULTICAST_TTL}, {"IP_MULTICAST_LOOP", IPPROTO_IP, IP_MULTICAST_LOOP}, {"IP_DONTFRAGMENT", IPPROTO_IP, IP_DONTFRAGMENT},
        {"IPV6_V6ONLY", IPPROTO_IPV6, IPV6_V6ONLY}, {"IPV6_UNICAST_HOPS", IPPROTO_IPV6, IPV6_UNICAST_HOPS}, {"IPV6_MULTICAST_HOPS", IPPROTO_IPV6, IPV6_MULTICAST_HOPS},
        {"TCP_KEEPALIVE", IPPROTO_TCP, 3 /* TCP_KEEPALIVE */}, {"TCP_KEEPINTVL", IPPROTO_TCP, 17}, {"TCP_KEEPCNT", IPPROTO_TCP, 16},
    };
    SOCKET s[3];
    size_t i, k;
    s[0] = tcp();
    s[1] = udp();
    s[2] = socket(AF_INET6, SOCK_STREAM, 0);
    for (i = 0; i < sizeof one / sizeof *one; i++) {
        printf("Net/opt_%s\t", one[i].name);
        for (k = 0; k < 3; k++) {
            int v[2] = {0, 0}, n = sizeof v, e = err(getsockopt(s[k], one[i].level, one[i].opt, (char *)v, &n));
            if (e) printf("%se%d", k ? " " : "", e); else printf("%s%d,%d/%d", k ? " " : "", v[0], v[1], n);
        }
        printf("\n");
    }
    {
        int v = 1, n = sizeof v;
        setsockopt(s[0], IPPROTO_TCP, TCP_NODELAY, (char *)&v, sizeof v);
        v = 0;
        getsockopt(s[0], IPPROTO_TCP, TCP_NODELAY, (char *)&v, &n);
        ANS("set_nodelay", "%d/%d", v, n);
        v = 100000;
        setsockopt(s[0], SOL_SOCKET, SO_RCVBUF, (char *)&v, sizeof v);
        n = sizeof v;
        getsockopt(s[0], SOL_SOCKET, SO_RCVBUF, (char *)&v, &n);
        ANS("set_rcvbuf", "%d", v);
        v = 0;
        setsockopt(s[0], SOL_SOCKET, SO_SNDBUF, (char *)&v, sizeof v);
        n = sizeof v;
        v = 5;
        getsockopt(s[0], SOL_SOCKET, SO_SNDBUF, (char *)&v, &n);
        ANS("set_sndbuf_0", "%d", v);
        v = 1;
        ANS("opt_unknown", "e%d level=e%d", err(setsockopt(s[0], SOL_SOCKET, 0x7777, (char *)&v, sizeof v)), err(setsockopt(s[0], 0x7777, 1, (char *)&v, sizeof v)));
    }
    closesocket(s[0]);
    closesocket(s[1]);
    closesocket(s[2]);
}

/* libuv、wepoll、mio 这样用：打开 \Device\Afd，在它上面一次看几个套接字 */
typedef struct { LARGE_INTEGER timeout; ULONG count; ULONG exclusive; struct { HANDLE s; ULONG events; NTSTATUS status; } h[2]; } AFD_POLL;
#define IOCTL_AFD_POLL 0x00012024
typedef NTSTATUS(NTAPI *ioctl_fn)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, ULONG, void *, ULONG, void *, ULONG);
typedef NTSTATUS(NTAPI *create_fn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
static ioctl_fn nt_ioctl;
static HANDLE afd;
static const char *afd_look(SOCKET s, ULONG events, int ms)
{
    static char out[8][96];
    static int at;
    char *o = out[at = (at + 1) & 7];
    AFD_POLL in, res;
    IO_STATUS_BLOCK io;
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    NTSTATUS st;
    memset(&in, 0, sizeof in);
    memset(&res, 0, sizeof res);
    io.Information = 99;
    in.timeout.QuadPart = -(LONGLONG)ms * 10000;
    in.count = 1;
    in.h[0].s = (HANDLE)s;
    in.h[0].events = events;
    st = nt_ioctl(afd, ev, NULL, NULL, &io, IOCTL_AFD_POLL, &in, 32, &res, 32);
    if (st == 0x103) { WaitForSingleObject(ev, INFINITE); st = io.Status; }
    sprintf(o, "%lx,n=%lu,%lx,%lx,i=%d", (unsigned long)st, res.count, res.h[0].events, (unsigned long)res.h[0].status, (int)io.Information);
    CloseHandle(ev);
    return o;
}
static void raw_afd(void)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    create_fn nt_create = (create_fn)(void *)GetProcAddress(nt, "NtCreateFile");
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    struct sockaddr_in at;
    SOCKET s = tcp(), l, c, d;
    NTSTATUS st;
    char b[8];
    nt_ioctl = (ioctl_fn)(void *)GetProcAddress(nt, "NtDeviceIoControlFile");
    name.Buffer = (PWSTR)L"\\Device\\Afd\\Keainie";
    name.Length = (USHORT)(wcslen(name.Buffer) * 2);
    name.MaximumLength = name.Length + 2;
    InitializeObjectAttributes(&oa, &name, 0, NULL, NULL);
    st = nt_create(&afd, SYNCHRONIZE, &oa, &io, NULL, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, 1 /* FILE_OPEN */, 0, NULL, 0);
    ANS("afd_open", "%lx type=%lu", (unsigned long)st, GetFileType(afd));
    ANS("afd_fresh", "%s", afd_look(s, 0x1ff, 20));
    closesocket(s);
    l = listening(&at);
    ANS("afd_listening", "%s", afd_look(l, 0x1ff, 20));
    c = tcp();
    connect(c, (struct sockaddr *)&at, sizeof at);
    ANS("afd_accept", "%s", afd_look(l, 0x1ff, 1000));
    d = accept(l, NULL, NULL);
    ANS("afd_connected", "%s", afd_look(c, 0x1ff, 1000));
    ANS("afd_accepted", "%s", afd_look(d, 0x1ff, 1000));
    ANS("afd_read_nothing", "%s", afd_look(c, 1, 20));
    send(d, "a", 1, 0);
    ANS("afd_read", "%s", afd_look(c, 1, 1000));
    recv(c, b, 8, 0);
    shutdown(d, SD_SEND);
    Sleep(50);
    ANS("afd_hup", "%s", afd_look(c, 0x1fb, 1000));
    ANS("afd_read_at_end", "%s", afd_look(c, 1, 20));
    closesocket(d);
    closesocket(c);
    /* 数据还没读，对面就不发了 */
    c = tcp();
    connect(c, (struct sockaddr *)&at, sizeof at);
    d = accept(l, NULL, NULL);
    send(d, "a", 1, 0);
    shutdown(d, SD_SEND);
    Sleep(50);
    ANS("afd_data_then_hup", "%s", afd_look(c, 0x1ff, 1000));
    ANS("afd_data_then_hup_read", "%s", afd_look(c, 1, 20));
    /* 自己不收了 */
    shutdown(d, SD_RECEIVE);
    ANS("afd_shut_both", "%s", afd_look(d, 0x1ff, 100));
    closesocket(d);
    closesocket(c);
    c = tcp();
    connect(c, (struct sockaddr *)&at, sizeof at);
    d = accept(l, NULL, NULL);
    hard_close(d);
    Sleep(50);
    ANS("afd_reset", "%s", afd_look(c, 0x1ff, 1000));
    closesocket(c);
    closesocket(l);
    at = nobody();
    c = tcp();
    nonblock(c, 1);
    connect(c, (struct sockaddr *)&at, sizeof at);
    ANS("afd_refused", "%s", afd_look(c, 0x1c0, 5000));
    ANS("afd_refused_all", "%s", afd_look(c, 0x1ff, 20));
    closesocket(c);
    ANS("afd_closed_socket", "%s", afd_look(c, 0x1ff, 20));
    /* 一直等着的，套接字关了、撤了 */
    {
        AFD_POLL in;
        HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
        pair(&c, &d);
        memset(&in, 0, sizeof in);
        in.timeout.QuadPart = 0x7fffffffffffffffLL;
        in.count = 1;
        in.h[0].s = (HANDLE)c;
        in.h[0].events = 0x1 | 0x8 | 0x10 | 0x20;
        st = nt_ioctl(afd, ev, NULL, NULL, &io, IOCTL_AFD_POLL, &in, 32, &in, 32);
        closesocket(c);
        WaitForSingleObject(ev, 1000);
        ANS("afd_close_under", "%lx wait=%lx st=%lx n=%lu %lx,%lx", (unsigned long)st, WaitForSingleObject(ev, 0), (unsigned long)io.Status, in.count, in.h[0].events, (unsigned long)in.h[0].status);
        closesocket(d);
        pair(&c, &d);
        in.timeout.QuadPart = 0x7fffffffffffffffLL;
        in.count = 1;
        in.h[0].s = (HANDLE)c;
        in.h[0].events = 1;
        ResetEvent(ev);
        nt_ioctl(afd, ev, NULL, NULL, &io, IOCTL_AFD_POLL, &in, 32, &in, 32);
        {
            BOOL r = CancelIoEx(afd, (OVERLAPPED *)&io);
            DWORD wait = WaitForSingleObject(ev, 1000);
            ANS("afd_cancel", "%d wait=%lx st=%lx", r, wait, (unsigned long)io.Status);
        }
        closesocket(c);
        closesocket(d);
        CloseHandle(ev);
    }
    /* 完成端口来的包：值是 APC 参数 */
    {
        HANDLE p = CreateIoCompletionPort(afd, NULL, 9, 0);
        AFD_POLL in;
        OVERLAPPED *ov = NULL;
        DWORD n = 0;
        ULONG_PTR key = 0;
        pair(&c, &d);
        memset(&in, 0, sizeof in);
        in.timeout.QuadPart = 0x7fffffffffffffffLL;
        in.count = 1;
        in.h[0].s = (HANDLE)c;
        in.h[0].events = 1;
        st = nt_ioctl(afd, NULL, NULL, &io, &io, IOCTL_AFD_POLL, &in, 32, &in, 32);
        send(d, "a", 1, 0);
        GetQueuedCompletionStatus(p, &n, &key, &ov, 1000);
        ANS("afd_port", "%lx key=%d same=%d n=%lu events=%lx", (unsigned long)st, (int)key, (void *)ov == (void *)&io, n, in.h[0].events);
        closesocket(c);
        closesocket(d);
        CloseHandle(p);
    }
    CloseHandle(afd);
}

static void as_files(void)
{
    SOCKET c, d;
    char b[8] = {0};
    DWORD n = 0, m = 0;
    OVERLAPPED ov;
    BOOL w, r;
    WSAPROTOCOL_INFOW info;
    SOCKET e;
    pair(&c, &d);
    memset(&ov, 0, sizeof ov);
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    w = WriteFile((HANDLE)c, "file", 4, &n, &ov);
    if (!w && GetLastError() == ERROR_IO_PENDING) w = GetOverlappedResult((HANDLE)c, &ov, &n, TRUE);
    memset(&ov, 0, offsetof(OVERLAPPED, hEvent));
    r = ReadFile((HANDLE)d, b, 8, &m, &ov);
    if (!r && GetLastError() == ERROR_IO_PENDING) r = GetOverlappedResult((HANDLE)d, &ov, &m, TRUE);
    ANS("as_file", "w=%d,%lu r=%d,%lu %s", w, n, r, m, b);
    CloseHandle(ov.hEvent);
    WSADuplicateSocketW(c, GetCurrentProcessId(), &info);
    e = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &info, 0, WSA_FLAG_OVERLAPPED);
    closesocket(c);
    send(e, "dup", 3, 0);
    memset(b, 0, 8);
    n = recv(d, b, 8, 0);
    ANS("duplicated", "%d recv=%lu %s", e != INVALID_SOCKET, n, b);
    closesocket(e);
    ANS("duplicated_closed", "recv=%d", recv(d, b, 8, 0));
    closesocket(d);
}

static void names(void)
{
    char h[256] = "";
    struct addrinfo *r = NULL, *p, hint;
    int e = err(gethostname(h, sizeof h));
    ANS("hostname", "e%d some=%d", e, h[0] != 0);
    memset(&hint, 0, sizeof hint);
    hint.ai_socktype = SOCK_STREAM;
    e = getaddrinfo("127.0.0.1", "80", &hint, &r);
    ANS("addrinfo_number", "e%d family=%d type=%d proto=%d len=%d next=%d", e, r ? r->ai_family : 0, r ? r->ai_socktype : 0, r ? r->ai_protocol : 0, r ? (int)r->ai_addrlen : 0, r && r->ai_next);
    if (r) freeaddrinfo(r);
    r = NULL;
    e = getaddrinfo("localhost", NULL, &hint, &r);
    printf("Net/addrinfo_localhost\te%d", e);
    for (p = r; p; p = p->ai_next) printf(" %d,%d,%d", p->ai_family, p->ai_socktype, p->ai_protocol);
    printf("\n");
    if (r) freeaddrinfo(r);
    hint.ai_flags = AI_NUMERICHOST;
    r = NULL;
    e = getaddrinfo("not.a.number", NULL, &hint, &r);
    ANS("addrinfo_not_number", "e%d", e);
    {
        struct sockaddr_in a = loop4(80);
        char host[64], serv[32];
        e = getnameinfo((struct sockaddr *)&a, sizeof a, host, sizeof host, serv, sizeof serv, NI_NUMERICHOST | NI_NUMERICSERV);
        ANS("nameinfo", "e%d %s %s", e, host, serv);
    }
}

static void extensions(void)
{
    SOCKET s = tcp();
    DWORD n;
    GUID a = WSAID_ACCEPTEX, c = WSAID_CONNECTEX, d = WSAID_DISCONNECTEX, t = WSAID_TRANSMITFILE, g = WSAID_GETACCEPTEXSOCKADDRS;
    int r = 0;
    r |= WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &a, sizeof a, &accept_ex, sizeof accept_ex, &n, NULL, NULL);
    r |= WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &c, sizeof c, &connect_ex, sizeof connect_ex, &n, NULL, NULL);
    r |= WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &d, sizeof d, &disconnect_ex, sizeof disconnect_ex, &n, NULL, NULL);
    r |= WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &t, sizeof t, &transmit_file, sizeof transmit_file, &n, NULL, NULL);
    r |= WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &g, sizeof g, &accept_addrs, sizeof accept_addrs, &n, NULL, NULL);
    ANS("extensions", "%d n=%lu", r, n);
    closesocket(s);
}

/* 带 MSG_WAITALL 的收：不阻塞的、数据报的都不行，一个字节不动 */
static int got(int r) { return r == SOCKET_ERROR ? -WSAGetLastError() : r; }
static void limit(SOCKET s, DWORD ms) { setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (char *)&ms, sizeof ms); }
static void waitall(void)
{
    SOCKET c, d, u;
    struct sockaddr_in a = loop4(0);
    char b[16];
    WSABUF w = {10, b};
    OVERLAPPED ov;
    DWORD flags = MSG_WAITALL, n;
    int e, r;
    pair(&c, &d);
    nonblock(c, 1);
    e = got(recv(c, b, 10, MSG_WAITALL));
    send(d, "abcd", 4, 0);
    Sleep(50);
    r = got(recv(c, b, 10, MSG_WAITALL));
    send(d, "efghij", 6, 0);
    Sleep(50);
    memset(b, 0, sizeof b);
    ANS("waitall_nonblock", "nothing=%d some=%d enough=%d", e, r, got(recv(c, b, 10, MSG_WAITALL)));
    ANS("waitall_nonblock_peek", "%d", got(recv(c, b, 10, MSG_WAITALL | MSG_PEEK)));
    memset(&ov, 0, sizeof ov);
    ov.hEvent = WSACreateEvent();
    e = err(WSARecv(c, &w, 1, &n, &flags, &ov, NULL));
    ANS("waitall_nonblock_over", "e%d", e);
    e = got(recv(c, b, 16, 0));
    ANS("waitall_nonblock_left", "%d %s", e, b);
    closesocket(c);
    closesocket(d);
    /* 阻塞的：当场收、重叠的都等到收满 */
    pair(&c, &d);
    memset(&ov, 0, sizeof ov);
    ov.hEvent = WSACreateEvent();
    flags = MSG_WAITALL;
    e = err(WSARecv(c, &w, 1, NULL, &flags, &ov, NULL));
    send(d, "abcd", 4, 0);
    r = WaitForSingleObject(ov.hEvent, 200);
    send(d, "efghij", 6, 0);
    n = WaitForSingleObject(ov.hEvent, 2000);
    ANS("waitall_over", "e%d part=%x all=%lx n=%d", e, r, n, (int)ov.InternalHigh);
    send(d, "abcd", 4, 0);
    Sleep(50);
    limit(c, 300);
    ANS("waitall_peek", "%d", got(recv(c, b, 10, MSG_WAITALL | MSG_PEEK)));
    closesocket(c);
    closesocket(d);
    u = udp();
    bind(u, (struct sockaddr *)&a, sizeof a);
    a = name_of(u);
    sendto(u, "xy", 2, 0, (struct sockaddr *)&a, sizeof a);
    Sleep(50);
    limit(u, 300);
    e = got(recv(u, b, 10, MSG_WAITALL));
    nonblock(u, 1);
    r = got(recv(u, b, 10, MSG_WAITALL));
    ANS("waitall_udp", "%d nonblock=%d left=%d", e, r, got(recv(u, b, 10, 0)));
    closesocket(u);
}

/* 断了的、两边都不收不发了的、没连上的：选项照样设，对面是谁照样答 */
static int set_int(SOCKET s, int level, int name, int v) { return err(setsockopt(s, level, name, (char *)&v, sizeof v)); }
static int get_int(SOCKET s, int level, int name)
{
    int v = 0, n = sizeof v;
    return err(getsockopt(s, level, name, (char *)&v, &n)) ? -2 : v;
}
static int peer_port(SOCKET s)
{
    struct sockaddr_in a = {0};
    int n = sizeof a;
    return err(getpeername(s, (struct sockaddr *)&a, &n)) ? -WSAGetLastError() : a.sin_port;
}
static void ended_peers(void)
{
    SOCKET c, d, l;
    struct sockaddr_in at, a, me;
    LINGER lg = {0, 0};
    char b[8];
    int e, n, p, k;
    pair(&c, &d);
    p = name_of(c).sin_port;
    hard_close(c);
    Sleep(50);
    e = set_int(d, IPPROTO_TCP, TCP_NODELAY, 1);
    n = get_int(d, IPPROTO_TCP, TCP_NODELAY);
    k = set_int(d, SOL_SOCKET, SO_KEEPALIVE, 1);
    ANS("reset_options", "nodelay=e%d,%d keepalive=e%d peer=%d", e, n, k, peer_port(d) == p);
    e = err(recv(d, b, 8, 0));
    k = set_int(d, SOL_SOCKET, SO_KEEPALIVE, 1);
    ANS("reset_options_told", "e%d keepalive=e%d peer=%d", e, k, peer_port(d) == p);
    closesocket(d);
    pair(&c, &d);
    p = name_of(c).sin_port;
    shutdown(d, SD_BOTH);
    e = err(setsockopt(d, SOL_SOCKET, SO_LINGER, (char *)&lg, sizeof lg));
    k = set_int(d, IPPROTO_IP, IP_TTL, 33);
    ANS("both_shut_options", "linger=e%d ttl=e%d peer=%d", e, k, peer_port(d) == p);
    closesocket(c);
    closesocket(d);
    pair(&c, &d);
    p = name_of(c).sin_port;
    shutdown(d, SD_SEND);
    closesocket(c);
    Sleep(50);
    e = set_int(d, IPPROTO_TCP, TCP_NODELAY, 1);
    n = name_of(d).sin_port != 0;
    ANS("both_closed_options", "nodelay=e%d name=%d peer=%d", e, n, peer_port(d) == p);
    closesocket(d);
    /* 接以前就断了的 */
    l = listening(&at);
    c = tcp();
    connect(c, (struct sockaddr *)&at, sizeof at);
    me = name_of(c);
    hard_close(c);
    Sleep(50);
    n = sizeof a;
    memset(&a, 0, sizeof a);
    d = accept(l, (struct sockaddr *)&a, &n);
    e = d == INVALID_SOCKET ? WSAGetLastError() : 0;
    k = set_int(d, IPPROTO_TCP, TCP_NODELAY, 1);
    p = err(recv(d, b, 8, 0));
    ANS("accept_reset", "e%d len=%d same_port=%d nodelay=e%d recv=e%d peer=%d", e, n, a.sin_port == me.sin_port, k, p, peer_port(d) == me.sin_port);
    closesocket(d);
    /* 没连上：设的选项再连上还在 */
    a = nobody();
    c = tcp();
    e = err(connect(c, (struct sockaddr *)&a, sizeof a));
    n = set_int(c, IPPROTO_TCP, TCP_NODELAY, 1);
    p = peer_port(c);
    printf("Net/refused_options\te%d nodelay=e%d peer=%d", e, n, p);
    e = err(connect(c, (struct sockaddr *)&at, sizeof at));
    n = get_int(c, IPPROTO_TCP, TCP_NODELAY);
    printf(" then=e%d nodelay=%d peer=%d\n", e, n, peer_port(c) == at.sin_port);
    closesocket(c);
    closesocket(l);
    /* 数据报：定了对面才有，连到全 0 就没了 */
    c = udp();
    a = loop4(0);
    bind(c, (struct sockaddr *)&a, sizeof a);
    at = name_of(c);
    e = peer_port(c);
    connect(c, (struct sockaddr *)&at, sizeof at);
    n = peer_port(c) == at.sin_port;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    p = err(connect(c, (struct sockaddr *)&a, sizeof a));
    ANS("udp_peer", "%d then=%d none=e%d,%d", e, n, p, peer_port(c));
    closesocket(c);
}

/* AcceptEx 接到的连接已经断了 */
static void accept_ended(void)
{
    static const struct { int receive, late; } one[] = {{0, 0}, {32, 0}, {0, 1}, {32, 1}};
    size_t i;
    for (i = 0; i < sizeof one / sizeof *one; i++) {
        struct sockaddr_in at, *la = NULL, *ra = NULL;
        SOCKET l = listening(&at), a = tcp(), c = tcp();
        char out[256], b[8];
        DWORD n = 0;
        OVERLAPPED ov;
        int e = -1, ln = 0, rn = 0, p;
        const char *s;
        memset(out, 0x55, sizeof out);
        memset(&ov, 0, sizeof ov);
        port = CreateIoCompletionPort((HANDLE)l, NULL, 1, 1);
        if (one[i].late) e = accept_ex(l, a, out, one[i].receive, 48, 48, &n, &ov) ? 0 : WSAGetLastError();
        connect(c, (struct sockaddr *)&at, sizeof at);
        p = name_of(c).sin_port;
        if (one[i].late) Sleep(50);
        hard_close(c);
        Sleep(50);
        if (!one[i].late) e = accept_ex(l, a, out, one[i].receive, 48, 48, &n, &ov) ? 0 : WSAGetLastError();
        s = packet(1000);
        accept_addrs(out, one[i].receive, 48, 48, (struct sockaddr **)&la, &ln, (struct sockaddr **)&ra, &rn);
        printf("Net/acceptex_reset_%d_%s\te%d %s local=%d,%d remote=%d,%d", one[i].receive, one[i].late ? "later" : "before", e, s, ln, ln == 16 && la->sin_port == at.sin_port, rn, rn == 16 && ra->sin_port == p);
        memset(&ov, 0, sizeof ov);
        setsockopt(a, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&l, sizeof l);
        e = accept_ex(l, a, out, 0, 48, 48, &n, &ov) ? 0 : WSAGetLastError();
        printf(" again=e%d recv=e%d\n", e, err(recv(a, b, 8, 0)));
        fflush(stdout);
        closesocket(a);
        closesocket(l);
        CloseHandle(port);
    }
}

/* 接到了、等头一批数据的 AcceptEx 归听的那个句柄撤 */
static void accept_cancel(void)
{
    static const char *const name[] = {"one", "all", "thread", "accepted", "closed"};
    int how;
    for (how = 0; how < 5; how++) {
        struct sockaddr_in at;
        SOCKET l = listening(&at), a = tcp(), c = tcp();
        char out[256], b[8];
        DWORD n = 0, wait;
        OVERLAPPED ov;
        int r = 0, e;
        memset(&ov, 0, sizeof ov);
        ov.hEvent = WSACreateEvent();
        accept_ex(l, a, out, 64, 48, 48, &n, &ov);
        connect(c, (struct sockaddr *)&at, sizeof at);
        Sleep(100);
        SetLastError(0);
        if (how == 0) r = CancelIoEx((HANDLE)l, &ov);
        if (how == 1) r = CancelIoEx((HANDLE)l, NULL);
        if (how == 2) r = CancelIo((HANDLE)l);
        if (how == 3) r = CancelIoEx((HANDLE)a, NULL);
        if (how == 4) r = closesocket(l);
        e = GetLastError();
        wait = WaitForSingleObject(ov.hEvent, 300);
        limit(c, 200);
        printf("Net/acceptex_cancel_%s\t%d,e%d wait=%lx st=%lx client=e%d", name[how], r, r ? 0 : e, wait, (unsigned long)ov.Internal, err(recv(c, b, 8, 0)));
        if (how < 3) {
            memset(&ov, 0, sizeof ov);
            printf(" again=e%d", accept_ex(l, a, out, 0, 48, 48, &n, &ov) ? 0 : WSAGetLastError());
        }
        if (how == 4) {
            send(c, "hi", 2, 0);
            wait = WaitForSingleObject(ov.hEvent, 1000);
            printf(" data=%lx st=%lx n=%d", wait, (unsigned long)ov.Internal, (int)ov.InternalHigh);
        }
        printf("\n");
        fflush(stdout);
        closesocket(a);
        closesocket(c);
        if (how != 4) closesocket(l);
    }
}

/* 投给窗口的 FD_CONNECT、FD_CLOSE 各几条、带什么错误 */
static char told[96];
static LRESULT CALLBACK heard(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m != WM_USER) return DefWindowProcA(h, m, w, l);
    sprintf(told + strlen(told), "%x,e%d ", WSAGETSELECTEVENT(l), WSAGETSELECTERROR(l));
    return 0;
}
static void pump(DWORD ms)
{
    DWORD end = GetTickCount() + ms;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
        Sleep(5);
    }
}
static HWND listener_window(void)
{
    WNDCLASSA k = {0};
    k.lpfnWndProc = heard;
    k.lpszClassName = "net";
    RegisterClassA(&k);
    return CreateWindowA("net", "", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, 0);
}
static const char *noted(SOCKET s, HANDLE ev, int bit, DWORD ms)
{
    static char out[8][64];
    static int at;
    char *o = out[at = (at + 1) & 7];
    WSANETWORKEVENTS ne;
    DWORD w = WaitForSingleObject(ev, ms);
    memset(&ne, 0, sizeof ne);
    WSAEnumNetworkEvents(s, ev, &ne);
    sprintf(o, "%lx,%lx,%d", w, ne.lNetworkEvents, ne.iErrorCode[bit]);
    return o;
}

/* 同一个套接字连了又连：每回连不上都说 */
static void connect_again(void)
{
    struct sockaddr_in at, no = nobody();
    SOCKET l = listening(&at), c = tcp();
    HANDLE ev = WSACreateEvent();
    HWND h = listener_window();
    int i;
    WSAEventSelect(c, ev, FD_CONNECT);
    printf("Net/connect_again\t");
    for (i = 0; i < 3; i++) {
        int e = err(connect(c, (struct sockaddr *)&no, sizeof no));
        printf("e%d:%s ", e, noted(c, ev, FD_CONNECT_BIT, 4000));
    }
    printf("\n");
    /* 上一次的没来拿就再连：先又没连上，再连上 */
    connect(c, (struct sockaddr *)&no, sizeof no);
    WaitForSingleObject(ev, 4000);
    ResetEvent(ev);
    connect(c, (struct sockaddr *)&no, sizeof no);
    i = WaitForSingleObject(ev, 4000);
    ResetEvent(ev);
    connect(c, (struct sockaddr *)&at, sizeof at);
    ANS("connect_again_not_taken", "%x then=%s", i, noted(c, ev, FD_CONNECT_BIT, 4000));
    closesocket(c);
    c = tcp();
    WSAAsyncSelect(c, h, WM_USER, FD_CONNECT);
    told[0] = 0;
    for (i = 0; i < 3; i++) {
        connect(c, (struct sockaddr *)&no, sizeof no);
        pump(2600);
    }
    ANS("connect_again_message", "%s", told);
    closesocket(c);
    closesocket(l);
    DestroyWindow(h);
}

/* 对面先不发、再硬关：FD_CLOSE 只说一次 */
static void close_once(void)
{
    SOCKET c, d;
    HANDLE ev = WSACreateEvent(), other = WSACreateEvent();
    HWND h = listener_window();
    const char *s;
    pair(&c, &d);
    WSAEventSelect(c, ev, FD_READ | FD_CLOSE);
    shutdown(d, SD_SEND);
    s = noted(c, ev, FD_CLOSE_BIT, 1000);
    hard_close(d);
    ANS("close_once", "%s then=%s", s, noted(c, ev, FD_CLOSE_BIT, 200));
    closesocket(c);
    pair(&c, &d);
    WSAEventSelect(c, ev, FD_READ | FD_CLOSE);
    shutdown(d, SD_SEND);
    Sleep(50);
    hard_close(d);
    Sleep(50);
    s = noted(c, ev, FD_CLOSE_BIT, 1000);
    WSAEventSelect(c, other, FD_READ | FD_CLOSE);
    ANS("close_once_late", "%s selected_again=%s", s, noted(c, other, FD_CLOSE_BIT, 200));
    closesocket(c);
    pair(&c, &d);
    WSAEventSelect(c, ev, FD_CLOSE);
    hard_close(d);
    s = noted(c, ev, FD_CLOSE_BIT, 1000);
    WSAEventSelect(c, ev, FD_READ | FD_CLOSE);
    ANS("close_once_hard", "%s selected_again=%s", s, noted(c, ev, FD_CLOSE_BIT, 200));
    closesocket(c);
    /* 关了以后才要的：照样说 */
    pair(&c, &d);
    closesocket(d);
    Sleep(50);
    WSAEventSelect(c, ev, FD_READ);
    s = noted(c, ev, FD_CLOSE_BIT, 100);
    WSAEventSelect(c, ev, FD_CLOSE);
    ANS("close_first", "read=%s close=%s", s, noted(c, ev, FD_CLOSE_BIT, 1000));
    closesocket(c);
    pair(&c, &d);
    WSAAsyncSelect(c, h, WM_USER, FD_READ | FD_CLOSE);
    told[0] = 0;
    shutdown(d, SD_SEND);
    pump(200);
    hard_close(d);
    pump(200);
    ANS("close_once_message", "%s", told);
    closesocket(c);
    DestroyWindow(h);
}

/* 数据报说过不收了：排着的、后来的都不给了，收就是 10058；正卡在收里的不叫醒，来了包照样给 */
static struct { SOCKET s; HANDLE done; int ret; } under;
static DWORD CALLBACK receive_one(void *p)
{
    char b[8];
    (void)p;
    under.ret = got(recv(under.s, b, 8, 0));
    SetEvent(under.done);
    return 0;
}
static void udp_shut(void)
{
    int i;
    char b[8];
    WSABUF w = {8, b};
    DWORD n, flags;
    OVERLAPPED ov;
    struct sockaddr_in at, a;
    SOCKET s = udp(), t;
    int e = err(shutdown(s, SD_RECEIVE));
    ANS("udp_shut_unbound", "e%d recv=e%d", e, err(recv(s, b, 8, 0)));
    closesocket(s);
    for (i = 0; i < 4; i++) {
        int how = i & 1 ? SD_BOTH : SD_RECEIVE, peer = i >> 1, r;
        const char *seen;
        s = udp();
        t = udp();
        a = loop4(0);
        bind(s, (struct sockaddr *)&a, sizeof a);
        bind(t, (struct sockaddr *)&a, sizeof a);
        at = name_of(s);
        a = name_of(t);
        if (peer) connect(s, (struct sockaddr *)&a, sizeof a);
        sendto(t, "old", 3, 0, (struct sockaddr *)&at, sizeof at);
        Sleep(50);
        e = err(shutdown(s, how));
        seen = look(s, 0);
        sendto(t, "newer", 5, 0, (struct sockaddr *)&at, sizeof at);
        Sleep(50);
        limit(s, 300);
        r = got(recv(s, b, 8, 0));
        memset(&ov, 0, sizeof ov);
        flags = 0;
        printf("Net/udp_shut_%d_%s\te%d look=%s recv=%d again=%d", how, peer ? "peer" : "open", e, seen, r, got(recv(s, b, 8, 0)));
        e = err(WSARecv(s, &w, 1, &n, &flags, &ov, NULL));
        seen = look(s, 0);
        printf(" over=e%d look=%s send=%d\n", e, seen, got(sendto(s, "q", 1, 0, (struct sockaddr *)&a, sizeof a)));
        fflush(stdout);
        closesocket(s);
        closesocket(t);
    }
    {
        HANDLE ev = WSACreateEvent();
        s = udp();
        a = loop4(0);
        bind(s, (struct sockaddr *)&a, sizeof a);
        WSAEventSelect(s, ev, FD_READ);
        shutdown(s, SD_RECEIVE);
        ANS("udp_shut_event", "%s", noted(s, ev, FD_READ_BIT, 200));
        closesocket(s);
        WSACloseEvent(ev);
    }
    s = udp();
    t = udp();
    a = loop4(0);
    bind(s, (struct sockaddr *)&a, sizeof a);
    at = name_of(s);
    under.s = s;
    under.done = CreateEventW(NULL, TRUE, FALSE, NULL);
    CloseHandle(CreateThread(NULL, 0, receive_one, NULL, 0, NULL));
    Sleep(100);
    shutdown(s, SD_BOTH);
    n = WaitForSingleObject(under.done, 200);
    sendto(t, "xy", 2, 0, (struct sockaddr *)&at, sizeof at);
    flags = WaitForSingleObject(under.done, 1000);
    ANS("udp_shut_under", "%lx packet=%lx,%d", n, flags, under.ret);
    closesocket(s);
    closesocket(t);
}

/* 定了对面、对面没人收：发照样成，收才答 10054 */
static void udp_nobody(void)
{
    SOCKET s = udp(), t = udp();
    struct sockaddr_in a = loop4(0);
    char b[8];
    int i, r[4];
    bind(t, (struct sockaddr *)&a, sizeof a);
    a = name_of(t);
    closesocket(t);
    connect(s, (struct sockaddr *)&a, sizeof a);
    for (i = 0; i < 4; i++) {
        r[i] = got(send(s, "1234", 4, 0));
        Sleep(50);
    }
    nonblock(s, 1);
    ANS("udp_nobody", "%d %d %d %d look=%s", r[0], r[1], r[2], r[3], look(s, 100));
    ANS("udp_nobody_recv", "%d", got(recv(s, b, 8, 0)));
    t = udp();
    bind(t, (struct sockaddr *)&a, sizeof a);
    limit(t, 500);
    r[0] = got(send(s, "now", 3, 0));
    ANS("udp_nobody_then_someone", "%d got=%d", r[0], got(recv(t, b, 8, 0)));
    closesocket(s);
    closesocket(t);
}

/* 一发一大块：当场整块收下，关了、进程没了也要送到 */
#define BIG (4 << 20)
static char *big;
static struct { SOCKET s; int size, ret; HANDLE done; } sending;
static DWORD CALLBACK send_big(void *p)
{
    (void)p;
    sending.ret = got(send(sending.s, big, sending.size, 0));
    SetEvent(sending.done);
    return 0;
}
static DWORD send_in_thread(SOCKET s, int size, DWORD ms)
{
    sending.s = s;
    sending.size = size;
    sending.ret = 0;
    sending.done = CreateEventW(NULL, TRUE, FALSE, NULL);
    CloseHandle(CreateThread(NULL, 0, send_big, NULL, 0, NULL));
    return WaitForSingleObject(sending.done, ms);
}
static int bad_bytes;
/* 收到完，答收到多少；`end` 是最后一次 recv 的答案 */
static long long drain(SOCKET s, long long most, int *end)
{
    static char b[65536];
    long long all = 0;
    int r = 1, i;
    limit(s, 5000);
    while (all < most && (r = recv(s, b, most - all < (long long)sizeof b ? (int)(most - all) : (int)sizeof b, 0)) > 0) {
        for (i = 0; i < r; i++) bad_bytes += b[i] != 7;
        all += r;
    }
    if (end) *end = all < most ? got(r) : 1;
    return all;
}
static DWORD CALLBACK own_pair(void *p)
{
    SOCKET c, d;
    int r, end;
    long long all;
    pair(&c, &d);
    r = got(send(c, big, BIG, 0));
    shutdown(c, SD_SEND);
    all = drain(d, 1LL << 40, &end);
    ANS("big_own_pair", "%d got=%lld end=%d", r, all, end);
    closesocket(c);
    closesocket(d);
    SetEvent(p);
    return 0;
}
static DWORD CALLBACK one_side(void *p)
{
    SOCKET s = (SOCKET)p;
    char *b = malloc(65536);
    int all = 0, r = got(send(s, big, BIG, 0)), n;
    while (all < BIG && (n = recv(s, b, 65536, 0)) > 0) all += n;
    free(b);
    return r == BIG && all == BIG;
}
static void big_sends(void)
{
    SOCKET c, d;
    DWORD w, zero = 0, x[2] = {9, 9};
    HANDLE done, h[2];
    const char *s1, *s2;
    int r, q;
    big = malloc(BIG);
    memset(big, 7, BIG);
    pair(&c, &d);
    w = send_in_thread(c, BIG, 1500);
    ANS("big_block", "%lx %d", w, w ? 0 : sending.ret);
    closesocket(d);
    WaitForSingleObject(sending.done, 2000);
    closesocket(c);
    pair(&c, &d);
    nonblock(c, 1);
    r = got(send(c, big, BIG, 0));
    s1 = look(c, 0);
    q = got(send(c, big, BIG, 0));
    s2 = look(c, 0);
    ANS("big_nonblock", "%d %s %d %s %d", r, s1, q, s2, got(send(c, big, BIG, 0)));
    r = drain(d, (long long)r + (q > 0 ? q : 0), NULL) == 2LL * BIG;
    s1 = look(c, 1000);
    ANS("big_nonblock_read", "%d %s %d bad=%d", r, s1, got(send(c, big, 1, 0)), bad_bytes);
    closesocket(c);
    closesocket(d);
    /* 不要系统替它攒：等到都送走 */
    pair(&c, &d);
    setsockopt(c, SOL_SOCKET, SO_SNDBUF, (char *)&zero, sizeof zero);
    w = send_in_thread(c, BIG, 500);
    r = drain(d, BIG, NULL) == BIG;
    q = WaitForSingleObject(sending.done, 2000);
    ANS("big_no_buffer", "%lx read=%d then=%x %d", w, r, q, sending.ret);
    closesocket(c);
    closesocket(d);
    /* 一条线程往自己的一对里先写再读；两头都先写再读 */
    done = CreateEventW(NULL, TRUE, FALSE, NULL);
    CloseHandle(CreateThread(NULL, 0, own_pair, done, 0, NULL));
    w = WaitForSingleObject(done, 5000);
    pair(&c, &d);
    h[0] = CreateThread(NULL, 0, one_side, (void *)c, 0, NULL);
    h[1] = CreateThread(NULL, 0, one_side, (void *)d, 0, NULL);
    r = WaitForMultipleObjects(2, h, TRUE, 5000);
    GetExitCodeThread(h[0], &x[0]);
    GetExitCodeThread(h[1], &x[1]);
    ANS("big_both_ways", "own=%lx both=%x %lu %lu", w, r, x[0], x[1]);
    closesocket(c);
    closesocket(d);
}

static void one_close(const char *name, int parts, int each, int shut, LINGER *lg)
{
    SOCKET c, d;
    OVERLAPPED *ov = calloc(parts, sizeof *ov);
    char *m = malloc((size_t)parts * each);
    int i, end, bad;
    long long all;
    memset(m, 7, (size_t)parts * each);
    pair(&c, &d);
    if (lg) setsockopt(d, SOL_SOCKET, SO_LINGER, (char *)lg, sizeof *lg);
    for (i = 0; i < parts; i++) {
        WSABUF w = {each, m + (size_t)i * each};
        ov[i].hEvent = WSACreateEvent();
        WSASend(d, &w, 1, NULL, 0, &ov[i], NULL);
    }
    if (shut) shutdown(d, shut);
    closesocket(d);
    WaitForSingleObject(ov[parts - 1].hEvent, 1000);
    /* 关了以后程序的内存随它改，送到的还是原来的 */
    memset(m, 9, (size_t)parts * each);
    Sleep(200);
    bad_bytes = 0;
    all = drain(c, 1LL << 40, &end);
    bad = bad_bytes;
    printf("Net/close_sending_%s\tfirst=%lx last=%lx all=%d bad=%d end=%d\n", name, (unsigned long)ov[0].Internal, (unsigned long)ov[parts - 1].Internal, all == (long long)parts * each, bad, end);
    fflush(stdout);
    closesocket(c);
    free(m);
    free(ov);
}
static void close_sending(void)
{
    LINGER hard = {1, 0};
    one_close("one", 1, BIG, 0, NULL);
    one_close("many", 64, 65536, 0, NULL);
    one_close("many_shut", 64, 65536, SD_SEND, NULL);
    one_close("huge_shut", 16, 1 << 20, SD_SEND, NULL);
    one_close("hard", 1, BIG, 0, &hard);
    one_close("many_shut_hard", 64, 65536, SD_SEND, &hard);
    one_close("many_both_hard", 64, 65536, SD_BOTH, &hard);
    one_close("one_both", 1, BIG, SD_BOTH, NULL);
    /* 都送到了、说过不发了，再硬关：对面还能不能发，看得出硬没硬断 */
    {
        SOCKET c, d;
        char b[8];
        int first, second;
        pair(&c, &d);
        setsockopt(d, SOL_SOCKET, SO_LINGER, (char *)&hard, sizeof hard);
        send(d, "abc", 3, 0);
        shutdown(d, SD_SEND);
        first = got(recv(c, b, 8, 0));
        second = got(recv(c, b, 8, 0));
        closesocket(d);
        Sleep(200);
        ANS("close_shut_hard", "recv=%d,%d send=%d", first, second, got(send(c, "x", 1, 0)));
        closesocket(c);
    }
}

/* 子进程连过来、发完马上结束：net.exe child <端口> <第几种> */
static const struct { const char *name; int size, over, shut, close; } leaving[] = {
    {"small", 1000, 0, 0, 0}, {"big", BIG, 0, 0, 0}, {"big_closed", BIG, 0, 0, 1}, {"huge_closed", 24 << 20, 0, 0, 1}, {"huge_shut", 24 << 20, 0, 1, 0},
    {"over", BIG, 1, 0, 0}, {"over_shut", BIG, 1, 1, 0}, {"over_shut_closed", BIG, 1, 1, 1},
};
static void child(int to, int how)
{
    struct sockaddr_in at = loop4((unsigned short)to);
    static OVERLAPPED ov[64];
    SOCKET s = tcp();
    int size = leaving[how].size, i;
    char *m = malloc(size);
    memset(m, 7, size);
    connect(s, (struct sockaddr *)&at, sizeof at);
    if (!leaving[how].over) send(s, m, size, 0);
    else for (i = 0; i < 64; i++) {
        WSABUF w = {65536, m + i * 65536};
        WSASend(s, &w, 1, NULL, 0, &ov[i], NULL);
    }
    if (leaving[how].shut) shutdown(s, SD_SEND);
    if (leaving[how].close) closesocket(s);
    ExitProcess(0);
}
static void exit_sending(void)
{
    int how;
    for (how = 0; how < (int)(sizeof leaving / sizeof *leaving); how++) {
        struct sockaddr_in at;
        SOCKET l = listening(&at), d;
        char me[MAX_PATH], line[MAX_PATH + 40];
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        DWORD w;
        long long all;
        int end;
        GetModuleFileNameA(NULL, me, sizeof me);
        sprintf(line, "\"%s\" child %d %d", me, ntohs(at.sin_port), how);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) continue;
        d = accept(l, NULL, NULL);
        w = WaitForSingleObject(pi.hProcess, 5000);
        Sleep(200);
        bad_bytes = 0;
        all = drain(d, 1LL << 40, &end);
        printf("Net/exit_sending_%s\t%lx all=%d bad=%d end=%d\n", leaving[how].name, w, all == leaving[how].size, bad_bytes, end);
        fflush(stdout);
        closesocket(d);
        closesocket(l);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
}

int main(int argc, char **argv)
{
    WSADATA w;
    const char *only = argc > 1 ? argv[1] : "";
#define RUN(f) if (!*only || !strcmp(only, #f)) f()
    ANS("before_startup", "e%d", tcp() == INVALID_SOCKET ? WSAGetLastError() : 0);
    WSAStartup(0x202, &w);
    if (argc > 3 && !strcmp(only, "child")) child(atoi(argv[2]), atoi(argv[3]));
    extensions();
    RUN(raw_afd);
    RUN(as_files);
    RUN(names);
    RUN(options);
    RUN(datagrams);
    RUN(unconnected);
    RUN(connecting);
    RUN(events);
    RUN(overlapped);
    RUN(routines);
    RUN(extended);
    RUN(blocking);
    RUN(binding);
    RUN(creating);
    RUN(waitall);
    RUN(ended_peers);
    RUN(accept_ended);
    RUN(accept_cancel);
    RUN(connect_again);
    RUN(close_once);
    RUN(udp_shut);
    RUN(udp_nobody);
    RUN(big_sends);
    RUN(close_sending);
    RUN(exit_sending);
    {
        int e = err(WSACleanup());
        ANS("cleanup", "e%d again=e%d", e, err(WSACleanup()));
    }
    return 0;
}
