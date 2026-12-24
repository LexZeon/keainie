/* SPDX-License-Identifier: MIT
 * 套接字上直接用 NtDeviceIoControlFile 收（libuv 这样收 UDP）：0x12017 收、0x1201b 收一份数据报。编号、参数照 libuv 公开的源码
 * （MIT，src/win/winsock.h）：WSABUF 数组、几个、AFD 标志（2 是重叠的）、TDI 标志（0x20 普通、0x40 带外、0x80 看一眼、0x8000 有多少收多少），
 * 收数据报的后面再加地址、地址长度两个指针。没有公开文档，答案都是真 Windows 的。
 * 每行一个答案：Afd/<题>\t<答案>。库：-lws2_32 -lntdll */
#include <winsock2.h>
#include <windows.h>
#include <winternl.h>
#include <ws2tcpip.h>
#include <stdio.h>
#include <string.h>

typedef struct { WSABUF *buffers; ULONG count, afd, tdi; } Receive;
typedef struct { WSABUF *buffers; ULONG count, afd, tdi; struct sockaddr *address; int *length; } Datagram;
#define RECEIVE 0x12017
#define DATAGRAM 0x1201b
enum { OVERLAPPED_ = 2, NORMAL = 0x20, EXPEDITED = 0x40, PEEK = 0x80, PARTIAL = 0x8000, WAIT_ALL = 0x4000 };

static HANDLE event;
static IO_STATUS_BLOCK iosb;
static char got[64];
static WSABUF buffer = {sizeof(got), got};

/* 头一回答的状态；挂着的等到有结果（最多 300 毫秒），没有就写 等着 */
static void ask(const char *name, SOCKET s, ULONG code, void *in, ULONG length, void (*later)(void))
{
    static const char *hex = "0123456789abcdef";
    char text[140] = "";
    unsigned i;
    NTSTATUS st;
    DWORD waited;
    memset(got, '.', sizeof(got));
    memset(&iosb, 0x55, sizeof(iosb));
    st = NtDeviceIoControlFile((HANDLE)s, event, NULL, NULL, &iosb, code, in, length, NULL, 0);
    printf("Afd/%s\t%08lx", name, st);
    if (later) later();
    waited = WaitForSingleObject(event, 300);
    if (st == (NTSTATUS)0x103) printf(waited ? " 等着" : " 后来");
    else printf(waited ? " 没触发" : " 触发");
    if (iosb.Status == 0x55555555) printf(" io=没写");
    else printf(" io=%08lx,%lld", iosb.Status, (long long)iosb.Information);
    for (i = 0; i < 8; i++)
        if (got[i] >= ' ') text[i] = got[i];
        else text[i] = hex[got[i] & 15];
    printf(" %s\n", text);
    fflush(stdout);
    if (st == (NTSTATUS)0x103 && waited) {
        CancelIoEx((HANDLE)s, NULL);
        WaitForSingleObject(event, 1000);
    }
}

static SOCKET from, to;
static void give(void) { Sleep(30); send(from, "later", 5, 0); }
static void leave(void) { Sleep(30); closesocket(from); }

static SOCKET bound(int type, struct sockaddr_in *a)
{
    int n = sizeof(*a);
    SOCKET s = WSASocketW(AF_INET, type, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    memset(a, 0, sizeof(*a));
    a->sin_family = AF_INET;
    a->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(s, (struct sockaddr *)a, sizeof(*a));
    getsockname(s, (struct sockaddr *)a, &n);
    return s;
}

static void pair_tcp(void)
{
    struct sockaddr_in a;
    SOCKET l = bound(SOCK_STREAM, &a);
    listen(l, 1);
    from = WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    connect(from, (struct sockaddr *)&a, sizeof(a));
    to = accept(l, NULL, NULL);
    closesocket(l);
}

static void pair_udp(void)
{
    struct sockaddr_in a;
    to = bound(SOCK_DGRAM, &a);
    from = WSASocketW(AF_INET, SOCK_DGRAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    connect(from, (struct sockaddr *)&a, sizeof(a));
}

static void put(const char *s) { send(from, s, (int)strlen(s), 0); Sleep(20); }

int main(void)
{
    WSADATA data;
    Receive r = {&buffer, 1, OVERLAPPED_, NORMAL};
    Datagram d;
    struct sockaddr_in6 address;
    int length = sizeof(address);
    WSABUF none = {0, got}, two[2] = {{2, got}, {20, got + 4}}, small = {3, got}, bad = {8, (char *)0x10};
    u_long on = 1;
    WSAStartup(0x202, &data);
    event = CreateEventW(NULL, TRUE, FALSE, NULL);
    setvbuf(stdout, NULL, _IONBF, 0);

    pair_udp();
    memset(&d, 0, sizeof(d));
    d.buffers = &buffer; d.count = 1; d.afd = OVERLAPPED_; d.tdi = NORMAL; d.address = (struct sockaddr *)&address; d.length = &length;
#define U(name, later) do { memset(&address, 0x55, sizeof(address)); length = sizeof(address); ask("udp_" name, to, DATAGRAM, &d, sizeof(d), later); \
        printf("Afd/udp_" name "_from\t%d %d %d\n", address.sin6_family, length, address.sin6_family == AF_INET && ((struct sockaddr_in *)&address)->sin_addr.s_addr == htonl(INADDR_LOOPBACK)); } while (0)
    U("none", NULL);
    U("later", give);
    put("one");
    U("ready", NULL);
    put("one"); put("two");
    d.tdi = NORMAL | PEEK;
    U("peek", NULL);
    d.tdi = NORMAL;
    U("after_peek", NULL);
    d.buffers = &small;
    put("too long");
    U("cut_before", NULL);
    U("cut", NULL);
    d.buffers = &buffer;
    U("after_cut", NULL);
    put("peeked long");
    d.buffers = &none; d.tdi = NORMAL | PEEK;
    U("zero_peek", NULL);
    d.buffers = &buffer; d.tdi = NORMAL;
    U("after_zero_peek", NULL);
    d.buffers = &none; d.tdi = NORMAL | PEEK;
    U("zero_peek_later", give);
    d.buffers = &buffer; d.tdi = NORMAL;
    U("after_zero_later", NULL);
    /* 没连着的 UDP 用收流的那个码（libuv 也这样） */
    ask("udp_stream_none", to, RECEIVE, &r, sizeof(r), NULL);
    ask("udp_stream_later", to, RECEIVE, &r, sizeof(r), give);
    r.buffers = &none; r.tdi = NORMAL | PEEK;
    ask("udp_stream_zero_peek", to, RECEIVE, &r, sizeof(r), give);
    r.buffers = &small; r.tdi = NORMAL;
    ask("udp_stream_cut", to, RECEIVE, &r, sizeof(r), NULL);
    r.buffers = &buffer;
    /* 地址不要、长度不够 */
    d.address = NULL; d.length = NULL;
    put("noaddr");
    ask("udp_no_address", to, DATAGRAM, &d, sizeof(d), NULL);
    d.address = (struct sockaddr *)&address; d.length = &length;
    put("short");
    memset(&address, 0x55, sizeof(address));
    length = 4;
    ask("udp_short_address", to, DATAGRAM, &d, sizeof(d), NULL);
    printf("Afd/udp_short_address_from\t%d %d\n", address.sin6_family, length);
    length = sizeof(address);
    /* 不重叠、不阻塞 */
    ioctlsocket(to, FIONBIO, &on);
    U("nonblocking_overlapped", NULL);
    d.afd = 0;
    U("nonblocking_plain", NULL);
    put("nb");
    U("nonblocking_ready", NULL);
    on = 0;
    ioctlsocket(to, FIONBIO, &on);
    U("blocking_plain", give);
    d.afd = OVERLAPPED_;
    d.tdi = 0;
    put("no kind");
    U("no_kind", NULL);
    d.tdi = NORMAL | EXPEDITED;
    U("both_kinds", NULL);
    d.tdi = EXPEDITED;
    U("urgent", NULL);
    d.tdi = NORMAL;
    U("left", NULL);
    d.count = 0;
    put("count");
    U("no_buffers", NULL);
    d.count = 1;
    U("after_no_buffers", NULL);
    d.buffers = &bad;
    put("bad");
    U("bad_buffer", NULL);
    d.buffers = (WSABUF *)0x10;
    U("bad_buffers", NULL);
    d.buffers = &buffer;
    U("after_bad", NULL);
    put("sizes");
    ask("udp_input_short", to, DATAGRAM, &d, 24, NULL);
    ask("udp_input_none", to, DATAGRAM, NULL, 0, NULL);
    ask("udp_input_long", to, DATAGRAM, &d, 48, NULL);
    closesocket(from); closesocket(to);

    pair_tcp();
    ask("tcp_none", to, RECEIVE, &r, sizeof(r), NULL);
    ask("tcp_later", to, RECEIVE, &r, sizeof(r), give);
    put("stream");
    r.tdi = NORMAL | PEEK;
    ask("tcp_peek", to, RECEIVE, &r, sizeof(r), NULL);
    r.tdi = NORMAL;
    r.buffers = &small;
    ask("tcp_part", to, RECEIVE, &r, sizeof(r), NULL);
    r.buffers = two; r.count = 2;
    ask("tcp_two", to, RECEIVE, &r, sizeof(r), NULL);
    r.buffers = &none; r.count = 1;
    ask("tcp_zero_none", to, RECEIVE, &r, sizeof(r), NULL);
    ask("tcp_zero_later", to, RECEIVE, &r, sizeof(r), give);
    r.buffers = &buffer;
    ask("tcp_after_zero", to, RECEIVE, &r, sizeof(r), NULL);
    r.tdi = NORMAL | PARTIAL;
    ask("tcp_partial", to, RECEIVE, &r, sizeof(r), give);
    r.tdi = NORMAL | WAIT_ALL;
    small.len = 8; r.buffers = &small;
    ask("tcp_wait_all", to, RECEIVE, &r, sizeof(r), give);
    r.buffers = &buffer; r.tdi = NORMAL; small.len = 3;
    ask("tcp_after_wait_all", to, RECEIVE, &r, sizeof(r), give);
    send(from, "!", 1, MSG_OOB); Sleep(20);
    r.tdi = EXPEDITED;
    ask("tcp_urgent", to, RECEIVE, &r, sizeof(r), NULL);
    ask("tcp_urgent_none", to, RECEIVE, &r, sizeof(r), NULL);
    r.tdi = 0;
    put("no kind");
    ask("tcp_no_kind", to, RECEIVE, &r, sizeof(r), NULL);
    r.tdi = NORMAL | EXPEDITED;
    ask("tcp_both_kinds", to, RECEIVE, &r, sizeof(r), NULL);
    r.tdi = NORMAL;
    ask("tcp_left", to, RECEIVE, &r, sizeof(r), give);
    ask("tcp_input_short", to, RECEIVE, &r, 16, NULL);
    ask("tcp_input_long", to, RECEIVE, &r, 40, give);
    d.buffers = &buffer; d.tdi = NORMAL;
    put("tcp dgram");
    ask("tcp_datagram", to, DATAGRAM, &d, sizeof(d), NULL);
    ask("tcp_after_datagram", to, RECEIVE, &r, sizeof(r), give);
    ask("tcp_closed", to, RECEIVE, &r, sizeof(r), leave);
    ask("tcp_closed_again", to, RECEIVE, &r, sizeof(r), NULL);
    shutdown(to, SD_RECEIVE);
    ask("tcp_shut", to, RECEIVE, &r, sizeof(r), NULL);
    closesocket(to);
    to = WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    ask("tcp_not_connected", to, RECEIVE, &r, sizeof(r), NULL);
    closesocket(to);
    to = WSASocketW(AF_INET, SOCK_DGRAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    ask("udp_not_bound", to, DATAGRAM, &d, sizeof(d), NULL);
    closesocket(to);
    return 0;
}
