/* 32 位栈对齐探针（MIT，B51）。
 *
 * Windows 32 位的调用约定只保证栈 4 字节对齐，MSVC 编的老游戏调用系统 DLL 时，栈可能偏 0、4、8、12 字节。
 * Keainie Wine 的 32 位部分用 SSE 做浮点（ADR 0023）：如果哪个函数默认栈是 16 字节对齐、用 movaps 这类指令访问栈，
 * 在这种情况下就会崩。这个探针按 -mpreferred-stack-boundary=2 编译（和 MSVC 一样不保证对齐），
 * 用一小段汇编把栈故意摆成四种偏移，再去调用 msvcrt、ucrtbase、d3dx9 的函数，加上参数 d3d9 时还调用 IDirect3DDevice9 的方法。
 * 全部通过打印 RESULT ok；哪种偏移崩了，最后一行进度会说明是哪个调用。 */
#define COBJMACROS
#include <windows.h>
#include <d3d9.h>
#include <d3dx9.h>
#include <stdio.h>
#include <string.h>

typedef unsigned (*test_fn)(void *);

/* 把 %esp 摆成「调用时 esp mod 16 == (12 - off) mod 16」再调用 fn(arg)。off 取 0、4、8、12，四种偏移都覆盖。 */
__attribute__((noinline)) static unsigned call_with_offset(test_fn fn, void *arg, unsigned off)
{
    unsigned r;
    __asm__ volatile("mov %%esp, %%esi\n\t"
                     "and $-16, %%esp\n\t"
                     "sub %[off], %%esp\n\t"
                     "sub $4, %%esp\n\t"
                     "mov %[arg], (%%esp)\n\t"
                     "call *%[fn]\n\t"
                     "mov %%esi, %%esp\n\t"
                     : "=a"(r)
                     : [fn] "r"(fn), [arg] "r"(arg), [off] "r"(off)
                     : "esi", "ecx", "edx", "memory", "cc");
    return r;
}

struct crt {
    const char *name;
    double(__cdecl *sin_)(double);
    double(__cdecl *pow_)(double, double);
    double(__cdecl *atan2_)(double, double);
    double(__cdecl *exp_)(double);
    double(__cdecl *floor_)(double);
    void(__cdecl *qsort_)(void *, size_t, size_t, int(__cdecl *)(const void *, const void *));
    int(__cdecl *sprintf_)(char *, const char *, ...);
    double(__cdecl *atof_)(const char *);
    void *(__cdecl *memcpy_)(void *, const void *, size_t);
};

static int __cdecl cmp_double(const void *a, const void *b)
{
    double x = *(const double *)a, y = *(const double *)b;
    return x < y ? -1 : x > y;
}

static unsigned test_crt(void *p)
{
    struct crt *c = p;
    double v[64];
    char buf[128];
    static char big_src[4096], big_dst[4096];
    unsigned ok = 1;
    for (int i = 0; i < 64; i++) v[i] = c->sin_(i * 0.37) * 100.0;
    c->qsort_(v, 64, sizeof(double), cmp_double);
    for (int i = 1; i < 64; i++) ok &= v[i - 1] <= v[i];
    ok &= c->pow_(2.0, 10.0) == 1024.0;
    ok &= c->atan2_(1.0, 1.0) > 0.785 && c->atan2_(1.0, 1.0) < 0.786;
    ok &= c->exp_(0.0) == 1.0 && c->floor_(-1.5) == -2.0;
    if (c->sprintf_) {
        c->sprintf_(buf, "%.3f %e %g", 3.14159, 12345.678, 0.5);
        ok &= strcmp(buf, "3.142 1.234568e+004 0.5") == 0 || strcmp(buf, "3.142 1.234568e+04 0.5") == 0;
    }
    ok &= c->atof_("2.5e3") == 2500.0;
    if (c->memcpy_) {
        for (int i = 0; i < 4096; i++) big_src[i] = (char)i;
        c->memcpy_(big_dst + 3, big_src + 1, 4000);
        ok &= memcmp(big_dst + 3, big_src + 1, 4000) == 0;
    }
    return ok;
}

struct dx {
    D3DXMATRIX *(WINAPI *mul)(D3DXMATRIX *, const D3DXMATRIX *, const D3DXMATRIX *);
    D3DXMATRIX *(WINAPI *inv)(D3DXMATRIX *, FLOAT *, const D3DXMATRIX *);
    D3DXMATRIX *(WINAPI *persp)(D3DXMATRIX *, FLOAT, FLOAT, FLOAT, FLOAT);
    D3DXMATRIX *(WINAPI *rot)(D3DXMATRIX *, FLOAT, FLOAT, FLOAT);
    D3DXVECTOR3 *(WINAPI *xform)(D3DXVECTOR3 *, const D3DXVECTOR3 *, const D3DXMATRIX *);
    D3DXVECTOR3 *(WINAPI *norm)(D3DXVECTOR3 *, const D3DXVECTOR3 *);
    D3DXQUATERNION *(WINAPI *slerp)(D3DXQUATERNION *, const D3DXQUATERNION *, const D3DXQUATERNION *, FLOAT);
};

static unsigned test_d3dx(void *p)
{
    struct dx *d = p;
    D3DXMATRIX a, b, c, i;
    D3DXVECTOR3 v = {1, 2, 3}, w, n;
    D3DXQUATERNION q0 = {0, 0, 0, 1}, q1 = {0, 0.7071068f, 0, 0.7071068f}, q;
    FLOAT det;
    unsigned ok = 1;
    d->rot(&a, 0.3f, 0.5f, 0.7f);
    d->persp(&b, 1.0f, 16.0f / 9.0f, 0.1f, 100.0f);
    d->mul(&c, &a, &b);
    ok &= d->inv(&i, &det, &a) != NULL;
    d->mul(&c, &a, &i); /* a × a⁻¹ ≈ 单位矩阵 */
    for (int r = 0; r < 4; r++)
        for (int k = 0; k < 4; k++) {
            float e = c.m[r][k] - (r == k ? 1.0f : 0.0f);
            ok &= e > -1e-4f && e < 1e-4f;
        }
    d->xform(&w, &v, &a);
    d->norm(&n, &w);
    float len = n.x * n.x + n.y * n.y + n.z * n.z;
    ok &= len > 0.999f && len < 1.001f;
    d->slerp(&q, &q0, &q1, 0.5f);
    ok &= q.w > 0.92f && q.w < 0.93f;
    return ok;
}

struct d9 {
    IDirect3DDevice9 *dev;
};

static unsigned test_d3d9(void *p)
{
    IDirect3DDevice9 *dev = ((struct d9 *)p)->dev;
    D3DMATRIX m = {{{1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1}}};
    struct { float x, y, z, rhw; DWORD c; } tri[3] = {
        {10, 10, 0.5f, 1, 0xffff0000}, {200, 10, 0.5f, 1, 0xff00ff00}, {10, 200, 0.5f, 1, 0xff0000ff}};
    unsigned ok = 1;
    ok &= SUCCEEDED(IDirect3DDevice9_SetTransform(dev, D3DTS_WORLD, &m));
    ok &= SUCCEEDED(IDirect3DDevice9_SetRenderState(dev, D3DRS_LIGHTING, FALSE));
    ok &= SUCCEEDED(IDirect3DDevice9_Clear(dev, 0, NULL, D3DCLEAR_TARGET, 0xff202020, 1.0f, 0));
    ok &= SUCCEEDED(IDirect3DDevice9_BeginScene(dev));
    ok &= SUCCEEDED(IDirect3DDevice9_SetFVF(dev, D3DFVF_XYZRHW | D3DFVF_DIFFUSE));
    ok &= SUCCEEDED(IDirect3DDevice9_DrawPrimitiveUP(dev, D3DPT_TRIANGLELIST, 1, tri, sizeof(tri[0])));
    ok &= SUCCEEDED(IDirect3DDevice9_EndScene(dev));
    ok &= SUCCEEDED(IDirect3DDevice9_Present(dev, NULL, NULL, NULL, NULL));
    return ok;
}

static int run(const char *what, test_fn fn, void *arg)
{
    int ok = 1;
    for (unsigned off = 0; off < 16; off += 4) {
        printf("  %s 栈偏移 %u…\n", what, off);
        fflush(stdout);
        unsigned r = call_with_offset(fn, arg, off);
        if (!r) printf("  %s 栈偏移 %u：结果不对\n", what, off);
        ok &= r != 0;
    }
    printf("%s %s\n", ok ? "ok  " : "bad ", what);
    return ok;
}

#define GET(m, n) ((void *)GetProcAddress(m, n))

static int crt_from(const char *dll, struct crt *c)
{
    HMODULE m = LoadLibraryA(dll);
    if (!m) return 0;
    c->name = dll;
    c->sin_ = GET(m, "sin");
    c->pow_ = GET(m, "pow");
    c->atan2_ = GET(m, "atan2");
    c->exp_ = GET(m, "exp");
    c->floor_ = GET(m, "floor");
    c->qsort_ = GET(m, "qsort");
    c->sprintf_ = GET(m, "sprintf");
    c->atof_ = GET(m, "atof");
    c->memcpy_ = GET(m, "memcpy");
    /* ucrtbase 不导出 sprintf（新版 CRT 的头文件里是内联的），memcpy 在 vcruntime140 里：缺的就跳过 */
    if (!c->sprintf_) printf("     %s 没有导出 sprintf，跳过\n", dll);
    if (!c->memcpy_) printf("     %s 没有导出 memcpy，跳过\n", dll);
    return c->sin_ && c->pow_ && c->atan2_ && c->exp_ && c->floor_ && c->qsort_ && c->atof_;
}

int main(int argc, char **argv)
{
    int ok = 1;
    struct crt c;
    const char *crts[] = {"msvcrt.dll", "ucrtbase.dll", "msvcr100.dll"};
    for (unsigned k = 0; k < sizeof(crts) / sizeof(crts[0]); k++) {
        if (!crt_from(crts[k], &c)) {
            printf("bad  加载 %s\n", crts[k]);
            ok = 0;
            continue;
        }
        ok &= run(crts[k], test_crt, &c);
    }

    HMODULE x = LoadLibraryA("d3dx9_43.dll");
    struct dx d = {0};
    if (x) {
        d.mul = GET(x, "D3DXMatrixMultiply");
        d.inv = GET(x, "D3DXMatrixInverse");
        d.persp = GET(x, "D3DXMatrixPerspectiveFovLH");
        d.rot = GET(x, "D3DXMatrixRotationYawPitchRoll");
        d.xform = GET(x, "D3DXVec3TransformCoord");
        d.norm = GET(x, "D3DXVec3Normalize");
        d.slerp = GET(x, "D3DXQuaternionSlerp");
    }
    if (d.mul && d.inv && d.persp && d.rot && d.xform && d.norm && d.slerp)
        ok &= run("d3dx9_43", test_d3dx, &d);
    else {
        printf("bad  加载 d3dx9_43\n");
        ok = 0;
    }

    if (argc > 1 && !strcmp(argv[1], "d3d9")) {
        HWND w = CreateWindowA("STATIC", "keainie stack probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 320, 240, NULL,
                               NULL, NULL, NULL);
        IDirect3D9 *d3d = Direct3DCreate9(D3D_SDK_VERSION);
        D3DPRESENT_PARAMETERS pp = {0};
        pp.Windowed = TRUE;
        pp.SwapEffect = D3DSWAPEFFECT_DISCARD;
        pp.hDeviceWindow = w;
        struct d9 s = {0};
        if (d3d && SUCCEEDED(IDirect3D9_CreateDevice(d3d, D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, w,
                                                     D3DCREATE_SOFTWARE_VERTEXPROCESSING, &pp, &s.dev)))
            ok &= run("IDirect3DDevice9", test_d3d9, &s);
        else {
            printf("bad  建 D3D9 设备\n");
            ok = 0;
        }
        if (s.dev) IDirect3DDevice9_Release(s.dev);
        if (d3d) IDirect3D9_Release(d3d);
    }
    printf("RESULT %s\n", ok ? "ok" : "bad");
    return ok ? 0 : 1;
}
