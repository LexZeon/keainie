/* SPDX-License-Identifier: MIT
 * 微软 tar on Windows、PKWARE APPNOTE §4.3、§4.4、RFC 1951。
 * 只读单卷普通 ZIP。先按中央目录核本地头、大小和 CRC，转成临时 ustar，
 * 后面的路径、文件类型和覆盖检查都跟 tar 走同一条路。 */
#pragma once

static unsigned le16(const BYTE *p)
{
    return p[0] | (unsigned)p[1] << 8;
}

static DWORD le32(const BYTE *p)
{
    return le16(p) | (DWORD)le16(p+2) << 16;
}

static BOOL seek_zip(ULONGLONG offset)
{
    LARGE_INTEGER pos;
    pos.QuadPart = offset;
    return SetFilePointerEx(archive, pos, NULL, FILE_BEGIN);
}

static BOOL zip_data(HANDLE spool, unsigned method, DWORD packed, DWORD size, DWORD checksum32)
{
    struct reader r = {0};
    r.file = archive;
    r.spool = spool;
    r.crc = MAXDWORD;
    r.capacity = size;
    r.remaining = packed;
    r.bounded = TRUE;
    if (method == 8) {
        if (!inflate_stream(&r)) return FALSE;
    } else {
        if (packed != size) return FALSE;
        for (DWORD i = 0; i < size; i++) if (!append_byte(&r, get_byte(&r))) return FALSE;
    }
    return !r.bad && !r.remaining && r.at == r.length && r.count == size &&
           ~r.crc == checksum32 && bytes(spool, r.window, size % WINDOW) &&
           bytes(spool, zeros, (BLOCK-size%BLOCK)%BLOCK);
}

/* APPNOTE 4.3.12、4.3.16。只接受普通文件、目录和方法 0、8。
 * 第 3 位表示本地头可不带最终长度，仍用中央目录给出的范围限住读写。 */
static BOOL read_zip(HANDLE spool)
{
    LARGE_INTEGER size;
    if (!GetFileSizeEx(archive, &size) || size.QuadPart < 22 || size.QuadPart > MAXDWORD) return FALSE;
    static BYTE tail[65535+22];
    DWORD n = size.QuadPart < (LONGLONG)sizeof(tail) ? size.LowPart : sizeof(tail);
    if (!seek_zip(size.LowPart-n) || !read_all(archive, tail, n)) return FALSE;
    DWORD i = n-22;
    while (le32(tail+i) != 0x06054b50 || le16(tail+i+20) != n-22-i) {
        if (!i) return FALSE;
        i--;
    }
    BYTE *end = tail+i;
    unsigned entries = le16(end+10);
    ULONGLONG start = le32(end+16), offset = start, stop = start + le32(end+12);
    if (stop != size.LowPart-n+i || le32(end+4) || le16(end+8) != entries || entries == 65535) return FALSE;
    crc_init();
    ULONGLONG used = 2*BLOCK;
    for (unsigned entry = 0; entry < entries; entry++) {
        BYTE central[46], local[30], name[257], actual[256];
        if (offset+46 > stop || !seek_zip(offset) || !read_all(archive, central, 46) ||
            le32(central) != 0x02014b50 || le16(central+34)) return FALSE;
        unsigned flags = le16(central+8), method = le16(central+10), len = le16(central+28);
        DWORD crc = le32(central+16), packed = le32(central+20), bytes_out = le32(central+24);
        DWORD attr = le32(central+38);
        unsigned kind = (attr >> 16) & 0170000;
        if ((flags & ~0x080eU) || (method != 0 && method != 8) || !len || len > 256 ||
            (attr & FILE_ATTRIBUTE_REPARSE_POINT) || (kind && kind != 0100000 && kind != 0040000)) return FALSE;
        used += BLOCK + (((ULONGLONG)bytes_out + BLOCK-1) & ~(ULONGLONG)(BLOCK-1));
        offset += 46 + len + le16(central+30) + le16(central+32);
        if (used > LIMIT || offset > stop || !read_all(archive, name, len) || memchr(name, 0, len)) return FALSE;
        name[len] = 0;
        BOOL folder = name[len-1] == '/';
        if ((folder && (bytes_out || kind == 0100000)) || (!folder && kind == 0040000)) return FALSE;
        WCHAR path[257];
        if (!MultiByteToWideChar(flags & 0x800 ? CP_UTF8 : 437, MB_ERR_INVALID_CHARS,
                                 (char *)name, -1, path, ARRAYSIZE(path))) return FALSE;
        ULONGLONG position = le32(central+42);
        if (position+30+len > start || !seek_zip(position) || !read_all(archive, local, 30) ||
            le32(local) != 0x04034b50 || le16(local+6) != flags || le16(local+8) != method ||
            le16(local+26) != len || !read_all(archive, actual, len) || memcmp(actual, name, len)) return FALSE;
        if (!(flags & 8) && (le32(local+14) != crc || le32(local+18) != packed ||
                             le32(local+22) != bytes_out)) return FALSE;
        position += 30 + len + le16(local+28);
        if (position+packed > start || !seek_zip(position)) return FALSE;
        FILETIME local_time, utc;
        if (!DosDateTimeToFileTime(le16(central+14), le16(central+12), &local_time) ||
            !LocalFileTimeToFileTime(&local_time, &utc)) return FALSE;
        ULONGLONG ticks = ((ULONGLONG)utc.dwHighDateTime << 32) | utc.dwLowDateTime;
        if (!header(spool, path, folder, bytes_out, ticks) ||
            !zip_data(spool, method, packed, bytes_out, crc)) return FALSE;
    }
    return offset == stop && bytes(spool, zeros, BLOCK) && bytes(spool, zeros, BLOCK);
}

/* 微软 tar -caf、PKWARE APPNOTE 4.3.7、4.3.12、4.3.16。
 * 写完一个文件回填它自己的头，中央目录只留头和名字，文件内容不留在内存里。 */
static struct {
    BYTE *data;
    DWORD used, capacity, entries, end, total;
} directory;

static void set16(BYTE *p, unsigned v)
{
    p[0] = (BYTE)v;
    p[1] = (BYTE)(v >> 8);
}

static void set32(BYTE *p, DWORD v)
{
    set16(p, v);
    set16(p+2, v >> 16);
}

static BOOL store_zip(WCHAR *name, BOOL folder, ULONGLONG size, FILETIME utc)
{
    if (!safe(name, folder) || directory.entries >= 65534 || size > LIMIT) return FALSE;
    DWORD needed = BLOCK + (((DWORD)size+BLOCK-1) & ~(DWORD)(BLOCK-1));
    if (needed > LIMIT-directory.total) return FALSE;
    directory.total += needed;
    char raw[257];
    if (!WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, name, -1, raw, sizeof(raw), NULL, NULL)) return FALSE;
    unsigned len = strlen(raw);
    if (folder && raw[len-1] != '/') {
        if (len == sizeof(raw)-1) return FALSE;
        raw[len++] = '/';
    }
    FILETIME local;
    WORD date, time;
    if (!FileTimeToLocalFileTime(&utc, &local) || !FileTimeToDosDateTime(&local, &date, &time)) return FALSE;
    BYTE record[30] = {0};
    set32(record, 0x04034b50);
    set16(record+4, 20);
    set16(record+6, 0x800);
    set16(record+8, size ? 8 : 0);
    set16(record+10, time);
    set16(record+12, date);
    set32(record+22, (DWORD)size);
    set16(record+26, len);
    if (!bytes(archive, record, sizeof(record)) || !bytes(archive, raw, len)) return FALSE;
    DWORD next = directory.end + sizeof(record) + len;
    if (!folder) {
        HANDLE in = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING,
                                FILE_FLAG_OPEN_REPARSE_POINT, NULL);
        if (in == INVALID_HANDLE_VALUE) return FALSE;
        DWORD crc = 0;
        BOOL ok = !size || deflate_stream(in, archive, (DWORD)size, &crc);
        CloseHandle(in);
        LARGE_INTEGER pos;
        if (!ok || !GetFileSizeEx(archive, &pos) || pos.QuadPart < next || pos.HighPart) return FALSE;
        set32(record+14, crc);
        set32(record+18, pos.LowPart-next);
        next = pos.LowPart;
        if (!seek_zip(directory.end) || !bytes(archive, record, sizeof(record)) || !seek_zip(next)) return FALSE;
    }
    if (directory.used + 46 + len > directory.capacity) {
        DWORD n = directory.capacity ? directory.capacity*2 : 4096;
        BYTE *larger = realloc(directory.data, n);
        if (!larger) return FALSE;
        directory.data = larger;
        directory.capacity = n;
    }
    BYTE *p = directory.data + directory.used;
    memset(p, 0, 46);
    set32(p, 0x02014b50);
    set16(p+4, 20);
    memcpy(p+6, record+4, 26);
    if (folder) set32(p+38, FILE_ATTRIBUTE_DIRECTORY);
    set32(p+42, directory.end);
    memcpy(p+46, raw, len);
    directory.used += 46 + len;
    directory.entries++;
    directory.end = next;
    return TRUE;
}

static BOOL finish_zip(void)
{
    BYTE end[22] = {0};
    set32(end, 0x06054b50);
    set16(end+8, directory.entries);
    set16(end+10, directory.entries);
    set32(end+12, directory.used);
    set32(end+16, directory.end);
    return bytes(archive, directory.data, directory.used) && bytes(archive, end, sizeof(end));
}
