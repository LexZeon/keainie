/* SPDX-License-Identifier: MIT
 * 令牌的其余几样：查各类信息、复制、冒充、比较、收窄、查特权够不够、照安全描述判断准不准。只放整卷，只问 64 位。
 * 依据（文档名）：「TOKEN_INFORMATION_CLASS」和各个 TOKEN_* 结构、「DuplicateTokenEx」「ImpersonateLoggedOnUser」「SetThreadToken」「OpenThreadToken」
 * 「RevertToSelf」「ImpersonateAnonymousToken」「CreateRestrictedToken」「PrivilegeCheck」「AccessCheck」「AdjustTokenGroups」「SetTokenInformation」
 * 「Impersonation Levels」「Access Rights for Access-Token Objects」。没有公开文档的 Nt 函数参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；
 * 怎么答以真 Windows 为准。真 Windows 上跑的是管理员，普通用户的样子用文档「CreateRestrictedToken」的 LUA_TOKEN 收窄出来的问（tu_ 开头的）。 */
#include <sddl.h>
#define SC_FN(ret, name, args) static ret (NTAPI *sc_##name) args
SC_FN(NTS, NtOpenProcessToken, (HANDLE, ACCESS_MASK, HANDLE *));
SC_FN(NTS, NtOpenThreadToken, (HANDLE, ACCESS_MASK, BOOLEAN, HANDLE *));
SC_FN(NTS, NtOpenThreadTokenEx, (HANDLE, ACCESS_MASK, BOOLEAN, ULONG, HANDLE *));
SC_FN(NTS, NtDuplicateToken, (HANDLE, ACCESS_MASK, OATTR *, BOOLEAN, int, HANDLE *));
SC_FN(NTS, NtQueryInformationToken, (HANDLE, int, void *, ULONG, ULONG *));
SC_FN(NTS, NtSetInformationToken, (HANDLE, int, void *, ULONG));
SC_FN(NTS, NtFilterToken, (HANDLE, ULONG, void *, void *, void *, HANDLE *));
SC_FN(NTS, NtCompareTokens, (HANDLE, HANDLE, BOOLEAN *));
SC_FN(NTS, NtPrivilegeCheck, (HANDLE, void *, BOOLEAN *));
SC_FN(NTS, NtAccessCheck, (void *, HANDLE, ACCESS_MASK, GENERIC_MAPPING *, void *, ULONG *, ACCESS_MASK *, NTS *));
SC_FN(NTS, NtAdjustGroupsToken, (HANDLE, BOOLEAN, void *, ULONG, void *, ULONG *));
SC_FN(NTS, NtImpersonateAnonymousToken, (HANDLE));
SC_FN(NTS, NtSetInformationThread, (HANDLE, int, void *, ULONG));
SC_FN(NTS, NtQueryObject, (HANDLE, int, void *, ULONG, ULONG *));
SC_FN(NTS, NtClose, (HANDLE));
#undef SC_FN
static int sc_get(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); int all = 1;
#define SC_GET(name) do { sc_##name = (void *)GetProcAddress(nt, #name); if (!sc_##name) { fprintf(stderr, "没有 %s\n", #name); all = 0; } } while (0)
    SC_GET(NtOpenProcessToken); SC_GET(NtOpenThreadToken); SC_GET(NtOpenThreadTokenEx); SC_GET(NtDuplicateToken); SC_GET(NtQueryInformationToken); SC_GET(NtSetInformationToken); SC_GET(NtFilterToken); SC_GET(NtCompareTokens);
    SC_GET(NtPrivilegeCheck); SC_GET(NtAccessCheck); SC_GET(NtAdjustGroupsToken); SC_GET(NtImpersonateAnonymousToken); SC_GET(NtSetInformationThread); SC_GET(NtQueryObject); SC_GET(NtClose);
#undef SC_GET
    return all;
}
static ULONG64 sc_buf[0x400];
/* 一个 SID 说成字：这个用户、这台机器上的用户组、登录号（每回不一样）不照抄 */
static const char *sc_sid(const void *sid)
{
    static char out[4][200]; static int at; char *o = out[at++ & 3], *s = NULL; const BYTE *b = sid;
    if (!sid) return "null";
    if (b[1] == 5 && b[7] == 5 && *(const ULONG *)(b + 8) == 21) { sprintf(o, "machine-%s", *(const ULONG *)(b + 24) >= 1000 || *(const ULONG *)(b + 24) == 500 ? "user" : "group"); if (*(const ULONG *)(b + 24) < 1000 && *(const ULONG *)(b + 24) != 500) sprintf(o + strlen(o), "%lu", (unsigned long)*(const ULONG *)(b + 24)); return o; }
    if (b[1] == 3 && b[7] == 5 && *(const ULONG *)(b + 8) == 5) return "logon";
    if (!ConvertSidToStringSidA((PSID)sid, &s)) return "bad"; snprintf(o, 200, "%s", s); LocalFree(s); return o;
}
static ULONG sc_access(HANDLE h) { struct { ULONG a, b, c, d; BYTE rest[0x30]; } i = { 0 }; return sc_NtQueryObject(h, 0, &i, 0x38, NULL) ? 0xffffffff : i.b; }
/* 这个令牌各类信息：每类说状态、一共要多大、短一个字节答什么，再说里头装的 */
static void sc_dump(const char *who, HANDLE t)
{
    char id[120], line[3000]; NTS s, s2; ULONG need, r;
    for (int c = 1; c <= 50; c++) {
        memset(sc_buf, 0xa5, sizeof(sc_buf)); need = 0xa5; s = sc_NtQueryInformationToken(t, c, sc_buf, sizeof(sc_buf), &need); r = 0xa5; s2 = sc_NtQueryInformationToken(t, c, sc_buf + 0x300, s || !need ? 0 : need - 1, &r); BYTE *b = (BYTE *)sc_buf; line[0] = 0;
#define L(...) snprintf(line + strlen(line), sizeof(line) - strlen(line), __VA_ARGS__)
#define SC_AT(p) ((ULONG)((BYTE *)(p) - b))
        if (!s) switch (c) {
        case 1: L("%s attr=%lx", sc_sid((void *)sc_buf[0]), *(ULONG *)(b + 8)); break;
        case 2: case 11: case 28: case 30: case 37: case 38: { ULONG n = *(ULONG *)b; L("n=%lu", n); ULONG low = ~0u; for (ULONG i = 0; i < n && i < 40; i++) { void *sid = (void *)sc_buf[1 + i * 2]; if (SC_AT(sid) < low) low = SC_AT(sid); L(" %s:%lx", sc_sid(sid), *(ULONG *)(b + 16 + i * 16)); } if (n) L(" first_sid_at=%lx", low); break; }
        case 3: { ULONG n = *(ULONG *)b; L("n=%lu", n); for (ULONG i = 0; i < n && i < 40; i++) L(" %lu:%lx", *(ULONG *)(b + 4 + i * 12), *(ULONG *)(b + 12 + i * 12)); break; }
        case 4: case 5: case 31: L("%s at=%lx", sc_sid((void *)sc_buf[0]), sc_buf[0] ? SC_AT(sc_buf[0]) : 0); break;
        case 6: { ACL *a = (ACL *)sc_buf[0]; if (!a) { L("null"); break; } L("at=%lx rev=%x size=%x count=%u", SC_AT(a), a->AclRevision, a->AclSize, a->AceCount); BYTE *p = (BYTE *)(a + 1); for (int i = 0; i < a->AceCount && i < 10; i++) { L(" %x:%x:%lx:%s", p[0], p[1], *(ULONG *)(p + 4), sc_sid(p + 8)); p += *(USHORT *)(p + 2); } break; }
        case 7: L("%.8s id=%d", (char *)b, *(ULONG64 *)(b + 8) != 0); break;
        case 10: L("token=%d auth=%d expire=%llx type=%lx level=%lx charged=%lx avail=%lx groups=%lu privs=%lu modified=%d", sc_buf[0] != 0, sc_buf[1] != 0, sc_buf[2], *(ULONG *)(b + 0x18), *(ULONG *)(b + 0x1c), *(ULONG *)(b + 0x20), *(ULONG *)(b + 0x24), *(ULONG *)(b + 0x28), *(ULONG *)(b + 0x2c), sc_buf[6] != 0); break;
        case 12: L("session=%d", *(ULONG *)b < 100); break;
        case 25: L("%s attr=%lx at=%lx", sc_sid((void *)sc_buf[0]), *(ULONG *)(b + 8), SC_AT(sc_buf[0])); break;
        case 13: L("sids=%lu len=%lx rsids=%lu rlen=%lx privs=%lu plen=%lx auth=%d", *(ULONG *)b, *(ULONG *)(b + 4), *(ULONG *)(b + 16), *(ULONG *)(b + 20), *(ULONG *)(b + 32), *(ULONG *)(b + 36), *(ULONG64 *)(b + 48) != 0); break;
        case 17: L("origin=%llx", sc_buf[0]); break;
        case 22: L("flags=%lx sidhash=%d count=%lu priv=%d auth=%d type=%lx level=%lx policy=%lx", *(ULONG *)(b + 0x28), sc_buf[0] != 0, sc_buf[0] ? *(ULONG *)sc_buf[0] : 0, sc_buf[2] != 0, sc_buf[3] != 0, *(ULONG *)(b + 0x20), *(ULONG *)(b + 0x24), *(ULONG *)(b + 0x24 + 4)); break;
        case 19: L("handle=%d", sc_buf[0] != 0); if (sc_buf[0]) sc_NtClose((HANDLE)sc_buf[0]); break;
        case 39: case 33: case 34: case 35: case 36: L("version=%x n=%lu", *(USHORT *)b, *(ULONG *)(b + 4)); break;
        default: for (ULONG i = 0; i < need && i < 32; i++) L("%02x", b[i]);
        }
        sprintf(id, "NtQueryInformationToken/%s_%d", who, c);
        /* 有几组、几样特权、等级、是不是提了权的，管理员和普通用户本来就不一样（底座是普通用户，ADR 0195）：打分的只说大小怎么算、短了答什么，里头装的另起一行不打分；
         * 22、39 类没有公开文档说的那么细，底座没做，整行不打分 */
        int own = c == 2 || c == 3 || c == 13 || c == 10 || c == 25 || c == 20;
        if (c == 22 || c == 39) printf("info_%s_%d\t%08lX need=%lx short=%08lX,%lx %s\n", who, c, CODE(s), (unsigned long)need, CODE(s2), (unsigned long)r, line);
        else if (own) { SAY(id, "%08lX short=%08lX same_need=%d", CODE(s), CODE(s2), need == r); printf("info_%s_%d\tneed=%lx %s\n", who, c, (unsigned long)need, line); }
        else SAY(id, "%08lX need=%lx short=%08lX,%lx %s", CODE(s), (unsigned long)need, CODE(s2), (unsigned long)r, line);
    }
}
/* 摆法：组、特权、组和特权都有的、统计里和人数对不对得上 */
static void sc_shape(HANDLE t)
{
    ULONG need, n; NTS s; BYTE *b = (BYTE *)sc_buf;
    s = sc_NtQueryInformationToken(t, 2, sc_buf, sizeof(sc_buf), &need); n = *(ULONG *)b; ULONG sum = 0, first = ~0u, world = 0, label = 0; for (ULONG i = 0; i < n; i++) { BYTE *sid = (BYTE *)sc_buf[1 + i * 2]; sum += 8 + 4 * sid[1]; if (SC_AT(sid) < first) first = SC_AT(sid); if (!strcmp(sc_sid(sid), "S-1-1-0")) world = *(ULONG *)(b + 16 + i * 16); if (sid[7] == 16) label = *(ULONG *)(b + 16 + i * 16); }
    SAY("NtQueryInformationToken/groups_shape", "%08lX first=%d tight=%d world=%lx label=%lx", CODE(s), first == 8 + n * 16, need == first + sum, (unsigned long)world, (unsigned long)label);
    ULONG groups = n; s = sc_NtQueryInformationToken(t, 3, sc_buf, sizeof(sc_buf), &need); ULONG privs = *(ULONG *)b; SAY("NtQueryInformationToken/privileges_shape", "%08lX tight=%d", CODE(s), need == 4 + 12 * privs);
    s = sc_NtQueryInformationToken(t, 13, sc_buf, sizeof(sc_buf), &need); SAY("NtQueryInformationToken/both_shape", "%08lX sids=%d privs=%d plen=%d rsids=%lu,%llx tight=%d first_is_user=%d", CODE(s), *(ULONG *)b == groups + 1, *(ULONG *)(b + 32) == privs, *(ULONG *)(b + 36) == privs * 12, (unsigned long)*(ULONG *)(b + 16), (unsigned long long)sc_buf[3], need == 0x38 + *(ULONG *)(b + 4) + *(ULONG *)(b + 36), !strcmp(sc_sid((void *)*(ULONG64 *)sc_buf[1]), "machine-user"));
    s = sc_NtQueryInformationToken(t, 10, sc_buf, 0x38, &need); SAY("NtQueryInformationToken/statistics_shape", "%08lX ids=%d,%d,%d groups=%d privs=%d expire=%llx type=%lx level=%lx charged=%lx", CODE(s), sc_buf[0] != 0, sc_buf[1] != 0, sc_buf[6] != 0, *(ULONG *)(b + 0x28) == groups, *(ULONG *)(b + 0x2c) == privs, (unsigned long long)sc_buf[2], (unsigned long)*(ULONG *)(b + 0x18), (unsigned long)*(ULONG *)(b + 0x1c), (unsigned long)*(ULONG *)(b + 0x20));
    s = sc_NtQueryInformationToken(t, 25, sc_buf, 0x100, &need); SAY("NtQueryInformationToken/integrity_shape", "%08lX need=%lx at=%lx attr=%lx mandatory=%d", CODE(s), (unsigned long)need, SC_AT(sc_buf[0]), (unsigned long)*(ULONG *)(b + 8), ((BYTE *)sc_buf[0])[7] == 16);
    need = 0xa5; sc_buf[0] = 0xa5; s = sc_NtQueryInformationToken(t, 19, sc_buf, 8, &need); SAY("NtQueryInformationToken/linked_8", "%08lX need=%lx out=%llx", CODE(s), (unsigned long)need, (unsigned long long)sc_buf[0]);
    need = 0xa5; ULONG up = 0xa5; s = sc_NtQueryInformationToken(t, 20, &up, 4, &need); SAY("NtQueryInformationToken/elevation_4", "%08lX need=%lx zero_or_one=%d", CODE(s), (unsigned long)need, up < 2);
    for (int c = 51; c < 60; c++) { char id[60]; need = 0xa5; s = sc_NtQueryInformationToken(t, c, sc_buf, 0x100, &need); sprintf(id, "NtQueryInformationToken/class_%d", c); SAY(id, "%08lX need=%lx", CODE(s), (unsigned long)need); }
    { HANDLE weak; DuplicateHandle(CUR, t, CUR, &weak, TOKEN_QUERY, FALSE, 0); s = sc_NtQueryInformationToken(weak, 7, sc_buf, 16, &need); SAY("NtQueryInformationToken/source_needs_right", "%08lX", CODE(s)); sc_NtClose(weak); }
}
static void sc_say(const char *id, NTS s, HANDLE h)
{
    if (s) { SAY(id, "%08lX", CODE(s)); return; }
    ULONG b[14] = { 0 }; NTS q = sc_NtQueryInformationToken(h, 10, b, 0x38, &(ULONG){ 0 }); SAY(id, "00000000 access=%lx stat=%08lX type=%lx level=%lx", (unsigned long)sc_access(h), CODE(q), (unsigned long)b[6], (unsigned long)b[7]); sc_NtClose(h);
}
static void sc_dup(const char *id, HANDLE t, ULONG access, OATTR *oa, int effective, int type)
{
    HANDLE h = (HANDLE)0xa5; NTS s = sc_NtDuplicateToken(t, access, oa, (BOOLEAN)effective, type, &h); sc_say(id, s, h);
}
static void sc_open_thread(const char *id, HANDLE t, ULONG access, int self) { HANDLE h = (HANDLE)0xa5; NTS s = sc_NtOpenThreadToken(t, access, (BOOLEAN)self, &h); sc_say(id, s, h); }
static NTS sc_wear(HANDLE t, HANDLE token) { return sc_NtSetInformationThread(t, 5, &token, sizeof(token)); }
static DWORD WINAPI sc_rest(void *arg) { WaitForSingleObject(arg, INFINITE); return 0; }

static void sc_tokens(HANDLE t)
{
    NTS s; HANDLE h, h2, imp[4] = { 0 }, weak; BOOLEAN same; ULONG r;
    /* 复制：SECURITY_QUALITY_OF_SERVICE 的等级、种类、权限 */
    SECURITY_QUALITY_OF_SERVICE q = { sizeof(q), SecurityImpersonation, 0, 0 }; OATTR oa = { sizeof(oa), 0, 0, 0, 0, &q };
    sc_dup("NtDuplicateToken/primary_same_access", t, 0, NULL, 0, 1); sc_dup("NtDuplicateToken/primary_max", t, 0x02000000, NULL, 0, 1); sc_dup("NtDuplicateToken/primary_query", t, 8, NULL, 0, 1); sc_dup("NtDuplicateToken/impersonation_no_qos", t, 8, NULL, 0, 2);
    for (int i = 0; i < 5; i++) { char id[60]; q.ImpersonationLevel = i; sprintf(id, "NtDuplicateToken/impersonation_%d", i); sc_dup(id, t, 0xf01ff, &oa, 0, 2); if (i < 4) sc_NtDuplicateToken(t, 0xf01ff, &oa, 0, 2, &imp[i]); }
    q.ImpersonationLevel = 2; sc_dup("NtDuplicateToken/type_0", t, 8, &oa, 0, 0); sc_dup("NtDuplicateToken/type_3", t, 8, &oa, 0, 3); sc_dup("NtDuplicateToken/effective_only", t, 8, &oa, 1, 2); sc_dup("NtDuplicateToken/bad_handle", (HANDLE)0x7ffc, 8, &oa, 0, 2); sc_dup("NtDuplicateToken/process", CUR, 8, &oa, 0, 2); sc_dup("NtDuplicateToken/pseudo", (HANDLE)-4, 8, &oa, 0, 2);
    q.Length = 4; sc_dup("NtDuplicateToken/qos_short", t, 8, &oa, 0, 2); q.Length = sizeof(q);
    s = sc_NtDuplicateToken(t, 8, &oa, 0, 2, NULL); SAY("NtDuplicateToken/null_out", "%08lX", CODE(s));
    for (int i = 0; i < 4; i++) for (int j = 0; j < 4; j++) { char id[60]; q.ImpersonationLevel = j; sprintf(id, "NtDuplicateToken/raise_%d_to_%d", i, j); sc_dup(id, imp[i], 0, &oa, 0, 2); }
    q.ImpersonationLevel = 2; sc_dup("NtDuplicateToken/impersonation_to_primary", imp[2], 0, &oa, 0, 1); sc_dup("NtDuplicateToken/identify_to_primary", imp[1], 0, &oa, 0, 1);
    DuplicateHandle(CUR, t, CUR, &weak, TOKEN_QUERY, FALSE, 0); sc_dup("NtDuplicateToken/needs_duplicate", weak, 8, &oa, 0, 2); sc_NtClose(weak);
    /* 没冒充时 */
    sc_open_thread("NtOpenThreadToken/none", CURT, 8, 1); sc_open_thread("NtOpenThreadToken/process_handle", CUR, 8, 1); sc_open_thread("NtOpenThreadToken/bad_handle", (HANDLE)0x7ffc, 8, 1); sc_open_thread("NtOpenThreadToken/none_no_access", CURT, 0, 1);
    s = sc_NtOpenThreadToken(CURT, 8, 1, NULL); SAY("NtOpenThreadToken/null_out", "%08lX", CODE(s)); h = (HANDLE)0xa5; s = sc_NtOpenThreadToken(CURT, 8, 1, &h); SAY("NtOpenThreadToken/none_out", "%08lX out=%llx", CODE(s), (unsigned long long)(ULONG_PTR)h);
    /* 冒充 */
    /* 说答案以前先脱下来：冒充着「匿名」「只识别」时，连往标准输出写都不一定准 */
    for (int i = 0; i < 4; i++) { char id[60]; s = sc_wear(CURT, imp[i]); h = 0; NTS o = sc_NtOpenThreadToken(CURT, 8, 1, &h), o2; ULONG b[14] = { 0 }; if (!o) { sc_NtQueryInformationToken(h, 10, b, 0x38, &r); sc_NtClose(h); } h = 0; o2 = sc_NtOpenThreadToken(CURT, 8, 0, &h); if (!o2) sc_NtClose(h); sc_wear(CURT, 0); sprintf(id, "NtSetInformationThread/impersonate_%d", i); SAY(id, "%08lX open=%08lX as_self_0=%08lX type=%lx level=%lx", CODE(s), CODE(o), CODE(o2), (unsigned long)b[6], (unsigned long)b[7]); sc_wear(CURT, 0); }
    s = sc_wear(CURT, imp[2]); sc_open_thread("NtOpenThreadToken/max", CURT, 0x02000000, 1); sc_open_thread("NtOpenThreadToken/zero_access", CURT, 0, 1); h = 0; s = sc_NtOpenThreadTokenEx(CURT, 8, 1, 2, &h); DWORD f = 0; GetHandleInformation(h, &f); SAY("NtOpenThreadToken/ex_inherit", "%08lX flags=%lx", CODE(s), (unsigned long)f); if (h) sc_NtClose(h);
    { BYTE b[200]; s = sc_NtQueryInformationToken((HANDLE)-5, 9, b, 4, &r); SAY("NtQueryInformationToken/thread_pseudo", "%08lX level=%lx", CODE(s), (unsigned long)*(ULONG *)b); s = sc_NtQueryInformationToken((HANDLE)-6, 8, b, 4, &r); SAY("NtQueryInformationToken/effective_pseudo", "%08lX type=%lx", CODE(s), (unsigned long)*(ULONG *)b); s = sc_NtQueryInformationToken((HANDLE)-4, 8, b, 4, &r); SAY("NtQueryInformationToken/process_pseudo", "%08lX type=%lx", CODE(s), (unsigned long)*(ULONG *)b); }
    s = sc_wear(CURT, 0); SAY("NtSetInformationThread/impersonate_none", "%08lX", CODE(s)); sc_open_thread("NtOpenThreadToken/after_revert", CURT, 8, 1); s = sc_wear(CURT, t); SAY("NtSetInformationThread/impersonate_primary", "%08lX", CODE(s)); sc_wear(CURT, 0); s = sc_wear(CURT, (HANDLE)0x7ffc); SAY("NtSetInformationThread/impersonate_bad", "%08lX", CODE(s)); s = sc_wear(CURT, CUR); SAY("NtSetInformationThread/impersonate_process", "%08lX", CODE(s));
    h = CreateEventW(NULL, 0, 0, NULL); s = sc_wear(CURT, h); SAY("NtSetInformationThread/impersonate_event", "%08lX", CODE(s)); CloseHandle(h); s = sc_NtSetInformationThread(CURT, 5, &imp[2], 4); SAY("NtSetInformationThread/impersonate_short", "%08lX", CODE(s));
    DuplicateHandle(CUR, imp[2], CUR, &weak, TOKEN_QUERY, FALSE, 0); s = sc_wear(CURT, weak); SAY("NtSetInformationThread/impersonate_needs_right", "%08lX", CODE(s)); sc_wear(CURT, 0); sc_NtClose(weak);
    { HANDLE go = CreateEventW(NULL, 1, 0, NULL), th = CreateThread(NULL, 0, sc_rest, go, 0, NULL); s = sc_wear(th, imp[2]); sc_open_thread("NtOpenThreadToken/other_thread", th, 8, 1); SAY("NtSetInformationThread/impersonate_other", "%08lX", CODE(s)); sc_open_thread("NtOpenThreadToken/this_thread_not", CURT, 8, 1); sc_wear(th, 0); DuplicateHandle(CUR, th, CUR, &weak, THREAD_SET_LIMITED_INFORMATION, FALSE, 0); s = sc_wear(weak, imp[2]); SAY("NtSetInformationThread/impersonate_thread_right", "%08lX", CODE(s)); sc_NtClose(weak); SetEvent(go); WaitForSingleObject(th, INFINITE); s = sc_wear(th, imp[2]); SAY("NtSetInformationThread/impersonate_exited", "%08lX", CODE(s)); CloseHandle(th); CloseHandle(go); }
    { BOOL ok = ImpersonateSelf(SecurityImpersonation); h = 0; BOOL o = OpenThreadToken(CURT, TOKEN_QUERY, TRUE, &h); SAY("NtOpenThreadToken/impersonate_self", "ok=%d open=%d", ok, o); if (h) CloseHandle(h); RevertToSelf(); o = OpenThreadToken(CURT, TOKEN_QUERY, TRUE, &h); SAY("NtOpenThreadToken/revert_error", "open=%d error=%lu", o, (unsigned long)GetLastError()); }
    /* 匿名 */
    s = sc_NtImpersonateAnonymousToken(CURT); h = 0; NTS o = sc_NtOpenThreadToken(CURT, 8, 1, &h); { char who[200] = "-"; ULONG lv = 99, ty = 99; if (!o) { sc_NtQueryInformationToken(h, 1, sc_buf, 0x100, &r); snprintf(who, 200, "%s", sc_sid((void *)sc_buf[0])); sc_NtQueryInformationToken(h, 9, &lv, 4, &r); sc_NtQueryInformationToken(h, 8, &ty, 4, &r); } sc_wear(CURT, 0); SAY("NtImpersonateAnonymousToken/this", "%08lX open=%08lX who=%s type=%lu level=%lu", CODE(s), CODE(o), who, (unsigned long)ty, (unsigned long)lv); if (h) { sc_wear(CURT, 0); sc_NtClose(h); } } s = sc_NtImpersonateAnonymousToken((HANDLE)0x7ffc); SAY("NtImpersonateAnonymousToken/bad", "%08lX", CODE(s)); sc_wear(CURT, 0);
    /* 比 */
#define SC_SAME(id, a, b) do { same = 0xa5; s = sc_NtCompareTokens(a, b, &same); SAY("NtCompareTokens/" id, "%08lX %x", CODE(s), same); } while (0)
    SC_SAME("self", t, t); SC_SAME("duplicate", t, imp[2]); SC_SAME("bad_first", (HANDLE)0x7ffc, t); SC_SAME("bad_second", t, (HANDLE)0x7ffc); SC_SAME("not_token", t, CUR); s = sc_NtCompareTokens(t, t, NULL); SAY("NtCompareTokens/null_out", "%08lX", CODE(s));
    s = sc_NtFilterToken(t, 1, NULL, NULL, NULL, &h); if (!s) { SC_SAME("filtered", t, h); sc_NtClose(h); }
    /* 特权够不够（文档「PrivilegeCheck」） */
    { struct { ULONG n, control; struct { ULONG lo, hi, attr; } p[3]; } ps; BOOLEAN ok; char line[100];
#define SC_PRIV(id, tok, cnt, ctl, a, b) do { memset(&ps, 0, sizeof(ps)); ps.n = cnt; ps.control = ctl; ps.p[0].lo = a; ps.p[1].lo = b; ok = 0xa5; s = sc_NtPrivilegeCheck(tok, &ps, &ok); sprintf(line, "%08lX ok=%x attr=%lx,%lx", CODE(s), ok, (unsigned long)ps.p[0].attr, (unsigned long)ps.p[1].attr); SAY("NtPrivilegeCheck/" id, "%s", line); } while (0)
      SC_PRIV("enabled", t, 1, 0, 23, 0); SC_PRIV("disabled", t, 1, 0, 19, 0); SC_PRIV("not_held", t, 1, 0, 2, 0); SC_PRIV("any_of_two", t, 2, 0, 19, 23); SC_PRIV("all_of_two", t, 2, 1, 19, 23); SC_PRIV("all_one", t, 1, 1, 23, 0); SC_PRIV("none", t, 0, 0, 0, 0); SC_PRIV("none_all", t, 0, 1, 0, 0); SC_PRIV("identify", imp[1], 1, 0, 23, 0); SC_PRIV("anonymous", imp[0], 1, 0, 23, 0); SC_PRIV("impersonate", imp[2], 1, 0, 23, 0); SC_PRIV("bad_handle", (HANDLE)0x7ffc, 1, 0, 23, 0); s = sc_NtPrivilegeCheck(t, NULL, &ok); SAY("NtPrivilegeCheck/null_set", "%08lX", CODE(s)); s = sc_NtPrivilegeCheck(t, &ps, NULL); SAY("NtPrivilegeCheck/null_out", "%08lX", CODE(s)); }
    /* 照安全描述判断（文档「AccessCheck」「How AccessCheck Works」） */
    { GENERIC_MAPPING m = { 0x120089, 0x120116, 0x1200a0, 0x1f01ff }; ULONG64 ps[32]; ULONG pn; ACCESS_MASK g; NTS st; PSECURITY_DESCRIPTOR sd;
#define SC_CHECK(id, sddl, tok, want) do { sd = NULL; if (!ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl, 1, &sd, NULL)) { SAY("NtAccessCheck/" id, "no_sd %lu", (unsigned long)GetLastError()); break; } pn = sizeof(ps); g = 0xa5a5a5a5; st = (NTS)0xa5a5a5a5; memset(ps, 0xa5, sizeof(ps)); s = sc_NtAccessCheck(sd, tok, want, &m, ps, &pn, &g, &st); SAY("NtAccessCheck/" id, "%08lX status=%08lX granted=%lx used=%lx privs=%lx", CODE(s), CODE(st), (unsigned long)g, (unsigned long)pn, (unsigned long)(ULONG)ps[0]); LocalFree(sd); } while (0)
      SC_CHECK("everyone_all", "O:SYG:SYD:(A;;FA;;;WD)", imp[2], 1); SC_CHECK("everyone_read_want_write", "O:SYG:SYD:(A;;FR;;;WD)", imp[2], 2); SC_CHECK("everyone_read_max", "O:SYG:SYD:(A;;FR;;;WD)", imp[2], 0x02000000); SC_CHECK("everyone_read_max_and_write", "O:SYG:SYD:(A;;FR;;;WD)", imp[2], 0x02000002); SC_CHECK("deny_first", "O:SYG:SYD:(D;;0x2;;;WD)(A;;FA;;;WD)", imp[2], 3); SC_CHECK("deny_first_max", "O:SYG:SYD:(D;;0x2;;;WD)(A;;FA;;;WD)", imp[2], 0x02000000); SC_CHECK("allow_first", "O:SYG:SYD:(A;;0x3;;;WD)(D;;0x2;;;WD)", imp[2], 3); SC_CHECK("empty_dacl", "O:SYG:SYD:", imp[2], 1); SC_CHECK("null_dacl", "O:SYG:SY", imp[2], 1); SC_CHECK("null_dacl_max", "O:SYG:SY", imp[2], 0x02000000); SC_CHECK("want_none", "O:SYG:SYD:(A;;FR;;;WD)", imp[2], 0); SC_CHECK("generic_wanted", "O:SYG:SYD:(A;;FA;;;WD)", imp[2], 0x80000000); SC_CHECK("inherit_only", "O:SYG:SYD:(A;IO;FA;;;WD)", imp[2], 1); SC_CHECK("system_only", "O:SYG:SYD:(A;;FA;;;SY)", imp[2], 1); SC_CHECK("two_halves", "O:SYG:SYD:(A;;0x1;;;WD)(A;;0x2;;;BU)", imp[2], 3); SC_CHECK("no_owner", "G:SYD:(A;;FA;;;WD)", imp[2], 1); SC_CHECK("no_group", "O:SYD:(A;;FA;;;WD)", imp[2], 1); SC_CHECK("primary", "O:SYG:SYD:(A;;FA;;;WD)", t, 1); SC_CHECK("identify", "O:SYG:SYD:(A;;FA;;;WD)", imp[1], 1); SC_CHECK("anonymous", "O:SYG:SYD:(A;;FA;;;WD)", imp[0], 1); SC_CHECK("bad_token", "O:SYG:SYD:(A;;FA;;;WD)", (HANDLE)0x7ffc, 1); SC_CHECK("security_access", "O:SYG:SYD:(A;;FR;;;WD)", imp[2], 0x01000000); SC_CHECK("take_owner", "O:SYG:SYD:", imp[2], 0x80000);
      { char mine[300]; snprintf(mine, sizeof(mine), "O:%sG:SYD:", ""); char *u = NULL; sc_NtQueryInformationToken(t, 1, sc_buf, 0x100, &r); ConvertSidToStringSidA((PSID)sc_buf[0], &u); snprintf(mine, sizeof(mine), "O:%sG:SYD:", u); SC_CHECK("owner_read_control", mine, imp[2], 0x20000); SC_CHECK("owner_write_dac", mine, imp[2], 0x40000); SC_CHECK("owner_max", mine, imp[2], 0x02000000); SC_CHECK("owner_delete", mine, imp[2], 0x10000); snprintf(mine, sizeof(mine), "O:SYG:SYD:(A;;0x4;;;%s)", u); SC_CHECK("by_user", mine, imp[2], 4); LocalFree(u); }
      ConvertStringSecurityDescriptorToSecurityDescriptorA("O:SYG:SYD:(A;;FA;;;WD)", 1, &sd, NULL); pn = 4; s = sc_NtAccessCheck(sd, imp[2], 1, &m, ps, &pn, &g, &st); SAY("NtAccessCheck/privs_short", "%08lX used=%lx", CODE(s), (unsigned long)pn); pn = 0; s = sc_NtAccessCheck(sd, imp[2], 1, &m, NULL, &pn, &g, &st); SAY("NtAccessCheck/privs_null", "%08lX used=%lx", CODE(s), (unsigned long)pn); pn = sizeof(ps); s = sc_NtAccessCheck(NULL, imp[2], 1, &m, ps, &pn, &g, &st); SAY("NtAccessCheck/null_sd", "%08lX", CODE(s)); s = sc_NtAccessCheck(sd, imp[2], 1, NULL, ps, &pn, &g, &st); SAY("NtAccessCheck/null_mapping", "%08lX", CODE(s)); s = sc_NtAccessCheck(sd, imp[2], 1, &m, ps, &pn, NULL, &st); SAY("NtAccessCheck/null_granted", "%08lX", CODE(s));
      DuplicateHandle(CUR, imp[2], CUR, &weak, TOKEN_IMPERSONATE, FALSE, 0); s = sc_NtAccessCheck(sd, weak, 1, &m, ps, &pn, &g, &st); SAY("NtAccessCheck/needs_query", "%08lX", CODE(s)); sc_NtClose(weak); LocalFree(sd); }
    /* 收窄（文档「CreateRestrictedToken」） */
    { struct { ULONG n; struct { ULONG lo, hi, attr; } p[2]; } del = { 1, { { 23, 0, 0 } } }; struct { ULONG n; SID_AND_ATTRIBUTES a[2]; } off = { 1, { { NULL, 0 } } }; PSID wd = NULL, bu = NULL; ConvertStringSidToSidA("S-1-1-0", &wd); ConvertStringSidToSidA("S-1-5-32-545", &bu); ULONG b[1000]; char line[300];
#define SC_FILTER(id, flags, g, p, rs) do { h = 0; s = sc_NtFilterToken(t, flags, g, p, rs, &h); if (s) { SAY("NtFilterToken/" id, "%08lX", CODE(s)); break; } line[0] = 0; ULONG has = 9, n; sc_NtQueryInformationToken(h, 21, &has, 4, &r); sprintf(line, "restricted=%lx", (unsigned long)has); sc_NtQueryInformationToken(h, 3, b, sizeof(b), &r); n = b[0]; sprintf(line + strlen(line), " only_23=%d no_23=%d", n == 1 && b[1] == 23, ({ int y = 1; for (ULONG i = 0; i < n; i++) if (b[1 + i * 3] == 23) y = 0; y; })); sc_NtQueryInformationToken(h, 2, b, sizeof(b), &r); for (ULONG i = 0; i < b[0]; i++) if (EqualSid(((TOKEN_GROUPS *)b)->Groups[i].Sid, wd)) sprintf(line + strlen(line), " world=%lx", (unsigned long)((TOKEN_GROUPS *)b)->Groups[i].Attributes); sc_NtQueryInformationToken(h, 11, b, sizeof(b), &r); sprintf(line + strlen(line), " rsids=%lu", (unsigned long)b[0]); SAY("NtFilterToken/" id, "00000000 %s", line); sc_NtClose(h); } while (0)
      SC_FILTER("nothing", 0, NULL, NULL, NULL); SC_FILTER("max_privilege", 1, NULL, NULL, NULL); SC_FILTER("delete_23", 0, NULL, &del, NULL); off.a[0].Sid = wd; SC_FILTER("world_deny_only", 0, &off, NULL, NULL); SC_FILTER("restrict_world", 0, NULL, NULL, &off); SC_FILTER("write_restricted", 8, NULL, NULL, &off); SC_FILTER("bad_flags", 0x100, NULL, NULL, NULL); off.a[0].Attributes = 7; SC_FILTER("restrict_with_attributes", 0, NULL, NULL, &off);
      s = sc_NtFilterToken((HANDLE)0x7ffc, 0, NULL, NULL, NULL, &h); SAY("NtFilterToken/bad_handle", "%08lX", CODE(s)); DuplicateHandle(CUR, t, CUR, &weak, TOKEN_QUERY, FALSE, 0); s = sc_NtFilterToken(weak, 0, NULL, NULL, NULL, &h); SAY("NtFilterToken/needs_duplicate", "%08lX", CODE(s)); sc_NtClose(weak); s = sc_NtFilterToken(t, 0, NULL, NULL, NULL, NULL); SAY("NtFilterToken/null_out", "%08lX", CODE(s));
      /* 收窄了的令牌判断准不准：受限的 SID 也要准 */
      GENERIC_MAPPING m = { 0x120089, 0x120116, 0x1200a0, 0x1f01ff }; ULONG64 ps[32]; ULONG pn = sizeof(ps); ACCESS_MASK g; NTS st; PSECURITY_DESCRIPTOR sd; HANDLE lim = 0, li = 0; off.a[0].Sid = bu; off.a[0].Attributes = 0; sc_NtFilterToken(t, 0, NULL, NULL, &off, &lim); sc_NtDuplicateToken(lim, 0xf01ff, &oa, 0, 2, &li);
      SC_CHECK("restricted_not_named", "O:SYG:SYD:(A;;FA;;;WD)", li, 1); SC_CHECK("restricted_named", "O:SYG:SYD:(A;;FA;;;WD)(A;;0x1;;;BU)", li, 1); SC_CHECK("restricted_max", "O:SYG:SYD:(A;;FA;;;WD)(A;;0x1;;;BU)", li, 0x02000000); if (lim) sc_NtClose(lim); if (li) sc_NtClose(li);
      off.a[0].Sid = wd; sc_NtFilterToken(t, 0, &off, NULL, NULL, &lim); sc_NtDuplicateToken(lim, 0xf01ff, &oa, 0, 2, &li); SC_CHECK("deny_only_allow", "O:SYG:SYD:(A;;FA;;;WD)", li, 1); SC_CHECK("deny_only_deny", "O:SYG:SYD:(D;;0x1;;;WD)(A;;FA;;;BU)", li, 1);
      LocalFree(wd); LocalFree(bu); }
    /* 完整性低的令牌（文档「Mandatory Integrity Control」）：没标签的对象算中等 */
    { GENERIC_MAPPING m = { 0x120089, 0x120116, 0x1200a0, 0x1f01ff }; ULONG64 ps[32]; ULONG pn; ACCESS_MASK g; NTS st; PSECURITY_DESCRIPTOR sd; PSID li = NULL; HANDLE c = 0; ConvertStringSidToSidA("S-1-16-4096", &li); SID_AND_ATTRIBUTES a = { li, 0x20 }; q.ImpersonationLevel = 2; sc_NtDuplicateToken(t, 0xf01ff, &oa, 0, 2, &c); sc_NtSetInformationToken(c, 25, &a, 16);
      SC_CHECK("low_read", "O:SYG:SYD:(A;;FA;;;WD)", c, 1); SC_CHECK("low_write", "O:SYG:SYD:(A;;FA;;;WD)", c, 2); SC_CHECK("low_max", "O:SYG:SYD:(A;;FA;;;WD)", c, 0x02000000); SC_CHECK("low_delete", "O:SYG:SYD:(A;;FA;;;WD)", c, 0x10000); SC_CHECK("low_write_dac", "O:SYG:SYD:(A;;FA;;;WD)", c, 0x40000); SC_CHECK("low_labelled_low", "O:SYG:SYD:(A;;FA;;;WD)S:(ML;;NW;;;LW)", c, 0x02000000); SC_CHECK("low_no_read_up", "O:SYG:SYD:(A;;FA;;;WD)S:(ML;;NR;;;ME)", c, 0x02000000); SC_CHECK("low_no_execute_up", "O:SYG:SYD:(A;;FA;;;WD)S:(ML;;NX;;;ME)", c, 0x02000000); SC_CHECK("low_null_dacl", "O:SYG:SY", c, 2); sc_NtClose(c); LocalFree(li); }
    /* 改组、改信息 */
    { ULONG b[1000], back[1000]; r = 0xa5; TOKEN_GROUPS *g = (TOKEN_GROUPS *)b; PSID wd = NULL, no = NULL; ConvertStringSidToSidA("S-1-1-0", &wd); ConvertStringSidToSidA("S-1-5-99", &no); g->GroupCount = 1; g->Groups[0].Sid = wd; g->Groups[0].Attributes = 0; s = sc_NtAdjustGroupsToken(imp[2], 0, g, sizeof(back), back, &r); SAY("NtAdjustGroupsToken/mandatory_off", "%08lX ret=%lx n=%lu", CODE(s), (unsigned long)r, s ? 99ul : (unsigned long)back[0]); g->Groups[0].Attributes = 4; r = 0xa5; s = sc_NtAdjustGroupsToken(imp[2], 0, g, sizeof(back), back, &r); SAY("NtAdjustGroupsToken/keep_on", "%08lX ret=%lx n=%lu", CODE(s), (unsigned long)r, s ? 99ul : (unsigned long)back[0]); g->Groups[0].Sid = no; r = 0xa5; s = sc_NtAdjustGroupsToken(imp[2], 0, g, sizeof(back), back, &r); SAY("NtAdjustGroupsToken/not_held", "%08lX ret=%lx", CODE(s), (unsigned long)r); r = 0xa5; s = sc_NtAdjustGroupsToken(imp[2], 1, NULL, 0, NULL, &r); SAY("NtAdjustGroupsToken/reset", "%08lX ret=%lx", CODE(s), (unsigned long)r); s = sc_NtAdjustGroupsToken(imp[2], 0, NULL, 0, NULL, NULL); SAY("NtAdjustGroupsToken/null_new", "%08lX", CODE(s)); s = sc_NtAdjustGroupsToken((HANDLE)0x7ffc, 1, NULL, 0, NULL, NULL); SAY("NtAdjustGroupsToken/bad_handle", "%08lX", CODE(s)); LocalFree(wd); LocalFree(no); }
#define SC_SET(id, tok, c, p, n) do { s = sc_NtSetInformationToken(tok, c, p, n); SAY("NtSetInformationToken/" id, "%08lX", CODE(s)); } while (0)
    { PSID ml = NULL, li = NULL, me, hi = NULL; ULONG64 u[64]; ConvertStringSidToSidA("S-1-16-8192", &ml); ConvertStringSidToSidA("S-1-16-4096", &li); ConvertStringSidToSidA("S-1-16-16384", &hi); SID_AND_ATTRIBUTES a = { li, 0x20 }; HANDLE c; sc_NtDuplicateToken(t, 0xf01ff, &oa, 0, 2, &c); SC_SET("integrity_low", c, 25, &a, 16); sc_NtQueryInformationToken(c, 25, sc_buf, 0x100, &r); SAY("NtQueryInformationToken/integrity_now", "%s attr=%lx", sc_sid((void *)sc_buf[0]), (unsigned long)(ULONG)sc_buf[1]); a.Sid = ml; SC_SET("integrity_back_up", c, 25, &a, 16); a.Sid = hi; SC_SET("integrity_system", c, 25, &a, 16); SC_SET("integrity_short", c, 25, &a, 8);
      sc_NtQueryInformationToken(t, 1, u, sizeof(u), &r); me = (PSID)u[0]; SC_SET("owner_me", c, 4, &me, 8); PSID wd = NULL; ConvertStringSidToSidA("S-1-1-0", &wd); SC_SET("owner_world", c, 4, &wd, 8); SC_SET("group_world", c, 5, &wd, 8); { PSID no = NULL; ConvertStringSidToSidA("S-1-5-99", &no); SC_SET("group_not_held", c, 5, &no, 8); LocalFree(no); }
      ACL *acl = calloc(1, 0x100); InitializeAcl(acl, 0x100, 2); AddAccessAllowedAce(acl, 2, 0x10000000, wd); void *pa = acl; SC_SET("dacl", c, 6, &pa, 8); sc_NtQueryInformationToken(c, 6, sc_buf, sizeof(sc_buf), &r); { ACL *n = (ACL *)sc_buf[0]; SAY("NtQueryInformationToken/dacl_now", "count=%u size=%x ret=%lx", n ? n->AceCount : 99, n ? n->AclSize : 0, (unsigned long)r); } pa = NULL; SC_SET("dacl_null", c, 6, &pa, 8); r = 0; s = sc_NtQueryInformationToken(c, 6, sc_buf, sizeof(sc_buf), &r); SAY("NtQueryInformationToken/dacl_null_now", "%08lX null=%d ret=%lx", CODE(s), sc_buf[0] == 0, (unsigned long)r);
      ULONG v = 0; SC_SET("session", c, 12, &v, 4); SC_SET("user", c, 1, u, 16); SC_SET("groups", c, 2, u, 16); SC_SET("type", c, 8, &v, 4); SC_SET("virtualization_allowed", c, 23, &v, 4); SC_SET("virtualization_enabled", c, 24, &v, 4); SC_SET("ui_access", c, 26, &v, 4); SC_SET("mandatory_policy", c, 27, &v, 4); SC_SET("origin", c, 17, u, 8); SC_SET("linked", c, 19, u, 8); SC_SET("class_0", c, 0, &v, 4); SC_SET("class_60", c, 60, &v, 4); SC_SET("bad_handle", (HANDLE)0x7ffc, 25, &a, 16); DuplicateHandle(CUR, c, CUR, &weak, TOKEN_QUERY, FALSE, 0); SC_SET("needs_adjust_default", weak, 25, &a, 16); sc_NtClose(weak); sc_NtClose(c); free(acl); LocalFree(wd); LocalFree(ml); LocalFree(li); LocalFree(hi); }
    for (int i = 0; i < 4; i++) if (imp[i]) sc_NtClose(imp[i]);
    (void)h2;
}
/* 拿一个令牌开子进程（文档「CreateProcessAsUserW」）：令牌要 TOKEN_ASSIGN_PRIMARY、TOKEN_DUPLICATE、TOKEN_QUERY，要是主令牌 */
static void sc_as_user(void)
{
    static const ULONG each[] = { 0xf01ff, 0xf01fe, 0xf01fd, 0xf01f7, 0xb }; char self[MAX_PATH], line[MAX_PATH + 40]; HANDLE t, d; GetModuleFileNameA(NULL, self, MAX_PATH); snprintf(line, sizeof(line), "\"%s\" no_such_group", self);
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t)) return;
    for (int i = 0; i < 8; i++) {
        STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi = { 0 }; char id[60]; d = NULL;
        if (i < 5) DuplicateTokenEx(t, each[i], NULL, SecurityImpersonation, TokenPrimary, &d); else if (i == 5) DuplicateTokenEx(t, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenImpersonation, &d); else if (i == 6) d = (HANDLE)0xabc4; else CreateRestrictedToken(t, DISABLE_MAX_PRIVILEGE, 0, NULL, 0, NULL, 0, NULL, &d);
        SetLastError(0); BOOL ok = CreateProcessAsUserA(d, self, line, NULL, NULL, FALSE, CREATE_SUSPENDED | CREATE_NO_WINDOW, NULL, NULL, &si, &pi); DWORD e = GetLastError(); snprintf(id, sizeof(id), "CreateProcess/as_user_%s", i == 0 ? "copy" : i == 1 ? "no_assign" : i == 2 ? "no_duplicate" : i == 3 ? "no_query" : i == 4 ? "just_enough" : i == 5 ? "impersonation" : i == 6 ? "bad" : "narrowed");
        SAY(id, "%d error=%lu", ok, ok ? 0 : e); if (ok) { TerminateProcess(pi.hProcess, 0); WaitForSingleObject(pi.hProcess, 5000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); } if (d && i != 6) CloseHandle(d);
    }
    CloseHandle(t);
}
static void q_token2(void)
{
    HANDLE t = 0, lua = 0, saved; NTS s;
    if (sizeof(void *) != 8 || !sc_get()) return;
    s = sc_NtOpenProcessToken(CUR, 0xf01ff, &t); if (s) { SAY("NtOpenProcessToken/all", "%08lX", CODE(s)); return; }
    sc_dump("mine", t); sc_shape(t);
    if (!CreateRestrictedToken(t, 4, 0, NULL, 0, NULL, 0, NULL, &lua)) lua = 0; saved = lua;
    if (lua) { sc_dump("tu", lua); }
    sc_tokens(t); (void)saved; if (lua) sc_NtClose(lua); sc_NtClose(t);
    sc_as_user();
}
