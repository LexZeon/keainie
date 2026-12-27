/* SPDX-License-Identifier: MIT
 * B159：一条线程在收信号时，别人去问它的寄存器，Rosetta 会把整个进程中止。这个小程序和 Windows、和底座都无关，几秒必现。
 * 数据和结论见 docs/research/rosettasignal.md。头一版由 Codex 写。
 *   clang -arch x86_64 -O2 -w tools/base-bench/rosetta-signal.c -o probe
 *   ./probe 15 unmap sample alt park     会死：sample＝一直问寄存器
 *   ./probe 15 unmap hop alt park        不死：hop＝停下马上放开
 */
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <mach/mach.h>
#include <mach/thread_state.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/sysctl.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

typedef unsigned long long Count;
typedef _Atomic Count Counter;
_Static_assert(ATOMIC_LLONG_LOCK_FREE == 2 && ATOMIC_INT_LOCK_FREE == 2, "信号里只用无锁原子量");
enum Mode { STILL, PROTECT, WRITE, FIXED, UNMAP, ALIAS, NEIGHBOR };
static const char *modes[] = {"still", "protect", "write", "fixed", "unmap", "alias", "neighbor"};
static enum Mode mode;
static bool entry, sys, alt, nested, park, serial, boundary, sample, hop, quiet;
static struct Stats {
    Counter sent, seen, inside, first, early, interrupted, resumed, done, samples;
    Counter calls, stale, edits, edit_ns, stops, stop_ns;
} *stats;
static Counter generation, accepted, entering;
static atomic_int ready, request, safe, ticket, turn, fresh;
static pthread_t target;
static size_t page;
static unsigned char *rx[2], *rw[2];
static sigset_t waiting;
static unsigned char stack[128 * 1024];

static Count now(void) {
    return clock_gettime_nsec_np(CLOCK_MONOTONIC);
}

static void check(int result, const char *what) {
    if (result == 0) return;
    if (result > 0) errno = result;
    perror(what);
    _exit(2);
}

// man mmap、mkstemp：两个 MAP_SHARED 视图共用文件偏移。文件只在当前目录创建，打开就去名。
static unsigned char *map(void *at, int prot, int flags, int fd) {
    void *p = mmap(at, page, prot, flags, fd, 0);
    if (p == MAP_FAILED) check(-1, "mmap");
    return p;
}

enum { RW = PROT_READ | PROT_WRITE, RX = PROT_READ | PROT_EXEC, STRIDE = 128 };

static void allocate_page(int i) {
    if (mode < ALIAS) {
        rx[i] = rw[i] = map(NULL, RW, MAP_PRIVATE | MAP_ANON, -1);
    } else if (mode == NEIGHBOR && i == 1) {
        rw[1] = rw[0] + STRIDE;
        rx[1] = rx[0] + STRIDE;
    } else {
        char name[] = "./b159.XXXXXX";
        int fd = mkstemp(name);
        if (fd < 0) check(-1, "mkstemp");
        check(unlink(name), "unlink");
        check(ftruncate(fd, page), "ftruncate");
        rw[i] = map(NULL, RW, MAP_SHARED, fd);
        rx[i] = map(NULL, RX, MAP_SHARED, fd);
        check(close(fd), "close");
    }
}

// Intel 指令手册 MOV、DEC、JNZ、RET，System V AMD64 ABI：edi 给循环次数，eax 答版本号。
// 不改正在跑的指令。照底座 NtFlushInstructionCache 的现状不另刷，另数实际返回值不对的次数。
static void emit(int i, unsigned version) {
    unsigned char code[] = {0x89,0xf9, 0xff,0xc9, 0x75,0xfc, 0xb8,0,0,0,0, 0xc3};
    memcpy(code + 7, &version, sizeof version);
    memcpy(rw[i], code, sizeof code);
    if (mode < ALIAS) check(mprotect(rx[i], page, RX), "mprotect RX");
}

// C11 原子量按取号次序交接，避免改页和发信号的一方一直抢不到。只有 B、C 取号，A 不碰。
static void begin(void) {
    if (!serial) return;
    int mine = atomic_fetch_add(&ticket, 1);
    while (turn != mine) {}
}

static void end(void) {
    if (serial) ++turn;
}

// B 等 A 用过最新入口才回收上一个。MAP_FIXED 只能覆盖仍归自己的页，munmap 后由系统重选地址。
static void *writer(void *unused) {
    (void)unused;
    for (Count n = 1;; ++n) {
        while (accepted != n - 1) {}
        int i = n & 1;
        Count start = now();
        begin();
        if (mode == FIXED) {
            map(rx[i], RW, MAP_PRIVATE | MAP_ANON | MAP_FIXED, -1);
        } else if (mode == UNMAP) {
            check(munmap(rx[i], page), "munmap");
            allocate_page(i);
        } else if (mode < ALIAS) {
            check(mprotect(rx[i], page, RW), "mprotect RW");
        }
        if (mode == PROTECT) check(mprotect(rx[i], page, RX), "mprotect RX");
        else emit(i, (unsigned)n);
        generation = n;
        end();
        stats->edit_ns += now() - start;
        ++stats->edits;
    }
}

// man sigaction、sigaltstack、sigsuspend：只读自己的 x86 现场。USR1 在等待模式下平时挡着，
// 原子地放开并睡眠，先到也不丢。嵌套模式则一直放开，在外层还没返回时收第二个信号。
static void receive(int sig, siginfo_t *info, void *context) {
    (void)info;
    uintptr_t pc = ((ucontext_t *)context)->uc_mcontext->__ss.__rip;
    if (sig == SIGUSR1) {
        if (pc) ++stats->resumed;
        return;
    }
    // A 本次在用的入口由它自己记下，不能读 B 可能正在换的另一个指针。
    uintptr_t offset = pc - atomic_load(&entering);
    if (offset < 12) {
        ++stats->inside;
        if (fresh) {
            ++stats->first;
            if (offset == 0) ++stats->early;
        }
    }
    Count n = ++stats->seen;
    if (park || nested) {
        int saved = errno;
        while (stats->resumed < n) {
            if (park) sigsuspend(&waiting);
        }
        errno = saved;
    }
    ++stats->done;
}

static Counter edge;
static void *runner(void *unused) {
    (void)unused;
    if (alt) {
        stack_t ss = {.ss_sp = stack, .ss_size = sizeof stack};
        check(sigaltstack(&ss, NULL), "sigaltstack");
    }
    sigset_t mask;
    sigemptyset(&mask);
    if (park) sigaddset(&mask, SIGUSR1);
    check(pthread_sigmask(SIG_SETMASK, &mask, NULL), "pthread_sigmask");
    ready = 1;
    Count last = ~0ULL;
    for (;;) {
        if (boundary && request) {
            safe = 1;
            while (request) {}
            safe = 0;
        }
        Count n = generation;
        int i = n & 1;
        unsigned (*call)(unsigned) = (void *)rx[i];
        entering = (uintptr_t)call;
        fresh = n != last;
        if (entry && (fresh || mode == STILL)) ++edge;
        unsigned result = call(512);
        if (result != (mode <= PROTECT ? (unsigned)i : (unsigned)n)) ++stats->stale;
        ++stats->calls;
        last = n;
        accepted = n;
        if (sys) {
            ++edge;
            if (poll(NULL, 0, 1) < 0) {
                if (errno != EINTR) check(-1, "poll");
                ++stats->interrupted;
            }
        }
    }
}

static void *sampler(void *unused) {
    (void)unused;
    // 公开的 mach/thread_state.h，和底座 barrier.rs 一样问自己的线程，丢掉返回的值。
    thread_t port = pthread_mach_thread_np(target);
    for (;;) {
        uintptr_t sp, values[128];
        size_t count = 128;
        if (hop) {
            // mach/thread_act.h：停下（等它从处理器上下来）马上又放开，不问寄存器
            if (thread_suspend(port) != KERN_SUCCESS || thread_resume(port) != KERN_SUCCESS) _exit(3);
            ++stats->samples;
            continue;
        }
        kern_return_t result = thread_get_register_pointer_values(port, &sp, &count, values);
        if (result != KERN_SUCCESS) {
            fprintf(stderr, "thread_get_register_pointer_values=%d\n", result);
            _exit(2);
        }
        ++stats->samples;
    }
}

// C 每回等处理函数交出现场再发下一回，计时从准备停到外层处理完（不含最后的信号返回）。
static void run(Count until, unsigned seconds) {
    // man alarm：即使父进程提前退出，卡在等信号的子进程也有自己的总时限。
    alarm(seconds);
    page = (size_t)getpagesize();
    for (int i = 0; i < 2; ++i) {
        allocate_page(i);
        emit(i, i);
    }
    sigemptyset(&waiting);
    sigaddset(&waiting, SIGUSR2);
    struct sigaction action = {.sa_sigaction = receive,
        .sa_flags = SA_SIGINFO | SA_RESTART | (alt ? SA_ONSTACK : 0)};
    sigemptyset(&action.sa_mask);
    check(sigaction(SIGUSR2, &action, NULL), "sigaction USR2");
    check(sigaction(SIGUSR1, &action, NULL), "sigaction USR1");
    check(pthread_create(&target, NULL, runner, NULL), "pthread_create A");
    while (!ready) {}
    pthread_t b, d;
    if (mode != STILL) check(pthread_create(&b, NULL, writer, NULL), "pthread_create B");
    if (sample) check(pthread_create(&d, NULL, sampler, NULL), "pthread_create D");
    Count last = 0;
    while (now() < until) {
        if (quiet) {
            usleep(1000);
            continue;
        }
        if (entry || sys) {
            if (edge == last) continue;
            last = edge;
        }
        Count start = now();
        if (boundary) {
            request = 1;
            while (!safe) {}
        }
        begin();
        check(pthread_kill(target, SIGUSR2), "pthread_kill USR2");
        Count n = ++stats->sent;
        if (park || nested) {
            while (stats->seen < n) {}
            check(pthread_kill(target, SIGUSR1), "pthread_kill USR1");
        }
        while (stats->done < n) {}
        end();
        if (boundary) {
            request = 0;
            while (safe) {}
        }
        stats->stop_ns += now() - start;
        ++stats->stops;
    }
    _exit(0);
}

static int usage(void) {
    fprintf(stderr, "用法：probe 秒数(1..60) still|protect|write|fixed|unmap|alias|neighbor"
            " [entry|sys] [alt] [nested|park] [serial|boundary] [sample|hop] [quiet]\n");
    return 2;
}

int main(int argc, char **argv) {
    if (argc < 3) return usage();
    char *endptr;
    long seconds = strtol(argv[1], &endptr, 10);
    if (*endptr || seconds < 1 || seconds > 60) return usage();
    for (mode = STILL; mode <= NEIGHBOR && strcmp(argv[2], modes[mode]); ++mode) {}
    if (mode > NEIGHBOR) return usage();
    for (int i = 3; i < argc; ++i) {
        if (!strcmp(argv[i], "alt")) alt = true;
        else if (!strcmp(argv[i], "entry")) entry = true;
        else if (!strcmp(argv[i], "sys")) sys = true;
        else if (!strcmp(argv[i], "nested")) nested = true;
        else if (!strcmp(argv[i], "park")) park = true;
        else if (!strcmp(argv[i], "serial")) serial = true;
        else if (!strcmp(argv[i], "boundary")) boundary = true;
        else if (!strcmp(argv[i], "sample")) sample = true;
        else if (!strcmp(argv[i], "hop")) sample = hop = true;
        else if (!strcmp(argv[i], "quiet")) quiet = true;
        else return usage();
    }
    if ((entry && sys) || (nested && park) || (serial && boundary) ||
        (quiet && (park || nested || serial || boundary || entry || sys))) return usage();

    int translated = 0;
    size_t size = sizeof translated;
    // 苹果「About the Rosetta translation environment」。不把原生运行算进来。
    check(sysctlbyname("sysctl.proc_translated", &translated, &size, NULL, 0), "sysctl.proc_translated");
    if (translated != 1) return 2;
    stats = mmap(NULL, sizeof *stats, RW, MAP_SHARED | MAP_ANON, -1, 0);
    if (stats == MAP_FAILED) check(-1, "mmap stats");
    printf("translated=%d", translated);
    for (int i = 1; i < argc; ++i) printf(" %s", argv[i]);
    puts("");
    fflush(stdout);

    // man fork、waitpid、kill：父进程保留计数和原样的标准错误，只收自己刚开的子进程。
    Count start = now(), until = start + seconds * 1000000000ULL;
    pid_t child = fork();
    if (child < 0) check(-1, "fork");
    if (!child) run(until - 30000000, (unsigned)seconds);
    int status;
    Count seen_samples = 0, seen_at = start, stuck = 0;
    for (;;) {
        if (stats->samples != seen_samples) seen_samples = stats->samples, seen_at = now();
        else if (sample && now() - seen_at > stuck) stuck = now() - seen_at;
        pid_t got = waitpid(child, &status, WNOHANG);
        if (got == child) break;
        if (got < 0 && errno != EINTR) check(-1, "waitpid");
        if (now() >= until) {
            if (kill(child, SIGKILL) && errno != ESRCH) check(-1, "kill");
            while (waitpid(child, &status, 0) < 0) if (errno != EINTR) check(-1, "waitpid");
            break;
        }
        usleep(2000);
    }
    if (sample) printf("stuck_ms=%.0f ", stuck / 1e6);
    int code = WIFSIGNALED(status) ? 128 + WTERMSIG(status) : WEXITSTATUS(status);
    printf("%.3fs exit=%d sent=%llu seen=%llu inside=%llu first=%llu early=%llu intr=%llu resumed=%llu"
           " done=%llu samples=%llu calls=%llu stale=%llu edits=%llu stop_us=%.3f edit_us=%.3f\n",
           (now() - start) / 1e9, code, stats->sent, stats->seen, stats->inside, stats->first, stats->early,
           stats->interrupted, stats->resumed, stats->done, stats->samples, stats->calls,
           stats->stale, stats->edits, stats->stops ? stats->stop_ns / (1000.0 * stats->stops) : 0,
           stats->edits ? stats->edit_ns / (1000.0 * stats->edits) : 0);
    return code;
}
