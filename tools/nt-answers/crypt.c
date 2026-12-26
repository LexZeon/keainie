/* SPDX-License-Identifier: MIT
   借来的 bcrypt 靠外面的库算的那些：散列、对称、非对称、密钥协商。给定的数，答案定死；随机的只看自己验不验得过。
   库：-lbcrypt -lcrypt32 */
#include <windows.h>
#include <bcrypt.h>
#include <stdio.h>
static void hex(const char *name, NTSTATUS st, const BYTE *p, ULONG n)
{
    ULONG h = 2166136261u;
    printf("%s %08lx %lu ", name, (ULONG)st, n);
    if (st) { printf("-\n"); fflush(stdout); return; }
    for (ULONG i = 0; i < n; i++) { h = (h ^ p[i]) * 16777619u; if (i < 16) printf("%02x", p[i]); }
    printf(" %08lx\n", h), fflush(stdout);
}
static const WCHAR *hashes[] = { L"MD2", L"MD4", L"MD5", L"SHA1", L"SHA256", L"SHA384", L"SHA512", L"SHA3-256", L"SHA3-384", L"SHA3-512", L"AES-CMAC" };
int main(int argc, char **argv)
{
    BYTE text[1000], out[1200], key[32], iv[16], tag[16];
    char name[100];
    ULONG got;
    for (int i = 0; i < 1000; i++) text[i] = (BYTE)(i * 7 + 3);
    for (int i = 0; i < 32; i++) key[i] = (BYTE)(i + 1);
    for (unsigned i = 0; i < sizeof(hashes) / sizeof(*hashes); i++) for (int mac = 0; mac < 2; mac++) {
        BCRYPT_ALG_HANDLE a = 0; BCRYPT_HASH_HANDLE h = 0; ULONG n = 0, c;
        NTSTATUS st = BCryptOpenAlgorithmProvider(&a, hashes[i], 0, mac ? BCRYPT_ALG_HANDLE_HMAC_FLAG : 0);
        if (!st) BCryptGetProperty(a, BCRYPT_HASH_LENGTH, (BYTE *)&n, 4, &c, 0);
        if (!st) st = BCryptCreateHash(a, &h, 0, 0, mac ? key : 0, mac ? 32 : 0, 0);
        if (!st) st = BCryptHashData(h, text, 1000, 0);
        if (!st) st = BCryptFinishHash(h, out, n, 0);
        sprintf(name, "%s_%ls", mac ? "hmac" : "hash", hashes[i]), hex(name, st, out, n);
        if (h) BCryptDestroyHash(h);
        if (a) BCryptCloseAlgorithmProvider(a, 0);
    }
    static const struct { const WCHAR *alg, *mode; ULONG key, block; } ciphers[] = {
        { L"AES", BCRYPT_CHAIN_MODE_CBC, 16, 16 }, { L"AES", BCRYPT_CHAIN_MODE_CBC, 32, 16 }, { L"AES", BCRYPT_CHAIN_MODE_ECB, 24, 16 },
        { L"AES", BCRYPT_CHAIN_MODE_CFB, 16, 16 }, { L"AES", BCRYPT_CHAIN_MODE_GCM, 16, 16 }, { L"AES", BCRYPT_CHAIN_MODE_GCM, 32, 16 },
        { L"AES", BCRYPT_CHAIN_MODE_CCM, 16, 16 }, { L"3DES", BCRYPT_CHAIN_MODE_CBC, 24, 8 }, { L"3DES", BCRYPT_CHAIN_MODE_ECB, 24, 8 }, { L"DES", BCRYPT_CHAIN_MODE_CBC, 8, 8 },
        { L"RC2", BCRYPT_CHAIN_MODE_CBC, 16, 8 }, { L"RC4", BCRYPT_CHAIN_MODE_NA, 16, 1 }, { L"CHACHA20_POLY1305", 0, 32, 1 } };
    for (unsigned i = 0; i < sizeof(ciphers) / sizeof(*ciphers); i++) for (int back = 0; back < 2; back++) {
        BCRYPT_ALG_HANDLE a = 0; BCRYPT_KEY_HANDLE k = 0;
        BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO info;
        int auth = !ciphers[i].mode || !lstrcmpW(ciphers[i].mode, BCRYPT_CHAIN_MODE_GCM) || !lstrcmpW(ciphers[i].mode, BCRYPT_CHAIN_MODE_CCM);
        NTSTATUS st = BCryptOpenAlgorithmProvider(&a, ciphers[i].alg, 0, 0);
        if (!st && ciphers[i].mode) st = BCryptSetProperty(a, BCRYPT_CHAINING_MODE, (BYTE *)ciphers[i].mode, (lstrlenW(ciphers[i].mode) + 1) * 2, 0);
        if (!st) st = BCryptGenerateSymmetricKey(a, &k, 0, 0, key, ciphers[i].key, 0);
        for (int j = 0; j < 16; j++) iv[j] = (BYTE)(j * 3);
        BCRYPT_INIT_AUTH_MODE_INFO(info);
        info.pbNonce = iv, info.cbNonce = 12, info.pbTag = tag, info.cbTag = 16, info.pbAuthData = text, info.cbAuthData = 20;
        int stream = ciphers[i].block == 1;
        got = 0;
        if (!st && !back) st = BCryptEncrypt(k, text, 960, auth ? &info : 0, auth || stream ? 0 : iv, auth || stream ? 0 : ciphers[i].block, out, 1200, &got, 0);
        if (!st && back) {
            BYTE mid[1200]; ULONG m;
            st = BCryptEncrypt(k, text, 960, auth ? &info : 0, auth || stream ? 0 : iv, auth || stream ? 0 : ciphers[i].block, mid, 1200, &m, 0);
            for (int j = 0; j < 16; j++) iv[j] = (BYTE)(j * 3);
            if (!st && !lstrcmpW(ciphers[i].alg, L"RC4")) BCryptDestroyKey(k), BCryptGenerateSymmetricKey(a, &k, 0, 0, key, ciphers[i].key, 0);
            if (!st) st = BCryptDecrypt(k, mid, m, auth ? &info : 0, auth || stream ? 0 : iv, auth || stream ? 0 : ciphers[i].block, out, 1200, &got, 0);
            if (!st && memcmp(out, text, 960)) st = 1;
        }
        sprintf(name, "%s_%ls_%ls_%lu", back ? "back" : "cipher", ciphers[i].alg, ciphers[i].mode ? ciphers[i].mode + 12 : L"-", ciphers[i].key * 8), hex(name, st, out, got);
        if (auth && !back) sprintf(name, "tag_%ls_%lu_%u", ciphers[i].alg, ciphers[i].key * 8, i), hex(name, st, tag, 16);
        if (k) BCryptDestroyKey(k);
        if (a) BCryptCloseAlgorithmProvider(a, 0);
    }
    {
        BCRYPT_ALG_HANDLE a = 0;
        NTSTATUS st = BCryptOpenAlgorithmProvider(&a, L"SHA256", 0, BCRYPT_ALG_HANDLE_HMAC_FLAG);
        if (!st) st = BCryptDeriveKeyPBKDF2(a, key, 16, text, 20, 1000, out, 40, 0);
        hex("pbkdf2", st, out, 40);
    }
    static const struct { const WCHAR *alg; ULONG bits; int kind; } pairs[] = { { L"RSA", 1024, 0 }, { L"RSA", 2048, 0 }, { L"RSA", 3072, 0 }, { L"DSA", 1024, 1 }, { L"ECDSA_P256", 256, 1 },
        { L"ECDSA_P384", 384, 1 }, { L"ECDSA_P521", 521, 1 }, { L"ECDH_P256", 256, 2 }, { L"ECDH_P384", 384, 2 }, { L"ECDH_P521", 521, 2 }, { L"DH", 1024, 2 }, { L"DH", 2048, 2 } };
    for (unsigned i = 0; i < sizeof(pairs) / sizeof(*pairs); i++) {
        BCRYPT_ALG_HANDLE a = 0; BCRYPT_KEY_HANDLE k = 0;
        BYTE digest[32]; ULONG n = 0;
        BCRYPT_PKCS1_PADDING_INFO pad = { BCRYPT_SHA256_ALGORITHM };
        BCRYPT_PSS_PADDING_INFO pss = { BCRYPT_SHA256_ALGORITHM, 32 };
        BCRYPT_OAEP_PADDING_INFO oaep = { BCRYPT_SHA256_ALGORITHM, 0, 0 };
        for (int j = 0; j < 32; j++) digest[j] = (BYTE)(j * 9);
        NTSTATUS st = BCryptOpenAlgorithmProvider(&a, pairs[i].alg, 0, 0);
        if (!st) st = BCryptGenerateKeyPair(a, &k, pairs[i].bits, 0);
        if (!st) st = BCryptFinalizeKeyPair(k, 0);
        printf("pair_%ls_%lu make %08lx\n", pairs[i].alg, pairs[i].bits, (ULONG)st);
        if (st) continue;
        if (pairs[i].kind < 2) {
            int len = pairs[i].alg[0] == 'D' ? 20 : 32;
            st = BCryptSignHash(k, pairs[i].kind ? 0 : (void *)&pad, digest, len, out, 1200, &n, pairs[i].kind ? 0 : BCRYPT_PAD_PKCS1);
            NTSTATUS v = BCryptVerifySignature(k, pairs[i].kind ? 0 : (void *)&pad, digest, len, out, n, pairs[i].kind ? 0 : BCRYPT_PAD_PKCS1);
            out[5] ^= 1;
            NTSTATUS bad = BCryptVerifySignature(k, pairs[i].kind ? 0 : (void *)&pad, digest, len, out, n, pairs[i].kind ? 0 : BCRYPT_PAD_PKCS1);
            printf("pair_%ls_%lu sign %08lx %lu check %08lx changed %08lx\n", pairs[i].alg, pairs[i].bits, (ULONG)st, n, (ULONG)v, (ULONG)bad);
            if (!pairs[i].kind) {
                st = BCryptSignHash(k, &pss, digest, 32, out, 1200, &n, BCRYPT_PAD_PSS);
                v = BCryptVerifySignature(k, &pss, digest, 32, out, n, BCRYPT_PAD_PSS);
                printf("pair_%ls_%lu pss %08lx %lu check %08lx\n", pairs[i].alg, pairs[i].bits, (ULONG)st, n, (ULONG)v);
                BYTE back[400]; ULONG m = 0;
                st = BCryptEncrypt(k, digest, 32, &pad, 0, 0, out, 1200, &n, BCRYPT_PAD_PKCS1);
                v = BCryptDecrypt(k, out, n, &pad, 0, 0, back, 400, &m, BCRYPT_PAD_PKCS1);
                printf("pair_%ls_%lu seal %08lx %lu open %08lx %lu %d\n", pairs[i].alg, pairs[i].bits, (ULONG)st, n, (ULONG)v, m, memcmp(back, digest, 32));
                st = BCryptEncrypt(k, digest, 32, &oaep, 0, 0, out, 1200, &n, BCRYPT_PAD_OAEP);
                v = BCryptDecrypt(k, out, n, &oaep, 0, 0, back, 400, &m, BCRYPT_PAD_OAEP);
                printf("pair_%ls_%lu oaep %08lx %lu open %08lx %lu %d\n", pairs[i].alg, pairs[i].bits, (ULONG)st, n, (ULONG)v, m, memcmp(back, digest, 32));
            }
        } else {
            BCRYPT_SECRET_HANDLE s = 0; ULONG m = 0;
            st = BCryptSecretAgreement(k, k, &s, 0);
            NTSTATUS d = st ? st : BCryptDeriveKey(s, BCRYPT_KDF_HASH, 0, out, 100, &m, 0);
            printf("pair_%ls_%lu agree %08lx derive %08lx %lu\n", pairs[i].alg, pairs[i].bits, (ULONG)st, (ULONG)d, m);
        }
        fflush(stdout);
        BCryptDestroyKey(k), BCryptCloseAlgorithmProvider(a, 0);
    }
    if (argc > 1) { /* 快慢：只在自己这里比前后，不和真 Windows 比 */
        LARGE_INTEGER f, x, y;
        static BYTE big[1 << 20], res[(1 << 20) + 64];
        QueryPerformanceFrequency(&f);
        (void)argv;
        for (int w = 0; w < 5; w++) {
            BCRYPT_ALG_HANDLE a = 0; BCRYPT_KEY_HANDLE k = 0; BCRYPT_HASH_HANDLE h;
            static const char *what[] = { "sha256_mb", "aes128cbc_mb", "aes256gcm_mb", "rsa2048_sign", "p256_sign" };
            int rounds = w < 3 ? 60 : 100;
            BYTE d[32] = { 1 }; ULONG n; BCRYPT_PKCS1_PADDING_INFO pad = { BCRYPT_SHA256_ALGORITHM };
            BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO info;
            BCryptOpenAlgorithmProvider(&a, w == 0 ? L"SHA256" : w < 3 ? L"AES" : w == 3 ? L"RSA" : L"ECDSA_P256", 0, 0);
            if (w == 2) BCryptSetProperty(a, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_GCM, sizeof(BCRYPT_CHAIN_MODE_GCM), 0);
            if (w == 1 || w == 2) BCryptGenerateSymmetricKey(a, &k, 0, 0, key, w == 1 ? 16 : 32, 0);
            if (w > 2) BCryptGenerateKeyPair(a, &k, w == 3 ? 2048 : 256, 0), BCryptFinalizeKeyPair(k, 0);
            QueryPerformanceCounter(&x);
            for (int r = 0; r < rounds; r++) {
                if (w == 0) BCryptCreateHash(a, &h, 0, 0, 0, 0, 0), BCryptHashData(h, big, sizeof(big), 0), BCryptFinishHash(h, d, 32, 0), BCryptDestroyHash(h);
                if (w == 1) BCryptEncrypt(k, big, sizeof(big), 0, iv, 16, res, sizeof(res), &n, 0);
                if (w == 2) { BCRYPT_INIT_AUTH_MODE_INFO(info); info.pbNonce = iv, info.cbNonce = 12, info.pbTag = tag, info.cbTag = 16; BCryptEncrypt(k, big, sizeof(big), &info, 0, 0, res, sizeof(res), &n, 0); }
                if (w == 3) BCryptSignHash(k, &pad, d, 32, res, 1200, &n, BCRYPT_PAD_PKCS1);
                if (w == 4) BCryptSignHash(k, 0, d, 32, res, 1200, &n, 0);
            }
            QueryPerformanceCounter(&y);
            printf("info_%s %.1f us\n", what[w], (y.QuadPart - x.QuadPart) * 1e6 / f.QuadPart / rounds);
        }
    }
    return 0;
}
