/* SPDX-License-Identifier: MIT
 * 没连上（或没绑过）的套接字上收、发：答什么错，当场答还是挂起。每一次调用放在单独的线程里，三秒不回来记「不回来」
 * 库：-lws2_32 */
#include <winsock2.h>
#include <ws2tcpip.h>
#include <stdio.h>
#include <string.h>
#define ANS(n, ...) (printf("答 NC/%s ", n), printf(__VA_ARGS__), printf("\n"), fflush(stdout))
static struct sockaddr_in loop(int port) { struct sockaddr_in a; memset(&a, 0, sizeof a); a.sin_family = AF_INET; a.sin_addr.s_addr = htonl(0x7f000001); a.sin_port = htons((u_short)port); return a; }
struct job { SOCKET s; int what; int r, e; char over[96]; };
static DWORD WINAPI work(void *p)
{
    struct job *j = p; static char b[64]; WSABUF w = {8, b}; DWORD got = 77, fl = 0; WSAOVERLAPPED o; int r = 0;
    memset(&o, 0, sizeof o); o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL); WSASetLastError(0);
    switch (j->what) {
    case 0: r = recv(j->s, b, 8, 0); break;
    case 1: r = send(j->s, "a", 1, 0); break;
    case 2: r = recv(j->s, b, 0, 0); break;
    case 3: r = send(j->s, "", 0, 0); break;
    case 4: r = recv(j->s, b, 8, MSG_PEEK); break;
    case 5: r = recvfrom(j->s, b, 8, 0, NULL, NULL); break;
    case 6: r = WSARecv(j->s, &w, 1, NULL, &fl, &o, NULL); break;
    case 7: w.len = 1; r = WSASend(j->s, &w, 1, NULL, 0, &o, NULL); break;
    case 8: r = WSARecv(j->s, &w, 1, &got, &fl, NULL, NULL); break;
    case 9: { u_long n = 99; r = ioctlsocket(j->s, FIONREAD, &n); if (!r) r = (int)n; break; }
    }
    j->r = r; j->e = r == SOCKET_ERROR ? WSAGetLastError() : 0;
    if ((j->what == 6 || j->what == 7) && j->e == WSA_IO_PENDING) {
        DWORD wait = WaitForSingleObject(o.hEvent, 500); BOOL ok; if (wait) CancelIoEx((HANDLE)j->s, &o);
        ok = WSAGetOverlappedResult(j->s, &o, &got, TRUE, &fl); sprintf(j->over, " 挂起 %lx %d,e%d", wait, ok, ok ? 0 : WSAGetLastError()); }
    return 0;
}
static const char *names[] = {"recv", "send", "recv0", "send0", "peek", "recvfrom", "over_recv", "over_send", "wsarecv", "fionread"};
static SOCKET make(const char *kind)
{
    int udp = kind[0] == 'u'; SOCKET s = socket(AF_INET, udp ? SOCK_DGRAM : SOCK_STREAM, 0); struct sockaddr_in a = loop(0); u_long one = 1; int n = sizeof a;
    if (strstr(kind, "bound") || strstr(kind, "listening") || strstr(kind, "refused")) bind(s, (void *)&a, sizeof a);
    if (strstr(kind, "listening")) listen(s, 5);
    if (strstr(kind, "refused")) { SOCKET t = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in to = loop(0); bind(t, (void *)&to, sizeof to); getsockname(t, (void *)&to, &n); closesocket(t); connect(s, (void *)&to, sizeof to); }
    if (strstr(kind, "nonblock")) ioctlsocket(s, FIONBIO, &one);
    return s;
}
int main(void)
{
    static const char *kinds[] = {"tcp_fresh", "tcp_bound", "tcp_listening", "tcp_refused", "tcp_nonblock", "udp_fresh", "udp_bound", "udp_nonblock"};
    static struct job jobs[8][10]; static HANDLE t[8][10]; WSADATA w; int k, i; char n[64]; DWORD end;
    WSAStartup(0x202, &w);
    for (k = 0; k < 8; k++) for (i = 0; i < 10; i++) { jobs[k][i].s = make(kinds[k]); jobs[k][i].what = i; }
    for (k = 0; k < 8; k++) for (i = 0; i < 10; i++) t[k][i] = CreateThread(NULL, 0, work, &jobs[k][i], 0, NULL);
    end = GetTickCount() + 3000;
    for (k = 0; k < 8; k++) for (i = 0; i < 10; i++) {
        DWORD now = GetTickCount(), wait = WaitForSingleObject(t[k][i], now < end ? end - now : 0);
        sprintf(n, "%s_%s", kinds[k], names[i]);
        if (wait) ANS(n, "不回来"); else ANS(n, "%d e%d%s", jobs[k][i].r, jobs[k][i].e, jobs[k][i].over);
    }
    fflush(stdout); ExitProcess(0);
}
