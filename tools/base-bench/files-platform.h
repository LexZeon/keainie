// SPDX-License-Identifier: MIT
// 微软 QueryPerformanceCounter、CreateThread、VirtualAlloc。苹果 clock_gettime_nsec_np、
// pthread_create、posix_memalign、proc_pidinfo（和 calls/stage.rs 的开门计数一样）。
#ifdef _WIN32
typedef HANDLE Worker;
static double now_us(void) {
    LARGE_INTEGER t, f;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t);
    return t.QuadPart * 1e6 / f.QuadPart;
}
static DWORD WINAPI worker(void *p) { work(p); return 0; }
static int start_worker(Worker *w, Job *j) { return (*w = CreateThread(NULL, 0, worker, j, 0, NULL)) != NULL; }
static void join_worker(Worker w) { WaitForSingleObject(w, INFINITE); CloseHandle(w); }
static void yield_worker(void) { SwitchToThread(); }
static int make_dir(const char *p) { return CreateDirectoryA(p, NULL); }
static int drop_dir(const char *p) { return RemoveDirectoryA(p); }
static int remove_one(const char *p) { return DeleteFileA(p); }
static int make_root(void) {
    sprintf(root, "files-%lu-%llu", GetCurrentProcessId(), GetTickCount64());
    return make_dir(root);
}
static unsigned char *allocate_buffer(void) { return VirtualAlloc(NULL, 8 * MB, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); }
static void release_buffer(void *p) { VirtualFree(p, 0, MEM_RELEASE); }
#else
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <libproc.h>
#include <pthread.h>
#include <sched.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
typedef pthread_t Worker;
static double now_us(void) { return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) / 1000.; }
static void *worker(void *p) { work(p); return NULL; }
static int start_worker(Worker *w, Job *j) { return pthread_create(w, NULL, worker, j) == 0; }
static void join_worker(Worker w) { pthread_join(w, NULL); }
static void yield_worker(void) { sched_yield(); }
static int make_dir(const char *p) { return mkdir(p, 0700) == 0; }
static int drop_dir(const char *p) { return rmdir(p) == 0; }
static int remove_one(const char *p) { return unlink(p) == 0; }
static int make_root(void) { strcpy(root, "files-XXXXXX"); return mkdtemp(root) != NULL; }
static unsigned char *allocate_buffer(void) {
    void *p;
    return posix_memalign(&p, PAGE4, 8 * MB) ? NULL : p;
}
static void release_buffer(void *p) { free(p); }
static int write_new(const char *p, const unsigned char *bytes, int size) {
    int fd = open(p, O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (fd < 0) return 0;
    int ok = !size || write(fd, bytes, size) == size;
    return close(fd) == 0 && ok;
}
static struct proc_taskinfo before;
static int counted;
static int sample(struct proc_taskinfo *out) {
    return proc_pidinfo(getpid(), PROC_PIDTASKINFO, 0, out, sizeof *out) == sizeof *out;
}
#endif

static double begin;
static void begin_sample(void) {
#ifndef _WIN32
    counted = sample(&before);
#endif
    begin = now_us();
}
static void measure(Job *jobs, int n, int count) {
    double elapsed = now_us() - begin;
    char counters[80] = "-\t-";
#ifndef _WIN32
    struct proc_taskinfo after;
    if (counted && sample(&after))
        snprintf(counters, sizeof counters, "%.4f\t%.4f",
                 (after.pti_syscalls_unix - before.pti_syscalls_unix) / (double)count,
                 (after.pti_syscalls_mach - before.pti_syscalls_mach) / (double)count);
#endif
    printf("%d\t%s\t%d\t%d\t%d\t%.4f\t%s", n, labels[jobs->op], jobs->depth, jobs->direct,
           count, elapsed / count, counters);
#ifdef FILES_NT
    for (int k = 0; k < 16; k++) {
        unsigned long long ns = 0, calls = 0;
        for (int t = 0; t < n; t++) { ns += jobs[t].ns[k]; calls += jobs[t].calls[k]; }
        if (calls) printf("\t%s=%llu/%.3f", nt_names[k], calls, ns / 1000. / count);
    }
#endif
    puts("");
    fflush(stdout);
}

// 乘数模 4 余 1，加数是奇数，各段独立。
static int offset_of(int seq, int blocks, int *random, Job *j) {
    if (j->op == RANDOM4) {
        *random = (1664525u * *random + 1013904223u) & (blocks - 1);
        seq = *random;
    }
    return (seq + j->id * blocks) * (j->op == RANDOM4 ? PAGE4 : MB);
}
#ifndef FILES_NT
static int supported(int op) { (void)op; return 1; }
#endif
