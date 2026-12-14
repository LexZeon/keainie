// SPDX-License-Identifier: MIT
// 底座依赖的 Mac 行为，每轮重跑一次（round.sh 的静态检查，ADR 0255）。
// 每一条打一行「名字 ok」或「名字 变了：…」，有变了的退出 1：苹果改了行为，靠它的代码要重新看。
// 只用公开的系统调用（man 2 stat、setxattr、fcntl）。在给的文件夹里建、删几个文件。
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/param.h>
#include <sys/stat.h>
#include <sys/xattr.h>
#include <unistd.h>

static int changed = 0;

static void report(const char *name, int ok, const char *why) {
    if (ok) {
        printf("%s ok\n", name);
    } else {
        printf("%s 变了：%s\n", name, why);
        changed = 1;
    }
}

static long long ctime_ns(const char *path) {
    struct stat s;
    if (stat(path, &s) != 0) return -1;
    return (long long)s.st_ctimespec.tv_sec * 1000000000LL + s.st_ctimespec.tv_nsec;
}

int main(int argc, char **argv) {
    if (argc != 2 || chdir(argv[1]) != 0) {
        fprintf(stderr, "用法：mac-facts <空文件夹>\n");
        return 2;
    }
    // 一、改扩展属性改状态改动时间，连着改每次都变（ADR 0255 的记录缓存靠它）
    close(open("x.dat", O_CREAT | O_WRONLY, 0644));
    long long t0 = ctime_ns("x.dat");
    setxattr("x.dat", "io.github.lexzeon.keainie.fact", "1", 1, 0, 0);
    long long t1 = ctime_ns("x.dat");
    setxattr("x.dat", "io.github.lexzeon.keainie.fact", "2", 1, 0, 0);
    long long t2 = ctime_ns("x.dat");
    removexattr("x.dat", "io.github.lexzeon.keainie.fact", 0);
    long long t3 = ctime_ns("x.dat");
    report("xattr-bumps-ctime", t0 < t1 && t1 < t2 && t2 < t3, "setxattr、removexattr 以后 st_ctime 没有每次都变");

    // 二、几个名字的文件，F_GETPATH 答最近查过的名字，不是经它开的那个（ADR 0254 的删除按名字记靠它才要做）
    link("x.dat", "y.dat");
    int fd = open("x.dat", O_RDONLY);
    struct stat s;
    stat("y.dat", &s);
    char path[MAXPATHLEN] = {0};
    fcntl(fd, F_GETPATH, path);
    const char *tail = strrchr(path, '/');
    report("getpath-names-last-looked-up", tail && strcmp(tail, "/y.dat") == 0,
           "经 x 开、查过 y 以后 F_GETPATH 不答 y 了（底座照样对，只是 ADR 0254 的核对可能用不着了）");
    close(fd);
    unlink("y.dat");
    unlink("x.dat");
    return changed;
}
