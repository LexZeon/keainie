/* SPDX-License-Identifier: MIT
 * 进程、线程、令牌这三种对象自己的安全描述符（文档「Mandatory Integrity Control」「SetKernelObjectSecurity」），
 * 和 toks.c 里没问清的几样：连着的令牌、是不是提了权（长度刚好时）、几类信息里头的字节、去掉特权时旧状态写什么。
 * 描述符照原样的字节打，SID 里跟机器走的不打：只看标签那一条。每行一个答案：TS/<题>\t<答案>。
 * 库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS N;
static N (NTAPI *Query)(HANDLE, ULONG, void *, ULONG, ULONG *);
static N (NTAPI *Set)(HANDLE, ULONG, void *, ULONG);
static N (NTAPI *Dup)(HANDLE, ACCESS_MASK, OBJECT_ATTRIBUTES *, BOOLEAN, ULONG, HANDLE *);
static N (NTAPI *Adjust)(HANDLE, BOOLEAN, TOKEN_PRIVILEGES *, ULONG, TOKEN_PRIVILEGES *, ULONG *);
static N (NTAPI *GetSec)(HANDLE, ULONG, void *, ULONG, ULONG *);
static N (NTAPI *PutSec)(HANDLE, ULONG, void *);

/* 标签那一条：控制位、几条、种类、标志、掩码、级别 */
static void label(const char *name, HANDLE h)
{
    __declspec(align(8)) static char b[400]; ULONG n = 0; N s = GetSec(h, LABEL_SECURITY_INFORMATION, b, sizeof b, &n);
    SECURITY_DESCRIPTOR_RELATIVE *d = (void *)b; ACL *a; SYSTEM_MANDATORY_LABEL_ACE *e;
    printf("TS/%s\t%08lx", name, s);
    if (s >= 0) {
        printf(" control=%x size=%lu", d->Control, n);
        if (d->Sacl) { a = (ACL *)(b + d->Sacl); e = (void *)(a + 1); printf(" count=%d", a->AceCount);
            if (a->AceCount) printf(" type=%x flags=%x mask=%lx level=%lx", e->Header.AceType, e->Header.AceFlags, e->Mask, *GetSidSubAuthority((PSID)&e->SidStart, 0)); }
    }
    printf("\n");
}
static N put(HANDLE h, DWORD mask, DWORD level)
{
    static char acl[100]; SECURITY_DESCRIPTOR d; SID_IDENTIFIER_AUTHORITY w = {{0, 0, 0, 0, 0, 16}}; char sid[16];
    InitializeSid((PSID)sid, &w, 1); *GetSidSubAuthority((PSID)sid, 0) = level;
    InitializeSecurityDescriptor(&d, 1); InitializeAcl((ACL *)acl, sizeof acl, 2); AddMandatoryAce((ACL *)acl, 2, 0, mask, (PSID)sid);
    SetSecurityDescriptorSacl(&d, TRUE, (ACL *)acl, FALSE);
    return PutSec(h, LABEL_SECURITY_INFORMATION, &d);
}
static void bytes(HANDLE t, ULONG c, ULONG length)
{
    __declspec(align(8)) static char b[4096]; ULONG n = 0x5555, i; N s;
    memset(b, 0xcc, sizeof b); s = Query(t, c, b, length, &n);
    printf("TS/bytes_%lu_%lu\t%08lx need=%lx ", c, length, s, n);
    for (i = 0; i < length && s >= 0; i++) printf("%02x", (unsigned char)b[i]);
    printf("\n");
}
static HANDLE with(HANDLE h, DWORD access) { HANDLE o = 0; DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &o, access, FALSE, 0); return o; }
static DWORD WINAPI idle(void *p) { (void)p; Sleep(5000); return 0; }
int main(void)
{
    HMODULE n = GetModuleHandleA("ntdll"); HANDLE t = 0, d = 0, h; N s; ULONG v;
#define G(p, x) p = (void *)GetProcAddress(n, x)
    G(Query, "NtQueryInformationToken"); G(Set, "NtSetInformationToken"); G(Dup, "NtDuplicateToken"); G(Adjust, "NtAdjustPrivilegesToken"); G(GetSec, "NtQuerySecurityObject"); G(PutSec, "NtSetSecurityObject");
    setvbuf(stdout, NULL, _IONBF, 0);
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t); Dup(t, 0, NULL, FALSE, 1, &d);
    { ULONG own = 0x3000; char b[100]; ULONG k; if (Query(t, 25, b, sizeof b, &k) >= 0) own = *GetSidSubAuthority(((TOKEN_MANDATORY_LABEL *)b)->Label.Sid, 0);
      label("process", GetCurrentProcess()); label("thread", GetCurrentThread()); label("token", t); label("token_copy", d);
      h = CreateThread(0, 0, idle, 0, 0, 0); label("new_thread", h);
      s = put(d, 7, own); printf("TS/set_token\t%08lx\n", s); label("token_after", d); label("token_other", t);
      s = put(d, 1, 0x1000); printf("TS/set_token_low\t%08lx\n", s); label("token_low", d);
      s = put(d, 1, 0x4000); printf("TS/set_token_up\t%08lx\n", s); label("token_up", d);
      s = put(GetCurrentProcess(), 7, own); printf("TS/set_process\t%08lx\n", s); label("process_after", GetCurrentProcess());
      s = put(GetCurrentThread(), 7, own); printf("TS/set_thread\t%08lx\n", s); label("thread_after", GetCurrentThread());
      s = put(with(d, TOKEN_QUERY), 1, own); printf("TS/set_no_right\t%08lx\n", s);
      s = PutSec(d, LABEL_SECURITY_INFORMATION, NULL); printf("TS/set_nothing\t%08lx\n", s);
      label("no_right", with(d, TOKEN_QUERY)); }
    bytes(t, 17, 8); bytes(t, 21, 1); bytes(t, 27, 4); bytes(t, 30, 8); bytes(t, 31, 8); bytes(t, 32, 4); bytes(t, 33, 16); bytes(t, 34, 16); bytes(t, 37, 24); bytes(t, 41, 8); bytes(t, 43, 16); bytes(t, 44, 16);
    s = Query(t, 20, &v, 4, &v); printf("TS/elevation\t%08lx\n", s);
    { HANDLE o = 0; ULONG k = 0; s = Query(t, 19, &o, 8, &k); printf("TS/linked\t%08lx need=%lu\n", s, k); }
    { TOKEN_PRIVILEGES p = {1, {{{23, 0}, SE_PRIVILEGE_REMOVED}}}, old; ULONG k = 0; memset(&old, 0xcc, sizeof old);
      s = Adjust(d, FALSE, &p, sizeof old, &old, &k); printf("TS/removed_before\t%08lx count=%lx luid=%lx attributes=%lx need=%lu\n", s, old.PrivilegeCount, old.Privileges[0].Luid.LowPart, old.Privileges[0].Attributes, k); }
    { HANDLE i = 0; BOOL ok = ImpersonateSelf(SecurityIdentification); N a, b; N (NTAPI *o)(HANDLE, ACCESS_MASK, BOOLEAN, HANDLE *) = (void *)GetProcAddress(n, "NtOpenThreadToken");
      a = o(GetCurrentThread(), TOKEN_QUERY, TRUE, &i); b = o(GetCurrentThread(), TOKEN_QUERY, FALSE, &i); RevertToSelf(); printf("TS/identify\t%d as_self=%08lx not=%08lx\n", ok, a, b); }
    { HANDLE i = 0; BOOL ok = ImpersonateSelf(SecurityAnonymous); N a, b; N (NTAPI *o)(HANDLE, ACCESS_MASK, BOOLEAN, HANDLE *) = (void *)GetProcAddress(n, "NtOpenThreadToken");
      a = o(GetCurrentThread(), TOKEN_QUERY, TRUE, &i); b = o(GetCurrentThread(), TOKEN_QUERY, FALSE, &i); RevertToSelf(); printf("TS/anonymous\t%d as_self=%08lx not=%08lx\n", ok, a, b); }
    return 0;
}
