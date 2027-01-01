// SPDX-License-Identifier: MIT
// 系统 TLS（schannel）拆开一段段的规矩：同一个进程里两头对接，把加过密的字节一截一截喂给 DecryptMessage。
// 起因：程序库（Rust 的 schannel、各种下载器）照「还差多少」再去收，答错就一直等下去。
// 用法：tlsparts <12|13|12c>-<段名>；段：sizes short two odd end big hello switches box（12c 是关掉 GCM；13 在 Windows 10 上不开，只在真机上看）
#define SECURITY_WIN32
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <windows.h>
#include <wincrypt.h>
#include <security.h>
#define SCHANNEL_USE_BLACKLISTS
#include <winternl.h>
#include <schannel.h>
#ifndef SP_PROT_TLS1_3
#define SP_PROT_TLS1_3 0x3000
#endif

static CredHandle client_cred, server_cred;
static CtxtHandle client, server;
static SecPkgContext_StreamSizes sizes;
static int thirteen, chained;

static PCCERT_CONTEXT make_cert(void)
{
    static WCHAR box[] = L"keainie-tlsparts";
    BYTE name[64];
    DWORD size = sizeof(name);
    CERT_NAME_BLOB blob;
    CRYPT_KEY_PROV_INFO info = {0};
    HCRYPTPROV prov = 0;
    HCRYPTKEY key = 0;
    PCCERT_CONTEXT cert;

    CryptAcquireContextW(&prov, box, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, CRYPT_DELETEKEYSET);
    if (!CryptAcquireContextW(&prov, box, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, CRYPT_NEWKEYSET)) printf("盒子 %lx\n", GetLastError());
    if (!CryptGenKey(prov, AT_KEYEXCHANGE, (2048u << 16) | CRYPT_EXPORTABLE, &key)) printf("钥匙 %lx\n", GetLastError());
    if (!CertStrToNameW(X509_ASN_ENCODING, L"CN=localhost", CERT_X500_NAME_STR, NULL, name, &size, NULL)) printf("名字 %lx\n", GetLastError());
    blob.cbData = size;
    blob.pbData = name;
    info.pwszContainerName = box;
    info.pwszProvName = (WCHAR *)MS_ENH_RSA_AES_PROV_W;
    info.dwProvType = PROV_RSA_AES;
    info.dwKeySpec = AT_KEYEXCHANGE;
    cert = CertCreateSelfSignCertificate(0, &blob, 0, &info, NULL, NULL, NULL, NULL);
    if (!cert) printf("证书 %lx\n", GetLastError());
    CryptDestroyKey(key);
    CryptReleaseContext(prov, 0);
    return cert;
}

// 钥匙盒子：一个把手里生成的，另一个把手看不看得到，放不放手都问
static void box(void)
{
    static WCHAR name[] = L"keainie-tlsparts-box";
    HCRYPTPROV a = 0, b = 0;
    HCRYPTKEY one = 0, two = 0;
    BYTE first[1000], second[1000];
    DWORD n, m;
    int i;

    CryptAcquireContextW(&a, name, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, CRYPT_DELETEKEYSET);
    printf("建 %d\n", CryptAcquireContextW(&a, name, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, CRYPT_NEWKEYSET));
    printf("早开的 %d\n", CryptAcquireContextW(&b, name, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, 0));
    SetLastError(0);
    printf("还没有 %d", CryptGetUserKey(b, AT_KEYEXCHANGE, &two));
    printf(" %lx\n", GetLastError());
    for (i = 0; i < 2; ++i)
    {
        HCRYPTPROV c = 0;
        printf("第 %d 把 %d\n", i, CryptGenKey(a, AT_KEYEXCHANGE, (1024u << 16) | CRYPT_EXPORTABLE, &one));
        n = sizeof(first);
        CryptExportKey(one, 0, PUBLICKEYBLOB, 0, first, &n);
        SetLastError(0);
        printf("早开的看得到 %d", CryptGetUserKey(b, AT_KEYEXCHANGE, &two));
        m = sizeof(second);
        printf(" 一样 %d\n", two && CryptExportKey(two, 0, PUBLICKEYBLOB, 0, second, &m) && m == n && !memcmp(first, second, n));
        printf("新开的 %d", CryptAcquireContextW(&c, name, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, 0));
        two = 0;
        printf(" 看得到 %d", CryptGetUserKey(c, AT_KEYEXCHANGE, &two));
        m = sizeof(second);
        printf(" 一样 %d\n", two && CryptExportKey(two, 0, PUBLICKEYBLOB, 0, second, &m) && m == n && !memcmp(first, second, n));
        CryptDestroyKey(two);
        CryptReleaseContext(c, 0);
        two = 0;
        CryptDestroyKey(one);
    }
    // 早开的那个放手，不该把旧的写回去
    printf("放手 %d\n", CryptReleaseContext(b, 0));
    CryptAcquireContextW(&b, name, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, 0);
    m = sizeof(second);
    two = 0;
    printf("放手以后看得到 %d", CryptGetUserKey(b, AT_KEYEXCHANGE, &two));
    printf(" 一样 %d\n", two && CryptExportKey(two, 0, PUBLICKEYBLOB, 0, second, &m) && m == n && !memcmp(first, second, n));
    CryptReleaseContext(a, 0);
    CryptReleaseContext(b, 0);
    printf("删 %d\n", CryptAcquireContextW(&a, name, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, CRYPT_DELETEKEYSET));
}

// 关掉各版协议：给不给凭据
static void switches(PCCERT_CONTEXT cert)
{
    static const DWORD all[] = {0, SP_PROT_TLS1_2, ~SP_PROT_TLS1_2, ~0u, SP_PROT_SSL3 | SP_PROT_TLS1_0 | SP_PROT_TLS1_1};
    unsigned int i, side;

    for (i = 0; i < sizeof(all) / sizeof(*all); ++i) for (side = 0; side < 2; ++side)
    {
        SCH_CREDENTIALS cred = {0};
        TLS_PARAMETERS tls = {0};
        CredHandle handle;
        TimeStamp when;
        SECURITY_STATUS status;
        cred.dwVersion = SCH_CREDENTIALS_VERSION;
        if (side) { cred.cCreds = 1; cred.paCred = &cert; }
        cred.cTlsParameters = 1;
        cred.pTlsParameters = &tls;
        tls.grbitDisabledProtocols = all[i];
        status = AcquireCredentialsHandleW(NULL, (WCHAR *)UNISP_NAME_W, side ? SECPKG_CRED_INBOUND : SECPKG_CRED_OUTBOUND, NULL, &cred, NULL, NULL, &handle, &when);
        printf("%s关 %lx：%lx\n", side ? "服务" : "客户", all[i], (long)status);
        if (!status) FreeCredentialsHandle(&handle);
    }
}

static SECURITY_STATUS creds(PCCERT_CONTEXT cert, CredHandle *out, int is_server)
{
    SCH_CREDENTIALS all = {0};
    TLS_PARAMETERS tls = {0};
    TimeStamp when;

    all.dwVersion = SCH_CREDENTIALS_VERSION;
    if (is_server) { all.cCreds = 1; all.paCred = &cert; }
    all.dwFlags = is_server ? 0 : SCH_CRED_MANUAL_CRED_VALIDATION | SCH_CRED_NO_DEFAULT_CREDS;
    all.cTlsParameters = 1;
    all.pTlsParameters = &tls;
    if (chained)
    {
        // 只留 CBC：把 GCM 那些关掉
        static UNICODE_STRING modes[3], aes;
        static CRYPTO_SETTINGS off[2];
        static UNICODE_STRING chacha;
        RtlInitUnicodeString(&aes, L"AES");
        RtlInitUnicodeString(&modes[0], L"ChainingModeGCM");
        RtlInitUnicodeString(&modes[1], L"ChainingModeCCM");
        RtlInitUnicodeString(&chacha, L"CHACHA20_POLY1305");
        off[0].eAlgorithmUsage = off[1].eAlgorithmUsage = TlsParametersCngAlgUsageCipher;
        off[0].strCngAlgId = aes;
        off[0].cChainingModes = 2;
        off[0].rgstrChainingModes = modes;
        off[1].strCngAlgId = chacha;
        tls.cDisabledCrypto = 2;
        tls.pDisabledCrypto = off;
    }
    tls.grbitDisabledProtocols = ~(DWORD)(thirteen ? SP_PROT_TLS1_3 : SP_PROT_TLS1_2);
    return AcquireCredentialsHandleW(NULL, (WCHAR *)UNISP_NAME_W, is_server ? SECPKG_CRED_INBOUND : SECPKG_CRED_OUTBOUND,
            NULL, &all, NULL, NULL, out, &when);
}

#define ASK (ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_CONFIDENTIALITY | ISC_REQ_STREAM | ISC_REQ_SEQUENCE_DETECT | ISC_REQ_REPLAY_DETECT)
#define GIVE (ASC_REQ_ALLOCATE_MEMORY | ASC_REQ_CONFIDENTIALITY | ASC_REQ_STREAM | ASC_REQ_SEQUENCE_DETECT | ASC_REQ_REPLAY_DETECT)
static const char *buffer_name(ULONG type);

static BYTE to_server[65536], to_client[65536];
static ULONG server_has, client_has;

// 一头走一步：吃掉 in 里的，写到 out 里
static SECURITY_STATUS step(int is_server, int first)
{
    BYTE *in = is_server ? to_server : to_client, *out = is_server ? to_client : to_server;
    ULONG *in_has = is_server ? &server_has : &client_has, *out_has = is_server ? &client_has : &server_has, got;
    SecBuffer ins[2] = {{*in_has, SECBUFFER_TOKEN, in}, {0, SECBUFFER_EMPTY, NULL}}, outs[1] = {{0, SECBUFFER_TOKEN, NULL}};
    SecBufferDesc ind = {SECBUFFER_VERSION, 2, ins}, outd = {SECBUFFER_VERSION, 1, outs};
    SECURITY_STATUS status;
    TimeStamp when;

    if (is_server)
        status = AcceptSecurityContext(&server_cred, first ? NULL : &server, &ind, GIVE, 0, &server, &outd, &got, &when);
    else
        status = InitializeSecurityContextW(&client_cred, first ? NULL : &client, (WCHAR *)L"localhost", ASK, 0, 0,
                first ? NULL : &ind, 0, &client, &outd, &got, &when);
    if (outs[0].cbBuffer && outs[0].pvBuffer)
    {
        memcpy(out + *out_has, outs[0].pvBuffer, outs[0].cbBuffer);
        *out_has += outs[0].cbBuffer;
        FreeContextBuffer(outs[0].pvBuffer);
    }
    if (status == SEC_E_INCOMPLETE_MESSAGE) return status;
    if (!first || is_server)
    {
        ULONG left = ins[1].BufferType == SECBUFFER_EXTRA ? ins[1].cbBuffer : 0;
        memmove(in, in + *in_has - left, left);
        *in_has = left;
    }
    return status;
}

static int join(void)
{
    SECURITY_STATUS c = step(0, 1), s = SEC_I_CONTINUE_NEEDED;
    int first = 1, i;

    for (i = 0; i < 12 && (c != SEC_E_OK || s != SEC_E_OK); ++i)
    {
        if (server_has && s != SEC_E_OK) { s = step(1, first); first = 0; if (s < 0 && s != SEC_E_INCOMPLETE_MESSAGE) { printf("服务那头 %lx\n", (long)s); return 0; } }
        if (client_has && c != SEC_E_OK) { c = step(0, 0); if (c < 0 && c != SEC_E_INCOMPLETE_MESSAGE) { printf("客户那头 %lx\n", (long)c); return 0; } }
    }
    if (c != SEC_E_OK || s != SEC_E_OK) { printf("没接上 %lx %lx\n", (long)c, (long)s); return 0; }
    return 1;
}

static const char *buffer_name(ULONG type)
{
    static char other[16];
    switch (type)
    {
    case SECBUFFER_EMPTY: return "空";
    case SECBUFFER_DATA: return "数据";
    case SECBUFFER_TOKEN: return "令牌";
    case SECBUFFER_MISSING: return "差";
    case SECBUFFER_EXTRA: return "多";
    case SECBUFFER_STREAM_TRAILER: return "尾";
    case SECBUFFER_STREAM_HEADER: return "头";
    case SECBUFFER_ALERT: return "警报";
    }
    sprintf(other, "%lu", type);
    return other;
}

// 服务那头把 size 个字节加密，接在 to 后面，答一共多长
static ULONG seal(BYTE *to, ULONG size, BYTE fill)
{
    SecBuffer b[4] = {{sizes.cbHeader, SECBUFFER_STREAM_HEADER, to}, {size, SECBUFFER_DATA, to + sizes.cbHeader},
        {sizes.cbTrailer, SECBUFFER_STREAM_TRAILER, to + sizes.cbHeader + size}, {0, SECBUFFER_EMPTY, NULL}};
    SecBufferDesc d = {SECBUFFER_VERSION, 4, b};
    SECURITY_STATUS status;

    memset(to + sizes.cbHeader, fill, size);
    status = EncryptMessage(&server, 0, &d, 0);
    if (status) { printf("加密 %lx\n", (long)status); return 0; }
    return b[0].cbBuffer + b[1].cbBuffer + b[2].cbBuffer;
}

// 客户那头拆 has 个字节。起点相对 data 写
static SECURITY_STATUS open_it(const char *what, BYTE *data, ULONG has, int count, int quiet)
{
    SecBuffer b[6] = {{has, SECBUFFER_DATA, data}};
    SecBufferDesc d = {SECBUFFER_VERSION, count, b};
    SECURITY_STATUS status;
    int i;

    for (i = 1; i < count; ++i) b[i].BufferType = SECBUFFER_EMPTY;
    status = DecryptMessage(&client, &d, 0, NULL);
    if (quiet) return status;
    printf("%s：%08lx", what, (long)status);
    for (i = 0; i < count; ++i)
    {
        printf(" %s%lu", buffer_name(b[i].BufferType), b[i].cbBuffer);
        if (b[i].pvBuffer && b[i].BufferType != SECBUFFER_MISSING && b[i].cbBuffer) printf("@%d", (int)((BYTE *)b[i].pvBuffer - data));
    }
    for (i = 0; i < count; ++i)
        if (!status && b[i].BufferType == SECBUFFER_DATA && b[i].cbBuffer) printf(" 头一个 %02x", *(BYTE *)b[i].pvBuffer);
    printf("\n");
    return status;
}

int main(int argc, char **argv)
{
    static BYTE wire[200000], copy[200000];
    char both[32] = "12-sizes", *what;
    SECURITY_STATUS status;
    PCCERT_CONTEXT cert;
    ULONG n, m, i;
    char line[64];

    setvbuf(stdout, NULL, _IONBF, 0);
    SetConsoleOutputCP(65001);
    if (argc > 1) lstrcpynA(both, argv[1], sizeof(both));
    if (!(what = strchr(both, '-'))) return 1;
    *what++ = 0;
    thirteen = !strcmp(both, "13");
    chained = !strcmp(both, "12c");
    if (!strcmp(what, "box")) { box(); goto done; }
    cert = make_cert();
    if (!strcmp(what, "switches")) { switches(cert); goto done; }
    if ((status = creds(cert, &server_cred, 1))) printf("服务凭据 %lx\n", (long)status);
    if ((status = creds(NULL, &client_cred, 0))) printf("客户凭据 %lx\n", (long)status);

    if (!strcmp(what, "hello"))
    {
        // 握手那几步里也是一截一截喂
        ULONG whole, cuts[] = {0, 1, 4, 5, 6, 7, 8, 9, 10, 11, 12, 40};
        step(0, 1);
        whole = server_has;
        for (i = 0; i < sizeof(cuts) / sizeof(*cuts); ++i)
        {
            SecBuffer ins[2] = {{cuts[i], SECBUFFER_TOKEN, copy}, {0, SECBUFFER_EMPTY, NULL}}, outs[1] = {{0, SECBUFFER_TOKEN, NULL}};
            SecBufferDesc ind = {SECBUFFER_VERSION, 2, ins}, outd = {SECBUFFER_VERSION, 1, outs};
            CtxtHandle one = {0};
            TimeStamp when;
            ULONG got;
            memset(copy, 0xee, sizeof(copy));
            memcpy(copy, to_server, cuts[i]);
            status = AcceptSecurityContext(&server_cred, NULL, &ind, GIVE, 0, &one, &outd, &got, &when);
            printf("开头 %lu：%08lx %s%d %s%d\n", cuts[i], (long)status, buffer_name(ins[0].BufferType),
                    (int)(ins[0].cbBuffer - cuts[i]), buffer_name(ins[1].BufferType),
                    ins[1].BufferType == SECBUFFER_MISSING && cuts[i] >= 5 ? (int)(ins[1].cbBuffer + cuts[i] - whole) : (int)ins[1].cbBuffer);
        }
        goto done;
    }
    if (!join()) goto done;
    QueryContextAttributesW(&server, SECPKG_ATTR_STREAM_SIZES, &sizes);
    // 1.3 版接上以后服务那头还会送票：先拆掉
    for (i = 0; i < 4 && client_has; ++i)
    {
        SecBuffer b[4] = {{client_has, SECBUFFER_DATA, to_client}, {0, SECBUFFER_EMPTY}, {0, SECBUFFER_EMPTY}, {0, SECBUFFER_EMPTY}};
        SecBufferDesc d = {SECBUFFER_VERSION, 4, b};
        status = DecryptMessage(&client, &d, 0, NULL);
        for (m = 1; m < 4; ++m) if (b[m].BufferType == SECBUFFER_EXTRA) break;
        if (!strcmp(what, "sizes")) printf("票：%08lx 有剩的 %d\n", (long)status, m < 4);
        if (status != SEC_I_RENEGOTIATE || m == 4) break;
        memmove(to_client, b[m].pvBuffer, b[m].cbBuffer);
        client_has = b[m].cbBuffer;
        status = step(0, 0);
        if (!strcmp(what, "sizes")) printf("交回去：%08lx 还剩 %d\n", (long)status, client_has > 0);
    }
    client_has = server_has = 0;

    if (!strcmp(what, "sizes"))
    {
        static const ULONG all[] = {0, 1, 100, 16384};
        printf("两头的大小：头 %lu 尾 %lu 最多 %lu 几块 %lu 块长 %lu\n", sizes.cbHeader, sizes.cbTrailer, sizes.cbMaximumMessage, sizes.cBuffers, sizes.cbBlockSize);
        for (i = 0; i < 4; ++i)
        {
            n = seal(wire, all[i], 0x41 + i);
            sprintf(line, "%lu 个写成 %lu", all[i], n);
            open_it(line, wire, n, 4, 0);
        }
    }
    else if (!strcmp(what, "short"))
    {
        // 后面放脏东西，看答的「还差多少」是不是从脏东西里读的
        static const int cuts[] = {0, 1, 2, 3, 4, 5, 6, 7, 30, -2, -1};
        n = seal(wire, 1000, 0x42);
        for (i = 0; i < sizeof(cuts) / sizeof(*cuts); ++i)
        {
            int dirt;
            for (dirt = 0; dirt < 2; ++dirt)
            {
                m = cuts[i] < 0 ? n + cuts[i] : (ULONG)cuts[i];
                memset(copy, dirt ? 0xee : 0, n + 64);
                memcpy(copy, wire, m);
                sprintf(line, "%lu 里给 %lu%s", n, m, dirt ? "（后面脏）" : "");
                open_it(line, copy, m, 4, 0);
            }
        }
        open_it("给全", wire, n, 4, 0);
    }
    else if (!strcmp(what, "two"))
    {
        // 两段、三段一起来，第二段只来了几个字节
        static const ULONG more[] = {1, 4, 5, 6, 100};
        for (i = 0; i < sizeof(more) / sizeof(*more); ++i)
        {
            n = seal(wire, 300, 0x43);
            m = seal(wire + n, 200, 0x44);
            sprintf(line, "%lu 加后面 %lu", n, more[i]);
            open_it(line, wire, n + more[i], 4, 0);
            memset(copy, 0xee, 64);
            memcpy(copy, wire + n, more[i]);
            sprintf(line, "剩的 %lu", more[i]);
            open_it(line, copy, more[i], 4, 0);
            open_it("后一段", wire + n, m, 4, 0);
        }
        n = seal(wire, 10, 0x45);
        m = seal(wire + n, 20, 0x46);
        i = seal(wire + n + m, 30, 0x47);
        open_it("三段", wire, n + m + i, 4, 0);
        open_it("剩两段", wire + n, m + i, 4, 0);
        open_it("剩一段", wire + n + m, i, 4, 0);
    }
    else if (!strcmp(what, "odd"))
    {
        // 块数不对、动过一个字节
        int count;
        for (count = 1; count <= 6; ++count)
        {
            n = seal(wire, 50, 0x48);
            sprintf(line, "%d 块", count);
            if (open_it(line, wire, n, count, 0)) open_it("再拆", wire, n, 4, 0);
        }
        n = seal(wire, 50, 0x49);
        wire[n - 1] ^= 1;
        open_it("动过", wire, n, 4, 0);
    }
    else if (!strcmp(what, "end"))
    {
        // 服务那头说完了
        DWORD type = SCHANNEL_SHUTDOWN;
        SecBuffer b = {sizeof(type), SECBUFFER_TOKEN, &type};
        SecBufferDesc d = {SECBUFFER_VERSION, 1, &b};
        n = seal(wire, 50, 0x4a);
        printf("说完了 %lx\n", (long)ApplyControlToken(&server, &d));
        client_has = server_has = 0;
        status = step(1, 0);
        printf("送出去 %lx 有 %d\n", (long)status, client_has > 0);
        memcpy(wire + n, to_client, client_has);
        open_it("末一段带收尾", wire, n + client_has, 4, 0);
        for (i = 1; i < 6 && i < client_has; i += 3)
        {
            memset(copy, 0xee, 64);
            memcpy(copy, wire + n, i);
            sprintf(line, "收尾 %lu 里给 %lu", client_has, i);
            open_it(line, copy, i, 4, 0);
        }
        open_it("收尾", wire + n, client_has, 4, 0);
        open_it("收尾以后", wire + n, client_has, 4, 0);
    }
    else if (!strcmp(what, "big"))
    {
        // 一百段连着，照程序库那样收一截拆一截，每次收的长短不同
        // 空的一段 GnuTLS 不写，所以从 1 个字节起
        ULONG total = 0, at = 0, have = 0, out = 0, rounds = 0, wrong = 0, chunk = 1;
        for (i = 0; i < 100; ++i) total += seal(wire + total, 1 + (i * 37) % 1500, (BYTE)i);
        while (at < total || have)
        {
            SecBuffer b[4] = {{have, SECBUFFER_DATA, copy}, {0, SECBUFFER_EMPTY}, {0, SECBUFFER_EMPTY}, {0, SECBUFFER_EMPTY}};
            SecBufferDesc d = {SECBUFFER_VERSION, 4, b};
            status = have ? DecryptMessage(&client, &d, 0, NULL) : SEC_E_INCOMPLETE_MESSAGE;
            if (status == SEC_E_INCOMPLETE_MESSAGE)
            {
                if (have && (b[1].BufferType != SECBUFFER_MISSING || b[1].cbBuffer > total - at)) ++wrong;
                if (at == total) break;
                chunk = chunk * 7 % 1987 + 1;
                m = chunk < total - at ? chunk : total - at;
                memcpy(copy + have, wire + at, m);
                at += m;
                have += m;
                continue;
            }
            if (status) { printf("第 %lu 回 %lx\n", rounds, (long)status); break; }
            ++rounds;
            for (i = 0, m = 0; i < 4; ++i)
            {
                if (b[i].BufferType == SECBUFFER_DATA) out += b[i].cbBuffer;
                if (b[i].BufferType == SECBUFFER_EXTRA) m = b[i].cbBuffer;
            }
            memmove(copy, copy + have - m, m);
            have = m;
        }
        printf("头 %lu 尾比块长 %d；", sizes.cbHeader, (int)(sizes.cbTrailer >= sizes.cbBlockSize));
        printf("拆了 %lu 段 %lu 字节，剩 %lu，说差的比还有的多 %lu 回\n", rounds, out, have, wrong);
    }
done:
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
