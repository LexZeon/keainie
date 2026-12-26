/* SPDX-License-Identifier: MIT
 * httpapi.c 读网页请求的那一半：请求行、头、地址怎么拆。吃的是网上来的字节，所以单独放、不碰 Windows 的东西，
 * tools/fuzz/http-head.sh 在 Mac 上开着内存检查乱喂它。
 * 每一条照 RFC 9112、RFC 3986；哪些写法收、哪些答哪个错误，问的是真 Windows（tools/nt-answers/httpd.c）。 */
#ifndef KEAINIE_HTTP_HEAD_H
#define KEAINIE_HTTP_HEAD_H
#include <stdint.h>
#include <string.h>

/* 请求头最长多少（请求行也算；真 Windows 的 MaxRequestBytes 默认是这个数），最多几行 */
enum { MOST_HEAD = 16384, MOST_FIELDS = 200 };
/* 写坏了的：系统自己答什么（httpapi.c 的 refusals 照这个次序） */
enum Bad { GOOD, BAD_VERB, BAD_URL, BAD_HOST, BAD_FIELD, BAD_LENGTH, BAD_CODING, NO_LENGTH, BAD_VERSION, LONG_URL, LONG_HEAD, NOT_FOUND, UNAVAILABLE, OFFLINE, NO_QUEUE };

typedef struct { const char *at; int length; } Text;
typedef struct { Text name, value; int next; } Field; /* next：同名的下一个，没有是 -1 */
typedef struct {
    Text verb, raw, host, whole_host, path, query; /* query 带着问号；host 不带端口，whole_host 带着 */
    int major, minor, fields;
    Field field[MOST_FIELDS];
    int64_t length; /* 正文多长；没说是 -1 */
    char chunked, close, keep, expects;
} Head;

static inline int lower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static inline int same(Text a, const char *b)
{
    int i;
    for (i = 0; i < a.length; i++) if (!b[i] || lower(a.at[i]) != lower(b[i])) return 0;
    return !b[a.length];
}
static inline int same_text(Text a, Text b)
{
    int i;
    if (a.length != b.length) return 0;
    for (i = 0; i < a.length; i++) if (lower(a.at[i]) != lower(b.at[i])) return 0;
    return 1;
}
/* 逗号隔开的几样里有没有这一样 */
static inline int has(Text list, const char *word)
{
    int i = 0;
    while (i < list.length) {
        Text one;
        while (i < list.length && (list.at[i] == ' ' || list.at[i] == '\t' || list.at[i] == ',')) i++;
        one.at = list.at + i;
        while (i < list.length && list.at[i] != ',') i++;
        one.length = (int)(list.at + i - one.at);
        while (one.length && (one.at[one.length - 1] == ' ' || one.at[one.length - 1] == '\t')) one.length--;
        if (one.length && same(one, word)) return 1;
    }
    return 0;
}
/* RFC 9110 的 token */
static inline int is_token(Text t)
{
    int i;
    if (!t.length) return 0;
    for (i = 0; i < t.length; i++) if (t.at[i] <= 32 || t.at[i] > 126 || strchr("()<>@,;:\\\"/[]?={}", t.at[i])) return 0;
    return 1;
}
static inline int hex(int c) { return c >= '0' && c <= '9' ? c - '0' : lower(c) >= 'a' && lower(c) <= 'f' ? lower(c) - 'a' + 10 : -1; }

/* 头完了没有：答它占几个字节（连着空行），没完答 0 */
static inline int head_end(const char *at, int have)
{
    int i;
    for (i = 0; i < have; i++) {
        if (at[i] != '\n') continue;
        if (i + 1 < have && at[i + 1] == '\n') return i + 2;
        if (i + 2 < have && at[i + 1] == '\r' && at[i + 2] == '\n') return i + 3;
    }
    return 0;
}

/* 一行：答它从哪到哪（不带换行），at 挪到下一行 */
static inline Text line_of(const char **at, const char *end)
{
    Text t = {*at, 0};
    const char *stop = memchr(*at, '\n', end - *at);
    if (!stop) stop = end;
    *at = stop < end ? stop + 1 : end;
    t.length = (int)(stop - t.at);
    if (t.length && t.at[t.length - 1] == '\r') t.length--;
    return t;
}

/* host[:端口] 里的 host；写坏了的 length 是 -1 */
static inline Text host_of(Text t)
{
    int i, digits = 0;
    if (t.length && t.at[0] == '[') {
        for (i = 1; i < t.length && t.at[i] != ']'; i++) if (hex(t.at[i]) < 0 && t.at[i] != ':' && t.at[i] != '.') { t.length = -1; return t; }
        if (i == t.length) { t.length = -1; return t; }
        i++;
    } else {
        for (i = 0; i < t.length && t.at[i] != ':'; i++) if (t.at[i] <= 32 || t.at[i] == 127 || strchr("/\\?#@[]", t.at[i])) { t.length = -1; return t; }
    }
    if (i < t.length) {
        int k;
        if (t.at[i] != ':') { t.length = -1; return t; }
        for (k = i + 1; k < t.length; k++, digits++) if (t.at[k] < '0' || t.at[k] > '9') { t.length = -1; return t; }
        if (digits > 5) { t.length = -1; return t; }
    }
    t.length = i;
    return t;
}

/* 头里没有零字节以外的规矩：at 起 length 个字节是一整个头（head_end 答的） */
static enum Bad read_head(const char *at, int length, Head *h)
{
    const char *end = at + length;
    Text line, target, version, hosts = {0, -1};
    int i, first = 0;
    memset(h, 0, offsetof(Head, field));
    h->length = -1;
    /* 请求行以前的空行不算（RFC 9112 第 2.2 节） */
    do line = line_of(&at, end); while (!line.length && at < end && ++first < 4);
    for (i = 0; i < line.length && line.at[i] != ' '; i++) {}
    h->verb.at = line.at; h->verb.length = i;
    if (!is_token(h->verb) || h->verb.length > 255) return BAD_VERB;
    target.at = line.at + i; target.length = line.length - i;
    while (target.length && *target.at == ' ') target.at++, target.length--;
    /* 最后一个空格后面是版本；没有版本的是 HTTP/0.9 */
    version.at = target.at + target.length; version.length = 0;
    for (i = target.length; i > 0; i--) if (target.at[i - 1] == ' ') { version.at = target.at + i; version.length = target.length - i; target.length = i - 1; break; }
    while (target.length && target.at[target.length - 1] == ' ') target.length--;
    if (version.length) {
        if (version.length != 8 || memcmp(version.at, "HTTP/", 5) || version.at[6] != '.' || version.at[5] < '0' || version.at[5] > '9' || version.at[7] < '0' || version.at[7] > '9') return BAD_URL;
        h->major = version.at[5] - '0'; h->minor = version.at[7] - '0';
    } else h->minor = 9;
    h->raw = target;
    for (i = 0; i < target.length; i++) {
        if (target.at[i] == '?') break; /* 问号后面原样，不解 */
        if (target.at[i] == '%' && (i + 2 >= target.length || hex(target.at[i + 1]) < 0 || hex(target.at[i + 2]) < 0 || (target.at[i + 1] == '0' && target.at[i + 2] == '0'))) return BAD_URL;
        if ((unsigned char)target.at[i] < 32 || target.at[i] == 127) return BAD_URL;
    }
    if (!target.length) return BAD_URL;
    if (*target.at != '/') {
        /* http://host/… 的整个写法；OPTIONS 的 * 也收 */
        Text rest = target;
        if (rest.length > 7 && (same((Text){rest.at, 7}, "http://") || (rest.length > 8 && same((Text){rest.at, 8}, "https://")))) {
            int skip = lower(rest.at[4]) == 's' ? 8 : 7;
            rest.at += skip; rest.length -= skip;
            for (i = 0; i < rest.length && rest.at[i] != '/' && rest.at[i] != '?'; i++) {}
            hosts.at = rest.at; hosts.length = i;
            target.at = rest.at + i; target.length = rest.length - i;
            if (!target.length) { target.at = "/"; target.length = 1; }
            if (*target.at != '/') return BAD_URL;
        } else if (!(target.length == 1 && *target.at == '*' && same(h->verb, "OPTIONS"))) return BAD_URL;
    }
    for (i = 0; i < target.length && target.at[i] != '?'; i++) {}
    h->path.at = target.at; h->path.length = i;
    h->query.at = target.at + i; h->query.length = target.length - i;
    if (h->major != 1 && version.length) return BAD_VERSION;

    while (at < end) {
        Field *f = &h->field[h->fields];
        Text name;
        line = line_of(&at, end);
        if (!line.length) break;
        if (h->fields == MOST_FIELDS) return LONG_HEAD;
        for (i = 0; i < line.length && line.at[i] != ':'; i++) {}
        if (i == line.length) return BAD_FIELD;
        name.at = line.at; name.length = i;
        while (name.length && (name.at[name.length - 1] == ' ' || name.at[name.length - 1] == '\t')) name.length--; /* 真 Windows 收 "A : b" */
        if (!is_token(name)) return BAD_FIELD; /* 折行的（以空格开头）也在这里答不行 */
        f->name = name;
        f->value.at = line.at + i + 1; f->value.length = line.length - i - 1;
        while (f->value.length && (*f->value.at == ' ' || *f->value.at == '\t')) f->value.at++, f->value.length--;
        while (f->value.length && (f->value.at[f->value.length - 1] == ' ' || f->value.at[f->value.length - 1] == '\t')) f->value.length--;
        for (i = 0; i < f->value.length; i++) if (((unsigned char)f->value.at[i] < 32 && f->value.at[i] != '\t') || f->value.at[i] == 127) return BAD_FIELD;
        f->next = -1;
        for (i = 0; i < h->fields; i++) if (same_text(h->field[i].name, name)) {
            int last = i;
            while (h->field[last].next >= 0) last = h->field[last].next;
            h->field[last].next = h->fields;
            break;
        }
        if (i < h->fields && same(name, "Referer")) return BAD_FIELD; /* referers；别的同名的都并得起来（get、cookies） */
        if (same(name, "Host")) {
            if (i < h->fields) return BAD_FIELD; /* 两个 Host */
            if (hosts.length < 0) hosts = f->value; /* 请求行里写了的算请求行的 */
        } else if (same(name, "Content-Length")) {
            int64_t n = 0;
            int k;
            if (!f->value.length || f->value.length > 18) return BAD_LENGTH;
            for (k = 0; k < f->value.length; k++) { if (f->value.at[k] < '0' || f->value.at[k] > '9') return BAD_LENGTH; n = n * 10 + (f->value.at[k] - '0'); }
            if (h->length >= 0 && h->length != n) return BAD_FIELD;
            h->length = n;
        } else if (same(name, "Transfer-Encoding")) {
            if (h->chunked || !same(f->value, "chunked")) return BAD_CODING;
            h->chunked = 1;
        } else if (same(name, "Connection")) {
            if (has(f->value, "close")) h->close = 1;
            if (has(f->value, "keep-alive")) h->keep = 1;
        } else if (same(name, "Expect")) {
            if (same(f->value, "100-continue")) h->expects = 1;
        }
        h->fields++;
    }
    /* 两样都写了的，照哪个都可能被人钻空子（RFC 9112 第 6.1 节）：不收 */
    if (h->chunked && h->length >= 0) return BAD_LENGTH;
    if (hosts.length <= 0) return BAD_HOST;
    h->whole_host = hosts;
    h->host = host_of(hosts);
    if (h->host.length <= 0) return BAD_HOST;
    if (h->length < 0 && !h->chunked && (same(h->verb, "POST") || same(h->verb, "PUT"))) return NO_LENGTH;
    return GOOD;
}

/* 地址里的路：%xx 解开，按 UTF-8 认成字（认不出的一个字节一个字），反斜杠当斜杠，连着的斜杠并成一个，. 和 .. 走掉。
 * out 至少要 path.length + 1 个，答写了几个 */
static int cook_path(Text path, uint16_t *out)
{
    int i = 0, n = 0;
    while (i < path.length) {
        unsigned char part[4];
        int k, have, used[4], want = 1;
        uint32_t c;
        for (k = i, have = 0; have < 4 && k < path.length; have++) {
            int hi = path.at[k] == '%' && k + 2 < path.length ? hex(path.at[k + 1]) : -1, lo = hi >= 0 ? hex(path.at[k + 2]) : -1;
            part[have] = lo >= 0 ? (unsigned char)(hi * 16 + lo) : (unsigned char)path.at[k];
            k += lo >= 0 ? 3 : 1;
            used[have] = k;
        }
        c = part[0];
        if (c >= 0xc2 && c < 0xf5) {
            int need = c < 0xe0 ? 2 : c < 0xf0 ? 3 : 4, ok = have >= need, j;
            uint32_t v = c & (0xff >> (need + 1));
            for (j = 1; ok && j < need; j++) { ok = (part[j] & 0xc0) == 0x80; v = v << 6 | (part[j] & 0x3f); }
            if (ok && !(need == 3 && (v < 0x800 || (v >= 0xd800 && v < 0xe000))) && !(need == 4 && (v < 0x10000 || v > 0x10ffff))) { c = v; want = need; }
        }
        i = used[want - 1];
        if (c == '\\') c = '/';
        if (c == '/' && n && out[n - 1] == '/') continue;
        if (c > 0xffff) { out[n++] = (uint16_t)(0xd7c0 + (c >> 10)); out[n++] = (uint16_t)(0xdc00 | (c & 0x3ff)); } else out[n++] = (uint16_t)c;
    }
    /* 走掉 . 和 ..：每一段是「/…」 */
    {
        int from = 0, to = 0, last = 0;
        while (from < n) {
            int stop = from + 1, long_;
            while (stop < n && out[stop] != '/') stop++;
            long_ = stop - from;
            last = 0;
            if (long_ == 2 && out[from] == '/' && out[from + 1] == '.') last = 1;
            else if (long_ == 3 && out[from] == '/' && out[from + 1] == '.' && out[from + 2] == '.') {
                last = 1;
                while (to > 0 && out[--to] != '/') {}
            } else { memmove(out + to, out + from, long_ * sizeof(*out)); to += long_; }
            from = stop;
        }
        if (last || !to) out[to++] = '/';
        n = to;
    }
    return n;
}

/* 一块一块来的正文（RFC 9112 第 7.1 节）：一块开头那一行「多长;别的」。答这一行占几个字节，没到齐答 0，写坏了答 -1 */
static int chunk_line(const char *at, int have, uint64_t *size)
{
    int i, digits = 0;
    uint64_t n = 0;
    for (i = 0; i < have && hex(at[i]) >= 0; i++, digits++) n = n << 4 | (unsigned)hex(at[i]);
    if (digits > 15 || (!digits && have)) return -1;
    for (; i < have; i++) {
        if (at[i] == '\n') { *size = n; return i + 1; }
        if (i == digits && at[i] != ';' && at[i] != '\r' && at[i] != ' ' && at[i] != '\t') return -1;
        if (i > 1000) return -1;
    }
    return 0;
}
#endif
