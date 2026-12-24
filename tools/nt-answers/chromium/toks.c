/* SPDX-License-Identifier: MIT
 * 令牌（文档「Access Tokens」「CreateRestrictedToken」「DuplicateTokenEx」「SetTokenInformation」「SetThreadToken」「CreateProcessAsUserW」）：
 * 各类信息怎么摆、复制、收窄、换完整性级别、线程冒充、拿收窄了的令牌开子进程。
 * 每台机器不一样的 SID 换成字：用户、本机账号前半截是 U，这次登录是 L。每行一个答案：TK/<题>\t<答案>。
 * 库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef NTSTATUS N;
static N (NTAPI *Query)(HANDLE, ULONG, void *, ULONG, ULONG *);
static N (NTAPI *Set)(HANDLE, ULONG, void *, ULONG);
static N (NTAPI *Dup)(HANDLE, ACCESS_MASK, OBJECT_ATTRIBUTES *, BOOLEAN, ULONG, HANDLE *);
static N (NTAPI *Filter)(HANDLE, ULONG, TOKEN_GROUPS *, TOKEN_PRIVILEGES *, TOKEN_GROUPS *, HANDLE *);
static N (NTAPI *OpenThread_)(HANDLE, ACCESS_MASK, BOOLEAN, HANDLE *);
static N (NTAPI *OpenProcess_)(HANDLE, ACCESS_MASK, HANDLE *);
static N (NTAPI *SetThread)(HANDLE, ULONG, void *, ULONG);
static N (NTAPI *Adjust)(HANDLE, BOOLEAN, TOKEN_PRIVILEGES *, ULONG, TOKEN_PRIVILEGES *, ULONG *);
static N (NTAPI *QuerySec)(HANDLE, ULONG, void *, ULONG, ULONG *);

static char user[200];
static PSID me; /* 这个用户的 SID，自己留的一份（get 的几块轮着用） */
static const char *sid(PSID s)
{
    static char b[8][120]; static int n; char *o = b[n = (n + 1) & 7], *t = NULL, *cut;
    if (!s) return "null";
    if (!ConvertSidToStringSidA(s, &t)) return "bad";
    cut = strrchr(user, '-');
    if (!strcmp(t, user)) strcpy(o, "U");
    else if (cut && !strncmp(t, user, cut - user + 1)) sprintf(o, "U%s", t + (cut - user));
    else if (!strncmp(t, "S-1-5-5-", 8)) strcpy(o, "L");
    else snprintf(o, 120, "%s", t);
    LocalFree(t);
    return o;
}
static void *get(HANDLE t, ULONG c)
{
    static char b[8][8192]; static int n; char *o = b[n = (n + 1) & 7]; ULONG need = 0;
    memset(o, 0, 8192);
    return Query(t, c, o, 8192, &need) < 0 ? NULL : o;
}
static int by_text(const void *a, const void *b) { return strcmp(*(char **)a, *(char **)b); }
static const char *groups(HANDLE t, ULONG c)
{
    static char b[4][3000]; static int n; char *o = b[n = (n + 1) & 3], *all[64]; TOKEN_GROUPS *g = get(t, c); DWORD i, k = 0;
    if (!g) return "none";
    for (i = 0; i < g->GroupCount && i < 64; i++) { all[k] = malloc(160); sprintf(all[k++], "%s:%lx", sid(g->Groups[i].Sid), g->Groups[i].Attributes); }
    qsort(all, k, sizeof *all, by_text);
    sprintf(o, "%lu", g->GroupCount);
    for (i = 0; i < k; i++) { strcat(o, " "); strcat(o, all[i]); free(all[i]); }
    return o;
}
static const char *privs(HANDLE t)
{
    static char b[4][1000]; static int n; char *o = b[n = (n + 1) & 3]; TOKEN_PRIVILEGES *p = get(t, 3); DWORD i;
    if (!p) return "none";
    sprintf(o, "%lu", p->PrivilegeCount);
    for (i = 0; i < p->PrivilegeCount; i++) sprintf(o + strlen(o), " %lu:%lx", p->Privileges[i].Luid.LowPart, p->Privileges[i].Attributes);
    return o;
}
static ULONG word(HANDLE t, ULONG c) { ULONG *p = get(t, c); return p ? *p : 0xdead; }
static const char *level(HANDLE t)
{
    static char b[4][80]; static int n; char *o = b[n = (n + 1) & 3]; TOKEN_MANDATORY_LABEL *l = get(t, 25);
    if (!l) return "none"; sprintf(o, "%s:%lx", sid(l->Label.Sid), l->Label.Attributes); return o;
}
static const char *brief(HANDLE t)
{
    static char b[4][300]; static int n; char *o = b[n = (n + 1) & 3]; TOKEN_STATISTICS *s = get(t, 10);
    if (!s) return "none";
    sprintf(o, "type=%d level=%d groups=%lu privs=%lu il=%s restricted=%lu/%lu/%lu", s->TokenType, s->ImpersonationLevel,
        s->GroupCount, s->PrivilegeCount, level(t), word(t, 21), word(t, 40), word(t, 11));
    return o;
}
static DWORD rights(HANDLE h) { OBJECT_BASIC_INFORMATION *x; static char b[200]; ULONG n;
    N (NTAPI *q)(HANDLE, int, void *, ULONG, ULONG *) = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryObject"); (void)x;
    return q(h, 0, b, 56, &n) < 0 ? 0xffffffff : *(DWORD *)(b + 4); }
static HANDLE with(HANDLE h, DWORD access) { HANDLE o = 0; DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &o, access, FALSE, 0); return o; }

static void classes(HANDLE t, const char *name)
{
    for (ULONG c = 0; c <= 52; c++) {
        static char b[8192]; ULONG need = 0x5555, need2 = 0x5555, need3 = 0x5555; N a, e, s;
        memset(b, 0xcc, sizeof b);
        a = Query(t, c, NULL, 0, &need);
        e = Query(t, c, b, sizeof b, &need2);
        s = Query(t, c, b, 1, &need3);
        printf("TK/%s_%lu\tempty=%08lx full=%08lx short=%08lx", name, c, a, e, s);
        /* 长度跟机器走的几类只说有没有 */
        if (c == 2 || c == 22 || c == 6 || c == 3 || c == 39 || c == 1 || c == 4 || c == 5 || c == 28) printf(" need=%d/%d", need != 0x5555, need == need2);
        else printf(" need=%lx,%lx,%lx", need, need2, need3);
        if (e >= 0 && need2 == 4) printf(" value=%lx", *(ULONG *)get(t, c));
        printf("\n");
    }
}
static void layout(HANDLE t)
{
    TOKEN_GROUPS *g = get(t, 2); char *base = (char *)g; DWORD i; int packed = 1; TOKEN_DEFAULT_DACL *d; TOKEN_STATISTICS *s; TOKEN_SOURCE *o; char *at;
    at = base + 8 + 16 * g->GroupCount;
    for (i = 0; i < g->GroupCount; i++) { if ((char *)g->Groups[i].Sid != at) packed = 0; at += GetLengthSid(g->Groups[i].Sid); }
    printf("TK/groups_layout\tpacked=%d\n", packed);
    printf("TK/groups\t%s\n", groups(t, 2));
    printf("TK/privileges\t%s\n", privs(t));
    printf("TK/owner\t%s\n", sid(((TOKEN_OWNER *)get(t, 4))->Owner));
    printf("TK/primary_group\t%s\n", sid(((TOKEN_PRIMARY_GROUP *)get(t, 5))->PrimaryGroup));
    base = get(t, 6); d = (TOKEN_DEFAULT_DACL *)base;
    printf("TK/dacl\tat=%d rev=%d count=%d", (int)((char *)d->DefaultDacl - base), d->DefaultDacl->AclRevision, d->DefaultDacl->AceCount);
    for (i = 0; i < d->DefaultDacl->AceCount; i++) { ACCESS_ALLOWED_ACE *a; GetAce(d->DefaultDacl, i, (void **)&a); printf(" %d:%x:%lx:%s", a->Header.AceType, a->Header.AceFlags, a->Mask, sid(&a->SidStart)); }
    printf("\n");
    o = get(t, 7); printf("TK/source\t%.8s id=%d\n", o->SourceName, o->SourceIdentifier.LowPart != 0);
    s = get(t, 10); g = get(t, 2);
    printf("TK/statistics\ttype=%d level=%d charged=%d available=%d groups=%d privs=%d expires=%d ids=%d,%d\n", s->TokenType, s->ImpersonationLevel,
        s->DynamicCharged != 0, s->DynamicAvailable != 0, s->GroupCount == g->GroupCount, s->PrivilegeCount == ((TOKEN_PRIVILEGES *)get(t, 3))->PrivilegeCount,
        s->ExpirationTime.HighPart == 0x7fffffff, s->TokenId.LowPart != 0, s->ModifiedId.LowPart != 0);
    printf("TK/logon_sid\t%s\n", groups(t, 28));
    base = get(t, 25); printf("TK/integrity\t%s at=%d\n", level(t), (int)((char *)((TOKEN_MANDATORY_LABEL *)(base))->Label.Sid - base));
    printf("TK/container_sid\t%s\n", sid(((TOKEN_APPCONTAINER_INFORMATION *)get(t, 31))->TokenAppContainer));
    printf("TK/capabilities\t%s\n", groups(t, 30));
    printf("TK/restricting\t%s\n", groups(t, 11));
}
static void twins(HANDLE t)
{
    HANDLE d; N s; OBJECT_ATTRIBUTES a; SECURITY_QUALITY_OF_SERVICE q = {sizeof q, SecurityImpersonation, 0, FALSE}; TOKEN_STATISTICS *x, *y; int l;
    InitializeObjectAttributes(&a, NULL, 0, NULL, NULL);
    s = Dup(t, 0, NULL, FALSE, TokenPrimary, &d); printf("TK/dup_primary\t%08lx rights=%lx %s\n", s, rights(d), brief(d));
    x = get(t, 10); y = get(d, 10);
    printf("TK/dup_ids\ttoken=%d auth=%d modified=%d\n", x->TokenId.LowPart == y->TokenId.LowPart, x->AuthenticationId.LowPart == y->AuthenticationId.LowPart, x->ModifiedId.LowPart == y->ModifiedId.LowPart);
    CloseHandle(d); d = 0;
    s = Dup(t, 0, NULL, FALSE, TokenImpersonation, &d); printf("TK/dup_impersonation_default\t%08lx rights=%lx %s\n", s, rights(d), brief(d)); CloseHandle(d); d = 0;
    a.SecurityQualityOfService = &q;
    for (l = -1; l <= 4; l++) { q.ImpersonationLevel = l; d = 0; s = Dup(t, 0, &a, FALSE, TokenImpersonation, &d); printf("TK/dup_level_%d\t%08lx %s\n", l, s, d ? brief(d) : ""); if (d) CloseHandle(d); }
    q.ImpersonationLevel = SecurityIdentification; Dup(t, 0, &a, FALSE, TokenImpersonation, &d);
    { HANDLE e = 0; s = Dup(d, 0, NULL, FALSE, TokenPrimary, &e); printf("TK/dup_up_primary\t%08lx\n", s); e = 0;
      q.ImpersonationLevel = SecurityImpersonation; s = Dup(d, 0, &a, FALSE, TokenImpersonation, &e); printf("TK/dup_up_level\t%08lx\n", s); e = 0;
      q.ImpersonationLevel = SecurityAnonymous; s = Dup(d, 0, &a, FALSE, TokenImpersonation, &e); printf("TK/dup_down_level\t%08lx %s\n", s, e ? brief(e) : ""); }
    CloseHandle(d);
    d = 0; s = Dup(t, 0, NULL, FALSE, 0, &d); printf("TK/dup_type_0\t%08lx\n", s);
    s = Dup(t, 0, NULL, FALSE, 3, &d); printf("TK/dup_type_3\t%08lx\n", s);
    s = Dup(with(t, TOKEN_QUERY), 0, NULL, FALSE, 1, &d); printf("TK/dup_no_right\t%08lx\n", s);
    s = Dup(with(t, TOKEN_QUERY | TOKEN_DUPLICATE), 0, NULL, FALSE, 1, &d); printf("TK/dup_same_right\t%08lx rights=%lx\n", s, rights(d)); CloseHandle(d);
    s = Dup(with(t, TOKEN_DUPLICATE), TOKEN_ALL_ACCESS, NULL, FALSE, 1, &d); printf("TK/dup_more\t%08lx rights=%lx\n", s, rights(d)); CloseHandle(d);
    s = Dup(t, MAXIMUM_ALLOWED, NULL, FALSE, 1, &d); printf("TK/dup_maximum\t%08lx rights=%lx\n", s, rights(d)); CloseHandle(d);
    s = Dup(t, GENERIC_READ, NULL, FALSE, 1, &d); printf("TK/dup_generic\t%08lx rights=%lx\n", s, rights(d)); CloseHandle(d);
    s = Dup(t, 0, NULL, FALSE, 1, NULL); printf("TK/dup_nowhere\t%08lx\n", s);
    d = 0; s = Dup(t, 0, NULL, TRUE, 2, &d); printf("TK/dup_effective\t%08lx %s\n", s, brief(d)); CloseHandle(d);
    s = Dup((HANDLE)-4, 0, NULL, FALSE, 1, &d); printf("TK/dup_pseudo\t%08lx\n", s);
    s = Dup(GetCurrentProcess(), 0, NULL, FALSE, 1, &d); printf("TK/dup_process\t%08lx\n", s);
}
static TOKEN_GROUPS *some(PSID a, PSID b, DWORD attributes)
{
    static struct { DWORD n; SID_AND_ATTRIBUTES g[2]; } b_[4]; static int k; void *o = &b_[k = (k + 1) & 3];
    b_[k].n = (a != 0) + (b != 0); b_[k].g[0].Sid = a; b_[k].g[0].Attributes = attributes; b_[k].g[1].Sid = b; b_[k].g[1].Attributes = attributes; return o;
}
static PSID make(const char *s) { PSID p = 0; ConvertStringSidToSidA(s, &p); return p; }
static HANDLE narrow(HANDLE t)
{
    HANDLE f = 0;
    Filter(t, 1, some(make("S-1-5-32-545"), make("S-1-5-11"), 0), NULL, some(make("S-1-1-0"), me, 0), &f);
    return f;
}
static void filters(HANDLE t)
{
    HANDLE f = 0, g = 0; N s; DWORD fl; PSID usid = me; TOKEN_STATISTICS *x, *y;
    struct { DWORD n; LUID_AND_ATTRIBUTES p[2]; } two = {2, {{{23, 0}, 0}, {{9999, 0}, 0}}};
    for (fl = 0; fl <= 16; fl = fl ? fl * 2 : 1) { f = 0; s = Filter(t, fl, NULL, NULL, NULL, &f);
        printf("TK/filter_flag_%lu\t%08lx rights=%lx %s privs=%s inert=%lu\n", fl, s, f ? rights(f) : 0, f ? brief(f) : "", f && fl != 4 ? privs(f) : "", f ? word(f, 15) : 9); if (f) CloseHandle(f); }
    s = Filter(t, 0, some(make("S-1-5-32-545"), make("S-1-5-32-1234"), 0), NULL, NULL, &f);
    printf("TK/filter_disable\t%08lx %s\nTK/filter_disable_groups\t%s\n", s, brief(f), groups(f, 2));
    s = Filter(f, 0, some(make("S-1-5-11"), 0, 0), NULL, NULL, &g); printf("TK/filter_twice\t%08lx %s\n", s, groups(g, 2)); CloseHandle(g); CloseHandle(f);
    s = Filter(t, 0, some(usid, 0, 0), NULL, NULL, &f); printf("TK/filter_user\t%08lx attr=%lx\n", s, ((TOKEN_USER *)get(f, 1))->User.Attributes); CloseHandle(f);
    s = Filter(t, 0, some(make("S-1-5-32-545"), 0, 7), NULL, NULL, &f); printf("TK/filter_disable_attributes\t%08lx\n", s);
    s = Filter(t, 0, NULL, (void *)&two, NULL, &f); printf("TK/filter_privileges\t%08lx %s\n", s, privs(f)); CloseHandle(f);
    f = 0; s = Filter(t, 0, NULL, NULL, some(make("S-1-1-0"), usid, 0), &f); printf("TK/filter_restrict\t%08lx %s list=%s\n", s, brief(f), groups(f, 11));
    s = Filter(f, 0, NULL, NULL, some(make("S-1-1-0"), make("S-1-5-12"), 0), &g); printf("TK/filter_restrict_twice\t%08lx %s\n", s, groups(g, 11));
    printf("TK/filter_restricted_win32\t%d %d\n", IsTokenRestricted(f), IsTokenRestricted(t));
    f = 0; s = Filter(t, 0, NULL, NULL, some(make("S-1-1-0"), 0, 7), &f); printf("TK/filter_restrict_attributes\t%08lx\n", s);
    f = 0; s = Filter(t, 8, NULL, NULL, some(make("S-1-1-0"), 0, 0), &f); printf("TK/filter_write_restricted\t%08lx %s\n", s, f ? brief(f) : "");
    s = Filter(with(t, TOKEN_QUERY), 0, NULL, NULL, NULL, &f); printf("TK/filter_no_right\t%08lx\n", s);
    s = Filter(with(t, TOKEN_DUPLICATE | TOKEN_QUERY), 0, NULL, NULL, NULL, &f); printf("TK/filter_same_right\t%08lx %lx\n", s, rights(f));
    s = Filter((HANDLE)-4, 0, NULL, NULL, NULL, &f); printf("TK/filter_pseudo\t%08lx\n", s);
    s = Filter(t, 0, NULL, NULL, NULL, NULL); printf("TK/filter_nowhere\t%08lx\n", s);
    f = narrow(t); x = get(t, 10); y = get(f, 10);
    printf("TK/filter_ids\ttoken=%d auth=%d modified=%d parent=%d\n", x->TokenId.LowPart == y->TokenId.LowPart, x->AuthenticationId.LowPart == y->AuthenticationId.LowPart,
        x->ModifiedId.LowPart == y->ModifiedId.LowPart, 0);
    CloseHandle(f);
}
static void sets(HANDLE t)
{
    HANDLE d = 0; N s; TOKEN_MANDATORY_LABEL l = {{0, 0}}; TOKEN_OWNER o; ULONG v; ACL acl; TOKEN_DEFAULT_DACL dd = {&acl}; char buf[300]; ULONG n;
    static const char *levels[] = {"S-1-16-8192", "S-1-16-4096", "S-1-16-0", "S-1-16-8192", "S-1-16-12345", "S-1-5-18"};
    Dup(t, 0, NULL, FALSE, 1, &d);
    for (int i = 0; i < 6; i++) { l.Label.Sid = make(levels[i]); l.Label.Attributes = i == 0 ? SE_GROUP_INTEGRITY : 0; s = Set(d, 25, &l, sizeof l + GetLengthSid(l.Label.Sid)); printf("TK/set_integrity_%d\t%08lx now %s\n", i, s, level(d)); }
    l.Label.Sid = make("S-1-16-0"); s = Set(d, 25, &l, 8); printf("TK/set_integrity_short\t%08lx\n", s); s = Set(d, 25, &l, 16); printf("TK/set_integrity_16\t%08lx\n", s);
    printf("TK/integrity_group\t%s\n", strstr(groups(d, 2), "S-1-16-"));
    s = Set(with(d, TOKEN_QUERY), 25, &l, sizeof l); printf("TK/set_no_right\t%08lx\n", s);
    CloseHandle(d); Dup(t, 0, NULL, FALSE, 1, &d);
    o.Owner = me; s = Set(d, 4, &o, sizeof o); printf("TK/set_owner_user\t%08lx %s\n", s, sid(((TOKEN_OWNER *)get(d, 4))->Owner));
    o.Owner = make("S-1-1-0"); s = Set(d, 4, &o, sizeof o); printf("TK/set_owner_everyone\t%08lx\n", s);
    o.Owner = make("S-1-1-0"); s = Set(d, 5, &o, sizeof o); printf("TK/set_group_everyone\t%08lx %s\n", s, sid(((TOKEN_OWNER *)get(d, 5))->Owner));
    o.Owner = make("S-1-5-32-9999"); s = Set(d, 5, &o, sizeof o); printf("TK/set_group_other\t%08lx\n", s);
    InitializeAcl(&acl, sizeof acl, ACL_REVISION); s = Set(d, 6, &dd, sizeof dd); printf("TK/set_dacl_empty\t%08lx count=%d\n", s, ((TOKEN_DEFAULT_DACL *)get(d, 6))->DefaultDacl->AceCount);
    dd.DefaultDacl = NULL; s = Set(d, 6, &dd, sizeof dd); printf("TK/set_dacl_null\t%08lx null=%d\n", s, ((TOKEN_DEFAULT_DACL *)get(d, 6))->DefaultDacl == NULL);
    v = word(d, 12); s = Set(d, 12, &v, 4); printf("TK/set_session_same\t%08lx\n", s);
    v = 0; s = Set(d, 24, &v, 4); printf("TK/set_virtualization_off\t%08lx %lx\n", s, word(d, 24)); v = 1; s = Set(d, 24, &v, 4); printf("TK/set_virtualization_on\t%08lx %lx\n", s, word(d, 24));
    v = 1; s = Set(d, 27, &v, 4); printf("TK/set_policy\t%08lx %lx\n", s, word(d, 27));
    for (ULONG c = 0; c < 45; c++) if (c != 25 && c != 4 && c != 5 && c != 6 && c != 12 && c != 24 && c != 27 && c != 26 && c != 23) { s = Set(d, c, buf, 0); printf("TK/set_class_%lu\t%08lx\n", c, s); }
    s = QuerySec(d, 0x10, buf, sizeof buf, &n);
    { char *text = NULL; if (s >= 0) ConvertSecurityDescriptorToStringSecurityDescriptorA(buf, 1, 0x10, &text, NULL); printf("TK/token_label\t%08lx %s\n", s, text ? text : ""); }
    s = QuerySec(GetCurrentProcess(), 0x10, buf, sizeof buf, &n);
    { char *text = NULL; if (s >= 0) ConvertSecurityDescriptorToStringSecurityDescriptorA(buf, 1, 0x10, &text, NULL); printf("TK/process_label\t%08lx %s\n", s, text ? text : ""); }
    { TOKEN_PRIVILEGES p = {1, {{{23, 0}, SE_PRIVILEGE_REMOVED}}}; ULONG before = word(d, 3); s = Adjust(d, FALSE, &p, 0, NULL, NULL); printf("TK/remove_privilege\t%08lx fewer=%ld\n", s, before - word(d, 3));
      s = Adjust(d, FALSE, &p, 0, NULL, NULL); printf("TK/remove_again\t%08lx\n", s); }
}
static void threads(HANDLE t)
{
    HANDLE h = 0, i = 0, id = 0, p = 0; N s; OBJECT_ATTRIBUTES a; SECURITY_QUALITY_OF_SERVICE q = {sizeof q, SecurityImpersonation, 0, FALSE}; BOOL ok; ULONG need;
    char b[100];
    InitializeObjectAttributes(&a, NULL, 0, NULL, NULL); a.SecurityQualityOfService = &q;
    s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, &h); printf("TK/thread_none\t%08lx\n", s);
    s = OpenThread_(GetCurrentThread(), 0, TRUE, &h); printf("TK/thread_none_0\t%08lx\n", s);
    s = OpenThread_(GetCurrentProcess(), TOKEN_QUERY, TRUE, &h); printf("TK/thread_process\t%08lx\n", s);
    s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, NULL); printf("TK/thread_nowhere\t%08lx\n", s);
    Dup(t, 0, &a, FALSE, TokenImpersonation, &i); q.ImpersonationLevel = SecurityIdentification; Dup(t, 0, &a, FALSE, TokenImpersonation, &id); Dup(t, 0, NULL, FALSE, 1, &p);
    s = SetThread(GetCurrentThread(), 5, &p, 8); printf("TK/thread_set_primary\t%08lx\n", s);
    s = SetThread(GetCurrentThread(), 5, &i, 4); printf("TK/thread_set_short\t%08lx\n", s);
    { HANDLE w = with(i, TOKEN_QUERY); s = SetThread(GetCurrentThread(), 5, &w, 8); printf("TK/thread_set_no_right\t%08lx\n", s); }
    s = SetThread(GetCurrentThread(), 5, &i, 8); printf("TK/thread_set\t%08lx\n", s);
    s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, &h); printf("TK/thread_open\t%08lx same=%d rights=%lx %s\n", s, ((TOKEN_STATISTICS *)get(h, 10))->TokenId.LowPart == ((TOKEN_STATISTICS *)get(i, 10))->TokenId.LowPart, rights(h), brief(h));
    s = Query((HANDLE)-5, 8, b, 4, &need); printf("TK/thread_pseudo_mine\t%08lx %lx\n", s, *(ULONG *)b);
    s = Query((HANDLE)-6, 8, b, 4, &need); printf("TK/thread_pseudo_effective\t%08lx %lx\n", s, *(ULONG *)b);
    s = Query((HANDLE)-4, 8, b, 4, &need); printf("TK/thread_pseudo_process\t%08lx %lx\n", s, *(ULONG *)b);
    ok = RevertToSelf(); s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, &h); printf("TK/thread_revert\t%d %08lx\n", ok, s);
    s = SetThread(GetCurrentThread(), 5, &id, 8); s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, &h); printf("TK/thread_identify_as_self\t%08lx\n", s);
    s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, FALSE, &h); printf("TK/thread_identify\t%08lx\n", s); RevertToSelf();
    ok = ImpersonateLoggedOnUser(p); s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, &h); printf("TK/thread_logged_on\t%d %08lx %s\n", ok, s, ok ? brief(h) : ""); RevertToSelf();
    ok = ImpersonateSelf(SecurityImpersonation); s = OpenThread_(GetCurrentThread(), TOKEN_ALL_ACCESS, TRUE, &h); printf("TK/thread_self\t%d %08lx %s\n", ok, s, brief(h)); RevertToSelf();
    { BOOL in = 9; ok = CheckTokenMembership(NULL, make("S-1-1-0"), &in); printf("TK/member_everyone\t%d %d\n", ok, in); in = 9; ok = CheckTokenMembership(NULL, make("S-1-5-32-1234"), &in); printf("TK/member_none\t%d %d\n", ok, in);
      in = 9; { HANDLE f = narrow(t), g = 0; q.ImpersonationLevel = SecurityIdentification; Dup(f, 0, &a, FALSE, 2, &g); ok = CheckTokenMembership(g, make("S-1-5-11"), &in); printf("TK/member_disabled\t%d %d e%lu\n", ok, in, ok ? 0 : GetLastError());
      ok = CheckTokenMembership(f, make("S-1-1-0"), &in); printf("TK/member_primary\t%d e%lu\n", ok, ok ? 0 : GetLastError()); } }
}
static void children(HANDLE t, const char *self)
{
    HANDLE f = narrow(t), d = 0, w; TOKEN_MANDATORY_LABEL l = {{make("S-1-16-4096"), SE_GROUP_INTEGRITY}}; STARTUPINFOA s = {sizeof s}; PROCESS_INFORMATION p; char line[600]; N r; BOOL ok;
    s.dwFlags = STARTF_USESTDHANDLES; s.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE); s.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    SetHandleInformation(s.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT); SetHandleInformation(s.hStdError, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    sprintf(line, "\"%s\" child plain", self); ok = CreateProcessAsUserA(t, NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p); printf("TK/child_plain\t%d e%lu\n", ok, ok ? 0 : GetLastError()); if (ok) WaitForSingleObject(p.hProcess, 20000);
    Dup(t, 0, NULL, FALSE, 1, &d); Set(d, 25, &l, sizeof l + 12);
    sprintf(line, "\"%s\" child low", self); ok = CreateProcessAsUserA(d, NULL, line, NULL, NULL, TRUE, CREATE_SUSPENDED, NULL, NULL, &s, &p); printf("TK/child_low\t%d e%lu\n", ok, ok ? 0 : GetLastError());
    if (ok) { r = OpenProcess_(p.hProcess, TOKEN_QUERY | TOKEN_DUPLICATE, &w); printf("TK/child_low_from_here\t%08lx %s\n", r, r < 0 ? "" : brief(w));
        if (r >= 0) printf("TK/child_low_same\t%d\n", ((TOKEN_STATISTICS *)get(w, 10))->TokenId.LowPart == ((TOKEN_STATISTICS *)get(d, 10))->TokenId.LowPart);
        { HANDLE i = 0; OBJECT_ATTRIBUTES a; SECURITY_QUALITY_OF_SERVICE q = {sizeof q, SecurityImpersonation, 0, FALSE}; InitializeObjectAttributes(&a, NULL, 0, NULL, NULL); a.SecurityQualityOfService = &q;
          Dup(t, 0, &a, FALSE, TokenImpersonation, &i); r = SetThread(p.hThread, 5, &i, 8); printf("TK/child_thread_token\t%08lx\n", r); }
        ResumeThread(p.hThread); WaitForSingleObject(p.hProcess, 20000); }
    sprintf(line, "\"%s\" child narrow", self); ok = CreateProcessAsUserA(f, NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p); printf("TK/child_narrow\t%d e%lu\n", ok, ok ? 0 : GetLastError()); if (ok) { WaitForSingleObject(p.hProcess, 20000); { DWORD c = 0; GetExitCodeProcess(p.hProcess, &c); printf("TK/child_narrow_exit\t%lx\n", c); } }
    { HANDLE there = 0; ok = DuplicateHandle(GetCurrentProcess(), f, p.hProcess, &there, 0, FALSE, DUPLICATE_SAME_ACCESS); printf("TK/token_to_gone_child\t%d e%lu\n", ok, ok ? 0 : GetLastError()); }
}
int main(int argc, char **argv)
{
    HMODULE n = GetModuleHandleA("ntdll"); HANDLE t = 0; TOKEN_USER *u; char self[MAX_PATH], *text;
#define G(p, x) p = (void *)GetProcAddress(n, x)
    G(Query, "NtQueryInformationToken"); G(Set, "NtSetInformationToken"); G(Dup, "NtDuplicateToken"); G(Filter, "NtFilterToken"); G(OpenThread_, "NtOpenThreadToken");
    G(OpenProcess_, "NtOpenProcessToken"); G(SetThread, "NtSetInformationThread"); G(Adjust, "NtAdjustPrivilegesToken"); G(QuerySec, "NtQuerySecurityObject");
    setvbuf(stdout, NULL, _IONBF, 0);
    OpenProcess_(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t);
    u = get(t, 1); if (u && ConvertSidToStringSidA(u->User.Sid, &text)) strcpy(user, text); if (u) { me = malloc(100); CopySid(100, me, u->User.Sid); }
    if (argc > 2) {
        HANDLE h = 0; N s;
        printf("TK/in_%s\t%s\n", argv[2], brief(t)); printf("TK/in_%s_groups\t%s\n", argv[2], groups(t, 2)); printf("TK/in_%s_restricting\t%s\n", argv[2], groups(t, 11));
        s = OpenThread_(GetCurrentThread(), TOKEN_QUERY, TRUE, &h); printf("TK/in_%s_thread\t%08lx %s\n", argv[2], s, s < 0 ? "" : brief(h));
        return 0;
    }
    classes(t, "primary"); layout(t); twins(t);
    { HANDLE i = 0; Dup(t, 0, NULL, FALSE, 2, &i); classes(i, "impersonation"); }
    filters(t); sets(t); threads(t);
    GetModuleFileNameA(NULL, self, MAX_PATH); children(t, self);
    return 0;
}
