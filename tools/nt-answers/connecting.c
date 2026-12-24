/* SPDX-License-Identifier: MIT
 * 不阻塞的连接还没问成没成，对面已经接到了：自己这头马上能不能用（Python 在 Windows 上的 socket.socketpair 就这么写）。
 * 每样来 200 遍，答各种结果各几遍：0 是成，别的是 WSAGetLastError。每行一个答案：Connecting/<题>\t<答案>。库：-lws2_32 */
#include <winsock2.h>
#include <windows.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#include <stdio.h>
#include <string.h>

static struct sockaddr_in at;
static SOCKET listener;

static int peer(SOCKET s) { struct sockaddr_in a; int n = sizeof(a); return getpeername(s, (void *)&a, &n) ? WSAGetLastError() : a.sin_port == at.sin_port ? 0 : -1; }
static int name(SOCKET s) { struct sockaddr_in a; int n = sizeof(a); return getsockname(s, (void *)&a, &n) ? WSAGetLastError() : a.sin_addr.s_addr == at.sin_addr.s_addr ? 0 : -1; }
static int give(SOCKET s) { return send(s, "1", 1, 0) == 1 ? 0 : WSAGetLastError(); }
static int take(SOCKET s) { char c; return recv(s, &c, 1, 0) == 1 ? 0 : WSAGetLastError(); }
static int shut(SOCKET s) { return shutdown(s, SD_SEND) ? WSAGetLastError() : 0; }
static int again(SOCKET s) { return connect(s, (void *)&at, sizeof(at)) ? WSAGetLastError() : 0; }
static int since(SOCKET s) { DWORD t = 7; int n = 4; return getsockopt(s, SOL_SOCKET, SO_CONNECT_TIME, (char *)&t, &n) ? WSAGetLastError() : t == 0xffffffff ? -1 : 0; }
static int told(SOCKET s) { WSANETWORKEVENTS e; memset(&e, 0, sizeof(e)); return WSAEnumNetworkEvents(s, NULL, &e) ? WSAGetLastError() : e.lNetworkEvents & FD_CONNECT ? 0 : -1; }
static int peer_after_wait(SOCKET s) { u_long off = 0; ioctlsocket(s, FIONBIO, &off); return peer(s); }

static void many(const char *what, int (*how)(SOCKET), int events)
{
    int seen[8], times[8], kinds = 0, i, j;
    for (i = 0; i < 200; i++) {
        SOCKET s = socket(AF_INET, SOCK_STREAM, 0), other;
        WSAEVENT event = WSACreateEvent();
        u_long on = 1;
        int r;
        if (events) WSAEventSelect(s, event, FD_CONNECT); else ioctlsocket(s, FIONBIO, &on);
        connect(s, (void *)&at, sizeof(at));
        other = accept(listener, NULL, NULL);
        r = how(s);
        for (j = 0; j < kinds && seen[j] != r; j++) ;
        if (j == kinds && kinds < 8) { seen[kinds] = r; times[kinds++] = 0; }
        if (j < 8) times[j]++;
        closesocket(s); closesocket(other); WSACloseEvent(event);
    }
    printf("Connecting/%s\t", what);
    for (j = 0; j < kinds; j++) printf("%s%d x%d", j ? " " : "", seen[j], times[j]);
    puts("");
    fflush(stdout);
}

int main(void)
{
    WSADATA data;
    int n = sizeof(at);
    WSAStartup(0x202, &data);
    listener = socket(AF_INET, SOCK_STREAM, 0);
    at.sin_family = AF_INET;
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(listener, (void *)&at, sizeof(at));
    listen(listener, 5);
    getsockname(listener, (void *)&at, &n);
    many("peer", peer, 0);
    many("peer_made_blocking", peer_after_wait, 0);
    many("name", name, 0);
    many("send", give, 0);
    many("receive", take, 0);
    many("shutdown", shut, 0);
    many("connect_again", again, 0);
    many("connect_time", since, 0);
    many("event", told, 1);
    return 0;
}
