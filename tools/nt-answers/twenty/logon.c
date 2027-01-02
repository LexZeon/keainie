/*
 * 集成登录（NTLM、Negotiate、Kerberos）：真 Windows 怎么答。
 * 消息的样子照公开规格 MS-NLMP；摘要、签名在题里自己另算一遍来核对。
 * SPDX-License-Identifier: LGPL-2.1-or-later
 */
#define SECURITY_WIN32
#include <windows.h>
#include <sspi.h>
#include <ntsecapi.h>
#include <bcrypt.h>
#include <stdio.h>
#include <string.h>

typedef unsigned char u8;
static WCHAR machine[64], account[64];
static int explicit_login; /* 现在这场用的是给定的用户名密码 */

static unsigned rd16(const u8 *p) { return p[0] | p[1] << 8; }
static unsigned rd32(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (unsigned)p[3] << 24; }
static void wr16(u8 *p, unsigned v) { p[0] = v; p[1] = v >> 8; }
static void wr32(u8 *p, unsigned v) { wr16(p, v); wr16(p + 2, v >> 16); }

static void digest(const WCHAR *alg, const u8 *key, ULONG keylen, const u8 *a, ULONG an, const u8 *b, ULONG bn, u8 *out)
{
    BCRYPT_ALG_HANDLE h = 0; BCRYPT_HASH_HANDLE s = 0;
    BCryptOpenAlgorithmProvider(&h, alg, NULL, key ? BCRYPT_ALG_HANDLE_HMAC_FLAG : 0);
    BCryptCreateHash(h, &s, NULL, 0, (u8 *)key, keylen, 0);
    if (an) BCryptHashData(s, (u8 *)a, an, 0);
    if (bn) BCryptHashData(s, (u8 *)b, bn, 0);
    BCryptFinishHash(s, out, 16, 0);
    BCryptDestroyHash(s); BCryptCloseAlgorithmProvider(h, 0);
}
static void rc4(const u8 *key, int klen, u8 *buf, int len)
{
    u8 s[256], t; int i, j = 0, k;
    for (i = 0; i < 256; i++) s[i] = i;
    for (i = 0; i < 256; i++) { j = (j + s[i] + key[i % klen]) & 255; t = s[i]; s[i] = s[j]; s[j] = t; }
    for (i = j = k = 0; k < len; k++) { i = (i + 1) & 255; j = (j + s[i]) & 255; t = s[i]; s[i] = s[j]; s[j] = t; buf[k] ^= s[(s[i] + s[j]) & 255]; }
}
/* NTOWFv2（MS-NLMP 3.3.2） */
static void owf(const WCHAR *user, const WCHAR *pass, const WCHAR *dom, u8 *out)
{
    WCHAR up[128]; u8 h[16];
    digest(L"MD4", NULL, 0, (u8 *)pass, wcslen(pass) * 2, NULL, 0, h);
    wcscpy(up, user); CharUpperW(up); wcscat(up, dom);
    digest(L"MD5", h, 16, (u8 *)up, wcslen(up) * 2, NULL, 0, out);
}

static unsigned crc32(const u8 *p, unsigned n) { unsigned c = ~0u; int i; while (n--) { c ^= *p++; for (i = 0; i < 8; i++) c = c >> 1 ^ (c & 1 ? 0xedb88320 : 0); } return ~c; }
/* 照 MS-NLMP 3.4.4 自己算一份签名；skip＝这把流密钥以前用掉几个字节 */
static void mysign(unsigned flags, const u8 *key, int server, unsigned seq, unsigned skip, const u8 *text, unsigned n, u8 *out)
{
    static const char *m[] = { "session key to client-to-server signing key magic constant", "session key to client-to-server sealing key magic constant",
                               "session key to server-to-client signing key magic constant", "session key to server-to-client sealing key magic constant" };
    u8 sk[16], ek[16], h[16], q[4], run[1100]; memset(run, 0, sizeof(run)); wr32(q, seq); wr32(out, 1);
    if (flags & 0x80000)
    {
        digest(L"MD5", NULL, 0, key, 16, (const u8 *)m[server * 2], strlen(m[0]) + 1, sk);
        digest(L"MD5", NULL, 0, key, flags & 0x20000000 ? 16 : flags & 0x80000000 ? 7 : 5, (const u8 *)m[server * 2 + 1], strlen(m[1]) + 1, ek);
        digest(L"MD5", sk, 16, q, 4, text, n, h);
        if (flags & 0x40000000) { memcpy(run + skip, h, 8); rc4(ek, 16, run, skip + 8); memcpy(h, run + skip, 8); }
        memcpy(out + 4, h, 8); wr32(out + 12, seq);
    }
    else { wr32(run + 4, crc32(text, n)); wr32(run + 8, seq); rc4(key, 16, run, 12); wr32(out + 4, 0); memcpy(out + 8, run + 4, 8); }
}

/* 名字里跟机器走的换成说法 */
static void name(const char *what, const u8 *p, unsigned len, int wide)
{
    WCHAR s[260]; unsigned i;
    if (len > 500) { printf(" %s 长 %u", what, len); return; }
    if (wide) { memcpy(s, p, len); s[len / 2] = 0; }
    else { for (i = 0; i < len; i++) s[i] = p[i]; s[len] = 0; }
    if (!len) printf(" %s 空", what);
    else if (!lstrcmpiW(s, machine)) printf(" %s <机器>", what);
    else if (!lstrcmpiW(s, account)) printf(" %s <账号>", what);
    else printf(" %s %ls", what, s);
}
static void version(const u8 *p)
{
    OSVERSIONINFOW v = { sizeof(v) };
    LONG (WINAPI *get)(OSVERSIONINFOW *) = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "RtlGetVersion");
    get(&v);
    if (!rd32(p) && !rd32(p + 4)) printf(" 版本空");
    else printf(" 版本%s %02x%02x%02x%02x", p[0] == v.dwMajorVersion && p[1] == v.dwMinorVersion && rd16(p + 2) == v.dwBuildNumber ? "对" : "不对", p[4], p[5], p[6], p[7]);
}
static void pairs(const u8 *p, const u8 *end)
{
    unsigned id, len;
    printf("    单子");
    while (p + 4 <= end)
    {
        id = rd16(p); len = rd16(p + 2); p += 4;
        if (!id) { printf(" | 完"); break; }
        printf(" | %u", id);
        if (id == 7) printf(" 时间 %u", len);
        else if (id == 6) printf(" 标志 %x", rd32(p));
        else if (id == 8) printf(" 单机 %u 说 %u", len, rd32(p));
        else if (id == 10) { unsigned i, z = 0; for (i = 0; i < len; i++) z |= p[i]; printf(" 绑定 %u %s", len, z ? "有" : "全零"); }
        else name("", p, len, 1);
        p += len;
    }
    printf(" 剩 %d\n", (int)(end - p));
}
static const u8 *inner; static unsigned inner_len;
static const u8 *list, *listmic; static unsigned list_len; /* 壳里那张方式单子的原样、总签 */
/* 把 DER 一层层打出来：长度跟机器名走，只打样子 */
static void der(const u8 *p, unsigned n)
{
    while (n >= 2)
    {
        unsigned tag = p[0], len = p[1], head = 2, i;
        if (len & 0x80) { unsigned k = len & 0x7f; for (len = 0, i = 0; i < k; i++) len = len << 8 | p[2 + i]; head += k; }
        if (head + len > n) { printf(" 越界"); return; }
        if (tag == 6 && len != 6 && !(len == 10 && p[head + 9] == 0x0a)) { p += head + len; n -= head + len; continue; } /* 别的方式不打：我们只列会做的 */
        printf(" %02x", tag);
        if (tag == 0x30 && len > 2 && p[head] == 6) { list = p; list_len = head + len; }
        if (tag & 0x20) { printf("("); der(p + head, len); printf(")"); }
        else if (tag == 4 && len > 12 && !memcmp(p + head, "NTLMSSP", 8)) { printf("=<NTLM>"); inner = p + head; inner_len = len; }
        else if (tag == 4) { printf("=%u 字节", len); if (len == 16) listmic = p + head; if (len >= 4 && len <= 16) printf(" 头 %08x", rd32(p + head)); }
        else if (tag == 6) { static const u8 nt[] = { 0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 0x0a }, sp[] = { 0x2b, 6, 1, 5, 5, 2 }; printf(len == 10 && !memcmp(p + head, nt, 10) ? "=NTLM" : len == 6 && !memcmp(p + head, sp, 6) ? "=SPNEGO" : "=别的"); }
        else { printf("="); for (i = 0; i < len; i++) printf("%02x", p[head + i]); }
        p += head + len; n -= head + len;
    }
    if (n) printf(" 余 %u", n);
}
static void dump(const char *who, const u8 *p, unsigned n)
{
    unsigned type;
    if (n > 2 && (p[0] == 0x60 || p[0] == 0xa1)) { printf("  %s：SPNEGO", who); der(p, n); printf("\n"); if (inner) { const u8 *q = inner; inner = NULL; dump("里面", q, inner_len); } return; }
    if (n < 12 || memcmp(p, "NTLMSSP", 8)) { printf("  %s：%u 字节，不是 NTLM\n", who, n); return; }
    type = rd32(p + 8);
    printf("  %s：第 %u 种", who, type);
    if (type == 1)
    {
        unsigned ml = n >= 32 ? rd16(p + 24) : 0; /* 机器名的长短不算在内 */
        printf(" 共 %u 标志 %08x", n - ml, rd32(p + 12));
        if (n >= 32) { printf(" 域 %u@%u", rd16(p + 16), rd32(p + 20) ? rd32(p + 20) - ml : 0); if (ml) { name("机器", p + rd32(p + 28), ml, 0); printf("@%u", rd32(p + 28)); } else printf(" 机器空@%u", rd32(p + 28)); }
        if (n >= 40) version(p + 32);
        printf("\n");
    }
    else if (type == 2)
    {
        unsigned tn = rd16(p + 12), to = rd32(p + 16), in = rd16(p + 40), io = rd32(p + 44);
        printf(" 标志 %08x", rd32(p + 20)); name("名", p + to, tn, rd32(p + 20) & 1);
        printf(" 名在 %u 题%s 留 %s 单子接在名后%d", to, rd32(p + 24) | rd32(p + 28) ? "有" : "空", rd32(p + 32) | rd32(p + 36) ? "有" : "空", io == to + tn);
        if (to >= 56) version(p + 48);
        printf(" 末尾对%d\n", io + in == n);
        pairs(p + io, p + io + in);
    }
    else if (type == 3)
    {
        unsigned lm = rd16(p + 12), lo = rd32(p + 16), nt = rd16(p + 20), no = rd32(p + 24), d = rd16(p + 28), dO = rd32(p + 32),
                 u = rd16(p + 36), uo = rd32(p + 40), w = rd16(p + 44), wo = rd32(p + 48), k = rd16(p + 52), ko = rd32(p + 56), f = rd32(p + 60), i, z = 0;
        printf(" 标志 %08x", f); name("域", p + dO, d, f & 1); name("人", p + uo, u, f & 1); name("机器", p + wo, w, f & 1);
        for (i = 0; i < lm; i++) z |= p[lo + i];
        printf("\n    次序 域@%u 人@+%d 机器@+%d 旧回@+%d 新回@+%d 钥匙@+%d 旧回 %u %s 钥匙 %u", dO, (int)(uo - dO - d), (int)(wo - uo - u), (int)(lo - wo - w), (int)(no - lo - lm), (int)(ko - no - nt), lm, z ? "有" : "全零", k);
        version(p + 64);
        if (nt > 24) { const u8 *b = p + no + 16; printf(" 新回 %s %u.%u 空 %x 空 %x 尾 %x\n", "二版", b[0], b[1], rd16(b + 2) | rd32(b + 4), rd32(b + 24), nt >= 48 ? rd32(p + no + nt - 4) : 0); pairs(b + 28, p + no + nt); }
        else printf(" 新回 %u\n", nt);
    }
}

static void attrs(const char *who, CtxtHandle *c)
{
    SecPkgContext_Sizes s; SecPkgContext_Flags f; SecPkgContext_SessionKey k; SecPkgContext_NegotiationInfoW n; SecPkgContext_PackageInfoW p;
    SecPkgContext_KeyInfoW ki; SecPkgContext_NamesW nm; SecPkgContext_Lifespan l; SecPkgContext_DceInfo d; SecPkgContext_AuthorityW a; SecPkgContext_StreamSizes ss;
    SecPkgContext_PasswordExpiry pe; SecPkgContext_NativeNamesW nn;
    HANDLE t; SECURITY_STATUS r;
#define Q(a, b) (r = QueryContextAttributesW(c, a, b))
    printf("  %s", who);
    if (!Q(SECPKG_ATTR_SIZES, &s)) printf(" 大小 %lu %lu %lu %lu", s.cbMaxToken, s.cbMaxSignature, s.cbBlockSize, s.cbSecurityTrailer); else printf(" 大小 %lx", r);
    if (!Q(SECPKG_ATTR_FLAGS, &f)) printf(" 标志 %08lx", f.Flags); else printf(" 标志 %lx", r);
    if (!Q(SECPKG_ATTR_SESSION_KEY, &k)) { printf(" 钥匙 %lu", k.SessionKeyLength); FreeContextBuffer(k.SessionKey); } else printf(" 钥匙 %lx", r);
    if (!Q(SECPKG_ATTR_NEGOTIATION_INFO, &n)) { printf(" 谈成 %lu %ls", n.NegotiationState, n.PackageInfo->Name); FreeContextBuffer(n.PackageInfo); } else printf(" 谈成 %lx", r);
    if (!Q(SECPKG_ATTR_PACKAGE_INFO, &p)) { printf(" 包 %ls %08lx", p.PackageInfo->Name, p.PackageInfo->fCapabilities); FreeContextBuffer(p.PackageInfo); } else printf(" 包 %lx", r);
    if (!Q(SECPKG_ATTR_KEY_INFO, &ki)) { printf(" 算法 %ls/%ls %lu %lx %lx", ki.sSignatureAlgorithmName, ki.sEncryptAlgorithmName, ki.KeySize, ki.SignatureAlgorithm, ki.EncryptAlgorithm); } else printf(" 算法 %lx", r);
    printf("\n   ");
    if (!Q(SECPKG_ATTR_NAMES, &nm)) { WCHAR *b = wcschr(nm.sUserName, '\\'); if (b) { *b = 0; name("谁", (u8 *)nm.sUserName, wcslen(nm.sUserName) * 2, 1); name("\\", (u8 *)(b + 1), wcslen(b + 1) * 2, 1); } else name("谁", (u8 *)nm.sUserName, wcslen(nm.sUserName) * 2, 1); FreeContextBuffer(nm.sUserName); } else printf(" 谁 %lx", r);
    if (!Q(SECPKG_ATTR_LIFESPAN, &l)) printf(" 到期 %s", l.tsExpiry.HighPart == 0x7fffffff ? "从不" : "有"); else printf(" 到期 %lx", r);
    if (!Q(SECPKG_ATTR_DCE_INFO, &d)) { printf(" DCE %lu %s", d.AuthzSvc, d.pPac ? "有" : "无"); } else printf(" DCE %lx", r);
    if (!Q(SECPKG_ATTR_AUTHORITY, &a)) { printf(" 管事的 [%d]", a.sAuthorityName ? (int)wcslen(a.sAuthorityName) : -1); } else printf(" 管事的 %lx", r);
    if (!Q(SECPKG_ATTR_STREAM_SIZES, &ss)) printf(" 流 %lu %lu %lu", ss.cbHeader, ss.cbTrailer, ss.cbMaximumMessage); else printf(" 流 %lx", r);
    if (!Q(SECPKG_ATTR_PASSWORD_EXPIRY, &pe)) printf(" 密码到期 %s", pe.tsPasswordExpires.HighPart == 0x7fffffff ? "从不" : "有"); else printf(" 密码到期 %lx", r);
    memset(&nn, 0, sizeof(nn));
    if (!Q(SECPKG_ATTR_NATIVE_NAMES, &nn)) printf(" 本名 %d %d", nn.sClientName ? 1 : 0, nn.sServerName ? 1 : 0); else printf(" 本名 %lx", r);
    if (!Q(SECPKG_ATTR_ACCESS_TOKEN, &t)) printf(" 令牌 %d", t != 0); else printf(" 令牌 %lx", r);
    printf("\n");
}

static SECURITY_STATUS wrap(CtxtHandle *a, CtxtHandle *b, const char *say, ULONG seq, int seal, u8 *keep)
{
    char text[40]; u8 sig[64]; ULONG qop = 99; SECURITY_STATUS r, q;
    SecBuffer sb[2]; SecBufferDesc d = { SECBUFFER_VERSION, 2, sb };
    strcpy(text, say); memset(sig, 0xcc, sizeof(sig));
    sb[0].BufferType = SECBUFFER_DATA; sb[0].cbBuffer = strlen(say); sb[0].pvBuffer = text;
    sb[1].BufferType = SECBUFFER_TOKEN; sb[1].cbBuffer = 16; sb[1].pvBuffer = sig;
    r = seal ? EncryptMessage(a, 0, &d, seq) : MakeSignature(a, 0, &d, seq);
    printf("  %s %08lx 签 %lu 头 %08x 尾 %08x 变%d", seal ? "封" : "签", r, sb[1].cbBuffer, rd32(sig), rd32(sig + 12), memcmp(text, say, strlen(say)) != 0);
    if (r) { printf("\n"); return r; }
    if (keep) memcpy(keep, sig, 16);
    q = seal ? DecryptMessage(b, &d, seq, &qop) : VerifySignature(b, &d, seq, &qop);
    printf(" 收 %08lx 成色 %lu 原样%d\n", q, qop, !memcmp(text, say, strlen(say)));
    return q;
}

/* 一场握手：两头都在这个进程里 */
static void meet(const char *title, const WCHAR *pkg, ULONG creq, ULONG sreq, const WCHAR *target, const WCHAR *user, const WCHAR *dom, const WCHAR *pass, int full)
{
    CredHandle cc, sc; CtxtHandle c, s; TimeStamp e; SECURITY_STATUS r, q; SEC_WINNT_AUTH_IDENTITY_W id = {0};
    static u8 t1[70000], t2[70000]; SecBuffer b1, b2; SecBufferDesc d1 = { 0, 1, &b1 }, d2 = { 0, 1, &b2 }; static u8 keeplist[200], cmic[16], smic[16]; unsigned keepn = 0; int gotc = 0, gots = 0; unsigned nflags = 0;
    list = listmic = NULL; ULONG ca = 0, sa = 0; int round, hc = 0, hs = 0;
    printf("%s\n", title);
    explicit_login = user != NULL;
    if (user) { id.User = (WCHAR *)user; id.UserLength = wcslen(user); id.Domain = (WCHAR *)dom; id.DomainLength = dom ? wcslen(dom) : 0; id.Password = (WCHAR *)pass; id.PasswordLength = wcslen(pass); id.Flags = SEC_WINNT_AUTH_IDENTITY_UNICODE; }
    memset(&e, 0xcc, sizeof(e));
    r = AcquireCredentialsHandleW(NULL, (WCHAR *)pkg, SECPKG_CRED_OUTBOUND, NULL, user ? &id : NULL, NULL, NULL, &cc, &e);
    printf("  拿客户 %08lx 到期%s", r, e.HighPart == 0x7fffffff ? "从不" : e.HighPart == (LONG)0xcccccccc ? "没写" : "有");
    memset(&e, 0xcc, sizeof(e));
    q = AcquireCredentialsHandleW(NULL, (WCHAR *)pkg, SECPKG_CRED_INBOUND, NULL, NULL, NULL, NULL, &sc, &e);
    printf(" 拿服务 %08lx 到期%s\n", q, e.HighPart == 0x7fffffff ? "从不" : e.HighPart == (LONG)0xcccccccc ? "没写" : "有");
    if (r || q) return;
    b2.cbBuffer = 0;
    for (round = 0; round < 6; round++)
    {
        b1.BufferType = SECBUFFER_TOKEN; b1.cbBuffer = sizeof(t1); b1.pvBuffer = t1; memset(&e, 0xcc, sizeof(e));
        r = InitializeSecurityContextW(&cc, hc ? &c : NULL, (WCHAR *)target, creq, 0, SECURITY_NATIVE_DREP, round ? &d2 : NULL, 0, &c, &d1, &ca, &e);
        printf("  客 %08lx 属性 %08lx 出 %s 到期%s\n", r, ca, b1.cbBuffer ? "有" : "无", e.HighPart == 0x7fffffff ? "从不" : e.HighPart == (LONG)0xcccccccc ? "没写" : e.HighPart ? "有" : "零");
        if (r < 0) break;
        hc = 1;
        if (b1.cbBuffer) dump("客说", t1, b1.cbBuffer);
        if (list && !keepn) { keepn = list_len; memcpy(keeplist, list, keepn); } if (listmic) { memcpy(cmic, listmic, 16); gotc = 1; listmic = NULL; }
        if (!b1.cbBuffer && !r) break;
        b2.BufferType = SECBUFFER_TOKEN; b2.cbBuffer = sizeof(t2); b2.pvBuffer = t2; memset(&e, 0xcc, sizeof(e));
        r = AcceptSecurityContext(&sc, hs ? &s : NULL, &d1, sreq, SECURITY_NATIVE_DREP, &s, &d2, &sa, &e);
        printf("  服 %08lx 属性 %08lx 出 %s 到期%s\n", r, sa, b2.cbBuffer ? "有" : "无", e.HighPart == 0x7fffffff ? "从不" : e.HighPart == (LONG)0xcccccccc ? "没写" : e.HighPart ? "有" : "零");
        if (r < 0) break;
        hs = 1;
        if (b2.cbBuffer) { const u8 *q = t2; unsigned n = b2.cbBuffer; for (; n > 24; q++, n--) if (!memcmp(q, "NTLMSSP\0\2", 10)) nflags = rd32(q + 20); dump("服说", t2, b2.cbBuffer); }
        if (listmic) { memcpy(smic, listmic, 16); gots = 1; listmic = NULL; }
        if (!b2.cbBuffer) break;
    }
    if (!r && full)
    {
        HANDLE t = 0; WCHAR who[64]; DWORD n = 64; SecPkgContext_SessionKey k1, k2; BOOL same;
        attrs("客", &c); attrs("服", &s);
        if (!QueryContextAttributesW(&c, SECPKG_ATTR_SESSION_KEY, &k1) && !QueryContextAttributesW(&s, SECPKG_ATTR_SESSION_KEY, &k2)) { same = k1.SessionKeyLength == k2.SessionKeyLength && !memcmp(k1.SessionKey, k2.SessionKey, k1.SessionKeyLength); printf("  两头钥匙一样%d\n", same);
            if (gotc && gots)
            {
                u8 w[16]; char text[] = "first"; u8 sig[16]; SecBuffer sb[2] = { { 5, SECBUFFER_DATA, text }, { 16, SECBUFFER_TOKEN, sig } }; SecBufferDesc d = { 0, 2, sb }; int fresh, on; ULONG qop;
                mysign(nflags, k1.SessionKey, 0, 0, 0, keeplist, keepn, w); printf("  壳的总签照规格：客%d", !memcmp(w, cmic, 16));
                mysign(nflags, k1.SessionKey, 1, 0, 0, keeplist, keepn, w); printf(" 服%d", !memcmp(w, smic, 16));
                MakeSignature(&c, 0, &d, 0); mysign(nflags, k1.SessionKey, 0, 1, 0, (u8 *)"first", 5, w); fresh = !memcmp(w, sig, 16); mysign(nflags, k1.SessionKey, 0, 1, 8, (u8 *)"first", 5, w); on = !memcmp(w, sig, 16);
                printf(" 头一条平常的签：流从头%d 接着%d 收 %08lx\n", fresh, on, VerifySignature(&s, &d, 0, &qop));
            }
        }
        r = QuerySecurityContextToken(&s, &t); printf("  取令牌 %08lx %d", r, t != 0);
        if (t) { TOKEN_TYPE ty = 0; SECURITY_IMPERSONATION_LEVEL lv = 9; TOKEN_STATISTICS st; GetTokenInformation(t, TokenType, &ty, sizeof(ty), &n); GetTokenInformation(t, TokenImpersonationLevel, &lv, sizeof(lv), &n); printf(" 种 %d 级 %d", ty, lv); CloseHandle(t); }
        { SECURITY_STATUS back; BOOL has, got; DWORD why; r = ImpersonateSecurityContext(&s); n = 64; who[0] = 0; got = GetUserNameW(who, &n); why = GetLastError(); t = 0; has = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t); if (t) CloseHandle(t);
          back = RevertSecurityContext(&s); printf(" 扮 %08lx 问得到名字%d", r, got); if (!got) printf(" 错%lu", why); name("成", (u8 *)who, wcslen(who) * 2, 1); printf(" 线程令牌 %d 还 %08lx", has, back); } t = 0; printf(" 线程令牌 %d\n", OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t));
        wrap(&c, &s, "hello", 0, 0, NULL); wrap(&c, &s, "hello", 1, 0, NULL); wrap(&s, &c, "world", 0, 0, NULL); wrap(&c, &s, "secret words", 2, 1, NULL); wrap(&s, &c, "secret words", 1, 1, NULL);
    }
    if (hc) DeleteSecurityContext(&c); if (hs) DeleteSecurityContext(&s);
    FreeCredentialsHandle(&cc); FreeCredentialsHandle(&sc);
}

/* 自己拼一条题（第 2 种消息）给客户端，看它答什么，再自己核一遍摘要 */
static unsigned challenge(u8 *p, unsigned flags, const WCHAR *target, int info, int stamp, int ver)
{
    unsigned n = ver ? 56 : 48, o; static const WCHAR *v[] = { L"SRVDOM", L"SRVBOX", L"srv.example.com", L"box.srv.example.com" }; static const int id[] = { 2, 1, 4, 3 }; int i;
    memset(p, 0, 600); memcpy(p, "NTLMSSP", 8); wr32(p + 8, 2); wr32(p + 20, flags); memcpy(p + 24, "\x01\x23\x45\x67\x89\xab\xcd\xef", 8);
    if (ver) memcpy(p + 48, "\x0a\x00\x63\x45\x00\x00\x00\x0f", 8);
    o = wcslen(target) * 2; if (!(flags & 1)) { for (i = 0; target[i]; i++) p[n + i] = target[i]; o /= 2; } else memcpy(p + n, target, o);
    wr16(p + 12, o); wr16(p + 14, o); wr32(p + 16, n); n += o;
    if (info)
    {
        unsigned s = n;
        for (i = 0; i < 4; i++) { unsigned l = wcslen(v[i]) * 2; wr16(p + n, id[i]); wr16(p + n + 2, l); memcpy(p + n + 4, v[i], l); n += 4 + l; }
        if (stamp) { wr16(p + n, 7); wr16(p + n + 2, 8); memcpy(p + n + 4, "\x80\x3e\xd5\xde\xb1\x9d\xd9\x01", 8); n += 12; }
        n += 4; wr16(p + 40, n - s); wr16(p + 42, n - s); wr32(p + 44, s);
    }
    return n;
}
static const WCHAR *answer_pkg = L"NTLM"; static int answer_raw = 1;
/* 把一条 NTLM 消息装进 SPNEGO 的回话里（RFC 4178）：negState=1，supportedMech=NTLM */
static unsigned spnego(u8 *out, const u8 *in, unsigned n)
{
    static const u8 mech[] = { 0xa0, 3, 0x0a, 1, 1, 0xa1, 0x0c, 6, 0x0a, 0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 0x0a };
    unsigned o = 0, body = sizeof(mech) + 8 + n;
    out[o++] = 0xa1; out[o++] = 0x82; out[o++] = (body + 4) >> 8; out[o++] = body + 4; out[o++] = 0x30; out[o++] = 0x82; out[o++] = body >> 8; out[o++] = body;
    memcpy(out + o, mech, sizeof(mech)); o += sizeof(mech);
    out[o++] = 0xa2; out[o++] = 0x82; out[o++] = (n + 4) >> 8; out[o++] = n + 4; out[o++] = 4; out[o++] = 0x82; out[o++] = n >> 8; out[o++] = n;
    memcpy(out + o, in, n); return o + n;
}
static void answer(const char *title, ULONG req, unsigned flags, const WCHAR *user, const WCHAR *dom, const WCHAR *pass, const WCHAR *target, int info, int stamp, int ver, int bind)
{
    CredHandle cc; CtxtHandle c; TimeStamp e; SECURITY_STATUS r; SEC_WINNT_AUTH_IDENTITY_W id = {0}; static u8 t1[4000], t2[600], t3[4000]; u8 cb[64]; ULONG ca, n1, n2;
    SecBuffer b1, b2[2], b3; SecBufferDesc d1 = { 0, 1, &b1 }, d2 = { 0, 1, b2 }, d3 = { 0, 1, &b3 };
    printf("%s\n", title);
    id.User = (WCHAR *)user; id.UserLength = wcslen(user); id.Domain = (WCHAR *)dom; id.DomainLength = dom ? wcslen(dom) : 0; id.Password = (WCHAR *)pass; id.PasswordLength = wcslen(pass); id.Flags = SEC_WINNT_AUTH_IDENTITY_UNICODE;
    r = AcquireCredentialsHandleW(NULL, (WCHAR *)answer_pkg, SECPKG_CRED_OUTBOUND, NULL, &id, NULL, NULL, &cc, &e);
    if (r) { printf("  拿 %08lx\n", r); return; }
    b1.BufferType = SECBUFFER_TOKEN; b1.cbBuffer = sizeof(t1); b1.pvBuffer = t1;
    r = InitializeSecurityContextW(&cc, NULL, (WCHAR *)target, req, 0, SECURITY_NATIVE_DREP, NULL, 0, &c, &d1, &ca, &e); n1 = b1.cbBuffer;
    printf("  头一句 %08lx 属性 %08lx\n", r, ca); if (r < 0) return; dump("客说", t1, n1);
    n2 = challenge(t2, flags, L"SRVDOM", info, stamp, ver);
    b2[0].BufferType = SECBUFFER_TOKEN; b2[0].cbBuffer = n2; b2[0].pvBuffer = t2;
    if (!answer_raw) { static u8 w[800]; b2[0].cbBuffer = spnego(w, t2, n2); b2[0].pvBuffer = w; }
    if (bind) { SEC_CHANNEL_BINDINGS *x = (void *)cb; memset(cb, 0, sizeof(cb)); x->cbApplicationDataLength = 20; x->dwApplicationDataOffset = sizeof(*x); memcpy(cb + sizeof(*x), "tls-unique:abcdefghi", 20); b2[1].BufferType = SECBUFFER_CHANNEL_BINDINGS; b2[1].cbBuffer = sizeof(*x) + 20; b2[1].pvBuffer = cb; d2.cBuffers = 2; }
    b3.BufferType = SECBUFFER_TOKEN; b3.cbBuffer = sizeof(t3); b3.pvBuffer = t3; memset(t3, 0, sizeof(t3));
    r = InitializeSecurityContextW(&cc, &c, (WCHAR *)target, req, 0, SECURITY_NATIVE_DREP, &d2, 0, &c, &d3, &ca, &e);
    printf("  答题 %08lx 属性 %08lx\n", r, ca);
    if (r == SEC_I_CONTINUE_NEEDED) dump("客说", t3, b3.cbBuffer);
    if (!r)
    {
        static u8 ses[16]; u8 key[16], proof[16], base[16], mic[16], was[16]; unsigned no = rd32(t3 + 24), nt = rd16(t3 + 20), lo = rd32(t3 + 16), ko = rd32(t3 + 56), f = rd32(t3 + 60); SecPkgContext_SessionKey k;
        dump("客说", t3, b3.cbBuffer);
        if (!memcmp(t3, "NTLMSSP", 8) && nt > 24)
        {
            owf(user, pass, dom ? dom : L"", key);
            digest(L"MD5", key, 16, t2 + 24, 8, t3 + no + 16, nt - 16, proof);
            printf("    核：新回%d", !memcmp(proof, t3 + no, 16));
            digest(L"MD5", key, 16, t2 + 24, 8, t3 + lo + 16, 8, mic); printf(" 旧回照二版%d", !memcmp(mic, t3 + lo, 16));
            digest(L"MD5", key, 16, proof, 16, NULL, 0, base); memcpy(ses, base, 16);
            if (f & 0x40000000) { memcpy(ses, t3 + ko, 16); rc4(base, 16, ses, 16); }
            r = QueryContextAttributesW(&c, SECPKG_ATTR_SESSION_KEY, &k); if (!r) printf(" 钥匙%d", !memcmp(k.SessionKey, ses, 16)); else printf(" 钥匙 %lx", r);
            memcpy(was, t3 + 72, 16); memset(t3 + 72, 0, 16);
            { BCRYPT_ALG_HANDLE h; BCRYPT_HASH_HANDLE s; BCryptOpenAlgorithmProvider(&h, L"MD5", NULL, BCRYPT_ALG_HANDLE_HMAC_FLAG); BCryptCreateHash(h, &s, NULL, 0, ses, 16, 0); BCryptHashData(s, t1, n1, 0); BCryptHashData(s, t2, n2, 0); BCryptHashData(s, t3, b3.cbBuffer, 0); BCryptFinishHash(s, mic, 16, 0); }
            if (bind)
            {
                u8 g[40] = {0}, w[16]; const u8 *q = t3 + no + 44, *z = t3 + no + nt; wr32(g + 16, 20); memcpy(g + 20, "tls-unique:abcdefghi", 20); digest(L"MD5", NULL, 0, g, 40, NULL, 0, w);
                while (q + 4 <= z && rd16(q) && rd16(q) != 10) q += 4 + rd16(q + 2);
                printf(" 绑定%d", rd16(q) == 10 && !memcmp(q + 4, w, 16));
            }
            printf(" 总签%d%s\n", !memcmp(mic, was, 16), rd32(was) | rd32(was + 4) ? "" : "（没写）");
        }
        if (!nt) { u8 z[16] = {0}; memcpy(ses, t3 + ko, 16); rc4(z, 16, ses, 16); r = QueryContextAttributesW(&c, SECPKG_ATTR_SESSION_KEY, &k); printf("    核：钥匙照全零%d", !r && !memcmp(k.SessionKey, ses, 16)); memcpy(was, t3 + 72, 16); printf(" 总签%s\n", rd32(was) | rd32(was + 4) ? "有" : "没写"); }
        attrs("客", &c);
        { char text[] = "hello"; u8 sig[16]; SecBuffer sb[2] = { { 5, SECBUFFER_DATA, text }, { 16, SECBUFFER_TOKEN, sig } }; SecBufferDesc d = { 0, 2, sb }; memset(sig, 0xcc, 16); u8 want[16]; r = MakeSignature(&c, 0, &d, 0); mysign(rd32(t3 + 60), ses, 0, 0, 0, (u8 *)"hello", 5, want); printf("  签 %08lx 头 %08x 照规格%d", r, rd32(sig), !memcmp(sig + 8, want + 8, 8));
          printf("\n"); }
    }
    DeleteSecurityContext(&c); FreeCredentialsHandle(&cc);
}

static const WCHAR *hear_pkg = L"NTLM";
static void hear(const char *title, const u8 *in, unsigned n, ULONG req)
{
    CredHandle sc; CtxtHandle s; TimeStamp e; SECURITY_STATUS r; static u8 t[4000]; SecBuffer a = { n, SECBUFFER_TOKEN, (void *)in }, b = { sizeof(t), SECBUFFER_TOKEN, t }; SecBufferDesc da = { 0, 1, &a }, db = { 0, 1, &b }; ULONG sa = 0;
    AcquireCredentialsHandleW(NULL, (WCHAR *)hear_pkg, SECPKG_CRED_INBOUND, NULL, NULL, NULL, NULL, &sc, &e);
    r = AcceptSecurityContext(&sc, NULL, &da, req, SECURITY_NATIVE_DREP, &s, &db, &sa, &e);
    printf("%s：%08lx 属性 %08lx\n", title, r, sa); if (r >= 0) { dump("服说", t, b.cbBuffer); DeleteSecurityContext(&s); }
    FreeCredentialsHandle(&sc);
}

/* 别的客户会怎么开头：方式单子里 NTLM 不在头一个、没带头一句、认不得的 */
static u8 *put(u8 *p, u8 tag, const void *d, unsigned n) { memmove(p + (n < 128 ? 2 : 3), d, n); p[0] = tag; if (n < 128) { p[1] = n; return p + 2 + n; } p[1] = 0x81; p[2] = n; return p + 3 + n; }
static unsigned resp(u8 *out, int state, const u8 *tok, unsigned tn, const u8 *mic)
{
    u8 a[300], b[300], *e = a, *f; u8 st = state;
    if (state >= 0) { f = put(b, 0x0a, &st, 1); e = put(e, 0xa0, b, f - b); }
    if (tok) { f = put(b, 4, tok, tn); e = put(e, 0xa2, b, f - b); }
    if (mic) { f = put(b, 4, mic, 16); e = put(e, 0xa3, b, f - b); }
    f = put(b, 0x30, a, e - a); e = put(out, 0xa1, b, f - b); return e - out;
}
static void offer(const char *title, int order, int token, int sign)
{
    static const u8 nt[] = { 6, 10, 0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 0x0a }, no[] = { 6, 3, 0x2a, 3, 4 }, sp[] = { 6, 6, 0x2b, 6, 1, 5, 5, 2 };
    u8 one[40] = "NTLMSSP", l[40], m[60], b[200], c[300], in[300], three[105], ses[16], zero[16] = {0}, mic[16], *e = l; static u8 t[4000]; unsigned mn, n; int step;
    CredHandle sc; CtxtHandle s; TimeStamp ex; SECURITY_STATUS r = 0; SecBuffer a = { 0, SECBUFFER_TOKEN, in }, o = { sizeof(t), SECBUFFER_TOKEN, t }; SecBufferDesc da = { 0, 1, &a }, dout = { 0, 1, &o }; ULONG sa = 0; BOOL live = FALSE;
    wr32(one + 8, 1); wr32(one + 12, 0xe2088297); memcpy(one + 32, "\x0a\x00\x63\x45\x00\x00\x00\x0f", 8);
    if (order == 1 || order == 2) { memcpy(e, no, 5); e += 5; }
    if (order < 2) { memcpy(e, nt, 12); e += 12; }
    mn = put(m, 0x30, l, e - l) - m;
    e = put(b, 0xa0, m, mn); if (token) { u8 x[60]; unsigned k = (order == 1 ? put(x, 4, "whatever", 8) : put(x, 4, one, 40)) - x; e = put(e, 0xa2, x, k); }
    n = put(c, 0x30, b, e - b) - c; memcpy(b, sp, 8); e = put(b + 8, 0xa0, c, n); n = put(in, 0x60, b, e - b) - in;
    AcquireCredentialsHandleW(NULL, (WCHAR *)L"Negotiate", SECPKG_CRED_INBOUND, NULL, NULL, NULL, NULL, &sc, &ex); printf("%s\n", title);
    for (step = 0; step < 4; step++)
    {
        a.cbBuffer = n; o.cbBuffer = sizeof(t); sa = 0; inner = NULL;
        r = AcceptSecurityContext(&sc, live ? &s : NULL, &da, 0, SECURITY_NATIVE_DREP, &s, &dout, &sa, &ex); printf("  服 %08lx 属性 %08lx 出%s\n", r, sa, r >= 0 && o.cbBuffer ? "有" : "无"); if (r < 0) break;
        live = TRUE; if (o.cbBuffer) { const u8 *q; unsigned i; int two = 0; dump("服说", t, o.cbBuffer); for (i = 0; i + 12 < o.cbBuffer; i++) if (!memcmp(t + i, "NTLMSSP\0\2\0\0\0", 12)) two = 1; if (r == 0) break;
            if (!two) { n = resp(in, 1, one, 40, NULL); continue; } } else break;
        memset(three, 0, sizeof(three)); memcpy(three, "NTLMSSP", 8); wr32(three + 8, 3); three[12] = three[14] = 1; for (n = 16; n < 60; n += 8) wr32(three + n, 88); three[52] = three[54] = 16; wr32(three + 56, 89); wr32(three + 60, 0xe2888a15); memcpy(three + 64, one + 32, 8);
        memset(ses, 0x11, 16); memcpy(three + 89, ses, 16); rc4(zero, 16, three + 89, 16); mysign(0xe2888a15, ses, 0, 0, 0, m, mn, mic); if (sign == 2) mic[5] ^= 1;
        n = resp(in, 1, three, 105, sign ? mic : NULL);
    }
    if (live) DeleteSecurityContext(&s); FreeCredentialsHandle(&sc);
}

int main(int argc, char **argv)
{
    const char *seg = argc > 1 ? argv[1] : "loop"; DWORD n = 64;
    setvbuf(stdout, 0, _IONBF, 0);
    GetComputerNameW(machine, &n); n = 64; GetUserNameW(account, &n);
    if (!strcmp(seg, "loop"))
    {
        meet("NTLM 什么都不要", L"NTLM", 0, 0, NULL, NULL, NULL, NULL, 1);
        meet("NTLM 要签要封", L"NTLM", ISC_REQ_CONFIDENTIALITY | ISC_REQ_INTEGRITY | ISC_REQ_REPLAY_DETECT | ISC_REQ_SEQUENCE_DETECT, 0, L"HTTP/localhost", NULL, NULL, NULL, 1);
        meet("NTLM 只认人", L"NTLM", ISC_REQ_IDENTIFY | ISC_REQ_CONNECTION, ASC_REQ_CONNECTION, NULL, NULL, NULL, NULL, 1);
    }
    else if (!strcmp(seg, "nego"))
    {
        meet("Negotiate 什么都不要", L"Negotiate", 0, 0, NULL, NULL, NULL, NULL, 1);
        meet("Negotiate 要签要封", L"Negotiate", ISC_REQ_CONFIDENTIALITY | ISC_REQ_INTEGRITY | ISC_REQ_MUTUAL_AUTH, 0, L"HTTP/localhost", NULL, NULL, NULL, 1);
    }
    else if (!strcmp(seg, "first"))
    {
        static WCHAR here[100]; static WCHAR full[200]; static const WCHAR *t[] = { NULL, L"", L"HTTP/localhost", L"HTTP/www.example.com", L"HTTP/127.0.0.1", L"kai@EXAMPLE.COM", here, L"bare", L"HTTP/10.1.2.3", L"HTTP/other", L"HTTP/localhost:8080", L"cifs/localhost/x", L"HTTP/[::1]", L"www.example.com", full, L"localhost", L"HTTP/LOCALHOST", L"a/b.c" }; static const WCHAR *pk[] = { L"NTLM", L"Negotiate" }; int i, j;
        wsprintfW(here, L"HTTP/%s", machine); { WCHAR f[150]; DWORD q = 150; GetComputerNameExW(ComputerNameDnsFullyQualified, f, &q); wsprintfW(full, L"HTTP/%s", f); }
        for (j = 0; j < 2; j++) for (i = 0; i < 18; i++)
        {
            CredHandle cc; CtxtHandle c; TimeStamp e; static u8 b[70000]; SecBuffer x = { sizeof(b), SECBUFFER_TOKEN, b }; SecBufferDesc d = { 0, 1, &x }; ULONG a = 0; SECURITY_STATUS r;
            AcquireCredentialsHandleW(NULL, (WCHAR *)pk[j], SECPKG_CRED_OUTBOUND, NULL, NULL, NULL, NULL, &cc, &e);
            r = InitializeSecurityContextW(&cc, NULL, (WCHAR *)t[i], 0, 0, SECURITY_NATIVE_DREP, NULL, 0, &c, &d, &a, &e); printf("%ls 找第 %d 个：%08lx 属性 %08lx\n", pk[j], i, r, a); if (r >= 0) { dump("客说", b, x.cbBuffer); DeleteSecurityContext(&c); } FreeCredentialsHandle(&cc);
        }
    }
    else if (!strcmp(seg, "attr"))
    {
        static const WCHAR *pk[] = { L"NTLM", L"Negotiate" }; int j, a, side, round;
        for (j = 0; j < 2; j++)
        {
            CredHandle cc, sc; CtxtHandle c, s2; TimeStamp e; static u8 b1[4000], b2[4000]; SecBuffer x = { sizeof(b1), SECBUFFER_TOKEN, b1 }, y = { 0, SECBUFFER_TOKEN, b2 }; SecBufferDesc dx = { 0, 1, &x }, dy = { 0, 1, &y }; ULONG at; SECURITY_STATUS r;
            static union { u8 b[2048]; void *p; } u; SecPkgCredentials_NamesW nm;
            AcquireCredentialsHandleW(NULL, (WCHAR *)pk[j], SECPKG_CRED_OUTBOUND, NULL, NULL, NULL, NULL, &cc, &e); AcquireCredentialsHandleW(NULL, (WCHAR *)pk[j], SECPKG_CRED_INBOUND, NULL, NULL, NULL, NULL, &sc, &e);
            for (round = 0; round < 3; round++)
            {
                x.cbBuffer = sizeof(b1); r = InitializeSecurityContextW(&cc, round ? &c : NULL, (WCHAR *)L"HTTP/localhost", 0, 0, SECURITY_NATIVE_DREP, round ? &dy : NULL, 0, &c, &dx, &at, &e); if (r < 0 || !x.cbBuffer) break;
                if (!round) { printf("%ls 半路上客：", pk[j]); for (a = 0; a < 32; a++) if (a != 18) { memset(&u, 0, sizeof(u)); r = QueryContextAttributesW(&c, a, &u); if (r != SEC_E_UNSUPPORTED_FUNCTION) printf(" %d=%lx", a, r); } printf("\n"); }
                y.cbBuffer = sizeof(b2); r = AcceptSecurityContext(&sc, round ? &s2 : NULL, &dx, 0, SECURITY_NATIVE_DREP, &s2, &dy, &at, &e); if (r < 0 || !y.cbBuffer) break;
            }
            for (side = 0; side < 2; side++) { printf("%ls %s：", pk[j], side ? "服" : "客"); for (a = 0; a < 32; a++) if (a != 18) { memset(&u, 0, sizeof(u)); r = QueryContextAttributesW(side ? &s2 : &c, a, &u); if (r != SEC_E_UNSUPPORTED_FUNCTION) printf(" %d=%lx", a, r); } printf("\n"); }
            for (side = 0; side < 2; side++)
            {
                CtxtHandle *h = side ? &s2 : &c; printf("%ls %s的数：", pk[j], side ? "服" : "客"); memset(&u, 0xcc, sizeof(u));
                r = QueryContextAttributesW(h, 11, &u); printf(" 用户标志 %lx %x", r, rd32(u.b)); memset(&u, 0xcc, sizeof(u)); r = QueryContextAttributesW(h, 21, &u); printf(" 登出 %lx %x", r, r ? 0 : rd32(u.b + 4));
                memset(&u, 0, sizeof(u)); r = QueryContextAttributesW(h, 27, &u); printf(" 客说的目标 %lx [%ls]", r, !r && u.p ? (WCHAR *)u.p : L"-"); memset(&u, 0xcc, sizeof(u)); r = QueryContextAttributesW(h, 30, &u); printf(" 末句 %lx %x", r, rd32(u.b));
                memset(&u, 0, sizeof(u)); r = QueryContextAttributesW(h, 17, &u); printf(" 题里的单子 %lx %u", r, rd32(u.b)); if (!r && rd32(u.b) > 4) { u8 *q = *(u8 **)(u.b + sizeof(void *)); printf(" 头 %u 尾 %u", rd16(q), rd32(q + rd32(u.b) - 4)); } printf("\n");
            }
            memset(&nm, 0, sizeof(nm)); r = QueryCredentialsAttributesW(&cc, SECPKG_CRED_ATTR_NAMES, &nm); printf("%ls 客的名字 %08lx", pk[j], r); if (!r && nm.sUserName) { WCHAR *b = wcschr(nm.sUserName, '\\'); if (b) { *b = 0; name("域", (u8 *)nm.sUserName, wcslen(nm.sUserName) * 2, 1); name("人", (u8 *)(b + 1), wcslen(b + 1) * 2, 1); } else if ((b = wcschr(nm.sUserName, '@'))) { *b = 0; name("人", (u8 *)nm.sUserName, wcslen(nm.sUserName) * 2, 1); name("@", (u8 *)(b + 1), wcslen(b + 1) * 2, 1); } else name("整个", (u8 *)nm.sUserName, wcslen(nm.sUserName) * 2, 1); } printf("\n");
            memset(&nm, 0, sizeof(nm)); r = QueryCredentialsAttributesW(&sc, SECPKG_CRED_ATTR_NAMES, &nm); printf("%ls 服的名字 %08lx %d\n", pk[j], r, nm.sUserName != NULL);
            r = ImpersonateSecurityContext(&c); printf("%ls 客扮 %08lx", pk[j], r); if (!r) RevertSecurityContext(&c); { HANDLE t = 0; r = QuerySecurityContextToken(&c, &t); printf(" 取令牌 %08lx\n", r); }
        }
        {
            static const char *n[] = { "NTLM", "Negotiate", "Kerberos", "MICROSOFT_AUTHENTICATION_PACKAGE_V1_0", "Schannel", "nope" }; HANDLE l; int i; NTSTATUS st = LsaConnectUntrusted(&l); printf("连 %08lx\n", st);
            for (i = 0; i < 6; i++) { LSA_STRING q = { strlen(n[i]), strlen(n[i]) + 1, (char *)n[i] }; ULONG id = 999; st = LsaLookupAuthenticationPackage(l, &q, &id); printf("找 %s：%08lx %s\n", n[i], st, st ? "-" : id == 0 ? "零号" : "有号"); }
        }
    }
    else if (!strcmp(seg, "child"))
    {
        HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE); CredHandle cc; CtxtHandle c; TimeStamp e; static u8 b1[4000], b2[4000]; SecBuffer x = { sizeof(b1), SECBUFFER_TOKEN, b1 }, y = { 0, SECBUFFER_TOKEN, b2 }; SecBufferDesc dx = { 0, 1, &x }, dy = { 0, 1, &y }; ULONG at; SECURITY_STATUS r; DWORD n, len; int round;
        static WCHAR pw[40]; MultiByteToWideChar(CP_ACP, 0, argv[2], -1, pw, 40);
        AcquireCredentialsHandleW(NULL, pw, SECPKG_CRED_OUTBOUND, NULL, NULL, NULL, NULL, &cc, &e);
        for (round = 0; round < 4; round++)
        {
            x.cbBuffer = sizeof(b1); r = InitializeSecurityContextW(&cc, round ? &c : NULL, NULL, 0, 0, SECURITY_NATIVE_DREP, round ? &dy : NULL, 0, &c, &dx, &at, &e); if (r < 0) x.cbBuffer = 0;
            len = x.cbBuffer; WriteFile(out, &len, 4, &n, NULL); if (len) WriteFile(out, b1, len, &n, NULL);
            if (r <= 0 && (r < 0 || !len || !strcmp(argv[2], "NTLM"))) break;
            if (!ReadFile(in, &len, 4, &n, NULL) || n != 4 || !len) break; ReadFile(in, b2, len, &n, NULL); y.cbBuffer = len;
        }
        { char text[] = "over the wall"; u8 sig[16]; SecBuffer sb[2] = { { 13, SECBUFFER_DATA, text }, { 16, SECBUFFER_TOKEN, sig } }; SecBufferDesc d = { 0, 2, sb }; r = MakeSignature(&c, 0, &d, 0); WriteFile(out, &r, 4, &n, NULL); WriteFile(out, sig, 16, &n, NULL); }
        TerminateProcess(GetCurrentProcess(), 0);
    }
    else if (!strcmp(seg, "pair"))
    {
        static const char *pk[] = { "NTLM", "Negotiate" }; int j, round;
        for (j = 0; j < 2; j++)
        {
            HANDLE ir, iw, or, ow; SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE }; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; char cmd[600], me[400]; CredHandle sc; CtxtHandle s2; TimeStamp e; static u8 b1[4000], b2[4000]; WCHAR pw[40]; DWORD n, len; ULONG at = 0; SECURITY_STATUS r = -1;
            CreatePipe(&ir, &iw, &sa, 0); CreatePipe(&or, &ow, &sa, 0); SetHandleInformation(iw, HANDLE_FLAG_INHERIT, 0); SetHandleInformation(or, HANDLE_FLAG_INHERIT, 0);
            GetModuleFileNameA(NULL, me, sizeof(me)); sprintf(cmd, "\"%s\" child %s", me, pk[j]); si.dwFlags = STARTF_USESTDHANDLES; si.hStdInput = ir; si.hStdOutput = ow; si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
            if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("开不了\n"); break; } CloseHandle(ir); CloseHandle(ow);
            MultiByteToWideChar(CP_ACP, 0, pk[j], -1, pw, 40); AcquireCredentialsHandleW(NULL, pw, SECPKG_CRED_INBOUND, NULL, NULL, NULL, NULL, &sc, &e);
            for (round = 0; round < 4; round++)
            {
                SecBuffer x = { 0, SECBUFFER_TOKEN, b1 }, y = { sizeof(b2), SECBUFFER_TOKEN, b2 }; SecBufferDesc dx = { 0, 1, &x }, dy = { 0, 1, &y };
                if (!ReadFile(or, &len, 4, &n, NULL) || n != 4 || !len) break; ReadFile(or, b1, len, &n, NULL); x.cbBuffer = len;
                r = AcceptSecurityContext(&sc, round ? &s2 : NULL, &dx, 0, SECURITY_NATIVE_DREP, &s2, &dy, &at, &e); printf("两个进程 %s：服 %08lx 属性 %08lx\n", pk[j], r, at);
                len = r < 0 ? 0 : y.cbBuffer; if (!r && !len) break; WriteFile(iw, &len, 4, &n, NULL); if (len) WriteFile(iw, b2, len, &n, NULL); if (r < 0) break;
            }
            if (!r)
            {
                char text[] = "over the wall"; u8 sig[16]; SecBuffer sb[2] = { { 13, SECBUFFER_DATA, text }, { 16, SECBUFFER_TOKEN, sig } }; SecBufferDesc d = { 0, 2, sb }; ULONG qop; SECURITY_STATUS q = -1; WCHAR who[64]; DWORD w = 64;
                if (!j) ; /* NTLM 那头答完就签；Negotiate 末一句空的在上面那圈里读掉了 */
                ReadFile(or, &q, 4, &n, NULL); ReadFile(or, sig, 16, &n, NULL); printf("  那头签 %08lx 这头收 %08lx", q, VerifySignature(&s2, &d, 0, &qop));
                r = ImpersonateSecurityContext(&s2); who[0] = 0; GetUserNameW(who, &w); printf(" 扮 %08lx", r); name("成", (u8 *)who, wcslen(who) * 2, 1); RevertSecurityContext(&s2); printf("\n");
            }
            CloseHandle(iw); WaitForSingleObject(pi.hProcess, 5000); CloseHandle(or);
        }
    }
    else if (!strcmp(seg, "krb"))
    {
        static const WCHAR *t[] = { L"HTTP/localhost", L"HTTP/www.example.com", L"host/nowhere", NULL }; int i, who;
        for (who = 0; who < 2; who++) for (i = 0; i < 4; i++)
        {
            CredHandle cc; CtxtHandle c; TimeStamp e; u8 b[9000]; SecBuffer x = { sizeof(b), SECBUFFER_TOKEN, b }; SecBufferDesc d = { 0, 1, &x }; ULONG a = 0; SECURITY_STATUS r;
            SEC_WINNT_AUTH_IDENTITY_W id = { (void *)L"kai", 3, (void *)L"NOWHERE", 7, (void *)L"Passw0rd", 8, SEC_WINNT_AUTH_IDENTITY_UNICODE };
            r = AcquireCredentialsHandleW(NULL, (WCHAR *)L"Kerberos", SECPKG_CRED_OUTBOUND, NULL, who ? &id : NULL, NULL, NULL, &cc, &e); printf("Kerberos %s 找 %ls：拿 %08lx", who ? "给了人" : "现成的", t[i] ? t[i] : L"(none)", r);
            r = InitializeSecurityContextW(&cc, NULL, (WCHAR *)t[i], 0, 0, SECURITY_NATIVE_DREP, NULL, 0, &c, &d, &a, &e); printf(" 头一句 %08lx 属性 %08lx\n", r, a); FreeCredentialsHandle(&cc);
        }
        meet("Kerberos", L"Kerberos", 0, 0, L"HTTP/localhost", NULL, NULL, NULL, 0);
        meet("Kerberos 没目标", L"Kerberos", 0, 0, NULL, NULL, NULL, NULL, 0);
        meet("Kerberos 给了人", L"Kerberos", 0, 0, L"HTTP/localhost", L"kai", L"NOWHERE", L"Passw0rd", 0);
    }
    else if (!strcmp(seg, "wrong"))
    {
        meet("没这个人", L"NTLM", ISC_REQ_INTEGRITY, 0, NULL, L"kai", L"", L"Passw0rd", 0);
        meet("别的域", L"NTLM", ISC_REQ_INTEGRITY, 0, NULL, L"kai", L"NOWHERE", L"Passw0rd", 0);
        meet("密码不对", L"NTLM", ISC_REQ_INTEGRITY, 0, NULL, account, machine, L"surely wrong 1", 0);
        meet("空名空密码", L"NTLM", ISC_REQ_INTEGRITY, 0, NULL, L"", L"", L"", 0);
    }
    else if (!strcmp(seg, "answer"))
    {
        answer("寻常的题", 0, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("要封，有目标", ISC_REQ_CONFIDENTIALITY, 0xe2898235, L"Kai", L"TEST", L"Passw0rd", L"HTTP/www.example.com", 1, 1, 1, 0);
        answer("没有时间", ISC_REQ_INTEGRITY, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 0, 1, 0);
        answer("没有单子", ISC_REQ_INTEGRITY, 0xe2098215, L"Kai", L"TEST", L"Passw0rd", NULL, 0, 0, 1, 0);
        answer("没有版本", ISC_REQ_INTEGRITY, 0xe0898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 0, 0);
        answer("不换钥匙", ISC_REQ_INTEGRITY, 0xa2898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("不认二版签法", ISC_REQ_INTEGRITY, 0xe2818215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("五十六位", ISC_REQ_INTEGRITY, 0xc2898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("老式字母", ISC_REQ_INTEGRITY, 0xe2898216, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("带绑定", ISC_REQ_INTEGRITY, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", L"HTTP/www.example.com", 1, 1, 1, 1);
        answer("没有域", 0, 0xe2898215, L"Kai", L"", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("邮箱样的名", 0, 0xe2898215, L"kai@example.com", NULL, L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("空名空密码", ISC_REQ_INTEGRITY, 0xe2898215, L"", L"", L"", NULL, 1, 1, 1, 0);
        answer("只有域", ISC_REQ_INTEGRITY, 0xe2898215, L"", L"TEST", L"", NULL, 1, 1, 1, 0);
        answer("多出来的标志", 0, 0xffffffff & ~0x4000, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("少得只剩字母", 0, 0x00800201, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("没要过的封", 0, 0xe2898235, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("空密码", 0, 0xe2898215, L"Kai", L"TEST", L"", NULL, 1, 1, 1, 0);
    }
    else if (!strcmp(seg, "negans"))
    {
        answer_pkg = L"Negotiate";
        answer("裸着答，寻常的题", 0, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("裸着答，有目标", ISC_REQ_INTEGRITY, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", L"HTTP/www.example.com", 1, 1, 1, 0);
        answer_raw = 0;
        answer("装着答，寻常的题", 0, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", NULL, 1, 1, 1, 0);
        answer("装着答，有目标", ISC_REQ_MUTUAL_AUTH | ISC_REQ_INTEGRITY, 0xe2898215, L"Kai", L"TEST", L"Passw0rd", L"HTTP/www.example.com", 1, 1, 1, 0);
    }
    else if (!strcmp(seg, "neghear"))
    {
        u8 m[64] = "NTLMSSP"; static const u8 z[] = { 0x60, 3, 6, 1, 0 };
        hear_pkg = L"Negotiate"; wr32(m + 8, 1); wr32(m + 12, 0xe2088297); memcpy(m + 32, "\x0a\x00\x63\x45\x00\x00\x00\x0f", 8);
        hear("裸的第 1 种", m, 40, 0); hear("裸的，短", m, 20, 0); hear("空", m, 0, 0); hear("坏的壳", z, 5, 0); hear("乱的", (const u8 *)"hello world", 11, 0);
        meet("给了人", L"Negotiate", ISC_REQ_INTEGRITY, 0, L"HTTP/localhost", L"kai", L"", L"Passw0rd", 0);
        meet("空名空密码", L"Negotiate", ISC_REQ_INTEGRITY, 0, NULL, L"", L"", L"", 0);
    }
    else if (!strcmp(seg, "want"))
    {
        static const ULONG f[] = { 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000, 0x10000, 0x20000, 0x40000, 0x80000, 0x10000000, 0x20000000 }; unsigned i;
        CredHandle cc; TimeStamp e; AcquireCredentialsHandleW(NULL, (WCHAR *)L"NTLM", SECPKG_CRED_OUTBOUND, NULL, NULL, NULL, NULL, &cc, &e);
        for (i = 0; i < sizeof(f) / sizeof(*f); i++)
        {
            CtxtHandle c; u8 t[400]; SecBuffer b = { sizeof(t), SECBUFFER_TOKEN, t }; SecBufferDesc d = { 0, 1, &b }; ULONG a = 0; SECURITY_STATUS r;
            r = InitializeSecurityContextW(&cc, NULL, NULL, f[i], 0, SECURITY_NATIVE_DREP, NULL, 0, &c, &d, &a, &e);
            printf("要 %08lx：%08lx 属性 %08lx", f[i], r, a); if (r >= 0) { printf(" 标志 %08x", rd32((u8 *)b.pvBuffer + 12)); DeleteSecurityContext(&c); } printf("\n");
        }
    }
    else if (!strcmp(seg, "offer"))
    {
        offer("头一个就是 NTLM", 0, 1, 1); offer("不带总签", 0, 1, 0); offer("总签不对", 0, 1, 2); offer("没带头一句", 0, 0, 1); offer("头一个不认得", 1, 1, 1); offer("头一个不认得，不带总签", 1, 1, 0); offer("头一个不认得，没带头一句", 1, 0, 1); offer("都不认得", 2, 1, 0); offer("空单子", 3, 1, 0);
    }
    else if (!strcmp(seg, "misc"))
    {
        static const WCHAR *pk[] = { L"NTLM", L"Negotiate" }; int j, way;
        for (j = 0; j < 2; j++)
        {
            CredHandle cc, sc; CtxtHandle c, s2; TimeStamp e; SecBuffer b = { 0, SECBUFFER_TOKEN, NULL }, y = { 0, SECBUFFER_TOKEN, NULL }, z = { 0, SECBUFFER_TOKEN, NULL }; SecBufferDesc d = { 0, 1, &b }, dy = { 0, 1, &y }, dz = { 0, 1, &z }; ULONG a = 0; SECURITY_STATUS r; u8 small[20];
            AcquireCredentialsHandleW(NULL, (WCHAR *)pk[j], SECPKG_CRED_OUTBOUND, NULL, NULL, NULL, NULL, &cc, &e); printf("%ls 客到期 %08lx:%08lx", pk[j], e.HighPart, e.LowPart);
            AcquireCredentialsHandleW(NULL, (WCHAR *)pk[j], SECPKG_CRED_INBOUND, NULL, NULL, NULL, NULL, &sc, &e); printf(" 服到期 %08lx:%08lx\n", e.HighPart, e.LowPart);
            r = InitializeSecurityContextW(&cc, NULL, NULL, ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_INTEGRITY, 0, SECURITY_NATIVE_DREP, NULL, 0, &c, &d, &a, &e); printf("%ls 客替我开：%08lx 属性 %08lx 出%d 到期 %s\n", pk[j], r, a, b.pvBuffer != NULL, e.HighPart > 0x7ff00000 ? "很远" : e.HighPart ? "近" : "零");
            r = AcceptSecurityContext(&sc, NULL, &d, ASC_REQ_ALLOCATE_MEMORY, SECURITY_NATIVE_DREP, &s2, &dy, &a, &e); printf("%ls 服替我开：%08lx 属性 %08lx 出%d 到期 %s\n", pk[j], r, a, y.pvBuffer != NULL, e.HighPart > 0x7ff00000 ? "很远" : e.HighPart ? "近" : "零");
            r = InitializeSecurityContextW(&cc, &c, NULL, ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_INTEGRITY, 0, SECURITY_NATIVE_DREP, &dy, 0, &c, &dz, &a, &e); printf("%ls 客再来：%08lx 属性 %08lx 出%d 到期 %s\n", pk[j], r, a, z.pvBuffer != NULL, e.HighPart > 0x7ff00000 ? "很远" : e.HighPart ? "近" : "零");
            r = AcceptSecurityContext(&sc, &s2, &dz, ASC_REQ_ALLOCATE_MEMORY, SECURITY_NATIVE_DREP, &s2, &dy, &a, &e); printf("%ls 服再来：%08lx 属性 %08lx 到期 %s\n", pk[j], r, a, e.HighPart > 0x7ff00000 ? "很远" : e.HighPart ? "近" : "零");
            for (way = 0; way < 5; way++)
            {
                CtxtHandle k = {0}; SecBuffer q = { way == 0 ? 20 : way == 1 ? 0 : way == 4 ? 2000 : 20, way == 2 ? SECBUFFER_DATA : SECBUFFER_TOKEN, way == 1 || way == 4 ? NULL : small }; SecBufferDesc dq = { 0, way == 3 ? 0 : 1, &q };
                a = 0; r = InitializeSecurityContextW(&cc, NULL, NULL, 0, 0, SECURITY_NATIVE_DREP, NULL, 0, &k, &dq, &a, &e); printf(way == 4 ? "%ls 地方%s：%08lx 出得比二十多%d\n" : "%ls 地方%s：%08lx 出 %lu\n", pk[j], way == 0 ? "太小" : way == 1 ? "没有" : way == 2 ? "种类不对" : way == 3 ? "一个不给" : "说够大可没给", r, way == 4 ? (ULONG)(q.cbBuffer > 20) : q.cbBuffer);
            }
            r = InitializeSecurityContextW(&cc, NULL, NULL, 0, 0, SECURITY_NATIVE_DREP, NULL, 0, &c, NULL, &a, &e); printf("%ls 不给放的地方：%08lx\n", pk[j], r);
            r = InitializeSecurityContextW(&sc, NULL, NULL, 0, 0, SECURITY_NATIVE_DREP, NULL, 0, &c, &d, &a, &e); printf("%ls 拿服务的凭据去开头：%08lx\n", pk[j], r);
            b.cbBuffer = 40; { static u8 m[40] = "NTLMSSP"; wr32(m + 8, 1); wr32(m + 12, 0xe2088297); b.pvBuffer = m; } y.pvBuffer = malloc(4000); y.cbBuffer = 4000;
            r = AcceptSecurityContext(&cc, NULL, &d, 0, SECURITY_NATIVE_DREP, &s2, &dy, &a, &e); printf("%ls 拿客户的凭据去接：%08lx\n", pk[j], r);
            y.cbBuffer = 20; r = AcceptSecurityContext(&sc, NULL, &d, 0, SECURITY_NATIVE_DREP, &s2, &dy, &a, &e); printf("%ls 服的地方太小：%08lx 出 %lu\n", pk[j], r, y.cbBuffer);
        }
    }
    else if (!strcmp(seg, "hear"))
    {
        u8 m[64] = "NTLMSSP"; static const ULONG f[] = { 0xe2088297, 0xe20882b7, 0xe2088295, 0xe2080297, 0xa2088297, 0xc2088297, 0xe2008297, 0xe2088296, 0xe0088297, 0x00000207, 0x00000001, 0x00000002, 0x00000000, 0xe2088217 }; unsigned i; char s[40];
        static const ULONG q[] = { 2, 4, 8, 0x10, 0x800, 0x2000, 0x8000, 0x10000, 0x80000, 0x100000, 0x8000000, 0x10000000 };
        wr32(m + 8, 1);
        for (i = 0; i < sizeof(f) / sizeof(*f); i++) { wr32(m + 12, f[i]); memcpy(m + 32, "\x0a\x00\x63\x45\x00\x00\x00\x0f", 8); sprintf(s, "标志 %08lx", f[i]); hear(s, m, 40, 0); }
        wr32(m + 12, 0xe2088297); for (i = 0; i < sizeof(q) / sizeof(*q); i++) { sprintf(s, "服务要 %08lx", q[i]); hear(s, m, 40, q[i]); }
        wr32(m + 12, 0x60088215); hear("没有版本，三十二字节", m, 32, 0); hear("没有版本，十六字节", m, 16, 0); wr32(m + 12, 0x60088205 | 0x3000); memcpy(m + 16, "\x04\0\x04\0\x24\0\0\0\x04\0\x04\0\x20\0\0\0HOSTDOMA", 24); hear("没有版本，带名字", m, 40, 0); wr32(m + 20, 400); hear("名字指到外面", m, 40, 0); memset(m + 16, 0, 24); wr32(m + 12, 0xe2088297);
        hear("三十二字节", m, 32, 0); hear("十六字节", m, 16, 0); hear("十二字节", m, 12, 0); hear("空", m, 0, 0);
        wr32(m + 8, 3); hear("一上来就第 3 种", m, 40, 0); wr32(m + 8, 2); hear("第 2 种", m, 40, 0); m[0] = 'X'; wr32(m + 8, 1); hear("抬头不对", m, 40, 0);
    }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
}
