// SPDX-License-Identifier: MIT
// d3dparts 没问 D3DSetBlobPart 和优化档。无参数问真机，传 dxmt 在底座上另测两个程序段名。
// 与 ../d3dparts.c 一起放，按原命令编，另链 -ld3d11。
#define main parts_main
#include "../d3dparts.c"
#undef main

typedef HRESULT (WINAPI *set_fn)(const void *, SIZE_T, D3D_BLOB_PART, UINT, const void *, SIZE_T, ID3DBlob **);
static UINT failed;

static int sealed(ID3DBlob *b)
{
    UINT n = ID3D10Blob_GetBufferSize(b);
    BYTE *p = ID3D10Blob_GetBufferPointer(b), *q;
    if (n < 32 || memcmp(p,"DXBC",4) || word(p+24)!=n || !(q=malloc(n))) return 0;
    memcpy(q,p,n);
    seal(q,n);
    int ok = !memcmp(p,q,n);
    free(q);
    return ok;
}

static void set_part(set_fn set, ID3DBlob *src, UINT part, UINT flags, const char *data, UINT size, int again)
{
    ID3DBlob *b = NULL, *get = NULL;
    HRESULT hr = set(ID3D10Blob_GetBufferPointer(src),ID3D10Blob_GetBufferSize(src),part,flags,data,size,&b);
    printf("set%u/%u/%u/%d\t%08lx",part,flags,size,again,hr);
    if (FAILED(hr) || !b) { puts(""); return; }
    if (!sealed(b)) failed++;
    BYTE *p = ID3D10Blob_GetBufferPointer(b);
    UINT n = ID3D10Blob_GetBufferSize(b);
    describe(p,n);
    hr = D3DGetBlobPart(p,n,part,0,&get);
    printf(" get=%08lx",hr);
    if (get) {
        int same = ID3D10Blob_GetBufferSize(get)==size && !memcmp(ID3D10Blob_GetBufferPointer(get),data,size);
        printf(" same=%d",same);
        if (part==10 && !same) failed++;
        ID3D10Blob_Release(get);
    }
    puts("");
    if (part==10 && !again && !flags) {
        set_part(set,b,10,0,"xyz",3,1);
        set_part(set,b,10,0,"",0,1);
    }
    ID3D10Blob_Release(b);
}

static void consumers(ID3DBlob *b)
{
    ID3D11Device *dev = NULL;
    HRESULT hr = D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,0,NULL,0,D3D11_SDK_VERSION,&dev,NULL,NULL);
    printf("device\t%08lx\n",hr);
    if (FAILED(hr)) failed++;
    BYTE *p=ID3D10Blob_GetBufferPointer(b);
    UINT n=ID3D10Blob_GetBufferSize(b);
    for (UINT i=0; i<word(p+28); i++) {
        BYTE *tag=p+word(p+32+i*4);
        if (memcmp(tag,"SHEX",4) && memcmp(tag,"SHDR",4)) continue;
        for (UINT j=0; j<2; j++) {
            ID3D11PixelShader *ps=NULL;
            ID3DBlob *text=NULL;
            memcpy(tag,j?"SHDR":"SHEX",4);
            seal(p,n);
            printf("%.4s\t",tag);
            if (dev) {
                hr=ID3D11Device_CreatePixelShader(dev,p,n,NULL,&ps);
                printf("CreatePixelShader=%08lx",hr);
                if (FAILED(hr)) failed++;
                if (ps) ID3D11PixelShader_Release(ps);
            }
            hr=D3DDisassemble(p,n,0,NULL,&text);
            printf(" D3DDisassemble=%08lx\n",hr);
            if (FAILED(hr)) failed++;
            if (text) ID3D10Blob_Release(text);
        }
    }
    if (dev) ID3D11Device_Release(dev);
}

int main(int argc, char **argv)
{
    static const UINT flags[]={0,D3DCOMPILE_DEBUG,D3DCOMPILE_SKIP_OPTIMIZATION,
        D3DCOMPILE_OPTIMIZATION_LEVEL0,D3DCOMPILE_OPTIMIZATION_LEVEL1,D3DCOMPILE_OPTIMIZATION_LEVEL2,
        D3DCOMPILE_OPTIMIZATION_LEVEL3,D3DCOMPILE_ENABLE_STRICTNESS,D3DCOMPILE_IEEE_STRICTNESS,
        D3DCOMPILE_DEBUG|D3DCOMPILE_SKIP_OPTIMIZATION,D3DCOMPILE_DEBUG|D3DCOMPILE_ENABLE_STRICTNESS};
    setvbuf(stdout,NULL,_IONBF,0);
    set_fn set=(set_fn)(void *)GetProcAddress(GetModuleHandleA("d3dcompiler_47.dll"),"D3DSetBlobPart");
    if (!set) return 2;
    for (UINT i=0; i<ARRAYSIZE(flags); i++) {
        ID3DBlob *b=NULL;
        HRESULT hr=D3DCompile(cases[0].code,strlen(cases[0].code),NULL,NULL,NULL,"main",cases[0].profile,
                flags[i],0,&b,NULL);
        printf("flags%u/%x\t%08lx",i,flags[i],hr);
        if (FAILED(hr) || !sealed(b)) return 3;
        BYTE *p=ID3D10Blob_GetBufferPointer(b);
        UINT n=ID3D10Blob_GetBufferSize(b);
        describe(p,n);
        for (UINT j=0; j<word(p+28); j++) {
            UINT off=word(p+32+j*4);
            if (!memcmp(p+off,"RDEF",4)) printf(" flags=%x",word(p+off+8+20));
        }
        puts("");
        if (argc>1 && !strcmp(argv[1],"dxmt")) {
            consumers(b);
            ID3D10Blob_Release(b);
            break;
        }
        if (!i) {
            for (UINT j=0; j<=12; j++) set_part(set,b,j,0,"a\0b\0c\0d",8,0);
            set_part(set,b,10,1,"abc",3,0);
        }
        ID3D10Blob_Release(b);
    }
    printf("失败=%u\n",failed);
    return failed!=0;
}
