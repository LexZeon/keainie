/* 纯计算测试（MIT，Keainie，B103）：只跑编进 exe 里的代码，不调任何 DLL，主要看 x86 代码翻译成 ARM 以后有多快。
 *
 * 用法：cpu-bench.exe [每项秒数=1]
 * 每项打一行 <名字>=<每秒次数>，越大越好；check= 是结果的校验和，同一种编法在哪里跑都应该一样。
 *   int     整数：乘、移位、异或（散列函数那类）
 *   branch  分支：对伪随机数做插入排序，分支很难预测
 *   call    间接调用：通过函数指针表调用小函数（C++ 虚函数那类）
 *   chase   内存：在 16 MB 里按打乱的顺序跳，主要看内存延迟
 *   store   内存写：填一块 32 KB 再读回（写内存要不要额外的顺序保证，影响在这里）
 *   double  双精度浮点：曼德博集合，64 位和 i686 用 SSE2，i686-x87 用 x87
 *   x87     80 位 x87 浮点：老的 32 位游戏常见
 * 另外打一行 x87_bits=<位数>：x87 实际用多少位尾数来算，真正的 x87 是 64，按双精度来算的是 53。
 * x87 的校验和只留三位小数，分不出这个差别，所以要单独看。 */
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static double now(void)
{
    LARGE_INTEGER c, f;
    QueryPerformanceCounter(&c);
    QueryPerformanceFrequency(&f);
    return (double)c.QuadPart / (double)f.QuadPart;
}

static uint32_t rng = 1;
static uint32_t next(void) { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; return rng; }

/* 每个测试做固定的一批活，返回校验值；第一次调用的返回值就是 check，和跑多久无关 */
static uint64_t t_int(void)
{
    uint64_t h = 0xcbf29ce484222325ull;
    for (uint32_t i = 0; i < 100000; i++) {
        h = (h ^ i) * 0x100000001b3ull;
        h ^= h >> 29;
        h = (h << 17) | (h >> 47);
    }
    return h;
}

static uint64_t t_branch(void)
{
    static uint32_t a[512];
    uint64_t sum = 0;
    rng = 12345;
    for (int i = 0; i < 512; i++) a[i] = next();
    for (int i = 1; i < 512; i++) {
        uint32_t v = a[i];
        int j = i - 1;
        for (; j >= 0 && a[j] > v; j--) a[j + 1] = a[j];
        a[j + 1] = v;
    }
    for (int i = 0; i < 512; i++) sum = sum * 31 + a[i];
    return sum;
}

static __attribute__((noinline)) uint32_t f0(uint32_t x) { return x + 7; }
static __attribute__((noinline)) uint32_t f1(uint32_t x) { return x * 3; }
static __attribute__((noinline)) uint32_t f2(uint32_t x) { return x ^ 0x5bd1e995; }
static __attribute__((noinline)) uint32_t f3(uint32_t x) { return x >> 1; }
static uint32_t (*volatile table[4])(uint32_t) = {f0, f1, f2, f3};
static uint64_t t_call(void)
{
    uint32_t x = 1;
    for (uint32_t i = 0; i < 100000; i++) x = table[(x ^ i) & 3](x);
    return x;
}

#define CHASE (4u << 20)
static uint32_t *ring;
static uint64_t t_chase(void)
{
    uint32_t at = 0;
    for (int i = 0; i < 100000; i++) at = ring[at];
    return at;
}

static uint64_t t_store(void)
{
    static volatile uint32_t buf[8192];
    uint64_t sum = 0;
    for (uint32_t i = 0; i < 8192; i++) buf[i] = i * 2654435761u;
    for (uint32_t i = 0; i < 8192; i++) sum += buf[i];
    return sum;
}

static uint64_t t_double(void)
{
    uint64_t total = 0;
    for (int py = 0; py < 32; py++)
        for (int px = 0; px < 32; px++) {
            double cx = px * (3.0 / 32) - 2.0, cy = py * (2.0 / 32) - 1.0, x = 0, y = 0;
            int n = 0;
            for (; n < 200 && x * x + y * y < 4.0; n++) {
                double t = x * x - y * y + cx;
                y = 2 * x * y + cy;
                x = t;
            }
            total += (uint64_t)n;
        }
    return total;
}

static uint64_t t_x87(void)
{
    volatile long double out;
    long double a = 1.0L, s = 0.0L;
    for (int i = 1; i <= 20000; i++) {
        a = a * 0.999L + 0.25L / i;
        s += a * a;
    }
    out = s;
    return (uint64_t)(out * 1000.0L);
}

/* 从 1 + 2^-1 往下试，找出加上以后还看得出差别的最小一位 */
static int x87_bits(void)
{
    volatile long double one = 1.0L, step = 1.0L, sum;
    int bits = 0;
    do {
        step = step / 2;
        sum = one + step;
        bits++;
    } while (bits < 80 && sum - one != 0.0L);
    return bits;
}

static const struct { const char *name; uint64_t (*run)(void); double per_call; } tests[] = {
    {"int", t_int, 1e5}, {"branch", t_branch, 1}, {"call", t_call, 1e5}, {"chase", t_chase, 1e5},
    {"store", t_store, 8192}, {"double", t_double, 1}, {"x87", t_x87, 2e4},
};

int main(int argc, char **argv)
{
    double seconds = argc > 1 ? atof(argv[1]) : 1.0;
    uint64_t check = 0;

    ring = malloc(CHASE * sizeof(*ring));
    if (!ring || seconds <= 0) { printf("RESULT bad\n"); return 1; }
    for (uint32_t i = 0; i < CHASE; i++) ring[i] = i;
    rng = 2463534242u;
    for (uint32_t i = CHASE - 1; i > 0; i--) { /* Sattolo 洗牌：整个数组连成一个环 */
        uint32_t j = next() % i, t = ring[i];
        ring[i] = ring[j];
        ring[j] = t;
    }
    for (size_t t = 0; t < sizeof(tests) / sizeof(tests[0]); t++) {
        double start, end;
        uint64_t n = 0;
        check = check * 1099511628211ull ^ tests[t].run();
        start = now();
        while (now() - start < seconds * 0.3) tests[t].run(); /* 预热：翻译器的首次翻译不计 */
        start = now();
        do {
            for (int i = 0; i < 8; i++) tests[t].run();
            n += 8;
            end = now();
        } while (end - start < seconds);
        printf("%s=%.0f\n", tests[t].name, (double)n * tests[t].per_call / (end - start));
    }
    printf("x87_bits=%d\n", x87_bits());
    printf("check=%016llx\nRESULT ok\n", (unsigned long long)check);
    return 0;
}
