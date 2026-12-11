/* SPDX-License-Identifier: MIT
 * CPU 特性探针：报告 cpuid 声明的指令集（程序和游戏就是靠这个决定能不能启动、走哪条代码路径），
 * 再真的执行 AVX2/FMA 代码核对结果，并和 SSE 版本比速度。
 * 用法：cpu-probe.exe [force]  —— force：cpuid 没声明 AVX2 也照样执行（看翻译层是不是其实支持）。
 * 输出 key=value 行，最后一行 RESULT ok / RESULT fail。 */
#include <cpuid.h>
#include <immintrin.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#ifdef _WIN32
#include <windows.h>
#endif

static double now(void) {
#ifdef _WIN32
    LARGE_INTEGER f, c;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&c);
    return (double)c.QuadPart / (double)f.QuadPart;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec + ts.tv_nsec * 1e-9;
#endif
}

static uint64_t xgetbv0(void) {
    uint32_t lo, hi;
    __asm__ volatile("xgetbv" : "=a"(lo), "=d"(hi) : "c"(0));
    return ((uint64_t)hi << 32) | lo;
}

#define N 4096
static float xs[N], ys[N];

/* 四个累加器，和优化过的真实代码一样不被单条依赖链卡住。每轮返回一次总和，用双精度累加各轮，避免单精度累加误差。 */
static double dot_sse(int reps) {
    double total = 0;
    for (int r = 0; r < reps; r++) {
        __m128 a0 = _mm_setzero_ps(), a1 = a0, a2 = a0, a3 = a0;
        for (int i = 0; i < N; i += 16) {
            a0 = _mm_add_ps(a0, _mm_mul_ps(_mm_loadu_ps(xs + i), _mm_loadu_ps(ys + i)));
            a1 = _mm_add_ps(a1, _mm_mul_ps(_mm_loadu_ps(xs + i + 4), _mm_loadu_ps(ys + i + 4)));
            a2 = _mm_add_ps(a2, _mm_mul_ps(_mm_loadu_ps(xs + i + 8), _mm_loadu_ps(ys + i + 8)));
            a3 = _mm_add_ps(a3, _mm_mul_ps(_mm_loadu_ps(xs + i + 12), _mm_loadu_ps(ys + i + 12)));
        }
        float o[4];
        _mm_storeu_ps(o, _mm_add_ps(_mm_add_ps(a0, a1), _mm_add_ps(a2, a3)));
        total += (double)o[0] + o[1] + o[2] + o[3];
    }
    return total;
}

__attribute__((target("avx"))) static double dot_avx(int reps) {
    double total = 0;
    for (int r = 0; r < reps; r++) {
        __m256 a0 = _mm256_setzero_ps(), a1 = a0, a2 = a0, a3 = a0;
        for (int i = 0; i < N; i += 32) {
            a0 = _mm256_add_ps(a0, _mm256_mul_ps(_mm256_loadu_ps(xs + i), _mm256_loadu_ps(ys + i)));
            a1 = _mm256_add_ps(a1, _mm256_mul_ps(_mm256_loadu_ps(xs + i + 8), _mm256_loadu_ps(ys + i + 8)));
            a2 = _mm256_add_ps(a2, _mm256_mul_ps(_mm256_loadu_ps(xs + i + 16), _mm256_loadu_ps(ys + i + 16)));
            a3 = _mm256_add_ps(a3, _mm256_mul_ps(_mm256_loadu_ps(xs + i + 24), _mm256_loadu_ps(ys + i + 24)));
        }
        float o[8];
        _mm256_storeu_ps(o, _mm256_add_ps(_mm256_add_ps(a0, a1), _mm256_add_ps(a2, a3)));
        for (int k = 0; k < 8; k++) total += o[k];
    }
    return total;
}

__attribute__((target("avx2,fma"))) static double dot_fma(int reps) {
    double total = 0;
    for (int r = 0; r < reps; r++) {
        __m256 a0 = _mm256_setzero_ps(), a1 = a0, a2 = a0, a3 = a0;
        for (int i = 0; i < N; i += 32) {
            a0 = _mm256_fmadd_ps(_mm256_loadu_ps(xs + i), _mm256_loadu_ps(ys + i), a0);
            a1 = _mm256_fmadd_ps(_mm256_loadu_ps(xs + i + 8), _mm256_loadu_ps(ys + i + 8), a1);
            a2 = _mm256_fmadd_ps(_mm256_loadu_ps(xs + i + 16), _mm256_loadu_ps(ys + i + 16), a2);
            a3 = _mm256_fmadd_ps(_mm256_loadu_ps(xs + i + 24), _mm256_loadu_ps(ys + i + 24), a3);
        }
        float o[8];
        _mm256_storeu_ps(o, _mm256_add_ps(_mm256_add_ps(a0, a1), _mm256_add_ps(a2, a3)));
        for (int k = 0; k < 8; k++) total += o[k];
    }
    return total;
}

/* 128 位的 FMA（VEX 编码 xmm）：看慢的是 256 位寄存器还是 FMA 本身。 */
__attribute__((target("avx2,fma"))) static double dot_fma128(int reps) {
    double total = 0;
    for (int r = 0; r < reps; r++) {
        __m128 a0 = _mm_setzero_ps(), a1 = a0, a2 = a0, a3 = a0;
        for (int i = 0; i < N; i += 16) {
            a0 = _mm_fmadd_ps(_mm_loadu_ps(xs + i), _mm_loadu_ps(ys + i), a0);
            a1 = _mm_fmadd_ps(_mm_loadu_ps(xs + i + 4), _mm_loadu_ps(ys + i + 4), a1);
            a2 = _mm_fmadd_ps(_mm_loadu_ps(xs + i + 8), _mm_loadu_ps(ys + i + 8), a2);
            a3 = _mm_fmadd_ps(_mm_loadu_ps(xs + i + 12), _mm_loadu_ps(ys + i + 12), a3);
        }
        float o[4];
        _mm_storeu_ps(o, _mm_add_ps(_mm_add_ps(a0, a1), _mm_add_ps(a2, a3)));
        total += (double)o[0] + o[1] + o[2] + o[3];
    }
    return total;
}

/* AVX2 整数和 BMI2：常见于压缩、哈希、字符串处理代码。 */
__attribute__((target("avx2,bmi2"))) static int int_check(void) {
    __m256i a = _mm256_set_epi32(8, 7, 6, 5, 4, 3, 2, 1);
    __m256i b = _mm256_set1_epi32(10);
    __m256i c = _mm256_mullo_epi32(_mm256_add_epi32(a, b), a);
    int32_t o[8];
    _mm256_storeu_si256((__m256i *)o, c);
    int sum = 0;
    for (int i = 0; i < 8; i++) sum += o[i];
    unsigned p = _pdep_u32(0xF, 0xF0F0);
    return sum == 564 && p == 0xF0 ? 1 : 0; /* Σ(i+10)*i, i=1..8 = 204+360 = 564 */
}

__attribute__((target("f16c"))) static int f16c_check(void) {
    __m128 v = _mm_set_ps(4.0f, 2.5f, -1.0f, 0.5f);
    __m128i h = _mm_cvtps_ph(v, 0);
    __m128 back = _mm_cvtph_ps(h);
    float o[4];
    _mm_storeu_ps(o, back);
    return o[0] == 0.5f && o[1] == -1.0f && o[2] == 2.5f && o[3] == 4.0f;
}

int main(int argc, char **argv) {
    int force = argc > 1 && strcmp(argv[1], "force") == 0;
    unsigned a, b, c, d;
    __cpuid(0, a, b, c, d);
    unsigned maxleaf = a;
    char vendor[13];
    memcpy(vendor, &b, 4); memcpy(vendor + 4, &d, 4); memcpy(vendor + 8, &c, 4); vendor[12] = 0;
    __cpuid(1, a, b, c, d);
    int sse42 = (c >> 20) & 1, osxsave = (c >> 27) & 1, avx = (c >> 28) & 1, f16c = (c >> 29) & 1, fma = (c >> 12) & 1;
    int avx2 = 0, bmi1 = 0, bmi2 = 0, avx512f = 0;
    if (maxleaf >= 7) {
        __cpuid_count(7, 0, a, b, c, d);
        bmi1 = (b >> 3) & 1; avx2 = (b >> 5) & 1; bmi2 = (b >> 8) & 1; avx512f = (b >> 16) & 1;
    }
    int ymm_os = osxsave ? ((xgetbv0() & 6) == 6) : 0;
    printf("vendor=%s\n", vendor);
    printf("cpuid sse4.2=%d avx=%d avx2=%d fma=%d f16c=%d bmi1=%d bmi2=%d avx512f=%d osxsave=%d ymm_enabled=%d\n",
           sse42, avx, avx2, fma, f16c, bmi1, bmi2, avx512f, osxsave, ymm_os);
#ifdef _WIN32
    /* Windows 程序常用的另一种查法。PF_AVX_INSTRUCTIONS_AVAILABLE=39，PF_AVX2=40，PF_AVX512F=41。 */
    printf("IsProcessorFeaturePresent avx=%d avx2=%d avx512f=%d\n", IsProcessorFeaturePresent(39) ? 1 : 0,
           IsProcessorFeaturePresent(40) ? 1 : 0, IsProcessorFeaturePresent(41) ? 1 : 0);
#endif
    for (int i = 0; i < N; i++) { xs[i] = (float)(i % 7) * 0.25f; ys[i] = (float)(i % 5) * 0.5f; }
    double want = 0;
    for (int i = 0; i < N; i++) want += (double)xs[i] * ys[i];
    int reps = 40000, ok = 1;
    double t0 = now();
    double s1 = dot_sse(reps) / reps;
    double t1 = now();
    printf("sse_dot_gflops=%.2f\n", 2.0 * N * reps / (t1 - t0) / 1e9);
    if (avx2 && fma && ymm_os || force) {
        double s[3];
        double (*fn[3])(int) = {dot_avx, dot_fma, dot_fma128};
        const char *name[3] = {"avx_dot_gflops", "avx2_fma256_dot_gflops", "fma128_dot_gflops"};
        for (int k = 0; k < 3; k++) {
            t0 = now();
            s[k] = fn[k](reps) / reps;
            t1 = now();
            printf("%s=%.2f\n", name[k], 2.0 * N * reps / (t1 - t0) / 1e9);
        }
        double worst = 0;
        double all[4] = {s1, s[0], s[1], s[2]};
        for (int k = 0; k < 4; k++) {
            double rel = (all[k] - want) / want;
            if (rel < 0) rel = -rel;
            if (rel > worst) worst = rel;
        }
        int ic = int_check(), fc = f16c_check();
        printf("check dot_max_rel_diff=%.2e avx2_int_bmi2=%d f16c=%d\n", worst, ic, fc);
        ok = worst < 1e-5 && ic && fc;
    } else {
        printf("avx2 skipped (not advertised)\n");
    }
    printf("RESULT %s\n", ok ? "ok" : "fail");
    return ok ? 0 : 1;
}
