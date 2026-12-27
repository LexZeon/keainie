/* SPDX-License-Identifier: MIT
   依据 Learn 的 CNG Algorithm Identifiers、Property Identifiers、Algorithm Pseudo-Handles。
   每段可单独点名。只用临时密钥和合成数据。-lbcrypt -lncrypt -lcrypt32 -ladvapi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <bcrypt.h>
#include <ncrypt.h>
#include <wincrypt.h>
#include <stdio.h>

#define COUNT(x) (sizeof(x) / sizeof((x)[0]))
#define SET(h,p,v) BCryptSetProperty(h,p,(BYTE *)&(v),sizeof(v),0)
static BYTE key[64], msg[128];

static void bench(void)
{
    static BYTE in[1<<20], out[1<<20];
    LARGE_INTEGER f, start, end;
    QueryPerformanceFrequency(&f);
    for (int i=0; i<3; i++) for (int j=0; j<2; j++) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_KEY_HANDLE k=NULL;
        BYTE iv[16]={0}, tag[16];
        ULONG n=j?64:sizeof(in), rounds=j?20000:24, got=0;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,i?L"AES":L"SHA256",NULL,0);
        if (!s && i==2) s=SET(a,BCRYPT_CHAINING_MODE,BCRYPT_CHAIN_MODE_GCM);
        if (!s && i) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,key,i==1?16:32,0);
        QueryPerformanceCounter(&start);
        for (ULONG r=0; !s && r<rounds; r++) {
            BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO b;
            BCRYPT_INIT_AUTH_MODE_INFO(b);
            memcpy(iv,&r,sizeof(r));
            b.pbNonce=iv; b.cbNonce=12; b.pbTag=tag; b.cbTag=16;
            if (!i) s=BCryptHash(a,NULL,0,in,n,out,32);
            else s=BCryptEncrypt(k,in,n,i==2?&b:NULL,i==1?iv:NULL,i==1?16:0,out,n,&got,0);
            if (i && !s && got!=n) s=1;
        }
        QueryPerformanceCounter(&end);
        printf("%s %lu %08lx %.3f us\n",i==0?"SHA256":i==1?"AES128-CBC":"AES256-GCM",
               n,(ULONG)s,(end.QuadPart-start.QuadPart)*1e6/f.QuadPart/rounds);
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static const WCHAR *names[]={
    L"MD2",L"MD4",L"MD5",L"SHA1",L"SHA256",L"SHA384",L"SHA512",L"SHA3-256",L"SHA3-384",L"SHA3-512",
    L"SHAKE128",L"SHAKE256",L"CSHAKE128",L"CSHAKE256",L"KMAC128",L"KMAC256",L"AES-CMAC",L"AES-GMAC",
    L"RSA",L"RSA_SIGN",L"DSA",L"DH",L"ECDH",L"ECDSA",L"ECDH_P256",L"ECDH_P384",L"ECDH_P521",
    L"ECDSA_P256",L"ECDSA_P384",L"ECDSA_P521",L"AES",L"XTS-AES",L"CHACHA20_POLY1305",L"DES",L"DESX",
    L"3DES",L"3DES_112",L"RC2",L"RC4",L"RNG",L"PBKDF2",L"HKDF",L"SP800_108_CTR_HMAC",
    L"SP800_56A_CONCAT",L"CAPI_KDF",L"TLS1_1_KDF",L"TLS1_2_KDF"
};

static void properties(void)
{
    const WCHAR *props[]={L"ObjectLength",L"KeyLengths",L"BlockLength",L"HashBlockLength",L"AuthTagLength",
        L"AlgorithmName",L"PrimitiveType",L"PaddingSchemes",L"HashDigestLength",L"ChainingMode",L"NotAProperty"};
    for (unsigned i=0; i<COUNT(names); i++) {
        BCRYPT_ALG_HANDLE a=NULL;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,names[i],NULL,0);
        printf("prop %ls %08lx\n",names[i],(ULONG)s);
        if (s) continue;
        for (unsigned j=0; j<COUNT(props); j++) {
            ULONG buf[64]={0}, n=0;
            s=BCryptGetProperty(a,props[j],(BYTE *)buf,sizeof(buf),&n,0);
            printf("%ls %ls %08lx %lu",names[i],props[j],(ULONG)s,n);
            if (!s && n<=sizeof(buf)) {
                if (j==5 || j==9) printf(" %.100ls",(WCHAR *)buf);
                else for (ULONG k=0; k<n/4; k++) printf(" %lu",buf[k]);
            }
            puts("");
        }
        BCryptCloseAlgorithmProvider(a,0);
    }
    for (int j=0; j<2; j++) {
        BCRYPT_ALG_HANDLE a=NULL;
        ULONG n=0;
        BCRYPT_AUTH_TAG_LENGTHS_STRUCT v={0};
        NTSTATUS r=BCryptOpenAlgorithmProvider(&a,L"AES",NULL,0);
        if (!r && !j) r=SET(a,BCRYPT_CHAINING_MODE,BCRYPT_CHAIN_MODE_GCM);
        if (!r && j) r=SET(a,BCRYPT_CHAINING_MODE,BCRYPT_CHAIN_MODE_CCM);
        if (!r) r=BCryptGetProperty(a,BCRYPT_AUTH_TAG_LENGTH,(BYTE *)&v,sizeof(v),&n,0);
        printf("tags %s %08lx %lu %lu %lu %lu\n",j?"CCM":"GCM",(ULONG)r,n,v.dwMinLength,v.dwMaxLength,v.dwIncrement);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static void pseudo(void)
{
    /* Learn 和 Wine bcrypt.h 列的编号，输出只用序号。*/
    for (ULONG i=0; i<=0x4a; i++) {
        WCHAR name[96]={0}, mode[64]={0};
        ULONG n=0;
        BCRYPT_ALG_HANDLE a=(BCRYPT_ALG_HANDLE)(ULONG_PTR)(16*i+1);
        NTSTATUS s=BCryptGetProperty(a,L"AlgorithmName",(BYTE *)name,sizeof(name),&n,0);
        NTSTATUS m=s?s:BCryptGetProperty(a,L"ChainingMode",(BYTE *)mode,sizeof(mode),&n,0);
        printf("pseudo %lu %08lx %.90ls %08lx %.60ls\n",i,(ULONG)s,s?L"-":name,(ULONG)m,m?L"-":mode);
    }
}

static void providers(void)
{
    for (unsigned i=0; i<COUNT(names); i++) {
        BCRYPT_PROVIDER_NAME *p=NULL;
        ULONG n=0;
        NTSTATUS s=BCryptEnumProviders(names[i],&n,&p,0);
        printf("provider %ls %08lx %lu",names[i],(ULONG)s,n);
        if (!s) for (ULONG j=0; j<n; j++) printf(" %ls",p[j].pszProviderName);
        puts("");
        if (p) BCryptFreeBuffer(p);
    }
}

static void algorithms(void)
{
    BCRYPT_ALGORITHM_IDENTIFIER *list=NULL;
    BOOLEAN on=0;
    ULONG n=0;
    NTSTATUS s=BCryptGetFipsAlgorithmMode(&on);
    printf("fips %08lx %d\n",(ULONG)s,on);
    s=BCryptEnumAlgorithms(0,&n,&list,0);
    printf("enum %08lx %lu\n",(ULONG)s,n);
    if (!s) for (ULONG i=0; i<n; i++) printf("enum %ls %lu %lu\n",list[i].pszName,list[i].dwClass,list[i].dwFlags);
    if (list) BCryptFreeBuffer(list);
}

/* 固定输入才印字节。NIST FIPS 202 的空串，SP 800-185 KMAC 示例 1 的 K 和 X。 */
static void fixed(NTSTATUS s, BYTE *p, ULONG n)
{
    printf(" %08lx ",(ULONG)s);
    if (!s) for (ULONG i=0; i<n; i++) printf("%02x",p[i]);
    puts("");
}

static void hashes(void)
{
    BYTE out[96], nonce[12]={0}, x[]={0,1,2,3}, k[32];
    for (int i=0; i<32; i++) k[i]=0x40+i;
    for (int i=7; i<18; i++) for (int mac=0; mac<=1; mac++) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_HASH_HANDLE h=NULL;
        ULONG n=i==7?32:i==8?48:i==9?64:i>=16?16:i>=14?32:73;
        int keyed=mac || i>=14;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,names[i],NULL,mac?BCRYPT_ALG_HANDLE_HMAC_FLAG:0);
        if (!s) s=BCryptCreateHash(a,&h,NULL,0,keyed?k:NULL,keyed?32:0,0);
        if (!s && i==17) s=SET(h,L"IV",nonce);
        if (!s && keyed) s=BCryptHashData(h,x,1,0);
        if (!s && keyed) s=BCryptHashData(h,x+1,3,0);
        if (!s) s=BCryptFinishHash(h,out,n,0);
        printf("hash %ls %d",names[i],mac);
        fixed(s,out,n);
        if (h) BCryptDestroyHash(h);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static void kdfs(void)
{
    /* RFC 5869 A.1 和 RFC 6070 第一个用例。 */
    BYTE ikm[22], salt[13], info[10], out[42];
    WCHAR hash[]=L"SHA256";
    ULONGLONG rounds=2;
    BCRYPT_ALG_HANDLE a=NULL;
    NTSTATUS s=BCryptOpenAlgorithmProvider(&a,L"SHA1",NULL,BCRYPT_ALG_HANDLE_HMAC_FLAG);
    if (!s) s=BCryptDeriveKeyPBKDF2(a,(BYTE *)"password",8,(BYTE *)"salt",4,1,out,20,0);
    printf("pbkdf2"); fixed(s,out,20);
    if (a) BCryptCloseAlgorithmProvider(a,0);
    memset(ikm,11,sizeof(ikm));
    for (int i=0; i<13; i++) salt[i]=i;
    for (int i=0; i<10; i++) info[i]=0xf0+i;
    for (int i=40; i<=42; i++) {
        BCryptBuffer buf[]={{sizeof(hash),KDF_HASH_ALGORITHM,hash},{13,KDF_SALT,salt},{8,KDF_ITERATION_COUNT,&rounds}};
        BCryptBufferDesc desc={0,3,buf};
        BCRYPT_KEY_HANDLE k=NULL;
        ULONG n=0;
        a=NULL;
        s=BCryptOpenAlgorithmProvider(&a,names[i],NULL,0);
        if (!s) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,ikm,sizeof(ikm),0);
        if (i==41) {
            if (!s) s=SET(k,L"HkdfHashAlgorithm",hash);
            if (!s) s=SET(k,L"HkdfSaltAndFinalize",salt);
            desc.cBuffers=1;
            buf[0]=(BCryptBuffer){10,20,info}; /* KDF_HKDF_INFO */
        } else if (i==42) {
            buf[1].BufferType=KDF_LABEL;
            buf[2]=(BCryptBuffer){10,KDF_CONTEXT,info};
        }
        if (!s) s=BCryptKeyDerivation(k,&desc,out,sizeof(out),&n,0);
        printf("derive %ls %lu",names[i],n);
        fixed(s,out,n<=sizeof(out)?n:0);
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static NTSTATUS pair(BCRYPT_ALG_HANDLE a, ULONG bits, BCRYPT_KEY_HANDLE *k)
{
    NTSTATUS s=BCryptGenerateKeyPair(a,k,bits,0);
    return s?s:BCryptFinalizeKeyPair(*k,0);
}

static void curves(void)
{
    const WCHAR *curve[]={L"nistP256",L"nistP384",L"nistP521",L"curve25519",L"secP256r1",L"secP384r1",L"secP521r1"};
    const ULONG bits[]={256,384,521,255,256,384,521};
    const WCHAR *kdf[]={L"HASH",L"HMAC",L"TLS_PRF",L"TRUNCATE"};
    for (int sign=0; sign<2; sign++) for (int i=0; i<10; i++) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_KEY_HANDLE x=NULL,y=NULL;
        BCRYPT_SECRET_HANDLE xy=NULL,yx=NULL;
        BYTE u[160],v[160];
        ULONG n=0,m=0;
        const WCHAR *alg=i<3?names[24+sign*3+i]:names[22+sign], *c=i<3?NULL:curve[i-3];
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,alg,NULL,0);
        if (!s && c) s=BCryptSetProperty(a,L"ECCCurveName",(BYTE *)c,2*(lstrlenW(c)+1),0);
        if (!s) s=pair(a,c?0:bits[i],&x);
        printf("curve %ls %ls %08lx\n",alg,c?c:L"-",(ULONG)s);
        if (!s && sign) {
            s=BCryptSignHash(x,NULL,msg,32,u,sizeof(u),&n,0);
            if (!s) s=BCryptVerifySignature(x,NULL,msg,32,u,n,0);
            printf("sign %d %08lx %lu\n",i,(ULONG)s,n);
        } else if (!s) {
            if (!s) s=pair(a,c?0:bits[i],&y);
            if (!s) s=BCryptSecretAgreement(x,y,&xy,0);
            if (!s) s=BCryptSecretAgreement(y,x,&yx,0);
            for (int j=0; j<4; j++) {
                WCHAR sha[]=L"SHA256";
                ULONG tls=0x0303;
                BCryptBuffer b[]={{sizeof(sha),KDF_HASH_ALGORITHM,sha},{16,KDF_HMAC_KEY,key},
                                  {4,KDF_TLS_PRF_LABEL,(void *)"test"},{64,KDF_TLS_PRF_SEED,msg},{4,KDF_TLS_PRF_PROTOCOL,&tls}};
                BCryptBufferDesc d={0,j==0?1:j==2?3:2,j==2?b+2:b};
                NTSTATUS r=s;
                n=m=0;
                if (!r) r=BCryptDeriveKey(xy,kdf[j],j==3?NULL:&d,u,j==2?48:sizeof(u),&n,0);
                if (!r) r=BCryptDeriveKey(yx,kdf[j],j==3?NULL:&d,v,j==2?48:sizeof(v),&m,0);
                printf("agree %d %ls %08lx %lu %d\n",i,kdf[j],(ULONG)r,n,!r && n && n==m && n<=sizeof(u) && !memcmp(u,v,n));
            }
        }
        if (xy) BCryptDestroySecret(xy);
        if (yx) BCryptDestroySecret(yx);
        if (x) BCryptDestroyKey(x);
        if (y) BCryptDestroyKey(y);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

/* Learn BCRYPT_RSAKEY_BLOB、BCryptEncrypt、BCryptSignHash。变异只喂本进程刚导出的临时样本。
   每份拷贝紧贴不可访问页。只数调用，不对随机数的 DER 长度或改动后的可接受性下结论。 */
static void imports(BCRYPT_ALG_HANDLE a,NCRYPT_PROV_HANDLE p,const WCHAR *type,BYTE *blob,DWORD n,int kind)
{
    SYSTEM_INFO si;
    DWORD old;
    GetSystemInfo(&si);
    if (!n || n>si.dwPageSize) { puts("skip size"); return; }
    BYTE *base=VirtualAlloc(NULL,2*si.dwPageSize,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE);
    if (!base || !VirtualProtect(base+si.dwPageSize,si.dwPageSize,PAGE_NOACCESS,&old)) {
        puts("skip guard");
        if (base) VirtualFree(base,0,MEM_RELEASE);
        return;
    }
    for (DWORD i=0; i<=2*n; i++) {
        int ok=0;
        DWORD size=i<n?i:n;
        BYTE *buf=base+si.dwPageSize-size;
        memcpy(buf,blob,size);
        if (i>=n && i<2*n) buf[i-n]^=0xff;
        if (kind==5) {
            HCRYPTKEY k=0;
            ok=CryptImportKey((HCRYPTPROV)p,buf,size,0,0,&k);
            if (ok) CryptDestroyKey(k);
        } else if (kind==4) {
            DATA_BLOB in={size,buf},out={0};
            WCHAR *desc=NULL;
            if (CryptUnprotectData(&in,&desc,NULL,NULL,NULL,CRYPTPROTECT_UI_FORBIDDEN,&out)) {
                ok=1;
                LocalFree(desc);
                LocalFree(out.pbData);
            }
        } else if (kind==2) {
            NCRYPT_KEY_HANDLE h=0;
            if (!NCryptImportKey(p,0,type,NULL,&h,buf,size,NCRYPT_SILENT_FLAG)) { ok=1; NCryptFreeObject(h); }
        } else if (kind==3) {
            CRYPT_PRIVATE_KEY_INFO *decoded=NULL;
            DWORD len=0;
            if (CryptDecodeObjectEx(X509_ASN_ENCODING,PKCS_PRIVATE_KEY_INFO,buf,size,
                                    CRYPT_DECODE_ALLOC_FLAG,NULL,&decoded,&len)) {
                ok=!decoded->Version && decoded->Algorithm.pszObjId && !strcmp(decoded->Algorithm.pszObjId,szOID_RSA_RSA)
                    && decoded->PrivateKey.cbData && decoded->PrivateKey.pbData[0]==0x30;
                LocalFree(decoded);
            }
        } else {
            BCRYPT_KEY_HANDLE k=NULL;
            NTSTATUS s=kind?BCryptImportKey(a,(BCRYPT_KEY_HANDLE)p,type,&k,NULL,0,buf,size,0):BCryptImportKeyPair(a,NULL,type,&k,buf,size,0);
            if (!s) { ok=1; BCryptDestroyKey(k); }
        }
        if (i==2*n) printf("import %ls %d %lu done valid %d\n",type,kind,n*2,ok);
    }
    VirtualFree(base,0,MEM_RELEASE);
}

static void more_blobs(void)
{
    static const struct {const WCHAR *alg,*pub,*priv; ULONG bits;} cases[]={
        {L"ECDH_P256",BCRYPT_ECCPUBLIC_BLOB,BCRYPT_ECCPRIVATE_BLOB,256},
        {L"ECDSA_P384",BCRYPT_ECCPUBLIC_BLOB,BCRYPT_ECCPRIVATE_BLOB,384},
        {L"ECDSA_P521",BCRYPT_ECCPUBLIC_BLOB,BCRYPT_ECCPRIVATE_BLOB,521},
        {L"DSA",BCRYPT_DSA_PUBLIC_BLOB,BCRYPT_DSA_PRIVATE_BLOB,1024},
        {L"DH",BCRYPT_DH_PUBLIC_BLOB,BCRYPT_DH_PRIVATE_BLOB,1024}
    };
    for (unsigned i=0; i<COUNT(cases); i++) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_KEY_HANDLE k=NULL;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,cases[i].alg,NULL,0);
        if (!s) s=pair(a,cases[i].bits,&k);
        for (int priv=0; priv<2; priv++) {
            BYTE bytes[4096];
            ULONG n=0;
            const WCHAR *type=priv?cases[i].priv:cases[i].pub;
            NTSTATUS r=s?s:BCryptExportKey(k,NULL,type,bytes,sizeof(bytes),&n,0);
            printf("sample %ls %ls %08lx %lu\n",cases[i].alg,type,(ULONG)r,n);
            if (!r && n<=sizeof(bytes)) imports(a,0,type,bytes,n,0);
        }
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static void rsa_case(BCRYPT_KEY_HANDLE k,ULONG bits,ULONG flag,const WCHAR *hash,ULONG salt)
{
    BYTE out[512],back[512],label[]={1,0,3};
    BCRYPT_OAEP_PADDING_INFO oa={hash,salt?label:NULL,salt?3:0};
    BCRYPT_PSS_PADDING_INFO ps={hash,salt};
    BCRYPT_PKCS1_PADDING_INFO pk={hash};
    ULONG n=0,m=0,shortlen=0;
    NTSTATUS s,v,bad,small;
    if (flag==BCRYPT_PAD_PSS || (flag==BCRYPT_PAD_PKCS1 && hash)) {
        void *pad=flag==BCRYPT_PAD_PSS?(void *)&ps:(void *)&pk;
        s=BCryptSignHash(k,pad,msg,32,out,sizeof(out),&n,flag);
        v=s?s:BCryptVerifySignature(k,pad,msg,32,out,n,flag);
        out[0]=s?0:out[0]^1;
        bad=s?s:BCryptVerifySignature(k,pad,msg,32,out,n,flag);
        printf("sig %lu %lu %lu %08lx %lu %08lx %08lx\n",bits,flag,salt,(ULONG)s,n,(ULONG)v,(ULONG)bad);
    } else {
        void *pad=hash?&oa:NULL;
        small=BCryptEncrypt(k,msg,16,pad,NULL,0,out,1,&shortlen,flag);
        s=BCryptEncrypt(k,msg,16,pad,NULL,0,out,sizeof(out),&n,flag);
        v=s?s:BCryptDecrypt(k,out,n,pad,NULL,0,back,sizeof(back),&m,flag);
        printf("rsa %lu %ls %lu short %08lx %lu seal %08lx %lu open %08lx %lu %d",bits,hash?hash:L"PKCS1",salt,
               (ULONG)small,shortlen,(ULONG)s,n,(ULONG)v,m,!v && m==16 && !memcmp(back,msg,16));
        m=0;
        small=s?s:BCryptDecrypt(k,out,n,pad,NULL,0,back,1,&m,flag);
        memset(out,0,sizeof(out));
        bad=BCryptDecrypt(k,out,bits/8,pad,NULL,0,back,sizeof(back),&shortlen,flag);
        printf(" short %08lx %lu bad %08lx\n",(ULONG)small,m,(ULONG)bad);
    }
}

static void rsa(int mutate)
{
    const WCHAR *types[]={BCRYPT_RSAPUBLIC_BLOB,BCRYPT_RSAPRIVATE_BLOB,BCRYPT_RSAFULLPRIVATE_BLOB};
    ULONG salts[]={0,1,16,32,64,512};
    for (ULONG bits=1024; bits<=4096; bits+=1024) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_KEY_HANDLE k=NULL;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,L"RSA",NULL,0);
        if (!s) s=pair(a,bits,&k);
        printf("rsa make %lu %08lx\n",bits,(ULONG)s);
        if (!s && !mutate) {
            rsa_case(k,bits,BCRYPT_PAD_PKCS1,L"SHA256",0);
            for (unsigned j=0; j<COUNT(salts); j++) rsa_case(k,bits,BCRYPT_PAD_PSS,L"SHA256",salts[j]);
            rsa_case(k,bits,BCRYPT_PAD_PKCS1,NULL,0);
            for (int i=3; i<=6; i++) for (int j=0; j<2; j++) rsa_case(k,bits,BCRYPT_PAD_OAEP,names[i],j);
            rsa_case(k,bits,BCRYPT_PAD_PKCS1,NULL,1);
        }
        if (!s) for (unsigned j=0; j<COUNT(types); j++) {
            BYTE buf[4096],pub[1024],copy[1024];
            ULONG n=0,m=0,r=0;
            BCRYPT_KEY_HANDLE h=NULL;
            NTSTATUS t=BCryptExportKey(k,NULL,types[j],buf,sizeof(buf),&n,0);
            if (!t && mutate) imports(a,0,types[j],buf,n,0);
            if (!t) t=BCryptImportKeyPair(a,NULL,types[j],&h,buf,n,0);
            if (!t) t=BCryptExportKey(k,NULL,types[0],pub,sizeof(pub),&m,0);
            if (!t) t=BCryptExportKey(h,NULL,types[0],copy,sizeof(copy),&r,0);
            printf("blob %lu %ls %08lx %lu %d\n",bits,types[j],(ULONG)t,n,!t && m==r && !memcmp(pub,copy,r));
            if (h) BCryptDestroyKey(h);
        }
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a,0);
        if (mutate) break;
    }
}

static void pkcs8(int mutate)
{
    NCRYPT_PROV_HANDLE p=0;
    NCRYPT_KEY_HANDLE k=0,h=0;
    DWORD policy=NCRYPT_ALLOW_PLAINTEXT_EXPORT_FLAG|NCRYPT_ALLOW_EXPORT_FLAG,n=0,m=0;
    BYTE blob[4096],out[512],back[512];
    SECURITY_STATUS s=NCryptOpenStorageProvider(&p,MS_KEY_STORAGE_PROVIDER,0);
    if (!s) s=NCryptCreatePersistedKey(p,&k,L"RSA",NULL,0,0);
    if (!s) s=NCryptSetProperty(k,NCRYPT_EXPORT_POLICY_PROPERTY,(BYTE *)&policy,4,0);
    if (!s) s=NCryptFinalizeKey(k,0);
    if (!s) s=NCryptExportKey(k,0,NCRYPT_PKCS8_PRIVATE_KEY_BLOB,NULL,blob,sizeof(blob),&n,0);
    printf("pkcs8 export %08lx %d\n",(ULONG)s,n>0 && n<=sizeof(blob));
    if (!s && mutate && n<=sizeof(blob)) {
        imports(NULL,p,NCRYPT_PKCS8_PRIVATE_KEY_BLOB,blob,n,2);
        imports(NULL,p,L"DER",blob,n,3);
    }
    if (!s) s=NCryptImportKey(p,0,NCRYPT_PKCS8_PRIVATE_KEY_BLOB,NULL,&h,blob,n,NCRYPT_SILENT_FLAG);
    if (!s) s=NCryptEncrypt(k,msg,16,NULL,out,sizeof(out),&n,NCRYPT_PAD_PKCS1_FLAG);
    if (!s) s=NCryptDecrypt(h,out,n,NULL,back,sizeof(back),&m,NCRYPT_PAD_PKCS1_FLAG);
    printf("pkcs8 back %08lx %lu %d\n",(ULONG)s,m,!s && m==16 && !memcmp(msg,back,m));
    if (h) NCryptFreeObject(h);
    if (k) NCryptFreeObject(k);
    if (p) NCryptFreeObject(p);
}

static void cipher(const WCHAR *name,const WCHAR *mode,ULONG len,ULONG block,ULONG feedback,ULONG pad,int wrong)
{
    BYTE out[96],back[96],iv[16]={0};
    BCRYPT_ALG_HANDLE a=NULL;
    BCRYPT_KEY_HANDLE k=NULL;
    ULONG n=0,m=0,sz=pad?47:48,ivlen=block==1 || (mode && !lstrcmpW(mode,BCRYPT_CHAIN_MODE_ECB))?0:block;
    NTSTATUS s=BCryptOpenAlgorithmProvider(&a,name,NULL,0);
    if (!s && mode) s=BCryptSetProperty(a,L"ChainingMode",(BYTE *)mode,2*(lstrlenW(mode)+1),0);
    if (!s) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,key,len,0);
    if (!s && feedback) s=SET(k,!lstrcmpW(name,L"RC2")?L"EffectiveKeyLength":L"MessageBlockLength",feedback);
    if (wrong) ivlen=block-1;
    if (!s) s=BCryptEncrypt(k,msg,sz,NULL,ivlen?iv:NULL,ivlen,out,sizeof(out),&n,pad);
    memset(iv,0,sizeof(iv));
    if (!s && block==1) {
        BCryptDestroyKey(k); k=NULL;
        s=BCryptGenerateSymmetricKey(a,&k,NULL,0,key,len,0);
    }
    if (!s) s=BCryptDecrypt(k,out,n,NULL,ivlen?iv:NULL,ivlen,back,sizeof(back),&m,pad);
    printf("cipher %ls %ls %lu pad%lu iv%lu %08lx %lu %lu %d",name,mode?mode:L"-",feedback,pad,ivlen,
           (ULONG)s,n,m,!s && m==sz && !memcmp(back,msg,m));
    fixed(s,out,n<=16?n:16);
    if (k) BCryptDestroyKey(k);
    if (a) BCryptCloseAlgorithmProvider(a,0);
}

static void ciphers(void)
{
    ULONG feedback[]={1,2,8,16},effective[]={40,64,128};
    const WCHAR *modes[]={BCRYPT_CHAIN_MODE_CBC,BCRYPT_CHAIN_MODE_ECB,BCRYPT_CHAIN_MODE_CFB};
    for (int j=0; j<3; j++) for (int p=0; p<2; p++)
        cipher(L"AES",modes[j],16,16,0,p,0);
    for (unsigned j=0; j<COUNT(feedback); j++) cipher(L"AES",modes[2],16,16,feedback[j],0,0);
    cipher(L"AES",modes[0],16,16,0,0,1);
    cipher(L"XTS-AES",NULL,32,16,0,0,0);
    for (int i=33; i<=37; i++) for (int j=0; j<3; j++) cipher(names[i],modes[j],i==33?8:i>=36?16:24,8,0,0,0);
    for (unsigned i=0; i<COUNT(effective); i++) cipher(L"RC2",modes[0],16,8,effective[i],0,0);
    cipher(L"RC4",BCRYPT_CHAIN_MODE_NA,16,1,0,0,0);
}

static void wrap(int mutate)
{
    /* RFC 3394 4.1 */
    BYTE kek[16],plain[16],blob[80],out[80];
    BCRYPT_ALG_HANDLE a=NULL;
    BCRYPT_KEY_HANDLE x=NULL,y=NULL,z=NULL;
    ULONG n=0,m=0;
    for (int i=0;i<16;i++) { kek[i]=i; plain[i]=17*i; }
    NTSTATUS s=BCryptOpenAlgorithmProvider(&a,L"AES",NULL,0);
    if (!s) s=BCryptGenerateSymmetricKey(a,&x,NULL,0,kek,16,0);
    if (!s) s=BCryptGenerateSymmetricKey(a,&y,NULL,0,plain,16,0);
    if (!s) s=BCryptExportKey(y,x,BCRYPT_AES_WRAP_KEY_BLOB,blob,sizeof(blob),&n,0);
    printf("wrap"); fixed(s,blob,n<=sizeof(blob)?n:0);
    if (!s) s=BCryptImportKey(a,x,BCRYPT_AES_WRAP_KEY_BLOB,&z,NULL,0,blob,n,0);
    if (!s) s=BCryptExportKey(z,NULL,BCRYPT_KEY_DATA_BLOB,out,sizeof(out),&m,0);
    printf("unwrap %08lx %d\n",(ULONG)s,!s && m==28 && !memcmp(out+12,plain,16));
    if (!s && mutate) {
        imports(a,0,BCRYPT_KEY_DATA_BLOB,out,m,1);
        imports(a,(NCRYPT_PROV_HANDLE)x,BCRYPT_AES_WRAP_KEY_BLOB,blob,n,1);
        if (!BCryptExportKey(z,NULL,BCRYPT_OPAQUE_KEY_BLOB,out,sizeof(out),&m,0))
            imports(a,0,BCRYPT_OPAQUE_KEY_BLOB,out,m,1);
    }
    if (x) BCryptDestroyKey(x);
    if (y) BCryptDestroyKey(y);
    if (z) BCryptDestroyKey(z);
    if (a) BCryptCloseAlgorithmProvider(a,0);
}

static void auth(void)
{
    ULONG sizes[]={3,4,8,12,13,16,17};
    for (int i=0;i<3;i++) for (unsigned j=0;j<COUNT(sizes);j++) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_KEY_HANDLE k=NULL;
        BYTE out[48],back[48],nonce[12]={0},tag[20]={0};
        BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO b;
        ULONG n=0,m=0;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,i==2?L"CHACHA20_POLY1305":L"AES",NULL,0);
        if (!s && i==0) s=SET(a,L"ChainingMode",BCRYPT_CHAIN_MODE_GCM);
        if (!s && i==1) s=SET(a,L"ChainingMode",BCRYPT_CHAIN_MODE_CCM);
        if (!s) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,key,i==2?32:16,0);
        BCRYPT_INIT_AUTH_MODE_INFO(b);
        b.pbNonce=nonce; b.cbNonce=12; b.pbTag=tag; b.cbTag=sizes[j]; b.pbAuthData=msg+80; b.cbAuthData=7;
        if (!s) s=BCryptEncrypt(k,msg,37,&b,NULL,0,out,sizeof(out),&n,0);
        NTSTATUS v=s?s:BCryptDecrypt(k,out,n,&b,NULL,0,back,sizeof(back),&m,0);
        printf("auth %d %lu %08lx %lu %08lx %d",i,sizes[j],(ULONG)s,n,(ULONG)v,!v && m==37 && !memcmp(msg,back,m));
        tag[0]^=1;
        NTSTATUS bad=s?s:BCryptDecrypt(k,out,n,&b,NULL,0,back,sizeof(back),&m,0);
        tag[0]^=1;
        fixed(s,tag,s?0:sizes[j]);
        printf("changed %d %lu %08lx\n",i,sizes[j],(ULONG)bad);
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static void chunks(void)
{
    for (int gcm=0; gcm<2; gcm++) {
        BCRYPT_ALG_HANDLE a=NULL;
        BCRYPT_KEY_HANDLE k=NULL;
        BYTE iv[16]={0}, nonce[12]={0}, mac[16]={0}, tag[16]={0},out[48]={0};
        BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO b;
        BCRYPT_INIT_AUTH_MODE_INFO(b);
        b.pbNonce=nonce; b.cbNonce=12; b.pbTag=tag; b.cbTag=16; b.pbMacContext=mac; b.cbMacContext=16;
        NTSTATUS s=BCryptOpenAlgorithmProvider(&a,L"AES",NULL,0);
        if (!s && gcm) s=SET(a,L"ChainingMode",BCRYPT_CHAIN_MODE_GCM);
        if (!s) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,key,16,0);
        for (int j=0;j<3;j++) {
            ULONG n=0;
            if (j<2) b.dwFlags|=BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG;
            else b.dwFlags&=~BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG;
            if (!s) s=BCryptEncrypt(k,msg+16*j,16,gcm?&b:NULL,iv,16,out+16*j,16,&n,0);
            printf("chunk %d %d %08lx %lu\n",gcm,j,(ULONG)s,n);
        }
        printf("chunks %d",gcm); fixed(s,out,48);
        if (gcm) {
            BYTE ref[48],check[16]={0},back[48],iv2[16]={0};
            ULONG n=0;
            printf("tag"); fixed(s,tag,16);
            BCRYPT_INIT_AUTH_MODE_INFO(b);
            b.pbNonce=nonce; b.cbNonce=12; b.pbTag=check; b.cbTag=16;
            if (!s) s=BCryptEncrypt(k,msg,48,&b,NULL,0,ref,sizeof(ref),&n,0);
            printf("one-shot %08lx %d %d\n",(ULONG)s,!s && !memcmp(ref,out,48),!s && !memcmp(check,tag,16));
            memset(mac,0,sizeof(mac));
            b.pbMacContext=mac; b.cbMacContext=16;
            for (int j=0; !s && j<3; j++) {
                if (j<2) b.dwFlags|=BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG;
                else b.dwFlags&=~BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG;
                s=BCryptDecrypt(k,ref+16*j,16,&b,iv2,16,back+16*j,16,&n,0);
            }
            printf("chunk back %08lx %d\n",(ULONG)s,!s && !memcmp(back,msg,48));
        }
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a,0);
    }
}

static void dpapi(int mutate)
{
    DATA_BLOB in={32,msg},entropy={8,key},blob={0},out={0};
    for (int i=0;i<2;i++) {
        BOOL ok=CryptProtectData(&in,L"测试",i?&entropy:NULL,NULL,NULL,CRYPTPROTECT_UI_FORBIDDEN,&blob);
        printf("protect %d %lu %lu\n",i,ok?0:GetLastError(),ok?blob.cbData:0);
        if (!ok) continue;
        if (mutate && !i) imports(NULL,0,L"DPAPI",blob.pbData,blob.cbData,4);
        for (int j=0;j<3;j++) {
            WCHAR *desc=NULL;
            out=(DATA_BLOB){0};
            if (j==2 && blob.cbData) blob.pbData[blob.cbData-1]^=1;
            ok=CryptUnprotectData(&blob,&desc,(i^(j==1))?&entropy:NULL,NULL,NULL,CRYPTPROTECT_UI_FORBIDDEN,&out);
            printf("unprotect %d %d %lu %d %d\n",i,j,ok?0:GetLastError(),ok && out.cbData==32 && !memcmp(out.pbData,msg,32),
                   ok && desc && !lstrcmpW(desc,L"测试"));
            LocalFree(out.pbData); LocalFree(desc);
        }
        LocalFree(blob.pbData);
    }
    for (int i=15;i<=16;i++) {
        BYTE data[16];
        memcpy(data,msg,16);
        BOOL ok=CryptProtectMemory(data,i,CRYPTPROTECTMEMORY_SAME_PROCESS);
        printf("memory %d %lu %d",i,ok?0:GetLastError(),ok && memcmp(data,msg,16)!=0);
        if (ok) ok=CryptUnprotectMemory(data,i,CRYPTPROTECTMEMORY_SAME_PROCESS);
        printf(" %d\n",ok && !memcmp(data,msg,16));
    }
}

static void capi(int mutate)
{
    HCRYPTPROV p=0;
    BOOL ready=CryptAcquireContextW(&p,NULL,NULL,PROV_RSA_AES,CRYPT_VERIFYCONTEXT|CRYPT_SILENT);
    printf("acquire %lu\n",ready?0:GetLastError());
    if (!ready) return;
    for (int i=0;i<2;i++) {
        HCRYPTKEY k=0,h=0;
        HCRYPTHASH hash=0;
        BYTE buf[256],data[64];
        DWORD n=sizeof(buf),m=16;
        BOOL ok=i?CryptGenKey(p,CALG_AES_128,CRYPT_EXPORTABLE,&k):
            CryptCreateHash(p,CALG_SHA_256,0,0,&hash) && CryptHashData(hash,msg,32,0) &&
            CryptDeriveKey(p,CALG_AES_128,hash,CRYPT_EXPORTABLE,&k);
        memcpy(data,msg,m);
        ok=ok && CryptExportKey(k,0,PLAINTEXTKEYBLOB,0,buf,&n) && CryptImportKey(p,buf,n,0,0,&h) &&
           CryptEncrypt(k,0,TRUE,0,data,&m,sizeof(data)) && CryptDecrypt(h,0,TRUE,0,data,&m);
        if (mutate && ok) imports(NULL,p,L"PLAINTEXTKEYBLOB",buf,n,5);
        printf("capi %d %lu %lu %d\n",i,ok?0:GetLastError(),n,ok && m==16 && !memcmp(data,msg,m));
        if (k) CryptDestroyKey(k);
        if (h) CryptDestroyKey(h);
        if (hash) CryptDestroyHash(hash);
    }
    /* Learn RSA/Schannel Key BLOBs。旧式 RSA 私钥也交给 CNG 的兼容入口。 */
    if (mutate) {
        HCRYPTKEY k=0;
        BYTE buf[2048];
        DWORD n=sizeof(buf);
        if (CryptGenKey(p,CALG_RSA_KEYX,(1024<<16)|CRYPT_EXPORTABLE,&k)) {
            if (CryptExportKey(k,0,PRIVATEKEYBLOB,0,buf,&n)) {
                BCRYPT_ALG_HANDLE a=NULL;
                imports(NULL,p,L"PRIVATEKEYBLOB",buf,n,5);
                if (!BCryptOpenAlgorithmProvider(&a,L"RSA",NULL,0)) {
                    imports(a,0,L"CAPIPRIVATEBLOB",buf,n,0);
                    BCryptCloseAlgorithmProvider(a,0);
                }
            } else puts("skip RSA export");
            n=sizeof(buf);
            if (CryptExportKey(k,0,PUBLICKEYBLOB,0,buf,&n))
                imports(NULL,p,L"PUBLICKEYBLOB",buf,n,5);
            CryptDestroyKey(k);
        } else puts("skip RSA gen");
    }
    CryptReleaseContext(p,0);
}

/* NIST SP 800-38D 的 GCM 示例（全零输入）、RFC 4493 示例 1、
   RFC 2268 第 5 节第一个向量。直接比标准答案，不靠两次调用互相抵消。 */
static void vectors(void)
{
    /* NIST FIPS 180-4，SHA-256 的 abc 示例。 */
    BYTE sha[]={0xba,0x78,0x16,0xbf,0x8f,0x01,0xcf,0xea,0x41,0x41,0x40,0xde,0x5d,0xae,0x22,0x23,
                0xb0,0x03,0x61,0xa3,0x96,0x17,0x7a,0x9c,0xb4,0x10,0xff,0x61,0xf2,0x00,0x15,0xad};
    BYTE zero[16]={0},out[32],iv[16]={0},tag[16]={0};
    BYTE ct[]={0x03,0x88,0xda,0xce,0x60,0xb6,0xa3,0x92,0xf3,0x28,0xc2,0xb9,0x71,0xb2,0xfe,0x78};
    BYTE mac[]={0xab,0x6e,0x47,0xd4,0x2c,0xec,0x13,0xbd,0xf5,0x3a,0x67,0xb2,0x12,0x57,0xbd,0xdf};
    BYTE aes[]={0x2b,0x7e,0x15,0x16,0x28,0xae,0xd2,0xa6,0xab,0xf7,0x15,0x88,0x09,0xcf,0x4f,0x3c};
    BYTE cmac[]={0xbb,0x1d,0x69,0x29,0xe9,0x59,0x37,0x28,0x7f,0xa3,0x7d,0x12,0x9b,0x75,0x67,0x46};
    BYTE rc2[]={0xeb,0xb7,0x73,0xf9,0x93,0x27,0x8e,0xff};
    BCRYPT_ALG_HANDLE a=NULL;
    BCRYPT_KEY_HANDLE k=NULL;
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO b;
    BCRYPT_INIT_AUTH_MODE_INFO(b);
    b.pbNonce=iv; b.cbNonce=12; b.pbTag=tag; b.cbTag=16;
    ULONG n=0,bits=63;
    NTSTATUS s=BCryptOpenAlgorithmProvider(&a,L"SHA256",NULL,0);
    if (!s) s=BCryptHash(a,NULL,0,(BYTE *)"abc",3,out,sizeof(out));
    printf("vector SHA256 %08lx %d\n",(ULONG)s,!s && !memcmp(out,sha,sizeof(sha)));
    if (a) BCryptCloseAlgorithmProvider(a,0);
    a=NULL;
    s=BCryptOpenAlgorithmProvider(&a,L"AES",NULL,0);
    if (!s) s=SET(a,L"ChainingMode",BCRYPT_CHAIN_MODE_GCM);
    if (!s) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,zero,16,0);
    if (!s) s=BCryptEncrypt(k,zero,16,&b,NULL,0,out,sizeof(out),&n,0);
    printf("vector GCM %08lx %d\n",(ULONG)s,!s && n==16 && !memcmp(out,ct,16) && !memcmp(tag,mac,16));
    if (k) BCryptDestroyKey(k);
    if (a) BCryptCloseAlgorithmProvider(a,0);
    a=NULL; k=NULL;
    s=BCryptOpenAlgorithmProvider(&a,L"AES-CMAC",NULL,0);
    if (!s) s=BCryptHash(a,aes,16,NULL,0,out,16);
    printf("vector CMAC %08lx %d\n",(ULONG)s,!s && !memcmp(out,cmac,16));
    if (a) BCryptCloseAlgorithmProvider(a,0);
    a=NULL;
    s=BCryptOpenAlgorithmProvider(&a,L"RC2",NULL,0);
    if (!s) s=SET(a,L"ChainingMode",BCRYPT_CHAIN_MODE_ECB);
    if (!s) s=BCryptGenerateSymmetricKey(a,&k,NULL,0,zero,8,0);
    if (!s) s=SET(k,L"EffectiveKeyLength",bits);
    if (!s) s=BCryptEncrypt(k,zero,8,NULL,NULL,0,out,sizeof(out),&n,0);
    printf("vector RC2 %08lx %d\n",(ULONG)s,!s && n==8 && !memcmp(out,rc2,8));
    if (k) BCryptDestroyKey(k);
    if (a) BCryptCloseAlgorithmProvider(a,0);
}

int main(int argc,char **argv)
{
    const char *part=argc>1?argv[1]:"all";
    int all=!strcmp(part,"all");
    setvbuf(stdout,NULL,_IONBF,0);
    for (unsigned i=0;i<sizeof(msg);i++) msg[i]=3+i*7;
    for (unsigned i=0;i<sizeof(key);i++) key[i]=i+1;
#define RUN(f) if (all || !strcmp(part,#f)) f()
    RUN(properties); RUN(pseudo); RUN(algorithms); RUN(hashes); RUN(kdfs); RUN(curves);
    if (all || !strcmp(part,"rsa")) rsa(0);
    if (all || !strcmp(part,"pkcs8")) pkcs8(0);
    RUN(ciphers); RUN(auth); RUN(chunks); RUN(vectors);
    if (all || !strcmp(part,"wrap")) wrap(0);
    if (all || !strcmp(part,"dpapi")) dpapi(0);
    if (all || !strcmp(part,"capi")) capi(0);
    RUN(providers);
    if (!strcmp(part,"imports")) { rsa(1); wrap(1); pkcs8(1); more_blobs(); dpapi(1); capi(1); }
    if (!strcmp(part,"bench")) bench();
    return 0;
}
