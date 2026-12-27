// SPDX-License-Identifier: MIT
// 底座回归用，参数为 d3dparts/windows-2025.tsv。现编卷供 d3dfuzz 和 asan.py 读。
// 只拼真机的 RDEF，不假冒会编接口着色器。拼的两份另验反射，不进 d3dparts 得分。
#define main parts_main
#include "../d3dparts.c"
#undef main

static int emit(const char *name, BYTE *p, UINT n)
{
    BYTE saved[16];
    if (n<32 || n!=word(p+24) || word(p+28)>(n-32)/4) return 0;
    memcpy(saved,p+4,16);
    seal(p,n);
    if (memcmp(saved,p+4,16)) return 0;
    printf("%s/码\t",name);
    for (UINT i=0; i<n; i++) printf("%02x",p[i]);
    puts("");
    return 1;
}

static int classes(const char *file, const BYTE *p, UINT n)
{
    char line[16384];
    BYTE q[16384];
    UINT count=0, start=word(p+32), old;
    if (start>n-8 || memcmp(p+start,"RDEF",4)) return 0;
    old=word(p+start+4);
    if (old>n-start-8 || n>sizeof(q)) return 0;
    FILE *f=fopen(file,"rb");
    if (!f) return 0;
    while (fgets(line,sizeof(line),f)) {
        char *s=strstr(line,"/rdef\t");
        if (!s) continue;
        *s=0;
        s+=6;
        memcpy(q,p,start+8);
        UINT len=0, v;
        while (*s>' ') {
            if (!isxdigit((BYTE)s[0]) || !isxdigit((BYTE)s[1]) || sscanf(s,"%2x",&v)!=1
                    || n-old+len>=sizeof(q)) return 0;
            q[start+8+len++]=v;
            s+=2;
        }
        put(q+start+4,len);
        memcpy(q+start+8+len,p+start+8+old,n-start-8-old);
        put(q+24,n-old+len);
        for (UINT i=1; i<word(q+28); i++) put(q+32+4*i,word(p+32+4*i)-old+len);
        seal(q,n-old+len);
        if (!emit(line,q,n-old+len)) return 0;
        count++;
    }
    fclose(f);
    return count==2;
}

int main(int argc, char **argv)
{
    if (argc!=2) return 2;
    for (UINT i=0; i<ARRAYSIZE(cases); i++) {
        ID3DBlob *b=NULL;
        const char *name=cases[i].name;
        if (!strcmp(name,"base") || !strcmp(name,"iface")) continue;
        if (FAILED(D3DCompile(cases[i].code,strlen(cases[i].code),NULL,NULL,NULL,"main",cases[i].profile,
                cases[i].flags,0,&b,NULL))) return 3;
        BYTE *p=ID3D10Blob_GetBufferPointer(b);
        UINT n=ID3D10Blob_GetBufferSize(b);
        if (!emit(name,p,n)) return 4;
        if (!strcmp(name,"debug")) {
            typedef HRESULT (WINAPI *set_fn)(const void *, SIZE_T, D3D_BLOB_PART, UINT, const void *, SIZE_T, ID3DBlob **);
            set_fn set=(set_fn)(void *)GetProcAddress(GetModuleHandleA("d3dcompiler_47.dll"),"D3DSetBlobPart");
            ID3DBlob *out=NULL;
            if (!set || FAILED(set(p,n,D3D_BLOB_PRIVATE_DATA,0,"a\0b\0c\0d",8,&out))) return 8;
            if (!emit("private",ID3D10Blob_GetBufferPointer(out),ID3D10Blob_GetBufferSize(out))) return 9;
            ID3D10Blob_Release(out);
        }
        if (!strcmp(name,"plain")) {
            if (!classes(argv[1],p,n)) return 5;
            for (UINT j=0; j<word(p+28); j++) {
                UINT off=word(p+32+4*j);
                if (off>n-8) return 6;
                if (memcmp(p+off,"SHEX",4)) continue;
                memcpy(p+off,"SHDR",4);
                seal(p,n);
                if (!emit("old",p,n)) return 7;
            }
        }
        ID3D10Blob_Release(b);
    }
    return 0;
}
