// SPDX-License-Identifier: MIT
// 连一个没人听的端口：过多久才答不行，中途有人开始听接不接得上。真 Windows 隔半秒敲一回，
// 时间都往上数到半秒（晚不到 0.15 秒的算上一格）：底座在两回之间就接上，也是同一格。
// 程序常常开了帮手就去连，靠的就是系统自己多敲几回门。
//   x86_64-w64-mingw32-gcc -O1 -static refused.c -lws2_32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#include <stdio.h>

#ifndef SIO_TCP_INITIAL_RTO // 文档「SIO_TCP_INITIAL_RTO」
#define SIO_TCP_INITIAL_RTO _WSAIOW(IOC_VENDOR, 17)
#endif
struct rto { USHORT rtt; UCHAR times; };

static int port = sizeof(void *) == 8 ? 48350 : 48450; /* 两种位数同时跑，不抢同一个端口 */
static LONGLONG hz, from;
static LONGLONG now(void) { LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart * 1000 / hz; }
static void start(void) { from = now(); }
/* 自己绑了端口的（ex、又连一次），Mac 上每敲一回要多花约 160 毫秒，最后一回赶在两秒边上就晚这么多：只有等满两秒的那几行宽到 250。
 * 对程序没差别，为它换端口不值；叫醒本身没有晚（2026-12-30 逐回记过时）。真 Windows 的答案宽多少都一样。 */
static int slack = 150;
static double took(void) { LONGLONG t = now() - from; return t < slack ? 0 : (double)((t - slack + 499) / 500) / 2; }

static int address(int family, int at, struct sockaddr_storage *to)
{
    memset(to, 0, sizeof(*to));
    to->ss_family = (short)family;
    if (family == AF_INET6) { ((struct sockaddr_in6 *)to)->sin6_port = htons(at); ((struct sockaddr_in6 *)to)->sin6_addr.s6_addr[15] = 1; return sizeof(struct sockaddr_in6); }
    ((struct sockaddr_in *)to)->sin_port = htons(at); ((struct sockaddr_in *)to)->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    return sizeof(struct sockaddr_in);
}
struct later { int family, port, after, stays; HANDLE thread; };
static DWORD WINAPI listens(void *p)
{
    struct later *l = p; struct sockaddr_storage at; int size = address(l->family, l->port, &at); SOCKET s;
    Sleep(l->after);
    s = socket(l->family, SOCK_STREAM, 0);
    if (bind(s, (void *)&at, size) || listen(s, 5)) printf("listen %d\n", WSAGetLastError());
    Sleep(l->stays); closesocket(s);
    return 0;
}
static void begin(struct later *l, int family, int after, int stays) { l->family = family; l->port = ++port; l->after = after; l->stays = stays; l->thread = after < 0 ? NULL : CreateThread(NULL, 0, listens, l, 0, NULL); }
static void done(struct later *l) { if (l->thread) { WaitForSingleObject(l->thread, INFINITE); CloseHandle(l->thread); } }
static int error_of(SOCKET s) { int e = -1, n = sizeof(e); getsockopt(s, SOL_SOCKET, SO_ERROR, (char *)&e, &n); return e; }

// 平常的连
static void plain(const char *what, int family, int after, struct rto *rto)
{
    struct later l; struct sockaddr_storage to; int size, r, asked = 0; DWORD got; SOCKET s = socket(family, SOCK_STREAM, 0);
    begin(&l, family, after, 2500);
    size = address(family, l.port, &to);
    if (rto) asked = WSAIoctl(s, SIO_TCP_INITIAL_RTO, rto, sizeof(*rto), NULL, 0, &got, NULL, NULL) ? WSAGetLastError() : 0;
    start();
    r = connect(s, (void *)&to, size) ? WSAGetLastError() : 0;
    printf("%s\t%d %d %.1f\n", what, asked, r, took());
    closesocket(s); done(&l);
}
// 不等的连：select 看写和错、WSAEventSelect 的 FD_CONNECT
static void waits(const char *what, int after, int events)
{
    struct later l; struct sockaddr_storage to; int size, r, n = 0; u_long yes = 1; SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    begin(&l, AF_INET, after, 2500);
    size = address(AF_INET, l.port, &to);
    if (events) {
        WSANETWORKEVENTS e = {0}; WSAEVENT h = WSACreateEvent();
        WSAEventSelect(s, h, FD_CONNECT); start();
        r = connect(s, (void *)&to, size) ? WSAGetLastError() : 0;
        n = WSAWaitForMultipleEvents(1, &h, 0, 6000, 0); WSAEnumNetworkEvents(s, h, &e);
        printf("%s\t%d %d %lx %d %.1f\n", what, r, n, e.lNetworkEvents, e.iErrorCode[FD_CONNECT_BIT], took());
        WSACloseEvent(h);
    } else {
        fd_set w, x; struct timeval t = {0, 300000}; int again, early;
        ioctlsocket(s, FIONBIO, &yes); start();
        r = connect(s, (void *)&to, size) ? WSAGetLastError() : 0;
        FD_ZERO(&w); FD_ZERO(&x); FD_SET(s, &w); FD_SET(s, &x);
        early = select(0, NULL, &w, &x, &t); again = connect(s, (void *)&to, size) ? WSAGetLastError() : 0;
        FD_ZERO(&w); FD_ZERO(&x); FD_SET(s, &w); FD_SET(s, &x); t.tv_sec = 6; t.tv_usec = 0;
        n = select(0, NULL, &w, &x, &t);
        printf("%s\t%d %d %d %d w%d x%d %d %.1f\n", what, r, early, again, n, FD_ISSET(s, &w) != 0, FD_ISSET(s, &x) != 0, error_of(s), took());
    }
    closesocket(s); done(&l);
}
// ConnectEx；cancel 毫秒以后撤（负的不撤），close 是关掉套接字
static void ex(const char *what, int after, int cancel, int close)
{
    GUID id = WSAID_CONNECTEX; LPFN_CONNECTEX call = NULL; struct later l; struct sockaddr_storage to, me; int size, r; DWORD got = 0; OVERLAPPED o = {0};
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof(id), &call, sizeof(call), &got, NULL, NULL);
    size = address(AF_INET, 0, &me); bind(s, (void *)&me, size);
    begin(&l, AF_INET, after, 2500);
    size = address(AF_INET, l.port, &to); o.hEvent = CreateEventA(NULL, 1, 0, NULL); start();
    r = call(s, (void *)&to, size, NULL, 0, &got, &o) ? 0 : WSAGetLastError();
    if (cancel >= 0) { Sleep(cancel); if (close) closesocket(s); else CancelIoEx((HANDLE)s, &o); }
    WaitForSingleObject(o.hEvent, 6000);
    printf("%s\t%d %lx %.1f\n", what, r, (unsigned long)o.Internal, took());
    if (!close) closesocket(s);
    CloseHandle(o.hEvent); done(&l);
}
static DWORD WINAPI closes(void *p) { Sleep(300); closesocket((SOCKET)p); return 0; }

int main(void)
{
    WSADATA d; LARGE_INTEGER f; struct rto none = {0xffff, 0xfe}, one = {0xffff, 1}, zero = {0xffff, 0}, five = {0xffff, 5}, quick = {100, 0xff}, slow = {1000, 2}, bad = {0xffff, 0xff};
    WSAStartup(0x202, &d); QueryPerformanceFrequency(&f); hz = f.QuadPart; setvbuf(stdout, NULL, _IONBF, 0);
    plain("plain", AF_INET, -1, NULL);
    plain("plain_6", AF_INET6, -1, NULL);
    plain("plain_up_at_0.2", AF_INET, 200, NULL);
    plain("plain_up_at_0.7", AF_INET, 700, NULL);
    plain("plain_up_at_1.2", AF_INET, 1200, NULL);
    plain("plain_up_at_1.7", AF_INET, 1700, NULL);
    plain("rto_none", AF_INET, -1, &none);
    plain("rto_zero", AF_INET, -1, &zero);
    plain("rto_one", AF_INET, -1, &one);
    plain("rto_five", AF_INET, -1, &five);
    plain("rto_quick", AF_INET, -1, &quick);
    plain("rto_slow", AF_INET, -1, &slow);
    plain("rto_unspecified", AF_INET, -1, &bad);
    waits("select", -1, 0);
    waits("select_up_at_0.7", 700, 0);
    waits("events", -1, 1);
    waits("events_up_at_0.7", 700, 1);
    slack = 250;
    ex("ex", -1, -1, 0);
    slack = 150;
    ex("ex_up_at_0.7", 700, -1, 0);
    ex("ex_cancel", -1, 300, 0);
    ex("ex_close", -1, 300, 1);
    { // 一条线程在连，别的线程关掉
        struct sockaddr_storage to; int size = address(AF_INET, ++port, &to), r; SOCKET s = socket(AF_INET, SOCK_STREAM, 0); HANDLE t = CreateThread(NULL, 0, closes, (void *)s, 0, NULL);
        start(); r = connect(s, (void *)&to, size) ? WSAGetLastError() : 0; printf("closed_under\t%d %.1f\n", r, took()); WaitForSingleObject(t, INFINITE);
    }
    { // 连不上以后，同一个套接字再连
        struct sockaddr_storage to; int size = address(AF_INET, ++port, &to), r, i; SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
        slack = 250;
        for (i = 0; i < 2; i++) { start(); r = connect(s, (void *)&to, size) ? WSAGetLastError() : 0; printf("again\t%d %.1f\n", r, took()); }
        closesocket(s);
    }
    return 0;
}
