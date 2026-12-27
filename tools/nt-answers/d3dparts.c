// SPDX-License-Identifier: MIT
// 问真 Windows：D3D_BLOB_PART 各项返回裸数据还是容器，D3DCOMPILER_STRIP_FLAGS 各位删掉哪些段。
// gcc -O2 -static d3dparts.c -o d3dparts.exe -ld3dcompiler_47 -ldxguid -luuid
// 带一个文件名时改用 d3drefl 真答案的字节码。无参数时现编，命令如下。
// d3dparts.exe > parts.tsv（和 dxbc-test.h 放一起编；不打印调试内容和路径）
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d3d11shader.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include "dxbc-test.h"

DEFINE_GUID(IID_Refl47, 0x8d536ca1, 0x0cca, 0x4956, 0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84);
static const struct { const char *name, *profile, *code; UINT flags; } cases[] = {
    {"plain", "ps_5_0", "cbuffer C{float4 a;};float4 main(float4 p:P):SV_Target{return a*p;}", 0},
    {"debug", "ps_5_0", "cbuffer C{float4 a;};float4 main(float4 p:P):SV_Target{return a*p;}", D3DCOMPILE_DEBUG},
    {"low", "ps_4_0_level_9_3", "float4 main():SV_Target{return 1;}", 0},
    {"min", "ps_5_0", "min16float4 main(min16float4 p:P):SV_Target{return p*p+1;}", D3DCOMPILE_DEBUG},
    {"gs", "gs_5_0", "struct V{float4 p:SV_Position;};[maxvertexcount(1)]void main(point V v[1],inout PointStream<V>o){o.Append(v[0]);}", 0},
    {"ds", "ds_5_0", "struct P{float4 p:P;};struct T{float e[3]:SV_TessFactor;float i:SV_InsideTessFactor;};"
        "[domain(\"tri\")]float4 main(T t,float3 d:SV_DomainLocation,const OutputPatch<P,3>p):SV_Position{return p[0].p*d.x+p[1].p*d.y+p[2].p*d.z;}", 0},
    {"iface", "ps_5_0", "interface I{float4 g(float x);};class A:I{float4 k;float4 g(float x){return k*x;}};"
        "class B:I{float j;float4 g(float x){return j+x;}};I i[2];I u;cbuffer Z{A aa;B bb;};"
        "float4 main(float x:X):SV_Target{return i[0].g(x)+i[1].g(x)+u.g(x);}", 0},
    {"base", "ps_5_0", "interface I{float4 g(float x);};class A:I{float4 k;float4 g(float x){return k*x;}};"
        "class B:A{float j;};I i;cbuffer Z{A aa;B bb;};float4 main(float x:X):SV_Target{return i.g(x);}", 0},
    {"vsuav", "vs_5_0", "RWBuffer<uint> o;float4 main(float4 p:P):SV_Position{o[0]=1;return p;}", 0},
};

static void describe(const BYTE *p, UINT n)
{
    UINT i;
    printf(" %u", n);
    if (n < 32 || memcmp(p, "DXBC", 4)) {
        printf(" raw");
        if (n == 8 && !memcmp(p, "a\0b\0c\0d", 8)) printf("=PRIV");
        return;
    }
    if (word(p+28) > (n-32)/4) return;
    for (i = 0; i < word(p+28); i++) {
        UINT off = word(p+32+4*i);
        if (off > n-8) return;
        printf(" %.4s=%u", (const char *)p+off, word(p+off+4));
    }
}

static void answer(HRESULT hr, ID3DBlob *b)
{
    printf("\t%08lx", hr);
    if (b) {
        describe(ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b));
        ID3D10Blob_Release(b);
    }
    putchar('\n');
}

static void parts(const char *name, const BYTE *p, UINT n)
{
    static const UINT masks[] = {0, 1, 2, 4, 8, 16, 3, 9, 10, 11, 31};
    ID3DBlob *b;
    UINT i;
    HRESULT hr;
    printf("%s/src\t", name);
    describe(p, n);
    putchar('\n');
    for (i = 0; i <= 12; i++) {
        b = NULL;
        hr = D3DGetBlobPart(p, n, (D3D_BLOB_PART)i, 0, &b);
        printf("%s/get%u", name, i);
        answer(hr, b);
    }
    for (i = 0; i < ARRAYSIZE(masks); i++) {
        b = NULL;
        hr = D3DStripShader(p, n, masks[i], &b);
        printf("%s/strip%u", name, masks[i]);
        answer(hr, b);
    }
}

// 按 vkd3d dxbc.c 的段表加 PRIV。拿同一份带调试信息的程序做有、无私有数据的对照。
static int with_private(const BYTE *p, UINT n)
{
    UINT i, count = word(p+28);
    BYTE *q = malloc(n+20);
    if (!q) return 0;
    memcpy(q, p, 32);
    put(q+24, n+20);
    put(q+28, count+1);
    for (i = 0; i < count; i++) put(q+32+4*i, word(p+32+4*i)+4);
    put(q+32+4*count, n+4);
    memcpy(q+36+4*count, p+32+4*count, n-32-4*count);
    memcpy(q+n+4, "PRIV", 4);
    put(q+n+8, 8);
    memcpy(q+n+12, "a\0b\0c\0d", 8);
    seal(q, n+20);
    parts("private", q, n+20);
    free(q);
    return 1;
}

// d3drefl 里没有非零 bit、第二个接口变量和基类。连同最低级别的边界一起问。
static void extra(const char *name, const BYTE *p, UINT n)
{
    ID3D11ShaderReflection *r = NULL;
    D3D11_SHADER_DESC d;
    D3D_FEATURE_LEVEL level = 0;
    HRESULT hr = D3DReflect(p, n, &IID_Refl47, (void **)&r);
    UINT i, j;
    printf("%s/refl\t%08lx", name, hr);
    if (FAILED(hr)) { putchar('\n'); return; }
    hr = r->lpVtbl->GetMinFeatureLevel(r, &level);
    printf(" level=%08lx,%x needs=%llx bit=%u slots=%u\n", hr, level, (unsigned long long)r->lpVtbl->GetRequiresFlags(r),
           r->lpVtbl->GetBitwiseInstructionCount(r), r->lpVtbl->GetNumInterfaceSlots(r));
    r->lpVtbl->GetDesc(r, &d);
    for (i = 0; i < d.ConstantBuffers; i++) {
        ID3D11ShaderReflectionConstantBuffer *c = r->lpVtbl->GetConstantBufferByIndex(r, i);
        D3D11_SHADER_BUFFER_DESC b;
        c->lpVtbl->GetDesc(c, &b);
        for (j = 0; j < b.Variables; j++) {
            ID3D11ShaderReflectionVariable *v = c->lpVtbl->GetVariableByIndex(c, j);
            ID3D11ShaderReflectionType *t = v->lpVtbl->GetType(v), *base = t->lpVtbl->GetBaseClass(t);
            D3D11_SHADER_VARIABLE_DESC q;
            v->lpVtbl->GetDesc(v, &q);
            printf("%s/%s\tat=%u size=%u slots=%u,%u,%u if=%u self=%08lx", name, q.Name, q.StartOffset, q.Size,
                   v->lpVtbl->GetInterfaceSlot(v, 0), v->lpVtbl->GetInterfaceSlot(v, 1), v->lpVtbl->GetInterfaceSlot(v, 2),
                   t->lpVtbl->GetNumInterfaces(t), t->lpVtbl->IsOfType(t, t));
            if (base) printf(" base=%08lx", t->lpVtbl->IsOfType(t, base));
            if (t->lpVtbl->GetNumInterfaces(t)) {
                ID3D11ShaderReflectionType *it = t->lpVtbl->GetInterfaceByIndex(t, 0);
                if (it) printf(" impl=%08lx of=%08lx", t->lpVtbl->ImplementsInterface(t, it), t->lpVtbl->IsOfType(t, it));
            }
            putchar('\n');
        }
    }
    r->lpVtbl->Release(r);
}

static int run(const char *name, BYTE *code, UINT size)
{
    /* vkd3d 的 parse_dxbc 分配前没验段数。文件回放只交给它有完整段表的输入。 */
    if (size < 32 || word(code+28) > (size-32)/4) return 0;
    parts(name, code, size);
    extra(name, code, size);
    return 1;
}

int main(int argc, char **argv)
{
    UINT i, j;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1) {
        if (!replay(argv[1], run)) return 2;
        puts("END");
        return 0;
    }
    for (i = 0; i < ARRAYSIZE(cases); i++) {
        ID3DBlob *b = NULL;
        const char *name = cases[i].name;
        BYTE *p;
        UINT n;
        HRESULT hr = D3DCompile(cases[i].code, strlen(cases[i].code), NULL, NULL, NULL, "main", cases[i].profile,
                cases[i].flags, 0, &b, NULL);
        printf("%s/compile\t%08lx\n", name, hr);
        if (FAILED(hr)) continue;
        p = ID3D10Blob_GetBufferPointer(b);
        n = ID3D10Blob_GetBufferSize(b);
        if (n < 32 || n > UINT32_MAX-20 || word(p+28) > (n-32)/4) return 2;
        run(name, p, n);
        if (!strcmp(name, "debug") && !with_private(p, n)) return 2;
        for (j = 0; j < word(p+28); j++) {
            UINT off = word(p+32+4*j), len, k;
            if (off > n-8 || (len = word(p+off+4)) > n-off-8) return 2;
            if (!memcmp(p+off, "Aon9", 4) && len >= 16) {
                UINT pos = word(p+off+8+12);
                if (pos <= len-4) printf("%s/legacy\t%08x\n", name, word(p+off+8+pos));
            }
            if (!strcmp(name, "plain") && !memcmp(p+off, "STAT", 4) && len >= 23*4) {
                put(p+off+8+22*4, 17);
                seal(p, n);
                extra("stat22", p, n);
            }
            if ((!strcmp(name, "base") || !strcmp(name, "iface")) && !memcmp(p+off, "RDEF", 4)) {
                printf("%s/rdef\t", name);
                for (k = 0; k < len; k++) printf("%02x", p[off+8+k]);
                putchar('\n');
            }
        }
        ID3D10Blob_Release(b);
    }
    puts("END");
    return 0;
}
