/* 发回声（ping）：IcmpSendEcho 一家答什么。答案来自真 Windows。SPDX-License-Identifier: MIT */
#include <winsock2.h>
#include <ws2ipdef.h>
#include <windows.h>
#include <winternl.h>
#include <iphlpapi.h>
#include <ipexport.h>
#include <icmpapi.h>
#include <stdio.h>
typedef unsigned char u8;
static u8 data[70000], back[80000];
#define LO 0x0100007f
static void show(const char *what, DWORD n, DWORD error, u8 *buf, unsigned want, const u8 *sent, unsigned room)
{
    ICMP_ECHO_REPLY *r = (void *)buf; unsigned i, head = 0;
    printf("%s：%lu", what, n); if (!n) printf(" 错%lu", error);
    for (i = 0; i < room && i < sizeof(*r); i++) if (buf[i] != 0xcc) head = 1;
    if (!head) { printf(" 没写\n"); return; }
    printf(" 谁 %08lx 状态 %lu 快%d 长 %u 保留 %u", r->Address, r->Status, r->RoundTripTime < 500, r->DataSize, r->Reserved);
    if (r->Data) printf(" 料在 +%ld", (long)((u8 *)r->Data - buf)); else printf(" 料空");
    printf(" 选项 ttl %u tos %u 标志 %u 长 %u", r->Options.Ttl, r->Options.Tos, r->Options.Flags, r->Options.OptionsSize);
    if (r->Options.OptionsData) printf(" 在 +%ld", (long)(r->Options.OptionsData - buf)); else printf(" 空");
    if (r->Data && r->DataSize && r->DataSize <= want) printf(" 料对%d", !memcmp(r->Data, sent, r->DataSize));
    printf("\n");
}
static void one(HANDLE h, const char *what, IPAddr to, unsigned len, IP_OPTION_INFORMATION *o, unsigned room, DWORD wait)
{
    DWORD n, e; memset(back, 0xcc, sizeof(back)); SetLastError(77); n = IcmpSendEcho(h, to, data, len, o, back, room, wait); e = GetLastError(); show(what, n, e, back, len, data, room);
}
static int apcs; static void WINAPI apc(void *ctx, IO_STATUS_BLOCK *io, ULONG r) { apcs++; printf("  叫到 %p 保留 %lu 状态 %08lx 多少 %lu\n", ctx, r, io ? (ULONG)io->Status : 1, io ? (ULONG)io->Information : 0); }
static DWORD run(const char *args, char *out, unsigned room, DWORD *ms)
{
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE }; HANDLE r, w; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; char cmd[300]; DWORD n, at = 0, code = 99, t;
    CreatePipe(&r, &w, &sa, 0); SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0); si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = si.hStdError = w; si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    sprintf(cmd, "ping.exe %s", args); t = GetTickCount(); if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { CloseHandle(r); CloseHandle(w); return 98; }
    CloseHandle(w); while (at < room - 1 && ReadFile(r, out + at, room - 1 - at, &n, NULL) && n) at += n; out[at] = 0;
    WaitForSingleObject(pi.hProcess, 30000); *ms = GetTickCount() - t; GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); CloseHandle(r); return code;
}
int main(int argc, char **argv)
{
    const char *seg = argc > 1 ? argv[1] : "send"; HANDLE h = IcmpCreateFile(); unsigned i; WSADATA wsa;
    setvbuf(stdout, 0, _IONBF, 0); WSAStartup(0x202, &wsa); for (i = 0; i < sizeof(data); i++) data[i] = i * 7 + (i >> 8);
    printf("把手好%d\n", h != INVALID_HANDLE_VALUE);
    if (!strcmp(seg, "send"))
    {
        static const unsigned lens[] = { 0, 1, 32, 1000, 1472, 1473, 8000, 65500, 65507, 65508, 65535 }; IP_OPTION_INFORMATION o = { 5, 0, 0, 0, NULL }; char t[60];
        for (i = 0; i < ARRAYSIZE(lens); i++) { sprintf(t, "长 %u", lens[i]); one(h, t, LO, lens[i], NULL, sizeof(back), 2000); }
        one(h, "ttl 5", LO, 32, &o, sizeof(back), 2000); o.Ttl = 0; one(h, "ttl 0", LO, 32, &o, sizeof(back), 2000); o.Ttl = 255; one(h, "ttl 255", LO, 32, &o, sizeof(back), 2000);
        o.Ttl = 64; o.Flags = IP_FLAG_DF; one(h, "不许切", LO, 32, &o, sizeof(back), 2000); one(h, "不许切，长", LO, 8000, &o, sizeof(back), 2000); o.Flags = 0; o.Tos = 8; one(h, "tos 8", LO, 32, &o, sizeof(back), 2000);
        one(h, "127.0.0.2", 0x0200007f, 32, NULL, sizeof(back), 2000); one(h, "127.255.255.254", 0xfeffff7f, 32, NULL, sizeof(back), 2000);
    }
    else if (!strcmp(seg, "room"))
    {
        unsigned s = sizeof(ICMP_ECHO_REPLY), k[] = { 0, 1, s - 1, s, s + 1, s + 31, s + 32, s + 39, s + 40, s + 100 }; char t[60];
        for (i = 0; i < ARRAYSIZE(k); i++) { if (k[i] < s) sprintf(t, "地方比头小 %u", s - k[i]); else sprintf(t, "地方头加 %u", k[i] - s); one(h, t, LO, 32, NULL, k[i], 2000); }
        SetLastError(77); printf("不给地方：%lu", IcmpSendEcho(h, LO, data, 32, NULL, NULL, 100, 1000)); printf(" 错%lu\n", GetLastError());
        SetLastError(77); printf("不给料，长 32：%lu", IcmpSendEcho(h, LO, NULL, 32, NULL, back, 1000, 1000)); printf(" 错%lu\n", GetLastError());
        one(h, "不给料，长 0", LO, 0, NULL, s, 1000); one(h, "不给料，长 0，加 8", LO, 0, NULL, s + 8, 1000);
    }
    else if (!strcmp(seg, "wrong"))
    {
        one(INVALID_HANDLE_VALUE, "坏把手", LO, 32, NULL, 1000, 1000); one(NULL, "空把手", LO, 32, NULL, 1000, 1000);
        one(h, "谁也不是", 0, 32, NULL, 1000, 1000); one(h, "等 0", LO, 32, NULL, 1000, 0); one(h, "等到头", LO, 32, NULL, 1000, INFINITE);
        SetLastError(77); i = IcmpCloseHandle(INVALID_HANDLE_VALUE); printf("关坏的 %u 错%lu\n", i, GetLastError()); SetLastError(77); i = IcmpCloseHandle(NULL); printf("关空的 %u 错%lu\n", i, GetLastError());
        SetLastError(77); i = IcmpCloseHandle(h); printf("关 %u 错%lu\n", i, GetLastError()); 
        memset(back, 0, 200); SetLastError(77); i = IcmpParseReplies(back, 200); printf("拆空的 %u 错%lu\n", i, GetLastError()); ((ICMP_ECHO_REPLY *)back)->Status = 11010; SetLastError(77); i = IcmpParseReplies(back, 200); printf("拆没等到的 %u 错%lu\n", i, GetLastError()); ((ICMP_ECHO_REPLY *)back)->Status = 0; ((ICMP_ECHO_REPLY *)back)->Reserved = 1; SetLastError(77); i = IcmpParseReplies(back, 200); printf("拆一份的 %u 错%lu\n", i, GetLastError());
    }
    else if (!strcmp(seg, "later"))
    {
        HANDLE e = CreateEventW(NULL, TRUE, FALSE, NULL); DWORD r, err;
        memset(back, 0xcc, 1000); SetLastError(77); r = IcmpSendEcho2(h, e, NULL, NULL, LO, data, 32, NULL, back, 1000, 2000); err = GetLastError(); printf("事件：先回 %lu 错%lu 等 %lu\n", r, err, WaitForSingleObject(e, 5000)); SetLastError(77); r = IcmpParseReplies(back, 1000); show("事件", r, GetLastError(), back, 32, data, 1000);
        memset(back, 0xcc, 1000); SetLastError(77); r = IcmpSendEcho2(h, NULL, (void *)apc, (void *)0x1234, LO, data, 32, NULL, back, 1000, 2000); err = GetLastError(); printf("回叫：先回 %lu 错%lu 叫过%d\n", r, err, apcs); r = SleepEx(5000, TRUE); printf("睡醒 %lu 叫过%d\n", r, apcs); r = IcmpParseReplies(back, 1000); show("回叫", r, GetLastError(), back, 32, data, 1000);
        ResetEvent(e); apcs = 0; memset(back, 0xcc, 1000); SetLastError(77); r = IcmpSendEcho2(h, e, (void *)apc, (void *)0x1234, LO, data, 32, NULL, back, 1000, 2000); err = GetLastError(); printf("都给：先回 %lu 错%lu", r, err); r = WaitForSingleObject(e, 2000); printf(" 等 %lu", r); SleepEx(200, TRUE); printf(" 叫过%d\n", apcs);
        SetLastError(77); r = IcmpSendEcho2Ex(h, NULL, NULL, NULL, LO, LO, data, 32, NULL, back, 1000, 2000); printf("从自己发 %lu\n", r); SetLastError(77); r = IcmpSendEcho2Ex(h, NULL, NULL, NULL, 0x01020308, LO, data, 32, NULL, back, 1000, 2000); printf("从别人那儿发 %lu 错%lu\n", r, GetLastError());
        r = IcmpCloseHandle(h); printf("关 %lu\n", r);
    }
    else if (!strcmp(seg, "six"))
    {
        HANDLE s6 = Icmp6CreateFile(); struct sockaddr_in6 from, to; IP_OPTION_INFORMATION o = { 64, 0, 0, 0, NULL }; ICMPV6_ECHO_REPLY *r6 = (void *)back; DWORD r, err; unsigned len[] = { 0, 1, 32, 2000 };
        memset(&from, 0, sizeof(from)); from.sin6_family = AF_INET6; to = from; to.sin6_addr.s6_addr[15] = 1;
        for (i = 0; i < ARRAYSIZE(len); i++) { memset(back, 0xcc, 4000); SetLastError(77); r = Icmp6SendEcho2(s6, NULL, NULL, NULL, &from, &to, data, len[i], &o, back, 4000, 2000); err = GetLastError(); printf("六版长 %u：%lu", len[i], r); if (!r) printf(" 错%lu", err); printf(" 状态 %lu 快%d 号 %04x %04x 末 %04x 口 %u 料对%d\n", (ULONG)r6->Status, r6->RoundTripTime < 500, r6->Address.sin6_addr[0], r6->Address.sin6_addr[1], r6->Address.sin6_addr[7], r6->Address.sin6_port, !memcmp(back + sizeof(*r6), data, len[i])); }
        memset(back, 0xcc, 4000); r = Icmp6SendEcho2(s6, NULL, NULL, NULL, &from, &to, data, 4, &o, back, 4000, 2000); r6->RoundTripTime = 0; printf("六版原样"); for (i = 0; i < 48; i++) printf("%s%02x", i % 4 ? "" : " ", back[i]); printf("\n");
        memset(back, 0xcc, 4000); SetLastError(77); r = Icmp6SendEcho2(s6, NULL, NULL, NULL, &from, &to, data, 32, &o, back, sizeof(*r6) - 1, 2000); printf("六版地方小 %lu 错%lu\n", r, GetLastError()); SetLastError(77); r = Icmp6SendEcho2(s6, NULL, NULL, NULL, &from, &to, data, 32, &o, back, sizeof(*r6) + 8, 2000); printf("六版地方加 8：%lu 错%lu\n", r, GetLastError()); printf("六版头 %u\n", (unsigned)sizeof(*r6)); IcmpCloseHandle(s6);
    }
    else if (!strcmp(seg, "far")) /* 机器外头的，各台机器不一样：只拿来看，不进题单 */
    {
        static const char *to[] = { "192.0.2.1", "240.0.0.1", "255.255.255.255", "224.0.0.1", "10.255.255.1", "169.254.1.1", "8.8.8.8", "0.0.0.1" }; IP_OPTION_INFORMATION o = { 1, 0, 0, 0, NULL }; DWORD t; char host[256]; struct hostent *he;
        for (i = 0; i < ARRAYSIZE(to); i++) { t = GetTickCount(); one(h, to[i], inet_addr(to[i]), 32, NULL, 1000, 700); printf("  用了 %lu\n", (GetTickCount() - t) / 100); one(h, "  ttl 1", inet_addr(to[i]), 32, &o, 1000, 700); }
        gethostname(host, 256); he = gethostbyname(host); if (he) { one(h, "自己", *(IPAddr *)he->h_addr, 32, NULL, 1000, 700); one(h, "自己，很长", *(IPAddr *)he->h_addr, 65535, NULL, 70000, 700); one(h, "自己，ttl 1", *(IPAddr *)he->h_addr, 32, &o, 1000, 700); }
    }
    else if (!strcmp(seg, "ping"))
    {
        static const char *a[] = { "-n 1 127.0.0.1", "-n 3 127.0.0.1", "127.0.0.1 -n 2", "/n 1 127.0.0.1", "-n 1 -l 100 127.0.0.1", "-n 1 -w 500 127.0.0.1", "-n 1 -i 9 127.0.0.1", "-n 1 -f 127.0.0.1", "-n 1 -4 localhost", "-n 1 -6 localhost", "-n 1 ::1", "-4 -n 1 ::1", "-n 1 -a 127.0.0.1", "-n 1 -S 127.0.0.1 127.0.0.1", "-n 1 -v 0 127.0.0.1", "-n 1 -j 127.0.0.1 127.0.0.1", "-n 1 -r 1 127.0.0.1", "", "-?", "/?", "-n", "-n 0 127.0.0.1", "-n x 127.0.0.1", "-l 65501 127.0.0.1", "-l 65500 -n 1 127.0.0.1", "-w 0 -n 1 127.0.0.1", "-i 0 127.0.0.1", "-i 256 127.0.0.1", "-zz 127.0.0.1", "-n 1 no-such-name.invalid", "127.0.0.1 127.0.0.2", "-n 1 0.0.0.0", "-n 2 -n 1 127.0.0.1", "-N 1 127.0.0.1", "-n1 127.0.0.1" };
        static char out[20000]; for (i = 0; i < ARRAYSIZE(a); i++) { DWORD ms = 0, code = run(a[i], out, sizeof(out), &ms); char *p; int lines = 0, ttl = 0, lt = 0, by = 0; for (p = out; *p; p++) { if (*p == '\n') lines++; if (!strncmp(p, "TTL=", 4)) ttl++; if (!strncmp(p, "time<1ms", 8)) lt++; if (!strncmp(p, "bytes=", 6)) by++; }
            printf("ping [%s] 退 %lu 约 %lu 秒 出%s TTL= %d bytes= %d\n", a[i], code, (ms + 400) / 1000, lines ? "有" : "无", ttl, by); }
    }
    return 0;
}
