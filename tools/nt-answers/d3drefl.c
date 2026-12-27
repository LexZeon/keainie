// SPDX-License-Identifier: MIT
// D3DReflect（ID3D11ShaderReflection）：各种着色器的统计、最低功能级别、需要的功能、绑定、变量、类型。
// 不带参数（问真 Windows）：现编现答，「码」行是编出来的字节码；带一个文件名（我们这边）：从真答案里取字节码再答，
// 这样比的是反射，不是编译器。
// gcc -O2 -static d3drefl.c -o d3drefl.exe -ld3dcompiler_47 -ldxguid -luuid
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d3d11shader.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <ctype.h>
#include <string.h>

DEFINE_GUID(IID_Refl47, 0x8d536ca1, 0x0cca, 0x4956, 0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84);
#define CB "cbuffer C:register(b1){float4 a;float2 b;int3 c;row_major float3x4 m;float4 arr[3];struct S{float x;uint2 y;}s;bool f;float un=2.5;};"
#define TX "Texture2D t:register(t2);SamplerState s0:register(s1);SamplerComparisonState sc:register(s3);"
static const struct { const char *name, *profile, *code; } shaders[] = {
    {"const91", "ps_4_0_level_9_1", "float4 main():SV_Target{return 1;}"},
    {"tex91", "ps_4_0_level_9_1", TX "float4 main(float2 u:TEXCOORD0):SV_Target{return t.Sample(s0,u);}"},
    {"tex93", "ps_4_0_level_9_3", TX "float4 main(float2 u:TEXCOORD0):SV_Target{return t.Sample(s0,u)*t.SampleBias(s0,u,1);}"},
    {"vs91", "vs_4_0_level_9_1", "float4 main(float4 p:POSITION):SV_Position{return p;}"},
    {"const40", "ps_4_0", "float4 main():SV_Target{return 1;}"},
    {"cb40", "ps_4_0", CB "float4 main():SV_Target{return a+b.xyxy+c.xyzx+mul(m,a).xyzx+arr[1]+s.x+s.y.xyxy+f+un;}"},
    {"index40", "ps_4_0", CB "float4 main(uint i:I):SV_Target{return arr[i%3];}"},
    {"tex40", "ps_4_0", TX "float4 main(float4 p:SV_Position,float2 u:U):SV_Target{return t.Sample(s0,u)+t.Load(int3(p.xy,0))+t.SampleCmp(sc,u,.5)+t.SampleGrad(s0,u,u,u)+t.SampleLevel(s0,u,1)+t.SampleBias(s0,u,2);}"},
    {"movc", "ps_4_0", "float4 main(float4 a:A,float4 b:B):SV_Target{return a.x>b.x?a:b;}"},
    {"bits", "ps_4_0", "uint4 main(nointerpolation uint4 a:A):SV_Target{return ((a<<3)&(a.yzwx>>2))|(~a^a.zwxy);}"},
    {"conv", "ps_4_0", "float4 main(nointerpolation int4 a:A,float4 b:B):SV_Target{return (float4)a+(float4)(int4)b+(float4)(uint4)b.wzyx;}"},
    {"flow", "ps_4_0", CB "float4 main(float4 p:P):SV_Target{float4 r=p;[loop]for(int i=0;i<c.x;i++){[branch]if(r.x>a.x)r+=sin(r);else r*=a;if(r.y>9)break;}[branch]if(f)r=0;clip(r.x);return r;}"},
    {"array", "ps_4_0", "float4 main(uint i:I,float4 p:P):SV_Target{float4 x[8];for(int k=0;k<8;k++)x[k]=p*k;x[i%8]=1;return x[(i+1)%8];}"},
    {"cent40", "ps_4_0", "float4 main(centroid float4 p:P,noperspective float2 q:Q):SV_Target{return p+q.xyxy;}"},
    {"prim40", "ps_4_0", "float4 main(uint i:SV_PrimitiveID):SV_Target{return i;}"},
    {"depth40", "ps_4_0", "float4 main(out float d:SV_Depth):SV_Target{d=.5;return 1;}"},
    {"sample41", "ps_4_1", "float4 main(sample float4 p:P):SV_Target{return p;}"},
    {"sindex", "ps_4_1", "float4 main(uint i:SV_SampleIndex):SV_Target{return i;}"},
    {"gather41", "ps_4_1", TX "float4 main(float2 u:U):SV_Target{return t.Gather(s0,u);}"},
    {"lod41", "ps_4_1", TX "float4 main(float2 u:U):SV_Target{return t.CalculateLevelOfDetail(s0,u);}"},
    {"cube41", "ps_4_1", "TextureCubeArray t;SamplerState s;float4 main(float4 u:U):SV_Target{return t.Sample(s,u);}"},
    {"const50", "ps_5_0", "float4 main():SV_Target{return 1;}"},
    {"snap50", "ps_5_0", "float4 main(float4 p:P):SV_Target{return EvaluateAttributeSnapped(p,int2(1,2));}"},
    {"double", "ps_5_0", "float4 main(nointerpolation uint4 p:P):SV_Target{double d=asdouble(p.x,p.y);d=d*d+d;return (float)d;}"},
    {"double111", "ps_5_0", "float4 main(nointerpolation uint4 p:P):SV_Target{double d=asdouble(p.x,p.y);d=fma(d,d,d)/d;return (float)d;}"},
    {"early", "ps_5_0", "[earlydepthstencil]float4 main():SV_Target{return 1;}"},
    {"uavps", "ps_5_0", "RWTexture2D<float4>o:register(u1);RWStructuredBuffer<uint>q:register(u3);float4 main(float4 p:SV_Position):SV_Target{o[(uint2)p.xy]=1;InterlockedAdd(q[0],1);return 1;}"},
    {"bits50", "ps_5_0", "uint4 main(nointerpolation uint4 a:A):SV_Target{return countbits(a)+reversebits(a)+firstbithigh(a)+firstbitlow(a);}"},
    {"half50", "ps_5_0", "float4 main(nointerpolation uint4 a:A,float4 b:B):SV_Target{return f16tof32(a)+f32tof16(b);}"},
    {"minprec", "ps_5_0", "min16float4 main(min16float4 p:P):SV_Target{return p*p+1;}"},
    {"min10", "ps_4_0_level_9_1", "min10float4 main(min10float4 p:P):SV_Target{return p*p;}"},
    {"gathercmp", "ps_5_0", TX "float4 main(float2 u:U):SV_Target{return t.GatherCmp(sc,u,.5)+t.GatherGreen(s0,u,int2(1,1));}"},
    {"iface", "ps_5_0", "interface I{float4 g(float x);};class A:I{float4 k;float4 g(float x){return k*x;}};class B:I{float j;float4 g(float x){return j+x;}};I i[2];cbuffer Z{A aa;B bb;};float4 main(float x:X):SV_Target{return i[0].g(x)+i[1].g(x);}"},
    {"vs40", "vs_4_0", CB "struct O{float4 p:SV_Position;float2 u:U;nointerpolation uint i:I;float c:SV_ClipDistance0;};O main(float4 p:POSITION,uint v:SV_VertexID,uint n:SV_InstanceID){O o;o.p=p+a;o.u=p.xy;o.i=v+n;o.c=p.x;return o;}"},
    {"gs40", "gs_4_0", "struct V{float4 p:SV_Position;};[maxvertexcount(6)]void main(triangle V v[3],inout TriangleStream<V>o){for(int i=0;i<3;i++)o.Append(v[i]);o.RestartStrip();o.Append(v[0]);}"},
    {"gsadj", "gs_4_0", "struct V{float4 p:SV_Position;};[maxvertexcount(2)]void main(lineadj V v[4],inout LineStream<V>o){o.Append(v[1]);o.Append(v[2]);}"},
    {"gs50", "gs_5_0", "struct V{float4 p:SV_Position;};[instance(4)][maxvertexcount(1)]void main(point V v[1],inout PointStream<V>o,uint i:SV_GSInstanceID){v[0].p.x+=i;o.Append(v[0]);}"},
    {"gsstream", "gs_5_0", "struct V{float4 p:SV_Position;};struct W{float4 q:Q;};[maxvertexcount(2)]void main(point V v[1],inout PointStream<V>o,inout PointStream<W>r){o.Append(v[0]);W w;w.q=1;r.Append(w);}"},
    {"hs50", "hs_5_0", "struct P{float4 p:P;};struct T{float e[3]:SV_TessFactor;float i:SV_InsideTessFactor;};T pc(InputPatch<P,3>p){T t;t.e[0]=t.e[1]=t.e[2]=p[0].p.x;t.i=2;return t;}[domain(\"tri\")][partitioning(\"fractional_odd\")][outputtopology(\"triangle_cw\")][outputcontrolpoints(3)][patchconstantfunc(\"pc\")]P main(InputPatch<P,3>p,uint i:SV_OutputControlPointID){return p[i];}"},
    {"ds50", "ds_5_0", "struct P{float4 p:P;};struct T{float e[3]:SV_TessFactor;float i:SV_InsideTessFactor;};[domain(\"tri\")]float4 main(T t,float3 d:SV_DomainLocation,const OutputPatch<P,3>p):SV_Position{return p[0].p*d.x+p[1].p*d.y+p[2].p*d.z;}"},
    {"cs40", "cs_4_0", "RWByteAddressBuffer o;[numthreads(8,4,1)]void main(uint3 i:SV_DispatchThreadID){o.Store(i.x*4,i.x);}"},
    {"cs50", "cs_5_0", "RWTexture2D<float4>o;groupshared uint g[16];[numthreads(4,2,3)]void main(uint3 i:SV_DispatchThreadID,uint n:SV_GroupIndex){g[n%16]=n;GroupMemoryBarrierWithGroupSync();InterlockedAdd(g[n%16],1);AllMemoryBarrier();o[i.xy]=g[n%16];}"},
    {"csload", "cs_5_0", "RWTexture2D<unorm float4>o;RWTexture2D<uint>r;AppendStructuredBuffer<float2>q;ConsumeStructuredBuffer<float2>w;StructuredBuffer<float3>z;Buffer<float4>bb;ByteAddressBuffer y;[numthreads(1,1,1)]void main(uint3 i:SV_DispatchThreadID){r[i.xy]=r[i.yx]+1;o[i.xy]=bb[i.x];q.Append(w.Consume()+z[i.x].xy+y.Load(4));}"},
    {"cs64uav", "cs_5_0", "RWBuffer<float>o[12];[numthreads(1,1,1)]void main(){o[0][0]=1;o[11][0]=2;}"},
};

static const char *n(const char *s) { return s ? s : "(null)"; }

static void type(ID3D11ShaderReflectionType *t, int depth)
{
    D3D11_SHADER_TYPE_DESC d; UINT i; HRESULT hr;
    if (!t) { printf(" type=null"); return; }
    memset(&d, 0xcc, sizeof(d));
    hr = t->lpVtbl->GetDesc(t, &d);
    if (FAILED(hr)) { printf(" type=%08lx", hr); return; }
    printf(" {%u %u %ux%u e%u m%u o%u %s if%u sub%d base%d", d.Class, d.Type, d.Rows, d.Columns, d.Elements, d.Members, d.Offset, n(d.Name),
           t->lpVtbl->GetNumInterfaces(t), !!t->lpVtbl->GetSubType(t), !!t->lpVtbl->GetBaseClass(t));
    if (depth < 3) for (i = 0; i < d.Members && i < 8; i++)
    {
        printf(" .%s", n(t->lpVtbl->GetMemberTypeName(t, i)));
        type(t->lpVtbl->GetMemberTypeByIndex(t, i), depth + 1);
    }
    printf(" same=%08lx}", t->lpVtbl->IsEqual(t, t));
}

static void param(const char *name, const char *kind, UINT i, HRESULT hr, const D3D11_SIGNATURE_PARAMETER_DESC *p)
{
    printf("%s/%s%u\t%08lx", name, kind, i, hr);
    if (SUCCEEDED(hr)) printf(" %s%u r%u sys%u ct%u mask%x rw%x st%u min%u", n(p->SemanticName), p->SemanticIndex, p->Register, p->SystemValueType,
                              p->ComponentType, p->Mask, p->ReadWriteMask, p->Stream, p->MinPrecision);
    putchar('\n');
}

static void reflect(const char *name, const void *code, SIZE_T size)
{
    ID3D11ShaderReflection *r = NULL; D3D11_SHADER_DESC d; D3D_FEATURE_LEVEL level = 0; UINT x = 9, y = 9, z = 9, i, j;
    HRESULT hr = D3DReflect(code, size, &IID_Refl47, (void **)&r);
    printf("%s/reflect\t%08lx\n", name, hr);
    if (FAILED(hr)) return;
    memset(&d, 0xcc, sizeof(d));
    hr = r->lpVtbl->GetDesc(r, &d);
    printf("%s/desc\t%08lx ver=%x flags=%x cb=%u res=%u in=%u out=%u patch=%u creator=%d\n", name, hr, d.Version, d.Flags, d.ConstantBuffers, d.BoundResources, d.InputParameters, d.OutputParameters, d.PatchConstantParameters, !!d.Creator);
    printf("%s/count\tins=%u temp=%u array=%u def=%u dcl=%u float=%u int=%u uint=%u static=%u dyn=%u macro=%u arr=%u\n", name, d.InstructionCount, d.TempRegisterCount, d.TempArrayCount, d.DefCount, d.DclCount,
           d.FloatInstructionCount, d.IntInstructionCount, d.UintInstructionCount, d.StaticFlowControlCount, d.DynamicFlowControlCount, d.MacroInstructionCount, d.ArrayInstructionCount);
    printf("%s/tex\tnormal=%u load=%u comp=%u bias=%u grad=%u store=%u barrier=%u lock=%u\n", name, d.TextureNormalInstructions, d.TextureLoadInstructions, d.TextureCompInstructions, d.TextureBiasInstructions, d.TextureGradientInstructions,
           d.cTextureStoreInstructions, d.cBarrierInstructions, d.cInterlockedInstructions);
    printf("%s/geom\tcut=%u emit=%u topo=%u max=%u in=%u inst=%u cp=%u hsout=%u hspart=%u dom=%u\n", name, d.CutInstructionCount, d.EmitInstructionCount, d.GSOutputTopology, d.GSMaxOutputVertexCount, d.InputPrimitive, d.cGSInstanceCount, d.cControlPoints, d.HSOutputPrimitive, d.HSPartitioning, d.TessellatorDomain);
    printf("%s/more\tmov=%u movc=%u conv=%u bit=%u gsin=%u sample=%d slots=%u\n", name, r->lpVtbl->GetMovInstructionCount(r), r->lpVtbl->GetMovcInstructionCount(r), r->lpVtbl->GetConversionInstructionCount(r), r->lpVtbl->GetBitwiseInstructionCount(r),
           r->lpVtbl->GetGSInputPrimitive(r), r->lpVtbl->IsSampleFrequencyShader(r), r->lpVtbl->GetNumInterfaceSlots(r));
    hr = r->lpVtbl->GetMinFeatureLevel(r, &level);
    printf("%s/level\t%08lx %x\n", name, hr, level);
    i = r->lpVtbl->GetThreadGroupSize(r, &x, &y, &z);
    printf("%s/needs\t%llx group=%u %u,%u,%u\n", name, (unsigned long long)r->lpVtbl->GetRequiresFlags(r), i, x, y, z);
    for (i = 0; i < d.InputParameters; i++) { D3D11_SIGNATURE_PARAMETER_DESC p; param(name, "in", i, r->lpVtbl->GetInputParameterDesc(r, i, &p), &p); }
    for (i = 0; i < d.OutputParameters; i++) { D3D11_SIGNATURE_PARAMETER_DESC p; param(name, "out", i, r->lpVtbl->GetOutputParameterDesc(r, i, &p), &p); }
    for (i = 0; i < d.PatchConstantParameters; i++) { D3D11_SIGNATURE_PARAMETER_DESC p; param(name, "patch", i, r->lpVtbl->GetPatchConstantParameterDesc(r, i, &p), &p); }
    for (i = 0; i < d.BoundResources; i++)
    {
        D3D11_SHADER_INPUT_BIND_DESC b;
        hr = r->lpVtbl->GetResourceBindingDesc(r, i, &b);
        printf("%s/bind%u\t%08lx %s type=%u at=%u n=%u flags=%x ret=%u dim=%u samples=%d\n", name, i, hr, n(b.Name), b.Type, b.BindPoint, b.BindCount, b.uFlags, b.ReturnType, b.Dimension, (int)b.NumSamples);
    }
    for (i = 0; i < d.ConstantBuffers; i++)
    {
        ID3D11ShaderReflectionConstantBuffer *c = r->lpVtbl->GetConstantBufferByIndex(r, i); D3D11_SHADER_BUFFER_DESC b;
        hr = c->lpVtbl->GetDesc(c, &b);
        printf("%s/cb%u\t%08lx %s type=%u vars=%u size=%u flags=%x\n", name, i, hr, n(b.Name), b.Type, b.Variables, b.Size, b.uFlags);
        for (j = 0; SUCCEEDED(hr) && j < b.Variables; j++)
        {
            ID3D11ShaderReflectionVariable *v = c->lpVtbl->GetVariableByIndex(c, j); D3D11_SHADER_VARIABLE_DESC q;
            HRESULT h = v->lpVtbl->GetDesc(v, &q);
            printf("%s/cb%u/var%u\t%08lx %s at=%u size=%u flags=%x def=%d t%d,%u s%d,%u slot=%u", name, i, j, h, n(q.Name), q.StartOffset, q.Size, q.uFlags, !!q.DefaultValue, (int)q.StartTexture, q.TextureSize, (int)q.StartSampler, q.SamplerSize,
                   v->lpVtbl->GetInterfaceSlot(v, 0));
            type(v->lpVtbl->GetType(v), 0);
            putchar('\n');
        }
    }
    printf("%s/release\t%lu\n", name, r->lpVtbl->Release(r));
}

int main(int argc, char **argv)
{
    static char line[1 << 20]; static BYTE code[1 << 18]; UINT i, k;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && argv[1][0])
    {
        FILE *f = fopen(argv[1], "rb");
        if (!f) { puts("打不开"); return 2; }
        while (fgets(line, sizeof(line), f))
        {
            char *tab = strstr(line, "/码\t"), *p;
            if (!tab) continue;
            *tab = 0;
            for (k = 0, p = tab + strlen("/码\t"); *p > ' '; p += 2)
            {
                if (k >= sizeof(code) || p[1] <= ' ' || !isxdigit((unsigned char)p[0]) || !isxdigit((unsigned char)p[1])) return 2;
                if (sscanf(p, "%2x", &i) != 1) return 2;
                code[k++] = i;
            }
            reflect(line, code, k);
        }
        puts("END");
        return 0;
    }
    for (i = 0; i < ARRAYSIZE(shaders); i++)
    {
        ID3DBlob *b = NULL, *e = NULL;
        HRESULT hr = D3DCompile(shaders[i].code, strlen(shaders[i].code), NULL, NULL, NULL, "main", shaders[i].profile, 0, 0, &b, &e);
        printf("%s/compile\t%08lx\n", shaders[i].name, hr);
        if (FAILED(hr)) { if (e) printf("  %.200s\n", (char *)ID3D10Blob_GetBufferPointer(e)); continue; }
        printf("%s/码\t", shaders[i].name);
        for (k = 0; k < ID3D10Blob_GetBufferSize(b); k++) printf("%02x", ((BYTE *)ID3D10Blob_GetBufferPointer(b))[k]);
        putchar('\n');
        reflect(shaders[i].name, ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b));
    }
    puts("END");
    return 0;
}
