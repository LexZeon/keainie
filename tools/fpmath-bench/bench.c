/* fpmath-bench：老游戏常调用的 Wine 浮点函数的吞吐量基准（MIT）。
 *
 * 用来比较 Wine 的 32 位 DLL 用 x87 还是 SSE 编译：Rosetta 下 x87 慢很多（docs/research/x87-rosetta.md）。
 * 函数都用 GetProcAddress 取，保证调用的是 Wine 的 d3dx9_43.dll、msvcrt.dll，而不是编译器内联的版本。
 * 本程序自己用 SSE 编译（build.sh），测的是被调用的 DLL。
 *
 * 每项跑若干秒（默认 2 秒），输出每秒完成多少次：
 *   d3dx_matmul_per_s     D3DXMatrixMultiply（4x4 矩阵相乘）
 *   d3dx_rotation_per_s   D3DXMatrixRotationYawPitchRoll
 *   d3dx_vec3xform_per_s  D3DXVec3TransformCoordArray，每次 64 个点，按点计
 *   d3dx_inverse_per_s    D3DXMatrixInverse
 *   crt_sin_per_s、crt_pow_per_s、crt_atan2_per_s、crt_exp_per_s   msvcrt 的数学函数
 * 用法：fpmath-bench.exe [秒数]
 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { float m[16]; } MAT;
typedef struct { float x, y, z; } VEC3;
typedef struct { float x, y, z, w; } VEC4;

typedef MAT *(WINAPI *matmul_fn)(MAT *, const MAT *, const MAT *);
typedef MAT *(WINAPI *rot_fn)(MAT *, float, float, float);
typedef VEC3 *(WINAPI *xform_fn)(VEC3 *, UINT, const VEC3 *, UINT, const MAT *, UINT);
typedef MAT *(WINAPI *inv_fn)(MAT *, float *, const MAT *);
typedef double(__cdecl *d1_fn)(double);
typedef double(__cdecl *d2_fn)(double, double);

static volatile double sink;
static LARGE_INTEGER freq;

static double now(void)
{
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart / (double)freq.QuadPart;
}

#define RUN(name, per_iter, body)                                                    \
    do {                                                                             \
        double t0 = now(), t;                                                        \
        long long n = 0;                                                             \
        do {                                                                         \
            for (int k = 0; k < 256; k++) { body; }                                  \
            n += 256;                                                                \
        } while ((t = now()) - t0 < seconds);                                        \
        printf("%s=%.0f\n", name, (double)n * (per_iter) / (t - t0));                \
        fflush(stdout);                                                              \
    } while (0)

int main(int argc, char **argv)
{
    double seconds = argc > 1 ? atof(argv[1]) : 2.0;
    QueryPerformanceFrequency(&freq);

    HMODULE d3dx = LoadLibraryA("d3dx9_43.dll");
    HMODULE crt = LoadLibraryA("msvcrt.dll");
    if (!d3dx || !crt) {
        printf("RESULT fail: LoadLibrary d3dx9_43=%p msvcrt=%p\n", (void *)d3dx, (void *)crt);
        return 1;
    }
    matmul_fn matmul = (matmul_fn)(void *)GetProcAddress(d3dx, "D3DXMatrixMultiply");
    rot_fn rot = (rot_fn)(void *)GetProcAddress(d3dx, "D3DXMatrixRotationYawPitchRoll");
    xform_fn xform = (xform_fn)(void *)GetProcAddress(d3dx, "D3DXVec3TransformCoordArray");
    inv_fn inv = (inv_fn)(void *)GetProcAddress(d3dx, "D3DXMatrixInverse");
    d1_fn c_sin = (d1_fn)(void *)GetProcAddress(crt, "sin");
    d1_fn c_exp = (d1_fn)(void *)GetProcAddress(crt, "exp");
    d2_fn c_pow = (d2_fn)(void *)GetProcAddress(crt, "pow");
    d2_fn c_atan2 = (d2_fn)(void *)GetProcAddress(crt, "atan2");
    if (!matmul || !rot || !xform || !inv || !c_sin || !c_exp || !c_pow || !c_atan2) {
        printf("RESULT fail: GetProcAddress\n");
        return 1;
    }
    printf("arch=%s seconds=%.1f\n", sizeof(void *) == 8 ? "x86_64" : "i386", seconds);

    MAT a, b, out;
    VEC3 pts[64], res[64];
    for (int i = 0; i < 16; i++) {
        a.m[i] = 0.5f + 0.01f * i;
        b.m[i] = (i % 5 == 0) ? 1.0f : 0.001f * i;
    }
    for (int i = 0; i < 64; i++) pts[i] = (VEC3){ 0.1f * i, 1.0f - 0.01f * i, 0.5f };

    /* 结果核对：两种编译方式算出的值应当一致（容许最后几位的差别）。 */
    rot(&out, 0.3f, 0.2f, 0.1f);
    matmul(&out, &out, &b);
    float det = 0;
    MAT inverse;
    inv(&inverse, &det, &out);
    xform(res, sizeof(VEC3), pts, sizeof(VEC3), &out, 64);
    printf("check matmul00=%.6f det=%.6f xform63=(%.5f,%.5f,%.5f) sin1=%.12f pow=%.12f atan2=%.12f exp=%.12f\n",
           out.m[0], det, res[63].x, res[63].y, res[63].z, c_sin(1.0), c_pow(1.7, 3.3), c_atan2(0.4, -0.7),
           c_exp(2.5));

    float ang = 0;
    double x = 0.001;
    RUN("d3dx_matmul_per_s", 1, matmul(&out, &a, &b); a.m[3] += 1e-7f);
    RUN("d3dx_rotation_per_s", 1, rot(&out, ang, ang * 0.5f, ang * 0.25f); ang += 0.001f);
    RUN("d3dx_vec3xform_per_s", 64, xform(res, sizeof(VEC3), pts, sizeof(VEC3), &a, 64));
    RUN("d3dx_inverse_per_s", 1, inv(&out, &det, &a); a.m[5] += 1e-7f);
    RUN("crt_sin_per_s", 1, sink += c_sin(x); x += 0.001);
    RUN("crt_pow_per_s", 1, sink += c_pow(1.0001 + x * 1e-6, x); x += 0.001);
    RUN("crt_atan2_per_s", 1, sink += c_atan2(x, 1.5); x += 0.001);
    RUN("crt_exp_per_s", 1, sink += c_exp(x * 1e-3); x += 0.001);
    printf("RESULT ok\n");
    return 0;
}
