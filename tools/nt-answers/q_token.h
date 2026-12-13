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

/* 打开这个进程的令牌（NtOpenProcessToken、NtOpenProcessTokenEx，ADR 0195），题都记在 NtOpenProcessToken 名下。
 * 文档「ZwOpenProcessTokenEx」（进程句柄、要的权限、句柄属性、放句柄的地方）、「OpenProcessToken」（进程句柄要有
 * PROCESS_QUERY_LIMITED_INFORMATION）、「Access Rights for Access-Token Objects」。打开了就拿 TokenUser 试一下：
 * 能查说明给了 TOKEN_QUERY，C0000022 说明没给。要跑它的人另给 pNtOpenProcessToken、pNtOpenProcessTokenEx；准备动作 weaker_handle。 */
static void token_open_say(const char *id, NTS s, HANDLE h)
{
    BYTE buf[256]; ULONG need = 0;
    if (s) { SAY(id, "%08lX", CODE(s)); return; }
    SAY(id, "00000000 handle=%d query=%08lX", h != NULL, CODE(pNtQueryInformationToken(h, 1, buf, sizeof(buf), &need)));
    pNtClose(h);
}
/* 先打开、再说：参数谁先算 C 语言不管，写成一句的话 h 可能在打开以前就读了 */
static void token_open_with(const char *id, HANDLE process, ULONG access)
{
    HANDLE h = NULL; NTS s = pNtOpenProcessToken(process, access, &h);
    token_open_say(id, s, h);
}
static void token_open_ex(const char *id, ULONG attributes)
{
    HANDLE h = NULL; NTS s = pNtOpenProcessTokenEx(CUR, TOKEN_QUERY, attributes, &h);
    token_open_say(id, s, h);
}
static void q_token_open(void)
{
    HANDLE h = NULL, h2 = NULL, p; NTS s, s2;

    /* 要的权限：查询；只要 TOKEN_QUERY_SOURCE（查不了用户）；MAXIMUM_ALLOWED；GENERIC_READ；什么都不要 */
    token_open_with("NtOpenProcessToken/query", CUR, TOKEN_QUERY);
    token_open_with("NtOpenProcessToken/query_source_only", CUR, TOKEN_QUERY_SOURCE);
    token_open_with("NtOpenProcessToken/maximum_allowed", CUR, 0x02000000);
    token_open_with("NtOpenProcessToken/generic_read", CUR, 0x80000000);
    token_open_with("NtOpenProcessToken/zero_access", CUR, 0);
    /* 打开两次：两个不一样的句柄 */
    s = pNtOpenProcessToken(CUR, TOKEN_QUERY, &h);
    s2 = pNtOpenProcessToken(CUR, TOKEN_QUERY, &h2);
    SAY("NtOpenProcessToken/twice", "%08lX %08lX different=%d", CODE(s), CODE(s2), h != h2);
    if (h) pNtClose(h);
    if (h2) pNtClose(h2);
    /* 进程句柄的权限：只能「有限地查」、能查（PROCESS_QUERY_INFORMATION）、只能读内存（PROCESS_VM_READ） */
    p = weaker_handle(CUR, 0x1000);
    token_open_with("NtOpenProcessToken/limited_process", p, TOKEN_QUERY);
    if (p) pNtClose(p);
    p = weaker_handle(CUR, 0x400);
    token_open_with("NtOpenProcessToken/query_process", p, TOKEN_QUERY);
    if (p) pNtClose(p);
    p = weaker_handle(CUR, 0x10);
    token_open_with("NtOpenProcessToken/no_query_process", p, TOKEN_QUERY);
    /* 关了的进程句柄；不是进程；线程的伪句柄；令牌的伪句柄当进程 */
    if (p) pNtClose(p);
    token_open_with("NtOpenProcessToken/closed_process", p, TOKEN_QUERY);
    h = new_handle();
    token_open_with("NtOpenProcessToken/not_a_process", h, TOKEN_QUERY);
    pNtClose(h);
    token_open_with("NtOpenProcessToken/current_thread", TOKEN_PSEUDO(-2), TOKEN_QUERY);
    token_open_with("NtOpenProcessToken/token_pseudo", TOKEN_PSEUDO(-4), TOKEN_QUERY);
    /* 放句柄的地方是空的 */
    st("NtOpenProcessToken/null_out", pNtOpenProcessToken(CUR, TOKEN_QUERY, NULL));
    /* Ex 的句柄属性：没有、OBJ_INHERIT、OBJ_CASE_INSENSITIVE（和句柄无关）、不认识的一位 */
    token_open_ex("NtOpenProcessToken/ex_plain", 0);
    token_open_ex("NtOpenProcessToken/ex_inherit", 0x2);
    token_open_ex("NtOpenProcessToken/ex_case_insensitive", 0x40);
    token_open_ex("NtOpenProcessToken/ex_unknown_attribute", 0x10000);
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
