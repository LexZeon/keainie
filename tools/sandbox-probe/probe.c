// SPDX-License-Identifier: MIT
// 苹果沙盒里能做什么：一行一个答案
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#include <spawn.h>
#include <dlfcn.h>
#include <dirent.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <sys/stat.h>
#include <sys/xattr.h>
#include <mach/mach_vm.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include <libkern/OSCacheControl.h>
#include <pthread.h>
extern char **environ;
static void say(const char *what, int ok) { int e = errno; printf("%-46s %s%s%s\n", what, ok ? "可以" : "不行", ok ? "" : "：", ok ? "" : strerror(e)); fflush(stdout); }
#ifdef __x86_64__
static const unsigned char ret7[] = { 0xb8, 7, 0, 0, 0, 0xc3 };
#else
static const unsigned int ret7[] = { 0x528000e0, 0xd65f03c0 };
#endif
static int runs(void *p) { pid_t c = fork(); int s = 0; if (!c) { _exit(((int (*)(void))p)()); } waitpid(c, &s, 0); errno = EFAULT; return WIFEXITED(s) && WEXITSTATUS(s) == 7; }
int main(int argc, char **argv)
{
    size_t size = 65536; void *p; char home[1024], path[1200]; int fd; struct stat st;
    if (argc > 1 && !strcmp(argv[1], "child")) { printf("子进程：能开 /Users 吗？%s\n", opendir("/Users/Shared") ? "能" : strerror(errno)); return 5; }
    snprintf(home, sizeof home, "%s", getenv("HOME")); printf("家 %s\n", strstr(home, "/Library/Containers/") ? "在容器里" : "不在容器里");
    p = mmap(0, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0); memcpy(p, ret7, sizeof ret7);
    say("先写、再改成能跑（mprotect）", !mprotect(p, size, PROT_READ | PROT_EXEC)); sys_icache_invalidate(p, size); say("  跑得了", runs(p));
    p = mmap(0, size, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANON, -1, 0); say("又能写又能跑（不带 MAP_JIT）", p != MAP_FAILED);
    p = mmap(0, size, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANON | MAP_JIT, -1, 0); say("又能写又能跑（带 MAP_JIT）", p != MAP_FAILED);
    if (p != MAP_FAILED) {
#ifdef __arm64__
        pthread_jit_write_protect_np(0);
#endif
        memcpy(p, ret7, sizeof ret7);
#ifdef __arm64__
        pthread_jit_write_protect_np(1);
#endif
        sys_icache_invalidate(p, size); say("  跑得了", runs(p)); }
    snprintf(path, sizeof path, "%s/code.bin", home); fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0600); say("在自己家里写文件", fd >= 0);
    ftruncate(fd, size); pwrite(fd, ret7, sizeof ret7, 0);
    { ssize_t n = getxattr(path, "com.apple.quarantine", 0, 0, 0, 0); printf("  自己写的文件带「来历」标记：%s\n", n > 0 ? "带" : "不带"); }
    { mach_port_t entry = 0; memory_object_size_t length = size; kern_return_t k = mach_make_memory_entry_64(mach_task_self(), &length, 0, MAP_MEM_NAMED_CREATE | VM_PROT_READ | VM_PROT_WRITE | VM_PROT_EXECUTE, &entry, 0); printf("不带文件的共享内存（Mach）：%d\n", k);
      if (!k) { mach_vm_address_t a = 0, b = 0; k = mach_vm_map(mach_task_self(), &a, size, 0, VM_FLAGS_ANYWHERE, entry, 0, 0, VM_PROT_READ | VM_PROT_WRITE, VM_PROT_ALL, VM_INHERIT_SHARE); printf("  映射成能写：%d\n", k); if (!k) memcpy((void *)a, ret7, sizeof ret7);
        k = mach_vm_map(mach_task_self(), &b, size, 0, VM_FLAGS_ANYWHERE, entry, 0, 0, VM_PROT_READ | VM_PROT_EXECUTE, VM_PROT_ALL, VM_INHERIT_SHARE); printf("  再映射一份能跑：%d\n", k); if (!k) { sys_icache_invalidate((void *)b, size); say("  跑得了", runs((void *)b)); } } }
    say("看 /Users/Shared", opendir("/Users/Shared") != 0); say("看 /Applications", opendir("/Applications") != 0); say("看 /System/Library/Fonts", opendir("/System/Library/Fonts") != 0); say("看 /", opendir("/") != 0); say("写 /private/tmp", open("/private/tmp/sbx-probe", O_CREAT | O_RDWR, 0600) >= 0); unlink("/private/tmp/sbx-probe");
    say("写 TMPDIR", (snprintf(path, sizeof path, "%s/x", getenv("TMPDIR")), open(path, O_CREAT | O_RDWR, 0600)) >= 0);
    { struct sockaddr_in a = { sizeof a, AF_INET }; int s = socket(AF_INET, SOCK_STREAM, 0); a.sin_addr.s_addr = htonl(INADDR_LOOPBACK); say("听本机端口", !bind(s, (void *)&a, sizeof a) && !listen(s, 1)); a.sin_port = htons(9); int r = connect(socket(AF_INET, SOCK_STREAM, 0), (void *)&a, sizeof a); say("连本机端口（没人听是另一种错）", !r || errno == ECONNREFUSED); }
    { mach_port_t port; kern_return_t k = bootstrap_check_in(bootstrap_port, "org.keainie.sbxprobe.x", &port); errno = 0; printf("登记一个服务名（Mach）：%d\n", k); k = bootstrap_check_in(bootstrap_port, "GROUP.org.keainie.sbxprobe.x", &port); printf("登记组名下的：%d\n", k); k = bootstrap_look_up(bootstrap_port, "com.apple.windowserver.active", &port); printf("找窗口服务：%d\n", k); }
    { void *h = dlopen("/System/Library/Frameworks/Metal.framework/Metal", RTLD_NOW); void *(*make)(void) = h ? dlsym(h, "MTLCreateSystemDefaultDevice") : 0; say("拿显卡（Metal）", make && make()); }
    { pid_t c; char *a[] = { argv[0], "child", 0 }; int e = posix_spawn(&c, argv[0], 0, 0, a, environ), s = 0; errno = e; say("开自己当子进程", !e); if (!e) { waitpid(c, &s, 0); printf("  退出 %d 信号 %d\n", WIFEXITED(s) ? WEXITSTATUS(s) : -1, WIFSIGNALED(s) ? WTERMSIG(s) : 0); } }
    { pid_t c = fork(); int s; if (!c) _exit(3); waitpid(c, &s, 0); say("fork", c > 0 && WEXITSTATUS(s) == 3); }
    { task_t t; pid_t c = fork(); if (!c) { sleep(2); _exit(0); } kern_return_t k = task_for_pid(mach_task_self(), c, &t); printf("拿子进程的任务口（task_for_pid）：%d\n", k); }
    { char *names[] = { "/opt/homebrew/bin/python3", "/bin/ls", 0 }; for (int i = 0; names[i]; i++) { pid_t c; char *a[] = { names[i], "--version", 0 }; int e = posix_spawn(&c, names[i], 0, 0, a, environ); errno = e; printf("开 %s：%s\n", names[i], e ? strerror(e) : "可以"); if (!e) { int s; waitpid(c, &s, 0); printf("  退出 %d 信号 %d\n", WIFEXITED(s) ? WEXITSTATUS(s) : -1, WIFSIGNALED(s) ? WTERMSIG(s) : 0); } } }
    return 0;
}
