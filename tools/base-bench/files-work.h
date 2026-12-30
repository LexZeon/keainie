// SPDX-License-Identifier: MIT
// 两边做同一份活。依据见 files.c、files-mac.c。每条线程一个文件夹，合计一万项。
// 大文件共用，各管一段。随机读用模 2 的幂的全周期同余序列，每块读一次。
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdatomic.h>

enum { N = 10000, GB = 1 << 30, MB = 1 << 20, PAGE4 = 4096, MAX_THREADS = 8 };
enum operation { CREATE, READ, ATTR, OPEN_ATTR, MISS, FIND, LIST, DEEP, CASE, MAP,
                 RENAME, REPLACE, MOVE, DELETE_FILE, TEMP, WRITE_SEQ, READ_SEQ, RANDOM4 };
static const char *labels[] = {
    "create", "read", "attributes", "open-attr", "missing", "find", "list", "deep", "case", "map",
    "rename", "replace", "move", "delete", "temporary", "write1M", "read1M", "random4K"
};

typedef struct {
    int id, count, threads, depth, direct, ok, verify;
    enum operation op;
    char folder[96];
    unsigned char *buffer;
    unsigned long long ns[16], calls[16];
} Job;

static atomic_int ready, go;
static int small(Job *j, int size, const char *path, const char *other);
static int listing(Job *j);
static int large(Job *j);
static int make_dir(const char *path);
static int drop_dir(const char *path);
static int remove_one(const char *path);
static int write_new(const char *p, const unsigned char *bytes, int size);
#ifdef _WIN32
static int seed_replacement(const Job *j, int i, const char *path);
static int check_replaced(Job *j);
#endif
static double now_us(void);
static void measure(Job *j, int threads, int count);
static void work(Job *j);
static char root[64], big[96];
#ifdef FILES_NT
static const char *nt_names[16];
static int supported(int op);
#endif
#include "files-platform.h"

static void filename(char *p, const Job *j, int i, char kind) {
    // 8.3 以内，换大小写时只换首字母。DEEP 用单独备好的同大小文件。
    sprintf(p, "%s%s/%c%05d.bin", j->folder, j->op == DEEP ? "/a/b/c/d/e/f/g/h/i/j/k/l" : "", kind, i);
}

static int seed(const char *p, int size) {
    static const unsigned char bytes[8192] = {1};
    return write_new(p, bytes, size);
}

static int small_size(int i) { return (1 + i % 8) * 1024; }

// Server 2025 NtReadFile/short_at_end：多要一字节，只交实际长度，后面原样保留。
static int read_size(const Job *j, int size) { return size + j->verify; }

// 据 Server 2025 NtWriteFile/five、NtReadFile/three 和微软 MapViewOfFile。
// 每四字节记下文件编号和在文件里的位置，能分出别的线程、同长的别件和调换的页。
// 读前每字节都取反，沿用上次的缓冲区也不能蒙混过关。核对单跑，不混进计时。
static int verify_one(Job *j, int i, const char *path) {
    int size = small_size(i);
    uint32_t id = j->id * j->count + i;
    unsigned char expected[8192 + 1];
    for (int at = 0; at < size; at += 4) {
        uint32_t word = (id << 16) | (unsigned)at;
        memcpy(expected + at, &word, sizeof word);
    }
    for (int at = 0; at < size; at++)
        j->buffer[at] = j->op == CREATE ? expected[at] : (unsigned char)~expected[at];
    expected[size] = j->buffer[size] = 0xa5;
    if (!small(j, size, path, NULL)) return 0;
    if (j->op == CREATE) return 1;
    for (int at = 0; at <= size; at++) {
        if (j->buffer[at] != expected[at]) {
            fprintf(stderr, "%s %s 偏移 %d 应为 %02x，读到 %02x\n",
                    labels[j->op], path, at, (unsigned)expected[at], (unsigned)j->buffer[at]);
            return 0;
        }
    }
    return 1;
}

static void work(Job *j) {
    atomic_fetch_add(&ready, 1);
    while (!atomic_load(&go)) yield_worker();
#ifdef FILES_NT
    if (getenv("FILES_SAMPLE")) {
        char label[64];
        snprintf(label, sizeof label, "files-%d-%s-%d-%d", j->threads, labels[j->op], j->depth, j->direct);
        pthread_setname_np(label);
    }
#endif
    if (j->op >= WRITE_SEQ) {
        j->ok = large(j);
    } else if (j->op == FIND || j->op == LIST) {
        j->ok = listing(j);
    } else {
        for (int i = 0; i < j->count; i++) {
            char path[160], other[160];
            filename(path, j, i, j->op == CASE ? 'F' : j->op == MISS ? 'x' :
                     j->op >= REPLACE && j->op <= DELETE_FILE ? 'g' : 'f');
            if (j->op >= RENAME && j->op <= MOVE)
                filename(other, j, i, j->op == RENAME ? 'g' : 's');
            int ok = j->verify ? verify_one(j, i, path) : small(j, small_size(i), path, other);
            if (!ok) {
                fprintf(stderr, "%s %s %d\n", labels[j->op], path, i);
                return;
            }
        }
        j->ok = 1;
    }
}

// 只收自己建的临时夹里的已知名字。失败也走这里，不递归跟链接。
static int prepare(Job *j, int clean) {
    char path[160];
    if (j->op == DEEP) {
        strcpy(path, j->folder);
        if (!clean) {
            for (int k = 0; k < 12; k++) {
                sprintf(path + strlen(path), "/%c", 'a' + k);
                if (!make_dir(path)) return 0;
            }
        }
        for (int i = 0; i < j->count; i++) {
            filename(path, j, i, 'f');
            if (clean) remove_one(path);
            else if (!seed(path, small_size(i))) return 0;
        }
        if (clean) {
            for (int k = 0; k < 12; k++) {
                *strrchr(path, '/') = 0;
                drop_dir(path);
            }
        }
    } else if (j->op == REPLACE || j->op == MOVE) {
        for (int i = 0; i < j->count; i++) {
            filename(path, j, i, 's');
#ifdef _WIN32
            if (j->op == REPLACE) {
                if (!seed_replacement(j, i, path)) return 0;
                continue;
            }
#endif
            if (!seed(path, small_size(i))) return 0;
        }
    }
    return 1;
}

static int phase(Job *jobs, int threads, enum operation op, int depth, int direct) {
    int count = op < WRITE_SEQ ? N : GB / (op == RANDOM4 ? PAGE4 : MB);
    int started = 0, ok = 1;
    atomic_store(&ready, 0);
    atomic_store(&go, 0);
    Worker workers[MAX_THREADS];
    for (int t = 0; t < threads; t++) {
        Job *j = jobs + t;
        j->op = op;
        j->ok = 0;
        j->depth = depth;
        j->direct = direct;
        memset(j->ns, 0, sizeof j->ns);
        memset(j->calls, 0, sizeof j->calls);
        if (!prepare(j, 0) || !start_worker(workers + t, j)) { ok = 0; break; }
        started++;
    }
    while (atomic_load(&ready) < started) yield_worker();
    if (!jobs->verify) begin_sample();
    atomic_store(&go, 1);
    for (int t = 0; t < started; t++) {
        join_worker(workers[t]);
        if (!jobs[t].ok) ok = 0;
    }
    if (ok && !jobs->verify) measure(jobs, threads, count);
#ifdef _WIN32
    // RP/no：换完立刻核对。下一轮 MOVE 又会覆盖这批文件，等到最后已看不出来。
    if (op == REPLACE)
        for (int t = 0; ok && t < threads; t++) ok = check_replaced(jobs + t);
#endif
    if (op == DEEP)
        for (int t = 0; t < threads; t++) prepare(jobs + t, 1);
    if (!ok) fprintf(stderr, "FAIL %d %s q%d direct%d\n", threads, labels[op], depth, direct);
    return ok;
}

static int bench(int threads, const char *group) {
    int verify = !strcmp(group, "verify");
    int reading = verify || !strcmp(group, "read");
    Job jobs[MAX_THREADS] = {0};
    int ok = 1, made = 0;
    if (!make_root()) return 0;
    sprintf(big, "%s/big", root);
    for (int t = 0; t < threads; t++) {
        Job *j = jobs + t;
        j->id = t;
        j->verify = verify;
        j->threads = threads;
        j->count = N / threads;
        sprintf(j->folder, "%s/w%d", root, t);
        if (!make_dir(j->folder)) { ok = 0; break; }
        made++;
        j->buffer = allocate_buffer();
        if (!j->buffer) { ok = 0; break; }
        memset(j->buffer, 0x63, 8 * MB);
    }
    if (reading) {
        // B173：同一批文件连读五遍，每遍重新打开。计时组另量只开属性，核对组另查映射。
        if (ok) ok = phase(jobs, threads, CREATE, 1, 0);
        for (int i = 0; ok && i < 5; i++) ok = phase(jobs, threads, READ, 1, 0);
        if (ok) ok = phase(jobs, threads, verify ? MAP : OPEN_ATTR, 1, 0);
    } else if (strcmp(group, "big")) {
        for (int op = CREATE; ok && op <= TEMP; op++) {
            if (!strcmp(group, "query") && op > CASE) break;
            if (supported(op)) ok = phase(jobs, threads, op, 1, 0);
        }
    }
    if (!strcmp(group, "all") || !strcmp(group, "big")) {
        if (ok) ok = seed(big, 0);
        for (int direct = 0; ok && direct <= 1; direct++)
            for (int depth = 1; ok && depth <= 8; depth *= 8)
                for (int op = WRITE_SEQ; ok && op <= RANDOM4; op++)
                    ok = phase(jobs, threads, op, depth, direct);
        remove_one(big);
    }
    for (int t = 0; t < made; t++) {
        Job *j = jobs + t;
        if (j->buffer) release_buffer(j->buffer);
        if (!ok || reading || !strcmp(group, "query")) {
            j->op = CREATE;
            for (int i = 0; i < j->count; i++) {
                char path[160];
                for (const char *k = reading ? "f" : "fgs"; *k; k++) {
                    filename(path, j, i, *k);
                    remove_one(path);
                }
            }
        }
        if (!drop_dir(j->folder)) ok = 0;
    }
    if (!drop_dir(root) || !ok) return 0;
    if (verify) printf("%d\tverify\t%d\n", threads, N);
    return 1;
}

static int run_files(int argc, char **argv) {
    const char *group = argc > 2 ? argv[2] : "all";
    if (argc > 3 || (strcmp(group, "all") && strcmp(group, "small") && strcmp(group, "big") &&
                     strcmp(group, "query") && strcmp(group, "read") && strcmp(group, "verify"))) return 2;
    int wanted = argc > 1 ? atoi(argv[1]) : 0;
    if (wanted && wanted != 1 && wanted != 4 && wanted != 8) return 2;
    for (int t = 1; t <= 8; t = t == 1 ? 4 : t * 2)
        if ((!wanted || wanted == t) && !bench(t, group)) return 1;
    puts("END");
    return 0;
}
