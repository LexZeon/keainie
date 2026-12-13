/* SPDX-License-Identifier: MIT
 * 查令牌（NtQueryInformationToken，ADR 0154）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtQueryInformationToken、pNtClose；准备动作 process_token（这个进程的令牌，只准给的这些操作）、new_handle。
 * 文档「NtQueryInformationToken」「TOKEN_INFORMATION_CLASS」（1 是 TokenUser）「TOKEN_USER」「SID」（版本、几段、6 字节的颁发机构、各段）、
 * 「Access Rights for Access-Token Objects」，和「GetCurrentProcessToken」「GetCurrentThreadToken」「GetCurrentThreadEffectiveToken」
 * 给的伪句柄 -4、-5、-6。不打 SID 的各段：每台机器、每个用户都不一样。 */

#ifndef TOKEN_QUERY
#define TOKEN_QUERY 0x8
#endif
#ifndef TOKEN_QUERY_SOURCE
#define TOKEN_QUERY_SOURCE 0x10
#endif
#define TOKEN_PSEUDO(n) ((HANDLE)(LONG_PTR)(n))

/* TokenUser 的答案里 SID 在哪、多长；不在缓冲区里答 0 */
static const BYTE *token_sid(const BYTE *buf, ULONG size, ULONG *length)
{
    ULONG_PTR at = *(const ULONG_PTR *)buf;
    if (at < (ULONG_PTR)buf || at + 8 > (ULONG_PTR)buf + size) return 0;
    *length = 8 + 4 * ((const BYTE *)at)[1];
    return at + *length <= (ULONG_PTR)buf + size ? (const BYTE *)at : 0;
}
static int token_same_sid(const BYTE *a, ULONG na, const BYTE *b, ULONG nb)
{
    ULONG i;
    if (!a || !b || na != nb) return 0;
    for (i = 0; i < na; i++) if (a[i] != b[i]) return 0;
    return 1;
}

static void q_token(void)
{
    BYTE buf[1024], other[1024]; const BYTE *sid, *sid2; ULONG need, first, length = 0, length2 = 0, i; NTS s;
    HANDLE tok = process_token(TOKEN_QUERY), h;

    if (!tok) return;
    need = 0; s = pNtQueryInformationToken(tok, 1, NULL, 0, &need); /* TokenUser */
    SAY("NtQueryInformationToken/user_no_buffer", "%08lX needs_more=%d", CODE(s), need > 0);
    first = need;
    st("NtQueryInformationToken/user", pNtQueryInformationToken(tok, 1, buf, sizeof(buf), &need));
    st("NtQueryInformationToken/bad_class", pNtQueryInformationToken(tok, 0x7fff, buf, sizeof(buf), &need));
    st("NtQueryInformationToken/null_need", pNtQueryInformationToken(tok, 1, buf, sizeof(buf), NULL));

    /* 摆法：先是 TOKEN_USER（指向 SID 的指针、属性），SID 跟在后面哪里；要多大、是不是刚好装下 */
    for (i = 0; i < sizeof(buf); i++) buf[i] = 0xa5;
    need = 0; s = pNtQueryInformationToken(tok, 1, buf, sizeof(buf), &need);
    sid = token_sid(buf, sizeof(buf), &length);
    if (sid)
        SAY("NtQueryInformationToken/user_layout", "%08lX need=%lx same_need=%d sid_at=%lx attributes=%lx revision=%u count=%u authority=%u first=%lu tight=%d",
            CODE(s), (unsigned long)need, need == first, (unsigned long)((ULONG_PTR)sid - (ULONG_PTR)buf),
            (unsigned long)*(const ULONG *)(buf + sizeof(void *)), sid[0], sid[1], sid[7], (unsigned long)*(const ULONG *)(sid + 8),
            need == (ULONG)((ULONG_PTR)sid - (ULONG_PTR)buf) + length);
    else
        SAY("NtQueryInformationToken/user_layout", "%08lX need=%lx sid_inside=0", CODE(s), (unsigned long)need);
    need = 0; s = pNtQueryInformationToken(tok, 1, other, first - 1, &need);
    SAY("NtQueryInformationToken/user_one_short", "%08lX same_need=%d", CODE(s), need == first);

    /* 伪句柄：这个进程的令牌、这条线程的（没有冒充别人时）、这条线程实际用的 */
    need = 0; s = pNtQueryInformationToken(TOKEN_PSEUDO(-4), 1, other, sizeof(other), &need);
    sid2 = s == 0 ? token_sid(other, sizeof(other), &length2) : 0;
    SAY("NtQueryInformationToken/current_process_token", "%08lX same_sid=%d", CODE(s), token_same_sid(sid, length, sid2, length2));
    st("NtQueryInformationToken/current_thread_token", pNtQueryInformationToken(TOKEN_PSEUDO(-5), 1, other, sizeof(other), &need));
    s = pNtQueryInformationToken(TOKEN_PSEUDO(-6), 1, other, sizeof(other), &need);
    sid2 = s == 0 ? token_sid(other, sizeof(other), &length2) : 0;
    SAY("NtQueryInformationToken/current_effective_token", "%08lX same_sid=%d", CODE(s), token_same_sid(sid, length, sid2, length2));
    st("NtQueryInformationToken/current_process", pNtQueryInformationToken(CUR, 1, other, sizeof(other), &need));

    /* 不是令牌；没有 TOKEN_QUERY；关了以后，又给了不认识的类别、太短的长度 */
    h = new_handle();
    st("NtQueryInformationToken/not_a_token", pNtQueryInformationToken(h, 1, other, sizeof(other), &need));
    pNtClose(h);
    h = process_token(TOKEN_QUERY_SOURCE);
    if (h) {
        st("NtQueryInformationToken/no_query_access", pNtQueryInformationToken(h, 1, other, sizeof(other), &need));
        pNtClose(h);
    }
    pNtClose(tok);
    st("NtQueryInformationToken/closed", pNtQueryInformationToken(tok, 1, other, sizeof(other), &need));
    st("NtQueryInformationToken/closed_bad_class", pNtQueryInformationToken(tok, 0x7fff, other, sizeof(other), &need));
    st("NtQueryInformationToken/closed_short", pNtQueryInformationToken(tok, 1, other, 1, &need));
}
