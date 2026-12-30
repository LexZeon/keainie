# SPDX-License-Identifier: LGPL-2.1-or-later
"""照 proxy-routing.py 取补过的真实函数。用内存分次喂响应，替掉传输和回调，不联网。"""
import sys
from pathlib import Path

source = (Path(sys.argv[1]) / "winhttp/request.c").read_text()


def function(name):
    start = source.index(name)
    print(source[start:source.index("\n}", start) + 2])


print(r"""
#include <winsock2.h>
#include <windows.h>
#include <winhttp.h>
#include <zlib.h>
#include <assert.h>
#include <stdio.h>
#define TRACE(...)
#define ACTUAL_DEFAULT_RECEIVE_RESPONSE_TIMEOUT 21000
struct request {
    struct { DWORD decompression; } hdr;
    struct { WCHAR *value; } headers[1];
    struct decoder *decoder;
    DWORD read_pos, read_size, read_chunked_size, read_reply_len;
    BOOL read_chunked, read_chunked_eof;
    UINT64 content_length, content_read;
    char read_buf[8192];
    void *netconn;
    int receive_timeout, receive_response_timeout;
};
static int get_header_index(struct request *r, WCHAR *name, int i, BOOL req) { return 0; }
static void close_connection(struct request *r) { r->netconn = NULL; }
static void finished_reading(struct request *r) { r->netconn = NULL; }
static DWORD query_data_ready(struct request *r) { return 0; }
static DWORD reason;
static void send_callback(void *h, DWORD what, void *data, DWORD n) {
    if (what == WINHTTP_CALLBACK_STATUS_SECURE_FAILURE && n == 4) reason = *(DWORD *)data;
}
static BYTE wire[90000], original[32768], copy[32768];
static int pos, length, step;
static DWORD netconn_recv(void *c, char *buf, int size, int flags, int *n) {
    *n = min(size, min(step, length-pos));
    if (!step) return WSAETIMEDOUT;
    memcpy(buf, wire+pos, *n);
    pos += *n;
    return 0;
}
""")
# Net/afd_refused_all 是底座给 DLL 的输入。取 WSAPoll 的整个回填循环，
# 分别喂连接失败、同一套接字三项和两只不同套接字。
dlls = Path(sys.argv[1])
ws = (dlls / "ws2_32/socket.c").read_text()
afd = (dlls.parent / "include/wine/afd.h").read_text()
print("\n".join(line for line in afd.splitlines() if line.startswith("#define AFD_POLL_")))
start = ws.index("    if (!status)\n    {", ws.index("int WINAPI WSAPoll("))
print(r"""
struct answers { unsigned count; struct { SOCKET socket; int flags; } sockets[3]; };
static int fill(WSAPOLLFD *fds, ULONG count, struct answers *params) {
    ULONG i, j;
    int status=0, ret_count=0;
""")
print(ws[start:ws.index("    if (status == STATUS_TIMEOUT)", start)])
print(r"""
    return ret_count;
}
static int poll_cases(void) {
    struct answers a = {1, {{7,AFD_POLL_CONNECT_ERR}}};
    WSAPOLLFD fail = {7,POLLIN|POLLOUT,0};
    WSAPOLLFD f[] = {{7,POLLRDNORM,0},{7,POLLWRNORM,0},{7,POLLIN|POLLOUT,0}};
    WSAPOLLFD g[] = {{7,POLLOUT,0},{8,POLLIN,0}};
    int bad = fill(&fail,1,&a)!=1 || fail.revents!=0x13;
    a = (struct answers){3, {{7,AFD_POLL_READ},{7,AFD_POLL_WRITE},{7,AFD_POLL_READ|AFD_POLL_WRITE}}};
    bad += fill(f,3,&a)!=3 || f[0].revents!=0x100 || f[1].revents!=0x10 || f[2].revents!=0x110;
    a = (struct answers){2, {{8,AFD_POLL_HUP},{7,AFD_POLL_WRITE}}};
    bad += fill(g,2,&a)!=2 || g[0].revents!=0x10 || g[1].revents!=2;
    printf("poll cases=3 bad=%d\n",bad);
    return bad;
}
""")
for name in ("static int request_receive_response_timeout(", "static DWORD secure_failure(",
             "static void remove_data(", "static DWORD read_more_data(", "static DWORD discard_eol(",
             "static void update_value_from_digit(", "static BOOL get_chunk_size(", "static DWORD start_next_chunk(",
             "static DWORD refill_buffer(", "static DWORD get_available_data(", "static BOOL end_of_read_data("):
    function(name)
print(source[source.index("struct decoder\n{"):source.index("static DWORD read_data(")])
function("static DWORD read_data(")
function("static DWORD query_data_available(")
print(r"""
static int run(int bits, int chunks, int mode, int large, int direct) {
    struct request r = {0};
    z_stream enc = {0};
    BYTE compressed[40000];
    DWORD n, avail, total = 0, err = 0;
    int size = large ? sizeof(original) : 11;
    r.hdr.decompression = 3;
    r.headers[0].value = bits == 31 ? L"gzip" : L"deflate";
    enc.zalloc = decoder_alloc;
    enc.zfree = decoder_free;
    if (deflateInit2(&enc, 6, Z_DEFLATED, bits, 8, Z_DEFAULT_STRATEGY) != Z_OK) return 1;
    enc.next_in = original;
    enc.avail_in = size;
    enc.next_out = compressed;
    enc.avail_out = sizeof(compressed);
    if (deflate(&enc, Z_FINISH) != Z_STREAM_END) return 1;
    int bytes = enc.total_out;
    deflateEnd(&enc);
    if (mode == 1) bytes--;
    length = pos = 0;
    if (chunks) {
        for (int i=0; i<bytes; i+=47) {
            int m = min(47, bytes-i);
            length += sprintf((char *)wire+length, "%x\r\n", m);
            memcpy(wire+length, compressed+i, m);
            length += m;
            memcpy(wire+length, "\r\n", 2);
            length += 2;
        }
        memcpy(wire+length, "0\r\n\r\n", 5);
        length += 5;
        r.read_chunked = TRUE;
        r.read_chunked_size = ~0u;
        r.content_length = ~0ull;
    } else {
        memcpy(wire, compressed, bytes);
        r.content_length = length = bytes;
    }
    if (start_decoder(&r) || !r.decoder) return 1;
    for (;;) {
        BYTE data[307];
        if (!direct && ((err=query_data_available(&r, &avail, FALSE)) || !avail)) break;
        if ((err=read_data(&r, data, sizeof(data), &n, FALSE)) || !n) break;
        if (n > sizeof(data) || total+n > size) { err=1; break; }
        memcpy(copy+total, data, n);
        total += n;
    }
    free_decoder(&r);
    if (mode == 2) return err != ERROR_WINHTTP_TIMEOUT;
    if (mode == 1) return err != ERROR_WINHTTP_INVALID_SERVER_RESPONSE;
    return err || total != size || memcmp(copy, original, size);
}

int main(void) {
    int bad = 0, cases = 0;
    struct request r = {0};
    for (int pattern=0; pattern<2; pattern++) {
        unsigned seed = 12;
        for (int i=0; i<sizeof(original); i++) {
            seed = seed*1664525u+1013904223u;
            original[i] = pattern ? seed >> 24 : 1;
        }
        for (int bits=15; bits<=31; bits+=16)
        for (int chunks=0; chunks<2; chunks++)
        for (int mode=0; mode<3; mode++)
        for (int large=0; large<2; large++)
        for (int direct=0; direct<2; direct++) {
            step = mode == 2 ? 0 : large ? 131 : 1;
            if (run(bits,chunks,mode,large,direct)) { printf("bad pattern=%d bits=%d chunks=%d mode=%d large=%d direct=%d\n",pattern,bits,chunks,mode,large,direct); bad++; }
            cases++;
        }
    }
    printf("decode cases=%d bad=%d\n", cases, bad);
    bad += poll_cases();
    r.receive_timeout = 150;
    r.receive_response_timeout = -1;
    bad += request_receive_response_timeout(&r) != 150;
    r.receive_response_timeout = 50;
    bad += request_receive_response_timeout(&r) != 50;
    DWORD errors[] = {12057, 12169, 12170, 12045, 12038, 12037, 12179, 12157};
    for (int i=0; i<8; i++) {
        reason = 0;
        bad += secure_failure(&r, errors[i]) != 12175 || reason != (i==7 ? 0x80000000u : 1u<<i);
    }
    bad += secure_failure(&r, 12002) != 12002;
    printf("total bad=%d\n", bad);
    return !!bad;
}
""")
