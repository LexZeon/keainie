/* SPDX-License-Identifier: MIT
 * 乱喂读网页请求头的那份（base/dlls/http_head.h）：好的请求随手改几个字节、截一截、拼一拼，每回正好放进那么大的一块内存，
 * 多读一个字节 AddressSanitizer 就报；路里还留着 . 和 .. 的也算错。改了那份就跑一回：
 *   clang -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -I base/dlls -o http-head tools/nt-answers/http-head-fuzz.c
 *   ./http-head <几回> <种子> */
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include "http_head.h"
static const char *seeds[] = {
    "GET /a/b%20c/../d?x=1&y=%41 HTTP/1.1\r\nHost: localhost:48123\r\nX-One:  two  \r\nCookie: a=b\r\nX-One: three\r\n\r\n",
    "POST http://[::1]:80/%E4%B8%AD/%F0%9F%98%80/..//./.. HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nConnection: a, close ,keep-alive\r\nExpect: 100-continue\r\n\r\n",
    "\r\nOPTIONS * HTTP/1.0\nHost: [::1]\nContent-Length: 00012\nA : b\n\n", "PUT /%2e%2e/%5c%5C\\x HTTP/1.1\r\nhost: a:65535\r\ncontent-length: 1\r\nContent-Length: 1\r\n\r\n", "GET /\r\n\r\n"};
static unsigned long long s; static unsigned next(unsigned n) { s ^= s << 13; s ^= s >> 7; s ^= s << 17; return (unsigned)((s >> 16) % n); }
int main(int count, char **args)
{
    long i, rounds = count > 1 ? atol(args[1]) : 100000; long seen[13] = {0}; static Head h;
    s = count > 2 ? strtoull(args[2], NULL, 0) : 88172645463325252ULL;
    for (i = 0; i < rounds; i++) {
        const char *seed = seeds[next(5)], *more = seeds[next(5)]; int n = strlen(seed), m = next(4) ? 0 : (int)strlen(more), k, end; char *text; uint16_t *out;
        text = malloc(n + m + 2000); memcpy(text, seed, n); memcpy(text + n, more, m); n += m;
        for (k = next(6); k > 0; k--) switch (next(5)) {
        case 0: text[next(n)] = (char)next(256); break;
        case 1: text[next(n)] = " \r\n:/%?.\\[],0"[next(14)]; break;
        case 2: { int at = next(n), cut = next(n - at + 1); if (cut < n) { memmove(text + at, text + at + cut, n - at - cut); n -= cut; } break; }
        case 3: { int at = next(n + 1), big = next(100); memmove(text + at + big, text + at, n - at); memset(text + at, "a/.%\n"[next(5)], big); n += big; break; }
        case 4: { int from = next(n), to = next(n), len = next(20); if (from + len <= n && to + len <= n) memmove(text + to, text + from, len); break; }
        }
        end = head_end(text, n); if (!end) end = n;
        if (end) {
            char *exact = malloc(end); enum Bad bad; memcpy(exact, text, end); bad = read_head(exact, end, &h); seen[bad]++;
            if (bad == GOOD) {
                int got, f; if (h.fields > MOST_FIELDS || h.length < -1) abort();
                for (f = 0; f < h.fields; f++) if (h.field[f].next >= h.fields || (h.field[f].next >= 0 && h.field[f].next <= f)) abort();
                out = malloc((h.path.length + 1) * 2); got = cook_path(h.path, out); if (got > h.path.length + 1 || got < 1) abort();
                /* 出来的路里不许还有 . 和 ..，这是给程序判权限用的 */
                for (f = 0; f + 1 < got; f++) if (out[f] == '/' && out[f + 1] == '.' && (f + 2 == got || out[f + 2] == '/' || (out[f + 2] == '.' && (f + 3 == got || out[f + 3] == '/')))) { printf("留着点 %.*s\n", h.path.length, h.path.at); abort(); }
                free(out);
            }
            free(exact);
        }
        free(text);
        { /* 一块一块来的正文，每块开头那一行 */
            static const char *lines[] = {"5\r\n", "1F;name=\"x\" \r\n", "0\r\n\r\n", "FFFFFFFFFFFFFFF\n", "00000000000000001\r\n"};
            const char *line = lines[next(5)]; int n = (int)strlen(line), cut = next(n + 1), at, got; char *exact = malloc(cut + 1); uint64_t size = 0;
            memcpy(exact + 1, line, cut); if (cut) for (k = next(3); k > 0; k--) exact[1 + next(cut)] = "0fG;\r\n \t"[next(8)];
            got = chunk_line(exact + 1, cut, &size); if (got < -1 || got > cut || size >> 60) abort();
            for (at = 0; got > 0 && at < got - 1; at++) if (exact[1 + at] == '\n') abort();
            free(exact);
        }
    }
    for (i = 0; i < 13; i++) printf("%ld ", seen[i]);
    printf("\n");
    return 0;
}
