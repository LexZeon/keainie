/* SPDX-License-Identifier: MIT
 * RFC 1952 §2、RFC 1951 §3。给 tar 读单个 gzip 成员，解到自动删除的临时文件。
 * 在校验尾部 CRC32 和 ISIZE 之前不让 tar 触碰目标目录。 */
#pragma once
#include "common.h"

enum { WINDOW = 32768, LIMIT = 256 * 1024 * 1024 };
static DWORD crc_table[256];

static void crc_init(void)
{
    for (unsigned i = 0; i < 256; i++) {
        DWORD v = i;
        for (int bit = 0; bit < 8; bit++) v = (v >> 1) ^ (v & 1 ? 0xedb88320U : 0);
        crc_table[i] = v;
    }
}

static DWORD crc_byte(DWORD previous, BYTE value)
{
    return crc_table[(previous ^ value) & 255] ^ (previous >> 8);
}

struct reader {
    HANDLE file, spool;
    BYTE input[16384], window[WINDOW];
    DWORD at, length, count, crc, pending;
    unsigned bits;
    DWORD remaining, capacity;
    BOOL bad, bounded;
};

static BYTE get_byte(struct reader *r)
{
    if (r->bad) return 0;
    if (r->at == r->length) {
        DWORD n = sizeof(r->input);
        if (r->bounded && n > r->remaining) n = r->remaining;
        if (!n || !ReadFile(r->file, r->input, n, &r->length, NULL) || !r->length) {
            r->bad = TRUE;
            return 0;
        }
        if (r->bounded) r->remaining -= r->length;
        r->at = 0;
    }
    return r->input[r->at++];
}

/* RFC 1951 §3.1.1。低位先放。每次最多取 16 位，余下的一定不足一个字节。 */
static unsigned take(struct reader *r, unsigned n)
{
    while (r->bits < n) {
        r->pending |= (DWORD)get_byte(r) << r->bits;
        r->bits += 8;
    }
    unsigned value = r->pending & ((1U << n) - 1);
    r->pending >>= n;
    r->bits -= n;
    return value;
}

static DWORD little32(struct reader *r)
{
    DWORD lo = take(r, 16);
    return lo | ((DWORD)take(r, 16) << 16);
}

static BOOL append_byte(struct reader *r, BYTE value)
{
    if (r->bad || r->count >= r->capacity) return FALSE;
    r->window[r->count++ % WINDOW] = value;
    r->crc = crc_byte(r->crc, value);
    return r->count % WINDOW || bytes(r->spool, r->window, WINDOW);
}

/* RFC 1951 §3.2.2。按码长排，同长按符号编号排。先算每层首码和下标。 */
struct codes {
    unsigned count[16], first[16], start[16], symbol[288];
};

static BOOL alphabet(struct codes *c, const BYTE *lengths, unsigned n)
{
    unsigned next[16], code = 0, used = 0;
    memset(c->count, 0, sizeof(c->count));
    for (unsigned i = 0; i < n; i++) if (lengths[i]) c->count[lengths[i]]++;
    for (unsigned bits = 1; bits <= 15; bits++) {
        next[bits] = c->start[bits] = used;
        c->first[bits] = code;
        used += c->count[bits];
        code += c->count[bits];
        if (code > (1U << bits)) return FALSE;
        code <<= 1;
    }
    for (unsigned i = 0; i < n; i++) if (lengths[i]) c->symbol[next[lengths[i]]++] = i;
    return code == 65536 || !used || (used == 1 && c->count[1] == 1);
}

static unsigned decode(struct reader *r, const struct codes *c)
{
    unsigned code = 0;
    for (unsigned bits = 1; bits <= 15; bits++) {
        code = code*2 + take(r, 1);
        unsigned delta = code - c->first[bits];
        if (delta < c->count[bits]) return c->symbol[c->start[bits]+delta];
    }
    r->bad = TRUE;
    return 0;
}

/* RFC 1951 §3.2.6、§3.2.7。动态码表中的 16、17、18 连续展开，可跨两张表。 */
static BOOL tables(struct reader *r, unsigned type, struct codes *lit, struct codes *dist)
{
    BYTE lens[288+32] = {0};
    unsigned a = 288, b = 32;
    if (type == 1) {
        for (unsigned i = 0; i < a; i++) lens[i] = i < 144 ? 8 : i < 256 ? 9 : i < 280 ? 7 : 8;
        memset(lens+a, 5, b);
    } else {
        static const BYTE order[] = {16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15};
        struct codes sizes;
        BYTE lengths[19] = {0};
        a = 257 + take(r, 5);
        b = 1 + take(r, 5);
        unsigned n = 4 + take(r, 4);
        if (a > 286) return FALSE;
        for (unsigned i = 0; i < n; i++) lengths[order[i]] = (BYTE)take(r, 3);
        if (!alphabet(&sizes, lengths, 19)) return FALSE;
        for (unsigned i = 0; i < a+b; ) {
            unsigned code = decode(r, &sizes);
            if (r->bad || (!i && code == 16)) return FALSE;
            if (code < 16) lens[i++] = (BYTE)code;
            else {
                unsigned times = code == 16 ? 3+take(r,2) : code == 17 ? 3+take(r,3) : 11+take(r,7);
                if (times > a+b-i) return FALSE;
                memset(lens+i, code == 16 ? lens[i-1] : 0, times);
                i += times;
            }
        }
    }
    return !r->bad && lens[256] && alphabet(lit, lens, a) && alphabet(dist, lens+a, b);
}

static const unsigned lengths[] = {3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,
    35,43,51,59,67,83,99,115,131,163,195,227,258};

/* RFC 1951 §3.2.4、§3.2.5。距离可以小于长度，刚写入的也能接着读。 */
static BOOL inflate_block(struct reader *r, unsigned type)
{
    struct codes lit, dist;
    if (type == 3) return FALSE;
    if (!type) {
        r->pending = r->bits = 0;
        unsigned n = take(r, 16);
        if (take(r, 16) != (n ^ 65535)) return FALSE;
        while (n--) if (!append_byte(r, get_byte(r))) return FALSE;
        return !r->bad;
    }
    if (!tables(r, type, &lit, &dist)) return FALSE;
    for (;;) {
        unsigned code = decode(r, &lit);
        if (r->bad || code > 285) return FALSE;
        if (code == 256) return TRUE;
        if (code < 256) {
            if (!append_byte(r, (BYTE)code)) return FALSE;
            continue;
        }
        unsigned i = code - 257;
        unsigned n = lengths[i] + take(r, i < 8 || i == 28 ? 0 : i/4-1);
        unsigned d = decode(r, &dist);
        if (r->bad || d > 29) return FALSE;
        unsigned shift = d < 4 ? 0 : d/2-1;
        unsigned back = d < 4 ? d+1 : 1 + ((2+(d&1)) << shift) + take(r, shift);
        if (back > r->count) return FALSE;
        while (n--) if (!append_byte(r, r->window[(r->count-back) % WINDOW])) return FALSE;
    }
}

static BYTE header_byte(struct reader *r)
{
    BYTE b = get_byte(r);
    r->crc = crc_byte(r->crc, b);
    return b;
}

static BOOL inflate_stream(struct reader *r)
{
    unsigned final;
    do {
        final = take(r, 1);
        unsigned type = take(r, 2);
        if (r->bad || !inflate_block(r, type)) return FALSE;
    } while (!final);
    r->pending = r->bits = 0;
    return TRUE;
}

static BOOL gunzip(HANDLE file, HANDLE spool)
{
    struct reader r = {0};
    r.file = file;
    r.capacity = LIMIT;
    r.spool = spool;
    r.crc = MAXDWORD;
    crc_init();
    if (header_byte(&r) != 31 || header_byte(&r) != 139 || header_byte(&r) != 8) return FALSE;
    unsigned flags = header_byte(&r);
    if (flags & 0xe0) return FALSE;
    for (int i = 0; i < 6; i++) header_byte(&r);
    if (flags & 4) {
        unsigned size = header_byte(&r);
        size += header_byte(&r) * 256;
        while (size--) header_byte(&r);
    }
    for (unsigned bit = 8; bit <= 16; bit *= 2) {
        if (flags & bit) {
            unsigned n = 0;
            while (header_byte(&r)) if (++n > 65535) return FALSE;
        }
    }
    if ((flags & 2) && take(&r, 16) != ((~r.crc) & 65535)) return FALSE;
    if (r.bad) return FALSE;
    r.crc = MAXDWORD;
    if (!inflate_stream(&r)) return FALSE;
    if (little32(&r) != ~r.crc || little32(&r) != r.count || r.bad || r.at != r.length) return FALSE;
    DWORD trailing;
    return ReadFile(file, r.input, 1, &trailing, NULL) && !trailing && bytes(spool, r.window, r.count % WINDOW);
}

/* 微软 GetTempPathW、CreateFileW。只建新文件，关掉最后一个句柄就清掉。 */
static HANDLE temporary(void)
{
    static unsigned sequence;
    WCHAR path[MAX_PATH];
    DWORD len = GetTempPathW(ARRAYSIZE(path), path);
    if (!len || len >= MAX_PATH-48) return INVALID_HANDLE_VALUE;
    _snwprintf(path+len, MAX_PATH-len, L"tar-%lu-%lu-%u.tmp", GetCurrentProcessId(), GetTickCount(), ++sequence);
    return CreateFileW(path, GENERIC_READ | GENERIC_WRITE | DELETE, 0, NULL, CREATE_NEW,
                       FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, NULL);
}

/* RFC 1951 §3.2.6。写固定表块，每块独立找重复串。位流按低位先放，
 * Huffman 码本身从高位开始。每个三字节前缀只试最近的一次，最长 258 字节。 */
struct writer {
    HANDLE out;
    BYTE buffer[16384];
    DWORD used, pending;
    unsigned bits;
    BOOL failed;
};

static void send_bits(struct writer *w, unsigned value, unsigned n)
{
    w->pending |= (DWORD)value << w->bits;
    w->bits += n;
    while (w->bits >= 8) {
        w->buffer[w->used++] = (BYTE)w->pending;
        w->pending >>= 8;
        w->bits -= 8;
        if (w->used == sizeof(w->buffer)) {
            if (!w->failed && !bytes(w->out, w->buffer, w->used)) w->failed = TRUE;
            w->used = 0;
        }
    }
}

static void send_code(struct writer *w, unsigned code, unsigned n)
{
    unsigned bits = 0;
    for (unsigned i = 0; i < n; i++) {
        bits = (bits << 1) | (code & 1);
        code >>= 1;
    }
    send_bits(w, bits, n);
}

static void literal(struct writer *w, unsigned value)
{
    if (value < 144) send_code(w, 48+value, 8);
    else if (value < 256) send_code(w, 400+value-144, 9);
    else if (value < 280) send_code(w, value-256, 7);
    else send_code(w, 192+value-280, 8);
}

static void repeat(struct writer *w, unsigned n, unsigned distance)
{
    unsigned i = 0;
    while (i < 28 && lengths[i+1] <= n) i++;
    literal(w, 257+i);
    if (i >= 8 && i != 28) send_bits(w, n-lengths[i], i/4-1);
    unsigned offset = distance-1, shift = 0;
    while ((offset >> shift) >= 4) shift++;
    send_code(w, (offset >> shift) + 2*shift, 5);
    send_bits(w, offset & ((1U << shift)-1), shift);
}

/* RFC 1951。gzip 和 ZIP 的方法 8 用同一段裸 Deflate，按起初量到的长度读取。 */
static BOOL deflate_stream(HANDLE raw, HANDLE out, DWORD size, DWORD *checksum32)
{
    BYTE input[WINDOW];
    WORD last[16384];
    struct writer w = {0};
    DWORD crc = MAXDWORD;
    w.out = out;
    for (;;) {
        DWORD want = size > WINDOW ? WINDOW : size, n = 0;
        if (want && (!ReadFile(raw, input, want, &n, NULL) || !n)) return FALSE;
        size -= n;
        for (DWORD i = 0; i < n; i++) crc = crc_byte(crc, input[i]);
        send_bits(&w, size ? 2 : 3, 3);
        memset(last, 0, sizeof(last));
        for (DWORD i = 0; i < n; ) {
            DWORD match = 0, prev = 0;
            if (i+2 < n) {
                unsigned key = (input[i]*251U*251U + input[i+1]*251U + input[i+2]) % ARRAYSIZE(last);
                if (last[key]) {
                    prev = last[key]-1;
                    while (match < 258 && i+match < n && input[i+match] == input[prev+match]) match++;
                }
                last[key] = (WORD)(i+1);
            }
            if (match < 3) literal(&w, input[i++]);
            else {
                repeat(&w, match, i-prev);
                i += match;
            }
        }
        literal(&w, 256);
        if (w.failed) return FALSE;
        if (!size) break;
    }
    if (w.bits) send_bits(&w, 0, 8-w.bits);
    *checksum32 = ~crc;
    return !w.failed && bytes(out, w.buffer, w.used);
}

static BOOL write_gzip(HANDLE raw, HANDLE out)
{
    static const BYTE header[10] = {31,139,8,0,0,0,0,0,0,255};
    LARGE_INTEGER start = {0}, size;
    DWORD crc;
    if (!GetFileSizeEx(raw, &size) || size.QuadPart > LIMIT ||
        !SetFilePointerEx(raw, start, NULL, FILE_BEGIN) || !bytes(out, header, sizeof(header))) return FALSE;
    crc_init();
    if (!deflate_stream(raw, out, size.LowPart, &crc)) return FALSE;
    BYTE tail[8];
    for (int i = 0; i < 4; i++) {
        tail[i] = (BYTE)(crc >> (8*i));
        tail[i+4] = (BYTE)(size.LowPart >> (8*i));
    }
    return bytes(out, tail, sizeof(tail));
}
