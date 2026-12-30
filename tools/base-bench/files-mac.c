// SPDX-License-Identifier: MIT
// 苹果 open(2)、stat(2)、mmap(2)、rename(2)、unlink(2)、readdir(3)、
// fcntl(2) 的 F_NOCACHE、aio_read/aio_write(2)。和 files.c 共用工作量。
#include <aio.h>
#include "files-work.h"

#ifndef FILES_NT
static int small(Job *j, int size, const char *path, const char *other) {
    struct stat info;
    switch (j->op) {
    case CREATE: return j->verify ? write_new(path, j->buffer, size) : seed(path, size);
    case ATTR: case CASE: case DEEP: return stat(path, &info) == 0 && info.st_size == size;
    case MISS: return stat(path, &info) < 0 && errno == ENOENT;
    case RENAME: return rename(path, other) == 0;
    case REPLACE: case MOVE: return rename(other, path) == 0;
    case DELETE_FILE: return remove_one(path);
    default: break;
    }
    int fd = open(path, j->op == TEMP ? O_CREAT | O_EXCL | O_RDWR : O_RDONLY, 0600);
    if (fd < 0) return 0;
    int ok = 1;
    if (j->op == READ) ok = read(fd, j->buffer, read_size(j, size)) == size;
    if (j->op == TEMP) ok = remove_one(path);
    if (j->op == MAP) {
        unsigned char *p = mmap(NULL, size, PROT_READ, MAP_PRIVATE, fd, 0);
        ok = p != MAP_FAILED;
        if (ok) {
            memcpy(j->buffer, p, size);
            ok = munmap(p, size) == 0;
        }
    }
    return close(fd) == 0 && ok;
}

static int listing(Job *j) {
    DIR *dir = opendir(j->folder);
    if (!dir) return 0;
    int count = 0;
    struct dirent *e;
    struct stat st;
    // 两种 Windows 查询都回属性和大小，一并取。
    while ((e = readdir(dir))) {
        if (e->d_name[0] == '.') continue;
        if (fstatat(dirfd(dir), e->d_name, &st, AT_SYMLINK_NOFOLLOW)) break;
        count++;
    }
    return closedir(dir) == 0 && count == j->count;
}

static int large(Job *j) {
    int size = j->op == RANDOM4 ? PAGE4 : MB, blocks = GB / size / j->threads;
    int writing = j->op == WRITE_SEQ, random = 7;
    int fd = open(big, writing ? O_WRONLY : O_RDONLY);
    if (fd < 0) return 0;
    int ok = !j->direct || fcntl(fd, F_NOCACHE, 1) == 0;
    for (int i = 0; ok && i < blocks; i += j->depth) {
        if (j->depth == 1) {
            int at = offset_of(i, blocks, &random, j);
            ok = (writing ? pwrite(fd, j->buffer, size, at) : pread(fd, j->buffer, size, at)) == size;
            continue;
        }
        struct aiocb batch[8] = {0};
        int submitted = 0;
        for (int k = 0; k < 8; k++) {
            struct aiocb *a = batch + k;
            a->aio_fildes = fd;
            a->aio_offset = offset_of(i + k, blocks, &random, j);
            a->aio_nbytes = size;
            a->aio_buf = j->buffer + k * size;
            a->aio_sigevent.sigev_notify = SIGEV_NONE;
            if ((writing ? aio_write(a) : aio_read(a)) != 0) { perror("aio"); ok = 0; break; }
            submitted++;
        }
        for (int k = 0; k < submitted; k++) {
            const struct aiocb *a = batch + k;
            while (aio_error(a) == EINPROGRESS) aio_suspend(&a, 1, NULL);
            if (aio_return(batch + k) != size) ok = 0;
        }
    }
    return close(fd) == 0 && ok;
}

int main(int argc, char **argv) { return run_files(argc, argv); }
#else
#include "files-nt.h"
#endif
