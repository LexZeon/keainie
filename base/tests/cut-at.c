// SPDX-License-Identifier: LGPL-2.1-or-later
// 程序打出「start」以后，在第 CUT_AT 次会改盘的系统调用以前把它杀掉。只有几微秒的缝，随机时刻杀几百回也碰不到。
//   cc -arch x86_64 -dynamiclib -O1 -o cut-at.dylib base/tests/cut-at.c
// 只数命令行里有 CUT_WHO 的进程，别的子进程照常跑。msi-cut.py 的 --cutter 用它。
#include <crt_externs.h>
#include <copyfile.h>
#include <fcntl.h>
#include <signal.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/clonefile.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <unistd.h>

static atomic_int counting, seen;
static int at = -1;

__attribute__((constructor)) static void begin(void)
{
    const char *who = getenv("CUT_WHO"), *number = getenv("CUT_AT");
    for (char **arg = *_NSGetArgv(); who && number && *arg; arg++)
        if (strstr(*arg, who)) at = atoi(number);
}

static void step(void)
{
    if (atomic_load(&counting) && atomic_fetch_add(&seen, 1) == at) kill(getpid(), SIGKILL);
}

static int is_file(int fd)
{
    struct stat info;
    return atomic_load(&counting) && !fstat(fd, &info) && S_ISREG(info.st_mode);
}

static void started(const void *text, size_t size)
{
    if (at >= 0 && size < 200 && memmem(text, size, "start", 5)) atomic_store(&counting, 1);
}

#define REPLACE(name) \
    __attribute__((used, section("__DATA,__interpose"))) static const struct { void *ours, *theirs; } replace_##name = {(void *)cut_##name, (void *)name}
#define BEFORE(name, args, ...) \
    static int cut_##name args { step(); return name(__VA_ARGS__); } \
    REPLACE(name)

BEFORE(rename, (const char *a, const char *b), a, b);
BEFORE(renamex_np, (const char *a, const char *b, unsigned flags), a, b, flags);
BEFORE(renameatx_np, (int d, const char *a, int e, const char *b, unsigned flags), d, a, e, b, flags);
BEFORE(unlink, (const char *a), a);
BEFORE(unlinkat, (int d, const char *a, int flags), d, a, flags);
BEFORE(mkdir, (const char *a, mode_t mode), a, mode);
BEFORE(mkdirat, (int d, const char *a, mode_t mode), d, a, mode);
BEFORE(rmdir, (const char *a), a);
BEFORE(linkat, (int d, const char *a, int e, const char *b, int flags), d, a, e, b, flags);
BEFORE(fsync, (int fd), fd);
BEFORE(ftruncate, (int fd, off_t size), fd, size);
BEFORE(futimens, (int fd, const struct timespec *times), fd, times);
BEFORE(fclonefileat, (int from, int d, const char *b, uint32_t flags), from, d, b, flags);
BEFORE(fcopyfile, (int a, int b, copyfile_state_t state, copyfile_flags_t flags), a, b, state, flags);

static ssize_t cut_pwrite(int fd, const void *data, size_t size, off_t offset)
{
    step();
    return pwrite(fd, data, size, offset);
}
REPLACE(pwrite);

static ssize_t cut_write(int fd, const void *data, size_t size)
{
    if (is_file(fd)) step();
    ssize_t done = write(fd, data, size);
    started(data, size);
    return done;
}
REPLACE(write);

static ssize_t cut_writev(int fd, const struct iovec *parts, int count)
{
    if (is_file(fd)) step();
    ssize_t done = writev(fd, parts, count);
    for (int i = 0; i < count; i++) started(parts[i].iov_base, parts[i].iov_len);
    return done;
}
REPLACE(writev);

static int cut_open(const char *path, int flags, ...)
{
    va_list rest;
    va_start(rest, flags);
    int mode = flags & O_CREAT ? va_arg(rest, int) : 0;
    va_end(rest);
    if (flags & (O_CREAT | O_TRUNC)) step();
    return open(path, flags, mode);
}
REPLACE(open);

static int cut_openat(int d, const char *path, int flags, ...)
{
    va_list rest;
    va_start(rest, flags);
    int mode = flags & O_CREAT ? va_arg(rest, int) : 0;
    va_end(rest);
    if (flags & (O_CREAT | O_TRUNC)) step();
    return openat(d, path, flags, mode);
}
REPLACE(openat);
