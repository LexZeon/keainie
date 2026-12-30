/* SPDX-License-Identifier: MIT
 * 微软「tar on Windows」及所引 FreeBSD tar(1)、tar(5)，POSIX ustar。
 * 普通文件、目录和链接（ADR 0401）。支持读写 gzip 和 ZIP，ZIP 里的链接不解。先核完整档再解，不接受越界路径、设备名。
 * 已有的普通文件照 tar(1) 覆盖。链接的目标原样写进去，指到外面的也照建，可是解包从不经过链接往里放。
 * 建不成的、要经过链接的报名字、跳过，其余照解，末了答 1（tools/nt-answers/tarlinks.c）。
 * 只用 Win32 文件接口，绝不把参数交给宿主的 tar 或命令解释器。 */
#include "paths.h"
#include "gzip.h"
#include <stdio.h>

enum { BLOCK = 512, NAME = 0, MODE = 100, UID = 108, GID = 116, LENGTH = 124, TIME = 136,
       SUM = 148, TYPE = 156, LINK = 157, MAGIC = 257, PREFIX = 345 };
static BYTE buffer[65536];
static const BYTE zeros[BLOCK];
static HANDLE archive;
static BOOL verbose, gzip, make_zip, skipped;
static const ULONGLONG epoch = 116444736000000000ULL;

static BOOL read_all(HANDLE file, BYTE *data, DWORD size)
{
    while (size) {
        DWORD n;
        if (!ReadFile(file, data, size, &n, NULL) || !n) return FALSE;
        data += n;
        size -= n;
    }
    return TRUE;
}

static BOOL transfer(HANDLE from, HANDLE to, ULONGLONG size)
{
    while (size) {
        DWORD n = size > sizeof(buffer) ? sizeof(buffer) : (DWORD)size;
        if (!read_all(from, buffer, n) || !bytes(to, buffer, n)) return FALSE;
        size -= n;
    }
    return TRUE;
}

static BOOL octal(const BYTE *p, unsigned length, ULONGLONG *value)
{
    unsigned i = 0;
    ULONGLONG n = 0;
    while (i < length && p[i] == ' ') i++;
    if (i == length || p[i] < '0' || p[i] > '7') return FALSE;
    while (i < length && p[i] >= '0' && p[i] <= '7') n = n*8 + p[i++]-'0';
    for (; i < length; i++) if (p[i] && p[i] != ' ') return FALSE;
    *value = n;
    return TRUE;
}

static unsigned checksum(const BYTE *record)
{
    unsigned sum = 0;
    for (int i = 0; i < BLOCK; i++) sum += i >= SUM && i < SUM+8 ? ' ' : record[i];
    return sum;
}

static BOOL safe(WCHAR *name, BOOL folder)
{
    if (!*name || *name == '/' || *name == '\\') return FALSE;
    for (WCHAR *p = name; ; ) {
        WCHAR *end = wcschr(p, '/');
        if (end) *end = 0;
        BOOL ok = (same(p, L".") && (end || folder)) || component(p);
        if (end) *end = '/';
        if (!ok) return FALSE;
        if (!end) return TRUE;
        if (!end[1]) return folder;
        p = end+1;
    }
}

static BOOL skip(DWORD error, const WCHAR *name)
{
    skipped = TRUE;
    report(error, name);
    return TRUE;
}

/* 走到 name 那里，只进真的目录，缺的在 write 时建；folder 是 name 自己也算。答 0 或者为什么走不到。
 * 走过的 / 换成 \。链接不进（Tarlinks/through、through_inside），进了就可能写到解包的地方以外。 */
static DWORD way(WCHAR *name, BOOL folder, BOOL write)
{
    for (WCHAR *p = name;;) {
        WCHAR *slash = wcschr(p, '/');
        if (!slash && !folder) return 0;
        if (slash) *slash = 0;
        DWORD attr = GetFileAttributesW(name), err = attr == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0;
        if (err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND)
            err = write && !CreateDirectoryW(name, NULL) ? GetLastError() : 0;
        else if (!err && (attr & FILE_ATTRIBUTE_REPARSE_POINT)) err = ERROR_STOPPED_ON_SYMLINK;
        else if (!err && !(attr & FILE_ATTRIBUTE_DIRECTORY)) err = ERROR_DIRECTORY;
        if (slash) *slash = err ? '/' : '\\';
        if (err || !slash || !slash[1]) return err;
        p = slash+1;
    }
}

static BOOL identical(const WCHAR *a, const WCHAR *b)
{
    BY_HANDLE_FILE_INFORMATION info[2];
    for (int i = 0; i < 2; i++) {
        HANDLE h = CreateFileW(i ? b : a, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
                               FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, NULL);
        BOOL ok = h != INVALID_HANDLE_VALUE && GetFileInformationByHandle(h, info+i);
        if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
        if (!ok) return FALSE;
    }
    return info[0].dwVolumeSerialNumber == info[1].dwVolumeSerialNumber &&
           info[0].nFileIndexHigh == info[1].nFileIndexHigh && info[0].nFileIndexLow == info[1].nFileIndexLow;
}

static BOOL make_link(const WCHAR *name, const WCHAR *target, BOOL hard, DWORD flags)
{
    return hard ? CreateHardLinkW(name, target, NULL) : CreateSymbolicLinkW(name, target, flags);
}

/* 微软 CreateSymbolicLinkW、CreateHardLinkW。符号链接只有目标写着结尾那个 / 的才是文件夹的（Tarlinks/after 的 ld、lds）。
 * 名字上有东西的先在旁边建好再换上：建不了链接的盘上，原来那个还在。硬链接指着自己的不动，真 Windows 会把它删掉。 */
static BOOL extract_link(WCHAR *name, WCHAR *target, BOOL hard)
{
    size_t len = wcslen(target);
    DWORD flags = SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE, err = way(name, FALSE, TRUE);
    if (!err && hard) {
        err = safe(target, FALSE) ? way(target, FALSE, FALSE) : ERROR_INVALID_NAME;
        DWORD attr = err ? 0 : GetFileAttributesW(target);
        if (!err && attr == INVALID_FILE_ATTRIBUTES) err = GetLastError();
        else if (attr & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) err = ERROR_ACCESS_DENIED;
    } else if (len && target[len-1] == '/') flags |= SYMBOLIC_LINK_FLAG_DIRECTORY;
    if (err) { SetLastError(err); return FALSE; }
    for (WCHAR *p = target; *p; p++) if (*p == '/') *p = '\\';
    if (make_link(name, target, hard, flags)) return TRUE;
    if (GetLastError() != ERROR_ALREADY_EXISTS) return FALSE;
    if (hard && identical(name, target)) return TRUE;
    WCHAR beside[300];
    for (DWORD tries = 0;; tries++) {
        _snwprintf(beside, ARRAYSIZE(beside), L"%s.%08lx", name, GetTickCount() + tries);
        if (make_link(beside, target, hard, flags)) break;
        if (GetLastError() != ERROR_ALREADY_EXISTS || tries == 16) return FALSE;
    }
    DWORD attr = GetFileAttributesW(name);
    if ((attr == INVALID_FILE_ATTRIBUTES || !(attr & FILE_ATTRIBUTE_DIRECTORY) || RemoveDirectoryW(name)) &&
        MoveFileExW(beside, name, MOVEFILE_REPLACE_EXISTING)) return TRUE;
    err = GetLastError();
    if (!DeleteFileW(beside)) RemoveDirectoryW(beside);
    SetLastError(err);
    return FALSE;
}

/* 微软 CreateFileW。重名的文件、链接先删掉再新建，删的是名字，不顺着重解析点写。
 * 新文件没写完时用原句柄标删除，避免按名字删到另一个文件。 */
static BOOL extract(WCHAR *name, BOOL folder, ULONGLONG size, ULONGLONG seconds, BOOL write)
{
    DWORD blocked = way(name, folder, write);
    if (blocked == ERROR_STOPPED_ON_SYMLINK) return !write || skip(blocked, name);
    if (blocked) return FALSE;
    if (folder) return TRUE;
    if (!write) {
        DWORD attr = GetFileAttributesW(name), err = GetLastError();
        if (attr != INVALID_FILE_ATTRIBUTES) return (attr & FILE_ATTRIBUTE_REPARSE_POINT) ||
                                                    !(attr & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_READONLY));
        return err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND;
    }
    if (!DeleteFileW(name) && GetLastError() != ERROR_FILE_NOT_FOUND && !RemoveDirectoryW(name)) return FALSE;
    HANDLE out = CreateFileW(name, GENERIC_WRITE | DELETE, 0, NULL, CREATE_NEW,
                             FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, NULL);
    if (out == INVALID_HANDLE_VALUE) return FALSE;
    ULONGLONG ticks = seconds * 10000000 + epoch;
    FILETIME ft = {(DWORD)ticks, (DWORD)(ticks >> 32)};
    BOOL ok = transfer(archive, out, size) && SetFileTime(out, NULL, NULL, &ft);
    if (!ok) {
        FILE_DISPOSITION_INFO discard = {TRUE};
        SetFileInformationByHandle(out, FileDispositionInfo, &discard, sizeof(discard));
    }
    return CloseHandle(out) && ok;
}

/* FreeBSD tar(5) 的 PAX Interchange Format。x 只管紧随其后的一项。
 * 每条的十进制长度包括自身和末尾换行。只收常用键，拒绝稀疏和未知布局。
 * 临时头、单个 UTF-8 路径、链接的目标分别限 64 KiB、256 字节和 1024 字节。 */
struct extended {
    char path[257], link[1025];
    BOOL pending, has_size, has_time;
    ULONGLONG size, seconds;
};

static BOOL decimal(const char **data, ULONGLONG max, ULONGLONG *out)
{
    const char *p = *data;
    ULONGLONG v = 0;
    while (*p >= '0' && *p <= '9') {
        unsigned d = *p++ - '0';
        if (v > (max-d)/10) return FALSE;
        v = v*10 + d;
    }
    if (p == *data) return FALSE;
    *data = p;
    *out = v;
    return TRUE;
}

static BOOL read_extended(struct extended *x, ULONGLONG size)
{
    if (x->pending || !size || size > sizeof(buffer) ||
        !read_all(archive, buffer, (DWORD)size) ||
        buffer[size-1] != '\n' || memchr(buffer, 0, (size_t)size)) return FALSE;
    x->pending = TRUE;
    for (unsigned at = 0; at < size; ) {
        const char *p = (char *)buffer+at;
        ULONGLONG n;
        if (!decimal(&p, sizeof(buffer), &n) || n > size-at || n < 5) return FALSE;
        at += (unsigned)n;
        char *end = (char *)buffer+at-1;
        if (*end != '\n' || p >= end || *p++ != ' ') return FALSE;
        *end = 0;
        char *sep = strchr(p, '=');
        if (!sep || sep == p) return FALSE;
        *sep++ = 0;
        const char *value = sep;
        if (!strcmp(p, "path")) {
            if (*x->path || !*value || strlen(value) >= sizeof(x->path)) return FALSE;
            strcpy(x->path, value);
        } else if (!strcmp(p, "linkpath")) {
            if (*x->link || strlen(value) >= sizeof(x->link)) return FALSE;
            strcpy(x->link, value);
        } else if (!strcmp(p, "size")) {
            if (x->has_size || !decimal(&value, 077777777777ULL, &x->size) || *value) return FALSE;
            x->has_size = TRUE;
        } else if (!strcmp(p, "mtime")) {
            if (x->has_time || !decimal(&value, 077777777777ULL, &x->seconds)) return FALSE;
            if (*value == '.' && value[1]) {
                value++;
                while (*value >= '0' && *value <= '9') value++;
            }
            if (*value) return FALSE;
            x->has_time = TRUE;
        } else if (strcmp(p, "uid") && strcmp(p, "gid") && strcmp(p, "uname") &&
                   strcmp(p, "gname") && strcmp(p, "atime") && strcmp(p, "ctime")) return FALSE;
    }
    return TRUE;
}

/* tar(5) 的 GNU 归档。L 的内容是下一项的长名字，K 的是它的长目标，以 0 结尾。 */
static BOOL read_long(struct extended *x, char *to, size_t room, ULONGLONG size)
{
    if (*to || size < 2 || size > room || !read_all(archive, (BYTE *)to, (DWORD)size) || to[size-1]) return FALSE;
    x->pending = TRUE;
    return TRUE;
}

static BOOL scan(BOOL list, BOOL write)
{
    LARGE_INTEGER end, next = {0};
    struct extended x = {0};
    if (!GetFileSizeEx(archive, &end) || !SetFilePointerEx(archive, next, NULL, FILE_BEGIN)) return FALSE;
    for (;;) {
        BYTE record[BLOCK];
        if (!read_all(archive, record, BLOCK)) return FALSE;
        if (!memcmp(record, zeros, BLOCK)) return !x.pending && read_all(archive, record, BLOCK) && !memcmp(record, zeros, BLOCK);
        ULONGLONG sum, size, seconds;
        /* g 是 git archive 开头那条全局头，里面是提交号，不影响文件。 */
        BYTE type = record[TYPE] ? record[TYPE] : '0';
        BOOL folder = type == '5', extended = strchr("xgLK", type) != NULL, link = type == '1' || type == '2';
        if (memcmp(record+MAGIC, "ustar", 5) || (!folder && !extended && !link && type != '0') ||
            !octal(record+SUM, 8, &sum) || sum != checksum(record) ||
            !octal(record+LENGTH, 12, &size) ||
            !octal(record+TIME, 12, &seconds)) return FALSE;
        if (!extended && x.has_size) size = x.size;
        if (!extended && x.has_time) seconds = x.seconds;
        if ((folder || link) && size) return FALSE;
        ULONGLONG step = BLOCK + ((size+BLOCK-1) & ~(ULONGLONG)(BLOCK-1));
        if (step > (ULONGLONG)(end.QuadPart-next.QuadPart)) return FALSE;
        next.QuadPart += step;
        if (extended) {
            if ((type == 'x' && !read_extended(&x, size)) || (type == 'L' && !read_long(&x, x.path, sizeof(x.path), size)) ||
                (type == 'K' && !read_long(&x, x.link, sizeof(x.link), size)) ||
                !SetFilePointerEx(archive, next, NULL, FILE_BEGIN)) return FALSE;
            continue;
        }
        char raw[257] = {0};
        WCHAR name[257];
        size_t prefix = record[MAGIC+5] ? 0 : strnlen((char *)record+PREFIX, 155);
        if (prefix) { memcpy(raw, record+PREFIX, prefix); raw[prefix++] = '/'; }
        memcpy(raw+prefix, record+NAME, 100);
        /* 覆盖后的路径也必须过同样的逐段检查。 */
        if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, *x.path ? x.path : raw, -1, name, ARRAYSIZE(name)) ||
            !safe(name, folder)) return FALSE;
        char to[1025] = {0};
        memcpy(to, *x.link ? x.link : (char *)record+LINK, *x.link ? sizeof(to) : 100);
        memset(&x, 0, sizeof(x));
        if ((list || (verbose && write)) && (!put(name) || !put(L"\r\n"))) return FALSE;
        if (link && write) {
            WCHAR target[1025];
            if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, to, -1, target, ARRAYSIZE(target)) ||
                !extract_link(name, target, type == '1')) skip(GetLastError(), name);
        } else if (!list && !link && !extract(name, folder, size, seconds, write)) return FALSE;
        if (!SetFilePointerEx(archive, next, NULL, FILE_BEGIN)) return FALSE;
    }
}

static BOOL field(BYTE *p, unsigned len, ULONGLONG v)
{
    p[--len] = 0;
    while (len) { p[--len] = '0' + (v & 7); v >>= 3; }
    return !v;
}

static BOOL write_header(HANDLE out, BYTE *record, BYTE type, ULONGLONG size, ULONGLONG seconds)
{
    if (!field(record+LENGTH, 12, size) || !field(record+TIME, 12, seconds)) return FALSE;
    field(record+MODE, 8, type == '5' ? 0755 : 0644);
    field(record+UID, 8, 0);
    field(record+GID, 8, 0);
    record[TYPE] = type;
    memcpy(record+MAGIC, "ustar\0" "00", 8);
    field(record+SUM, 7, checksum(record));
    record[SUM+7] = ' ';
    return bytes(out, record, BLOCK);
}

static BOOL header(HANDLE out, WCHAR *name, BOOL folder, ULONGLONG size, ULONGLONG ticks)
{
    if (!safe(name, folder)) return FALSE;
    BYTE record[BLOCK] = {0};
    char raw[257];
    if (!WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, name, -1, raw, sizeof(raw), NULL, NULL)) return FALSE;
    size_t len = strlen(raw);
    while (len && raw[len-1] == '/') raw[--len] = 0;
    ULONGLONG seconds = ticks < epoch ? 0 : (ticks-epoch)/10000000;
    char *tail = raw;
    if (len > 100) {
        char *slash = strchr(raw+len-101, '/');
        if (slash && slash-raw <= 155) {
            memcpy(record+PREFIX, raw, slash-raw);
            tail = slash+1;
        } else {
            /* tar(5)。超过 100 字节且无法按斜线拆开的名字，写一条 path 记录。
             * 这里长度在 101 到 256 之间，连长度自身恰好三位十进制。 */
            char line[BLOCK] = {0};
            int n = snprintf(line, sizeof(line), "%u path=%s\n", (unsigned)len+10, raw);
            if (n != (int)len+10) return FALSE;
            memcpy(record, "PaxHeader", 9);
            if (!write_header(out, record, 'x', n, seconds) || !bytes(out, line, BLOCK)) return FALSE;
            memset(record, 0, sizeof(record));
            tail = "PaxEntry";
        }
    }
    memcpy(record, tail, strlen(tail));
    return write_header(out, record, folder ? '5' : '0', size, seconds);
}

#include "zip.h"

static BOOL store(WCHAR *name, unsigned depth)
{
    WIN32_FILE_ATTRIBUTE_DATA info;
    if (depth > 128 || !GetFileAttributesExW(name, GetFileExInfoStandard, &info) ||
        (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT)) return FALSE;
    BOOL folder = !!(info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY);
    ULONGLONG size = folder ? 0 : ((ULONGLONG)info.nFileSizeHigh << 32) | info.nFileSizeLow;
    ULONGLONG ticks = ((ULONGLONG)info.ftLastWriteTime.dwHighDateTime << 32) | info.ftLastWriteTime.dwLowDateTime;
    if (gzip) {
        LARGE_INTEGER offset;
        if (!GetFileSizeEx(archive, &offset) || offset.QuadPart + size + 3*BLOCK > LIMIT) return FALSE;
    }
    if (make_zip) {
        if (!store_zip(name, folder, size, info.ftLastWriteTime)) return FALSE;
    } else if (!header(archive, name, folder, size, ticks)) return FALSE;
    if (verbose && (!output(STD_ERROR_HANDLE, name) || !output(STD_ERROR_HANDLE, L"\r\n"))) return FALSE;
    if (make_zip && !folder) return TRUE;
    if (!folder) {
        HANDLE in = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING,
                                FILE_FLAG_OPEN_REPARSE_POINT, NULL);
        if (in == INVALID_HANDLE_VALUE) return FALSE;
        BOOL ok = transfer(in, archive, size);
        CloseHandle(in);
        return ok && bytes(archive, zeros, (BLOCK-size%BLOCK)%BLOCK);
    }
    WCHAR *mask = join(name, L"*");
    if (!mask) return FALSE;
    WIN32_FIND_DATAW item;
    HANDLE h = FindFirstFileW(mask, &item);
    DWORD err = GetLastError();
    free(mask);
    if (h == INVALID_HANDLE_VALUE) return err == ERROR_FILE_NOT_FOUND;
    BOOL ok = TRUE;
    do {
        if (dots(item.cFileName)) continue;
        WCHAR *child = join(name, item.cFileName);
        if (!child) { ok = FALSE; break; }
        for (WCHAR *p = child; *p; p++) if (*p == '\\') *p = '/';
        ok = store(child, depth+1);
        free(child);
        if (!ok) break;
    } while (FindNextFileW(h, &item));
    if (GetLastError() != ERROR_NO_MORE_FILES) ok = FALSE;
    FindClose(h);
    return ok;
}

/* FreeBSD tar(1) 的 -f -。对标准输入也保留先验后解的两遍扫描。
 * 微软 ReadFile，管道的写端关掉以 ERROR_BROKEN_PIPE 收尾。 */
static BOOL read_standard_input(void)
{
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
    LARGE_INTEGER start = {0};
    DWORD total = 0, n, mode;
    if (GetConsoleMode(in, &mode)) return FALSE;
    for (;;) {
        if (!ReadFile(in, buffer, sizeof(buffer), &n, NULL)) {
            if (GetLastError() == ERROR_BROKEN_PIPE) break;
            return FALSE;
        }
        if (!n) break;
        if (n > LIMIT-total || !bytes(archive, buffer, n)) return FALSE;
        total += n;
    }
    return SetFilePointerEx(archive, start, NULL, FILE_BEGIN);
}

int wmain(int argc, WCHAR **argv)
{
    const WCHAR *file = NULL, *dir = NULL;
    BOOL automatic = FALSE;
    WCHAR op = 0;
    int i;
    if (argc == 2 && (same(argv[1], L"--help") || same(argv[1], L"/?")))
        return !put(L"tar -c[azv]f <file.tar[.gz]|file.zip|-> [-C <dir>] <path> ...\r\ntar -[tx][zv]f <file.tar[.gz]|file.zip|-> [-C <dir>]\r\n");
    for (i = 1; i < argc; i++) {
        const WCHAR *p = argv[i];
        if (*p == '-') p++;
        else if (i != 1) break;
        if (!*p) return 1;
        for (; *p; p++) {
            if (*p == 'v') verbose = TRUE;
            else if (*p == 'a') automatic = TRUE;
            else if (*p == 'z') gzip = TRUE;
            else if (wcschr(L"ctx", *p) && !op) op = *p;
            else if (*p == 'f' && !file && !p[1] && i+1 < argc) file = argv[++i];
            else if (*p == 'C' && !dir && !p[1] && i+1 < argc) dir = argv[++i];
            else { report(ERROR_NOT_SUPPORTED, argv[i]); return 1; }
        }
    }
    BOOL create = op == 'c';
    if (!op || !file || (create ? i == argc : i < argc)) return 1;
    BOOL stream = same(file, L"-");
    if (automatic) {
        const WCHAR *ext = wcsrchr(file, '.');
        if (!create || !ext) return 1;
        make_zip = same(ext, L".zip");
        gzip = same(ext, L".tgz") || same(ext, L".gz");
        if (!gzip && !make_zip && !same(ext, L".tar")) return 1;
    }
    if (stream) archive = create ? GetStdHandle(STD_OUTPUT_HANDLE) : temporary();
    else archive = CreateFileW(file, create ? GENERIC_WRITE | DELETE : GENERIC_READ,
                          create ? 0 : FILE_SHARE_READ, NULL, create ? CREATE_NEW : OPEN_EXISTING,
                          FILE_ATTRIBUTE_NORMAL, NULL);
    if (archive == INVALID_HANDLE_VALUE) { report(GetLastError(), file); return 1; }
    BOOL ok = !dir || SetCurrentDirectoryW(dir);
    if (ok && stream && !create) ok = read_standard_input();
    if (create) {
        HANDLE output = archive;
        if (make_zip) {
            crc_init();
            directory.total = 2*BLOCK;
        }
        if (gzip) {
            archive = temporary();
            if (archive == INVALID_HANDLE_VALUE) ok = FALSE;
        }
        for (; ok && i < argc; i++) {
            for (WCHAR *p = argv[i]; *p; p++) if (*p == '\\') *p = '/';
            ok = store(argv[i], 0);
        }
        if (make_zip) {
            ok = ok && finish_zip();
            free(directory.data);
        } else ok = ok && bytes(archive, zeros, BLOCK) && bytes(archive, zeros, BLOCK);
        if (gzip) {
            if (ok) ok = write_gzip(archive, output);
            if (archive != INVALID_HANDLE_VALUE) CloseHandle(archive);
            archive = output;
        }
        if (!ok && !stream) {
            FILE_DISPOSITION_INFO discard = {TRUE};
            SetFileInformationByHandle(archive, FileDispositionInfo, &discard, sizeof(discard));
        }
    } else if (ok) {
        BYTE sig[4];
        LARGE_INTEGER start = {0};
        ok = read_all(archive, sig, sizeof(sig)) && SetFilePointerEx(archive, start, NULL, FILE_BEGIN);
        BOOL zip = ok && !gzip && (le32(sig) == 0x04034b50 || le32(sig) == 0x06054b50);
        if (ok && (zip || gzip || (sig[0] == 31 && sig[1] == 139))) {
            HANDLE spool = temporary();
            ok = spool != INVALID_HANDLE_VALUE && (zip ? read_zip(spool) : gunzip(archive, spool));
            if (ok) {
                CloseHandle(archive);
                archive = spool;
            } else if (spool != INVALID_HANDLE_VALUE) CloseHandle(spool);
        }
        if (ok) ok = scan(op == 't', FALSE) && (op == 't' || scan(FALSE, TRUE));
    }
    if (!(stream && create) && !CloseHandle(archive)) ok = FALSE;
    if (!ok) report(ERROR_INVALID_DATA, file);
    return !ok || skipped;
}
