/* SPDX-License-Identifier: MIT
 * 微软「Using SO_REUSEADDR and SO_EXCLUSIVEADDRUSE」。等答案：两种顺序、同一个用户，
 * 再绑的一方也要求独占或重用时错误号是否相同。只绑临时端口，不监听、不发包。链接 ws2_32。 */
#define _WIN32_WINNT 0x0601
#include <winsock2.h>
#include <ws2tcpip.h>
#include <stdio.h>

static int option(SOCKET s, int which)
{
    int on = 1;
    return which && setsockopt(s, SOL_SOCKET, which, (char *)&on, sizeof(on)) ? WSAGetLastError() : 0;
}

static void pair(int family, int type, int first, int mode)
{
    SOCKADDR_STORAGE any = {0}, local = {0};
    SOCKET a = socket(family, type, 0), b = socket(family, type, 0);
    int six = family == AF_INET6, size = six ? sizeof(SOCKADDR_IN6) : sizeof(SOCKADDR_IN);
    SOCKADDR *one = (SOCKADDR *)(first ? &any : &local), *two = (SOCKADDR *)(first ? &local : &any);
    int err, retry = -1;
    printf("v%d %s %s mode%d ", six ? 6 : 4, type == SOCK_STREAM ? "tcp" : "udp", first ? "all-first" : "local-first", mode);
    any.ss_family = local.ss_family = (ADDRESS_FAMILY)family;
    if (six) ((SOCKADDR_IN6 *)&local)->sin6_addr = in6addr_loopback;
    else ((SOCKADDR_IN *)&local)->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (a == INVALID_SOCKET || b == INVALID_SOCKET) { puts("socket failed"); goto done; }
    err = option(first ? a : b, SO_EXCLUSIVEADDRUSE);
    if (!err) err = option(first ? b : a, mode == 0 ? 0 : mode == 1 ? SO_EXCLUSIVEADDRUSE : SO_REUSEADDR);
    if (err) { printf("option %d\n", err); goto done; }
    if (bind(a, one, size) || getsockname(a, one, &size)) { printf("first %d\n", WSAGetLastError()); goto done; }
    if (six) ((SOCKADDR_IN6 *)two)->sin6_port = ((SOCKADDR_IN6 *)one)->sin6_port;
    else ((SOCKADDR_IN *)two)->sin_port = ((SOCKADDR_IN *)one)->sin_port;
    err = bind(b, two, size) ? WSAGetLastError() : 0;
    closesocket(a);
    a = INVALID_SOCKET;
    if (err) retry = bind(b, two, size) ? WSAGetLastError() : 0;
    printf("second %d retry %d\n", err, retry);
done:
    if (a != INVALID_SOCKET) closesocket(a);
    if (b != INVALID_SOCKET) closesocket(b);
}

int main(void)
{
    WSADATA data;
    int six, udp, first, mode;
    if (WSAStartup(MAKEWORD(2,2), &data)) return 1;
    for (six = 0; six <= 1; six++)
        for (udp = 0; udp <= 1; udp++)
            for (first = 1; first >= 0; first--)
                for (mode = 0; mode <= 2; mode++)
                    pair(six ? AF_INET6 : AF_INET, udp ? SOCK_DGRAM : SOCK_STREAM, first, mode);
    WSACleanup();
    return 0;
}
