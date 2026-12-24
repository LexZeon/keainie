/* SPDX-License-Identifier: MIT
 * 等着收带外数据（recv 的 MSG_OOB），这时对面硬断、好好关了、只是不发了；关了以后才来收；和本机的名字查得到地址。
 * 每道题都有上限，等不到的答 stuck。一行一个答案：Urgent/<题>\t<答案>。库：-lws2_32。用 tools/nt-answers/one.sh 跑。 */
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define P(x) printf("Urgent/" x "\t"
static SOCKET A, B, listener;
static struct sockaddr_in where = {AF_INET};
static void pair_up(void)
{
    A = socket(AF_INET, SOCK_STREAM, 0);
    connect(A, (struct sockaddr *)&where, sizeof where);
    B = accept(listener, NULL, NULL);
}
typedef struct { SOCKET s; int flags, n; DWORD e; char data[8]; HANDLE t; } Job;
static DWORD WINAPI job(void *p)
{
    Job *j = p;
    WSASetLastError(0);
    j->n = recv(j->s, j->data, 1, j->flags);
    j->e = WSAGetLastError();
    return 0;
}
static Job *go(SOCKET s, int flags)
{
    Job *j = calloc(1, sizeof *j);
    j->s = s;
    j->flags = flags;
    j->t = CreateThread(NULL, 0, job, j, 0, NULL);
    WaitForSingleObject(j->t, 150);
    return j;
}
static const char *done(Job *j)
{
    static char out[8][80];
    static int at;
    char *o = out[at = (at + 1) & 7];
    if (WaitForSingleObject(j->t, 1500)) sprintf(o, "stuck");
    else sprintf(o, j->data[0] ? "%d e%lu %s" : "%d e%lu", j->n, j->e, j->data);
    return o;
}
static void hard(SOCKET s)
{
    struct linger l = {1, 0};
    setsockopt(s, SOL_SOCKET, SO_LINGER, (char *)&l, sizeof l);
    closesocket(s);
}

int main(void)
{
    WSADATA data;
    u_long on = 1;
    int size = sizeof where, i;
    Job *j;
    setvbuf(stdout, NULL, _IONBF, 0);
    WSAStartup(0x202, &data);
    where.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    listener = socket(AF_INET, SOCK_STREAM, 0);
    bind(listener, (struct sockaddr *)&where, sizeof where);
    getsockname(listener, (struct sockaddr *)&where, &size);
    listen(listener, 5);
    pair_up(); j = go(B, MSG_OOB); hard(A); P("reset") "%s\n", done(j)); P("reset_again") "%s\n", done(go(B, MSG_OOB))); P("reset_plain") "%s\n", done(go(B, 0)));
    pair_up(); j = go(B, MSG_OOB); closesocket(A); P("closed") "%s\n", done(j)); P("closed_again") "%s\n", done(go(B, MSG_OOB))); P("closed_plain") "%s\n", done(go(B, 0)));
    pair_up(); j = go(B, MSG_OOB); shutdown(A, SD_SEND); P("shut") "%s\n", done(j)); P("shut_plain") "%s\n", done(go(B, 0)));
    pair_up(); j = go(B, MSG_OOB); send(A, "ab", 2, 0); closesocket(A); P("data_then_closed") "%s\n", done(j)); P("data_then_closed_plain") "%s\n", done(go(B, 0)));
    pair_up(); j = go(B, MSG_OOB); send(A, "u", 1, MSG_OOB); P("comes") "%s\n", done(j)); P("none_left") "%s\n", (closesocket(A), done(go(B, MSG_OOB))));
    /* 读到过末尾再收带外的 */
    pair_up(); closesocket(A); P("ended_plain") "%s\n", done(go(B, 0))); P("ended_urgent") "%s\n", done(go(B, MSG_OOB)));
    pair_up(); hard(A); Sleep(100); P("reset_before") "%s\n", done(go(B, MSG_OOB)));
    pair_up(); closesocket(A); Sleep(100); P("closed_before") "%s\n", done(go(B, MSG_OOB)));
    pair_up(); ioctlsocket(B, FIONBIO, &on); P("nonblock_none") "%s\n", done(go(B, MSG_OOB))); closesocket(A); Sleep(100); P("nonblock_closed") "%s\n", done(go(B, MSG_OOB)));
    pair_up(); shutdown(B, SD_RECEIVE); P("own_shut") "%s\n", done(go(B, MSG_OOB)));
    {
        /* 重叠的 */
        WSAOVERLAPPED o = {0};
        char text[4] = "";
        WSABUF one = {1, text};
        DWORD flags = MSG_OOB, n = 0, e, k;
        for (i = 0; i < 2; i++) {
            pair_up();
            memset(&o, 0, sizeof o);
            o.hEvent = WSACreateEvent();
            flags = MSG_OOB;
            WSASetLastError(0);
            e = WSARecv(B, &one, 1, NULL, &flags, &o, NULL) ? WSAGetLastError() : 0;
            if (i) hard(A); else closesocket(A);
            k = WaitForSingleObject(o.hEvent, 1500);
            WSASetLastError(0);
            if (k) printf("Urgent/overlapped_%s\t%lu stuck\n", i ? "reset" : "closed", e);
            else {
                BOOL ok = WSAGetOverlappedResult(B, &o, &n, FALSE, &flags);
                printf("Urgent/overlapped_%s\t%lu / %d e%d n%lu\n", i ? "reset" : "closed", e, ok, WSAGetLastError(), n);
            }
        }
    }
    {
        /* 自己的名字查得到自己的地址（文档「gethostbyname function」） */
        char own[256] = "", text[8] = "";
        struct hostent *found;
        struct addrinfo ask = {0}, *list = NULL, *a;
        int own_ones = 0, all = 0, error;
        gethostname(own, sizeof own);
        found = gethostbyname(own);
        error = found ? 0 : WSAGetLastError();
        if (found) sprintf(text, "%d", found->h_addrtype);
        for (i = 0; found && found->h_addr_list[i]; i++) {
            SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
            struct sockaddr_in mine = {AF_INET};
            memcpy(&mine.sin_addr, found->h_addr_list[i], 4);
            all++;
            own_ones += bind(s, (struct sockaddr *)&mine, sizeof mine) == 0;
            closesocket(s);
        }
        P("own_name") "e%d family=%s some=%d all_mine=%d\n", error, text, all > 0, all == own_ones);
        ask.ai_family = AF_INET;
        error = getaddrinfo(own, "80", &ask, &list);
        for (all = own_ones = 0, a = list; a; a = a->ai_next) {
            SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
            struct sockaddr_in mine = *(struct sockaddr_in *)a->ai_addr;
            mine.sin_port = 0;
            all++;
            own_ones += bind(s, (struct sockaddr *)&mine, sizeof mine) == 0;
            closesocket(s);
        }
        P("own_name_list") "e%d some=%d all_mine=%d\n", error, all > 0, all == own_ones);
        SetLastError(0);
        found = gethostbyname("");
        P("no_name") "%d\n", found && found->h_addr_list[0]);
    }
    P("end") "1\n");
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
