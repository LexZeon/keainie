/* SPDX-License-Identifier: MIT
 * Server 2025 notconn.c 只问 IPv4、recvfrom 不取地址。再问 IPv6、取地址和 WSARecvFrom。
 * 每问新开一只，只绑本机，串行，不尝试连接。库：-lws2_32 */
#include <winsock2.h>
#include <ws2tcpip.h>
#include <stdio.h>
#include <string.h>

enum state { FRESH, NONBLOCK, BOUND, LISTENING };
enum operation { RECV, FROM, FROM_ADDR, WSA_FROM, WSA_FROM_ADDR, AVAILABLE };
static const char *states[] = {"fresh", "nonblock", "bound", "listening"};
static const char *names[] = {"recv", "recvfrom", "recvfrom_addr", "wsafrom", "wsafrom_addr", "fionread"};

static int setup(SOCKET s, int family, enum state state)
{
    u_long on = 1;
    if (state == FRESH) return 0;
    if (state == NONBLOCK) return ioctlsocket(s, FIONBIO, &on);
    if (family == AF_INET) {
        struct sockaddr_in addr = {0};
        addr.sin_family = AF_INET;
        addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        if (bind(s, (struct sockaddr *)&addr, sizeof addr)) return -1;
    } else {
        struct sockaddr_in6 addr = {0};
        addr.sin6_family = AF_INET6;
        addr.sin6_addr.s6_addr[15] = 1;
        if (bind(s, (struct sockaddr *)&addr, sizeof addr)) return -1;
    }
    return state == LISTENING ? listen(s, 5) : 0;
}

static int ask(int family, enum state state, enum operation op)
{
    SOCKET s = socket(family, SOCK_STREAM, 0);
    struct sockaddr_storage peer;
    int len = sizeof peer, r, error;
    int address = op == FROM_ADDR || op == WSA_FROM_ADDR;
    struct sockaddr *from = address ? (struct sockaddr *)&peer : NULL;
    char data[8] = {0};
    WSABUF buffer = {sizeof data, data};
    DWORD got = 77, flags = 0;
    u_long n = 99;

    if (s == INVALID_SOCKET || setup(s, family, state)) {
        error = WSAGetLastError();
        fprintf(stderr, "setup %d %s %s e%d\n", family, states[state], names[op], error);
        if (s != INVALID_SOCKET) closesocket(s);
        return 1;
    }
    memset(&peer, 0x55, sizeof peer);
    WSASetLastError(0);
    switch (op) {
    case RECV: r = recv(s, data, sizeof data, 0); break;
    case FROM: case FROM_ADDR: r = recvfrom(s, data, sizeof data, 0, from, address ? &len : NULL); break;
    case WSA_FROM: case WSA_FROM_ADDR:
        r = WSARecvFrom(s, &buffer, 1, &got, &flags, from, address ? &len : NULL, NULL, NULL);
        break;
    default:
        r = ioctlsocket(s, FIONREAD, &n);
        if (!r) r = (int)n;
        break;
    }
    error = r == SOCKET_ERROR ? WSAGetLastError() : 0;
    printf("答 NC/tcp%s_%s_%s %d e%d\n", family == AF_INET ? "" : "6", states[state], names[op], r, error);
    fflush(stdout);
    return closesocket(s) != 0;
}

int main(void)
{
    WSADATA w;
    int failures = 0;
    if (WSAStartup(MAKEWORD(2, 2), &w)) return 2;
    for (int v6 = 0; v6 <= 1; ++v6)
        for (int state = FRESH; state <= LISTENING; ++state)
            for (int op = RECV; op <= AVAILABLE; ++op)
                failures += ask(v6 ? AF_INET6 : AF_INET, state, op);
    WSACleanup();
    return failures != 0;
}
