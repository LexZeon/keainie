// SPDX-License-Identifier: MIT
// ADR 0130 的直接考法。照微软 OBJECT_ATTRIBUTES、UNICODE_STRING、NtCreateFile、
// NtQueryFullAttributesFile、NtReadFile、NtWriteFile 和 tools/nt-answers 的 q_create、q_read。
// 这里的号只给 files-bench.rs 排表用，和 Windows 的系统调用号无关。
static const char *nt_names[16] = {
    "NtCreateFile", "NtClose", "NtQueryFullAttributesFile", "NtReadFile", "NtWriteFile",
    "NtQueryDirectoryFile", "NtSetInformationFile", "NtCreateSection", "NtMapViewOfSection",
    "NtUnmapViewOfSection", "NtWaitForSingleObject", "NtCreateEvent"
};
const char *files_name(unsigned n) { return n < 16 ? nt_names[n] : NULL; }
extern unsigned dispatch(unsigned number, const uint64_t *args);
static int profile;
int files_main(int argc, char **argv) {
    profile = getenv("FILES_TIMES") != NULL;
    return run_files(argc, argv);
}
static unsigned nt(Job *j, int n, const uint64_t *args) {
    double start = profile ? now_us() : 0;
    unsigned status = dispatch(n, args);
    if (profile) {
        j->ns[n] += (now_us() - start) * 1000;
        j->calls[n]++;
    }
    if (status && status != 0x103 && status != 0x80000006 && !(j->op == MISS && status == 0xc0000034))
        fprintf(stderr, "%s %08x\n", nt_names[n], status);
    return status;
}
#define P(x) ((uintptr_t)(x))
#define NT(n, ...) nt(j, n, (uint64_t[16]){__VA_ARGS__})
typedef struct {
    uint64_t obj[6], text[2];
    uint16_t wide[200];
} Name;

static int name_of(Name *name, const char *p) {
    const char prefix[] = "\\??\\C:\\";
    int n = 0;
    for (const char *s = prefix; *s; s++) name->wide[n++] = *s;
    for (; *p; p++) name->wide[n++] = *p == '/' ? '\\' : *p;
    name->text[0] = n * 2 * 65537;
    name->text[1] = P(name->wide);
    name->obj[0] = 48;
    name->obj[2] = P(name->text);
    name->obj[3] = 0x40;
    return n * 2;
}

static uint64_t open_nt(Job *j, const char *p, unsigned access, int create, unsigned options) {
    Name name = {0};
    name_of(&name, p);
    uint64_t h = 0, io[2];
    if (NT(0, P(&h), access | 0x100000, P(name.obj), P(io), 0, 0, 7, create ? 2 : 1, options, 0, 0))
        return 0;
    return h;
}

// 第 10 类照 FILE_RENAME_INFORMATION，删除照 FILE_DISPOSITION_INFORMATION（ADR 0249）。
// ReplaceFile 的额外步骤、FindFirstFileEx 的封装只能在 Windows 版量。
static int supported(int op) { return op != REPLACE && op != FIND; }
static int small(Job *j, int size, const char *path, const char *other) {
    uint64_t io[2] = {0};
    if (j->op == ATTR || j->op == MISS || j->op == DEEP || j->op == CASE) {
        Name name = {0};
        name_of(&name, path);
        uint64_t info[7] = {0};
        unsigned status = NT(2, P(name.obj), P(info));
        return j->op == MISS ? status == 0xc0000034 : !status && info[5] == (unsigned)size;
    }
    unsigned access = j->op == CREATE ? 0x40000000 : j->op == OPEN_ATTR ? 0x80 :
                      j->op >= RENAME ? 0x10000 : 0x80000000;
    uint64_t h = open_nt(j, j->op == MOVE ? other : path, access, j->op == CREATE || j->op == TEMP,
                         0x60 | (j->op == TEMP ? 0x1000 : 0));
    if (!h) return 0;
    int ok = 1;
    if (j->op == CREATE || j->op == READ)
        ok = !NT(j->op == CREATE ? 4 : 3, h, 0, 0, 0, P(io), P(j->buffer),
                 j->op == READ ? read_size(j, size) : size, 0, 0) && io[1] == (unsigned)size;
    if (j->op == RENAME || j->op == MOVE) {
        Name target = {0};
        int len = name_of(&target, j->op == MOVE ? path : other);
        unsigned buf[110] = {0};
        buf[0] = j->op == MOVE;
        buf[4] = len;
        memcpy(buf + 5, target.wide, len);
        ok = !NT(6, h, P(io), P(buf), 20 + len, 10);
    }
    if (j->op == DELETE_FILE) {
        unsigned remove = 1;
        ok = !NT(6, h, P(io), P(&remove), 1, 13);
    }
    if (j->op == MAP) {
        // 微软 NtCreateSection、ZwMapViewOfSection、ZwUnmapViewOfSection，PAGE_READONLY。
        uint64_t section = 0, at = 0, length = 0;
        ok = !NT(7, P(&section), 4, 0, 0, 2, 0x8000000, h);
        if (ok) {
            ok = !NT(8, section, UINT64_MAX, P(&at), 0, 0, 0, P(&length), 2, 0, 2);
            if (ok) {
                if (length >= (unsigned)size && at) memcpy(j->buffer, (void *)at, size);
                else ok = 0;
                if (NT(9, UINT64_MAX, at)) ok = 0;
            }
            if (NT(1, section)) ok = 0;
        }
    }
    return !NT(1, h) && ok;
}

// 微软 FILE_DIRECTORY_INFORMATION。文件名从 64 开始，每条按 NextEntryOffset 走。
static int listing(Job *j) {
    uint64_t h = open_nt(j, j->folder, 1, 0, 0x21);
    if (!h) return 0;
    int count = 0, ok = 1;
    while (ok) {
        uint64_t io[2] = {0};
        unsigned status = NT(5, h, 0, 0, 0, P(io), P(j->buffer), 65536, 1, 0, 0, 0);
        if (status == 0x80000006) break;
        if (status || io[1] > 65536) { ok = 0; break; }
        unsigned at = 0;
        for (;;) {
            if (at + 66 > io[1]) { ok = 0; break; }
            if (j->buffer[at + 64] != '.') count++;
            unsigned next;
            memcpy(&next, j->buffer + at, 4);
            if (!next) break;
            if (next < 66 || next > io[1] - at) { ok = 0; break; }
            at += next;
        }
    }
    return !NT(1, h) && ok && count == j->count;
}

// 微软 NtCreateFile 的 FILE_NO_INTERMEDIATE_BUFFERING，异步各用自己的事件和 IO_STATUS_BLOCK。
static int large(Job *j) {
    int size = j->op == RANDOM4 ? PAGE4 : MB, blocks = GB / size / j->threads;
    int writing = j->op == WRITE_SEQ, random = 7;
    uint64_t h = open_nt(j, big, writing ? 0x40000000 : 0x80000000, 0,
                         0x40 | (j->direct ? 8 : 0) | (j->depth == 1 ? 0x20 : 0));
    if (!h) return 0;
    uint64_t events[8] = {0};
    int ok = 1;
    if (j->depth == 8)
        for (int k = 0; ok && k < 8; k++) ok = !NT(11, P(events + k), 0x1f0003, 0, 0, 0);
    for (int i = 0; ok && i < blocks; i += j->depth) {
        uint64_t io[8][2] = {0}, offsets[8];
        unsigned status[8];
        int sent = 0;
        for (int k = 0; k < j->depth; k++) {
            offsets[k] = offset_of(i + k, blocks, &random, j);
            status[k] = NT(writing ? 4 : 3, h, events[k], 0, 0, P(io[k]), P(j->buffer + k * size),
                           size, P(offsets + k), 0);
            if (status[k] && status[k] != 0x103) { ok = 0; break; }
            sent++;
        }
        for (int k = 0; k < sent; k++) {
            if (status[k] && NT(10, events[k] ? events[k] : h, 0, 0)) ok = 0;
            if ((unsigned)io[k][0] || io[k][1] != (unsigned)size) ok = 0;
        }
    }
    for (int k = 0; k < 8; k++) if (events[k] && NT(1, events[k])) ok = 0;
    return !NT(1, h) && ok;
}
