// SPDX-License-Identifier: MIT
/* net.c 的 exit_sending_*：交一整块以后不自己退出，等 leave-send.py 叫停环境。只连本机。 */
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char data[8 << 20];

int main(int argc, char **argv)
{
    WSADATA startup;
    struct sockaddr_in at = {0};
    SOCKET s;
    FILE *ready;
    int port, i;

    if (argc != 3 || (port = atoi(argv[1])) < 1 || port > 65535) return 2;
    if (WSAStartup(MAKEWORD(2, 2), &startup)) return 3;
    at.sin_family = AF_INET;
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    at.sin_port = htons((unsigned short)port);
    s = socket(AF_INET, SOCK_STREAM, 0);
    if (s == INVALID_SOCKET || connect(s, (struct sockaddr *)&at, sizeof at)) return 4;
    for (i = 0; i < (int)sizeof data; ++i) data[i] = (char)(i % 251);
    if (send(s, data, sizeof data, 0) != (int)sizeof data) return 5;
    if (!strcmp(argv[2], "shut")) {
        if (shutdown(s, SD_SEND)) return 6;
    } else if (strcmp(argv[2], "open") && closesocket(s)) return 7;
    ready = fopen("C:\\sent", "wb");
    if (!ready || fclose(ready)) return 8;
    Sleep(15000);
    return 9;
}
