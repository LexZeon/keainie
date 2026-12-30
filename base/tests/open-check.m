// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0349。只试交给 NSWorkspace 之前的复核。用两个自建的文件模拟选程序期间的替换。
#include "../crates/host/src/cocoa/workspace.m"

int main(int argc, char **argv)
{
    if (argc != 2 || !getenv("KEAINIE_BASE_HEADLESS")) return 1;
    if (!dlopen("/System/Library/Frameworks/Foundation.framework/Foundation", RTLD_NOW|RTLD_GLOBAL)) return 2;
    if (chdir(argv[1])) return 3;
    char path[PATH_MAX];
    if (snprintf(path, sizeof(path), "%s/one.pdf", argv[1]) >= sizeof(path)) return 4;
    @autoreleasepool {
        struct stat s;
        int fd = open(path, O_RDWR|O_CREAT|O_EXCL, 0600);
        if (fd < 0 || write(fd, "%PDF-1.4\n", 9) != 9 || fstat(fd, &s)) return 5;
        struct target item = {path, fd, s.st_ctimespec.tv_sec, s.st_ctimespec.tv_nsec, 1};
        if (!checked(&item, choose)) return 6;
        if (fchmod(fd, 0700) || checked(&item, choose)) return 7;
        if (fchmod(fd, 0600) || fstat(fd, &s)) return 8;
        item.changed = s.st_ctimespec.tv_sec;
        item.nanos = s.st_ctimespec.tv_nsec;
        if (!checked(&item, choose) || rename(path, "original")) return 9;
        if (symlink("original", path) || checked(&item, choose) || unlink(path)) return 10;
        int other = open(path, O_RDWR|O_CREAT|O_EXCL, 0600);
        if (other < 0 || checked(&item, choose)) return 11;
        close(other);
        close(fd);
    }
    puts("复核：原件通过，执行位、符号链接、同名替换拒绝");
    return 0;
}
