/* SPDX-License-Identifier: MIT
 * 文档 WSAPoll、WSAEventSelect、WSAEnumNetworkEvents。只用 127.0.0.1 和临时端口。
 * 问重复项计数、读失败和部分读之后的重报、读与关闭的合并次序。链接 ws2_32。 */
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>

static long events(SOCKET s, HANDLE ev, const char *name, DWORD ms)
{
    WSANETWORKEVENTS n = {0};
    DWORD wait = WaitForSingleObject(ev, ms);
    int rc = WSAEnumNetworkEvents(s, ev, &n);
    printf("Events/%s\twait=%lx rc=%d mask=%lx connect=%d close=%d\n", name, wait, rc,
           n.lNetworkEvents, n.iErrorCode[FD_CONNECT_BIT], n.iErrorCode[FD_CLOSE_BIT]);
    return n.lNetworkEvents;
}

int main(void)
{
    WSADATA w;
    struct sockaddr_in a = {0};
    int len = sizeof(a), n;
    char buf[4];
    if (WSAStartup(0x202, &w)) return 1;
    SOCKET listener = socket(AF_INET, SOCK_STREAM, 0);
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    HANDLE ev = WSACreateEvent();
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (bind(listener, (SOCKADDR *)&a, len) || getsockname(listener, (SOCKADDR *)&a, &len)) return 2;
    /* 绑定后还没有 listen，测试的端口不会被别人拿走。 */
    SOCKET refused = socket(AF_INET, SOCK_STREAM, 0);
    if (WSAEventSelect(refused, ev, FD_CONNECT) || !connect(refused, (SOCKADDR *)&a, len)) return 3;
    events(refused, ev, "refused", 5000);
    WSAPOLLFD fail = {refused, POLLIN | POLLOUT, 0};
    n = WSAPoll(&fail, 1, 0);
    printf("Poll/refused\tn=%d mask=%x\n", n, fail.revents);
    closesocket(refused);
    if (listen(listener, 1) || WSAEventSelect(c, ev, FD_CONNECT | FD_WRITE | FD_READ | FD_CLOSE)) return 4;
    if (connect(c, (SOCKADDR *)&a, len) && WSAGetLastError() != WSAEWOULDBLOCK) return 5;
    SOCKET d = accept(listener, NULL, NULL);
    if (d == INVALID_SOCKET) return 6;
    events(c, ev, "connected", 2000);
    if (send(d, "abc", 3, 0) != 3) return 7;
    events(c, ev, "read", 2000);
    WSAPOLLFD f[] = {{c,POLLRDNORM,0},{c,POLLWRNORM,0},{c,POLLIN | POLLOUT,0}};
    n = WSAPoll(f, 3, 0);
    printf("Poll/three\tn=%d masks=%x,%x,%x\n", n, f[0].revents, f[1].revents, f[2].revents);
    events(c, ev, "quiet", 50);
    n = recv(c, buf, sizeof(buf), MSG_WAITALL);
    printf("Events/waitall\tn=%d e=%d\n", n, n < 0 ? WSAGetLastError() : 0);
    events(c, ev, "failed", 500);
    if (recv(c, buf, 1, 0) != 1) return 8;
    events(c, ev, "part", 500);
    if (recv(c, buf, 2, 0) != 2 || send(d, "z", 1, 0) != 1 || shutdown(d, SD_SEND)) return 9;
    Sleep(80);
    events(c, ev, "tail", 500);
    recv(c, buf, 1, 0);
    events(c, ev, "after", 100);
    closesocket(c);
    closesocket(d);
    closesocket(listener);
    WSACloseEvent(ev);
    WSACleanup();
    return 0;
}
