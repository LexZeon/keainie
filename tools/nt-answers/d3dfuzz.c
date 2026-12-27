// SPDX-License-Identifier: MIT
// 只在底座上跑。编法同 d3drefl.c，参数是真答案解压后的文件名。
// 依据 VirtualAlloc、VirtualProtect，头尾各留一页 PAGE_NOACCESS，每份输入贴前、贴后各问一次。
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d3d11shader.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include "dxbc-test.h"

DEFINE_GUID(IID_Refl47, 0x8d536ca1, 0x0cca, 0x4956, 0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84);
static UINT calls, accepted, cuts, changes, inner, cycles, total;
static volatile size_t touched;

static void touch(const char *s) { if (s) touched += strlen(s); }

static void inspect_type(ID3D11ShaderReflectionType *t, UINT depth)
{
    D3D11_SHADER_TYPE_DESC d;
    UINT i;
    if (!t || FAILED(t->lpVtbl->GetDesc(t, &d))) return;
    touch(d.Name);
    if (depth == 3) return;
    for (i = 0; i < d.Members && i < 8; i++) {
        touch(t->lpVtbl->GetMemberTypeName(t, i));
        inspect_type(t->lpVtbl->GetMemberTypeByIndex(t, i), depth+1);
    }
    for (i = 0; i < t->lpVtbl->GetNumInterfaces(t) && i < 8; i++)
        inspect_type(t->lpVtbl->GetInterfaceByIndex(t, i), depth+1);
    inspect_type(t->lpVtbl->GetSubType(t), depth+1);
    inspect_type(t->lpVtbl->GetBaseClass(t), depth+1);
}

static int ask(BYTE *at, const BYTE *code, UINT size)
{
    ID3D11ShaderReflection *r = NULL;
    D3D11_SHADER_DESC d;
    D3D11_SIGNATURE_PARAMETER_DESC p;
    D3D11_SHADER_INPUT_BIND_DESC b;
    UINT i, j;
    if (size) memcpy(at, code, size);
    calls++;
    if (FAILED(D3DReflect(at, size, &IID_Refl47, (void **)&r))) return 0;
    accepted++;
    r->lpVtbl->GetDesc(r, &d);
    touch(d.Creator);
    for (i = 0; i < d.InputParameters; i++)
        if (SUCCEEDED(r->lpVtbl->GetInputParameterDesc(r, i, &p))) touch(p.SemanticName);
    for (i = 0; i < d.OutputParameters; i++)
        if (SUCCEEDED(r->lpVtbl->GetOutputParameterDesc(r, i, &p))) touch(p.SemanticName);
    for (i = 0; i < d.PatchConstantParameters; i++)
        if (SUCCEEDED(r->lpVtbl->GetPatchConstantParameterDesc(r, i, &p))) touch(p.SemanticName);
    for (i = 0; i < d.BoundResources; i++)
        if (SUCCEEDED(r->lpVtbl->GetResourceBindingDesc(r, i, &b))) touch(b.Name);
    for (i = 0; i < d.ConstantBuffers; i++) {
        ID3D11ShaderReflectionConstantBuffer *cb = r->lpVtbl->GetConstantBufferByIndex(r, i);
        D3D11_SHADER_BUFFER_DESC c;
        if (FAILED(cb->lpVtbl->GetDesc(cb, &c))) continue;
        touch(c.Name);
        for (j = 0; j < c.Variables; j++) {
            ID3D11ShaderReflectionVariable *v = cb->lpVtbl->GetVariableByIndex(cb, j);
            D3D11_SHADER_VARIABLE_DESC q;
            if (FAILED(v->lpVtbl->GetDesc(v, &q))) continue;
            touch(q.Name);
            if (q.DefaultValue && q.Size) touched += ((BYTE *)q.DefaultValue)[q.Size-1];
            v->lpVtbl->GetInterfaceSlot(v, 0);
            inspect_type(v->lpVtbl->GetType(v), 0);
        }
    }
    r->lpVtbl->Release(r);
    return 1;
}

static int both(BYTE *lo, BYTE *hi, BYTE *code, UINT size)
{
    int left = ask(lo, code, size);
    int right = ask(hi-size, code, size);
    if (left != right) { puts("前后结果不一致"); exit(3); }
    return left;
}

// d3drefl 和 d3dparts：第 4 格是子类型，第 5 格是基类。分别指回自身，检查循环引用的失败清理。
static int cycle(BYTE *lo, BYTE *hi, BYTE *buf, UINT size, UINT off, UINT len)
{
    BYTE *r = buf+off;
    UINT cb, var, type;
    if (len < 60 || (word(r+16) & 0xffff) < 0x500 || !word(r)) return 1;
    cb = word(r+4);
    if (cb > len-24 || !word(r+cb+4)) return 1;
    var = word(r+cb+8);
    if (var > len-40) return 1;
    type = word(r+var+16);
    if (!type || type > len-36) return 1;
    for (UINT field=16; field<=20; field+=4) {
        UINT old=word(r+type+field);
        put(r+type+field, type);
        seal(buf, size);
        cycles++;
        if (both(lo, hi, buf, size)) return 0;
        put(r+type+field, old);
    }
    return 1;
}

static int exercise(const BYTE *src, UINT size)
{
    SYSTEM_INFO info;
    DWORD old;
    BYTE *pages, *lo, *hi, *buf;
    UINT i, j, page, span, count;
    GetSystemInfo(&info);
    page = info.dwPageSize;
    span = (size + page-1) / page * page;
    pages = VirtualAlloc(NULL, span + page*2, MEM_RESERVE | MEM_COMMIT, PAGE_NOACCESS);
    if (!pages || !VirtualProtect(pages+page, span, PAGE_READWRITE, &old)) return 0;
    lo = pages+page; hi = lo+span;
    buf = malloc(size);
    if (!buf) return 0;
    memcpy(buf, src, size);
    seal(buf, size);
    if (memcmp(buf, src, size) || !both(lo, hi, buf, size)) return 0;
    for (i = 0; i < size; i++) {
        memcpy(buf, src, size);
        if (i >= 28) put(buf+24, i);
        seal(buf, i);
        both(lo, hi, buf, i);
        cuts++;

        memcpy(buf, src, size);
        buf[i] ^= 0xff;
        // 校验码自身改坏时也先送一遍，否则重算后等于原样。
        if (i >= 4 && i < 20 && both(lo, hi, buf, size)) return 0;
        seal(buf, size);
        both(lo, hi, buf, size);
        changes++;
    }

    // 只截总长往往在段表就退了。逐段截短，同时修段数、段长和总长，让每个解析器也贴着保护页读。
    count = word(src+28);
    if (count > (size-32)/4) return 0;
    for (i = 0; i < count; i++) {
        UINT off = word(src+32+4*i), len;
        if (off > size-8 || off < 36+4*i) return 0;
        len = word(src+off+4);
        if (len > size-off-8) return 0;
        if (!memcmp(src+off, "RDEF", 4)) {
            memcpy(buf, src, size);
            if (!cycle(lo, hi, buf, size, off+8, len)) return 0;
        }
        for (j = 0; j < len; j++) {
            UINT n = off+8+j;
            memcpy(buf, src, n);
            put(buf+24, n);
            put(buf+28, i+1);
            put(buf+off+4, j);
            seal(buf, n);
            both(lo, hi, buf, n);
            inner++;
        }
    }
    free(buf);
    return VirtualFree(pages, 0, MEM_RELEASE);
}

static int run(const char *name, BYTE *code, UINT size)
{
    printf("%s %u ", name, size);
    if (!exercise(code, size)) { printf("失败 %lu\n", GetLastError()); return 0; }
    total++;
    puts("通过");
    return 1;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc != 2 || !replay(argv[1], run)) return 2;
    printf("原样=%u 截断=%u 改坏=%u 段内截断=%u 自环=%u 调用=%u 反射成功=%u\n", total, cuts, changes, inner, cycles, calls, accepted);
    return 0;
}
