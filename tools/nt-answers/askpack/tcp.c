// SPDX-License-Identifier: MIT
// Server 2025 的 notconn/windows-2025.tsv 已答 IPv4 四态的 recv、无地址 recvfrom、
// FIONREAD。只补其余三种入口，再量 IPv6 全六种。每个状态都用新套接字。
#define main original
#include "../notconn/entry.c"
#undef main

int main(void)
{
    WSADATA w;
    if (WSAStartup(MAKEWORD(2, 2), &w)) return 2;
    int failed = 0;
    for (int op = RECV; op <= AVAILABLE; ++op) {
        for (int state = FRESH; state <= LISTENING; ++state) {
            if (op == FROM_ADDR || op == WSA_FROM || op == WSA_FROM_ADDR)
                failed |= ask(AF_INET, state, op);
            failed |= ask(AF_INET6, state, op);
        }
    }
    WSACleanup();
    return failed;
}
