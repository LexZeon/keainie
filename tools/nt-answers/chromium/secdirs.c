/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32。程序自己建的目录、符号链接、完成端口的安全描述符：没给的有没有、是哪一份；放在会话目录里、全局目录里、
 * 程序建的目录里（没说 DACL 的、空指针的、写了一条不往下传的、写了一条往下传的、没名字的）的对象各得到哪一份；
 * 目录的 DACL 不准的，照名字打开、走过它找里头的、在里头建，各答什么；改目录、链接的 DACL。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
#define N(x) extern NTSTATUS NTAPI x
N(NtQuerySecurityObject)(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, ULONG, PULONG);
N(NtSetSecurityObject)(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR);
N(NtQueryObject)(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
N(NtCreateDirectoryObject)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
N(NtOpenDirectoryObject)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
N(NtCreateSymbolicLinkObject)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, UNICODE_STRING *);
N(NtOpenSymbolicLinkObject)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
N(NtCreateIoCompletion)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG);
N(NtOpenIoCompletion)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
N(NtCreateEvent)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, int, BOOLEAN);
N(NtOpenEvent)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; if (h) NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static char me_sid[200], logon_sid[200];
static void acl(ACL *a) { BYTE *p = (BYTE *)(a + 1); for (int i = 0; i < a->AceCount; i++) { ACCESS_ALLOWED_ACE *e = (void *)p; char *t; ConvertSidToStringSidA(&e->SidStart, &t); printf(" [%d %x %lX %s]", e->Header.AceType, e->Header.AceFlags, e->Mask, !strcmp(t, me_sid) ? "ME" : !strcmp(t, logon_sid) ? "LOGON" : t); p += e->Header.AceSize; } }
static void sids(void)
{
    HANDLE t; BYTE b[4000]; DWORD n; char *s; OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    if (GetTokenInformation(t, TokenUser, b, sizeof b, &n)) { ConvertSidToStringSidA(((TOKEN_USER *)b)->User.Sid, &s); strcpy(me_sid, s); }
    if (GetTokenInformation(t, TokenGroups, b, sizeof b, &n)) { TOKEN_GROUPS *g = (void *)b; for (DWORD i = 0; i < g->GroupCount; i++) if ((g->Groups[i].Attributes & SE_GROUP_LOGON_ID) == SE_GROUP_LOGON_ID) { ConvertSidToStringSidA(g->Groups[i].Sid, &s); strcpy(logon_sid, s); } }
    if (GetTokenInformation(t, TokenDefaultDacl, b, sizeof b, &n)) { printf("token_default_dacl"); acl(((TOKEN_DEFAULT_DACL *)b)->DefaultDacl); printf("\n"); }
}
static void show(const char *name, HANDLE h)
{
    BYTE b[1024] = { 0 }; ULONG need = 0; NTSTATUS s = NtQuerySecurityObject(h, 7, b, sizeof b, &need); SECURITY_DESCRIPTOR_RELATIVE *r = (void *)b;
    printf("%s query=%08lX control=%04x owner=%d", name, s, r->Control, r->Owner != 0); if (!s && r->Dacl) acl((void *)(b + r->Dacl)); printf("\n");
}
static OBJECT_ATTRIBUTES oa; static UNICODE_STRING us; static WCHAR text[300];
static OBJECT_ATTRIBUTES *at(HANDLE root, const char *name, void *sd)
{
    MultiByteToWideChar(CP_UTF8, 0, name, -1, text, 300); RtlInitUnicodeString(&us, text);
    InitializeObjectAttributes(&oa, *name ? &us : 0, 0x40, root, sd); return &oa;
}
/* 0 目录 1 链接 2 端口 3 事件 */
static const char *kind[] = { "directory", "link", "port", "event" };
static NTSTATUS make(int k, HANDLE *h, ULONG want, OBJECT_ATTRIBUTES *o)
{
    static UNICODE_STRING to; RtlInitUnicodeString(&to, L"\\BaseNamedObjects"); *h = 0;
    switch (k) { case 0: return NtCreateDirectoryObject(h, want, o); case 1: return NtCreateSymbolicLinkObject(h, want, o, &to);
    case 2: return NtCreateIoCompletion(h, want, o, 0); default: return NtCreateEvent(h, want, o, 0, 0); }
}
static NTSTATUS open(int k, HANDLE *h, ULONG want, OBJECT_ATTRIBUTES *o)
{
    *h = 0;
    switch (k) { case 0: return NtOpenDirectoryObject(h, want, o); case 1: return NtOpenSymbolicLinkObject(h, want, o);
    case 2: return NtOpenIoCompletion(h, want, o); default: return NtOpenEvent(h, want, o); }
}
static HANDLE made(const char *label, int k, OBJECT_ATTRIBUTES *o)
{
    char line[120]; HANDLE h; NTSTATUS s = make(k, &h, 0x2000000, o); sprintf(line, "%s %s", label, kind[k]);
    if (s) { printf("%s make=%08lX\n", line, s); return 0; }
    printf("%s access=%lX\n", line, access_of(h)); show(line, h); return h;
}
static void opened(const char *label, int k, ULONG want, OBJECT_ATTRIBUTES *o)
{
    HANDLE h; NTSTATUS s = open(k, &h, want, o); printf("%s %s %lX open=%08lX access=%lX\n", label, kind[k], want, s, access_of(h)); if (h) NtClose(h);
}
static void *sddl(const char *text) { void *sd = 0; ConvertStringSecurityDescriptorToSecurityDescriptorA(text, 1, &sd, 0); return sd; }
int main(int argc, char **argv)
{
    char base[80], name[200], line[80]; DWORD session = 0; HANDLE h, dirs[14] = { 0 };
    (void)argc; (void)argv; setvbuf(stdout, 0, _IONBF, 0); sids(); ProcessIdToSessionId(GetCurrentProcessId(), &session);
    sprintf(base, "\\Sessions\\%lu\\BaseNamedObjects", session); if (!session) strcpy(base, "\\BaseNamedObjects");
    printf("session0=%d\n", !session);
    for (int k = 0; k < 4; k++) if (k != 1) made("unnamed", k, at(0, "", 0));
    for (int k = 0; k < 4; k++) { sprintf(name, "%s\\ksd-%s", base, kind[k]); made("in_session", k, at(0, name, 0)); }
    for (int k = 0; k < 4; k++) { sprintf(name, "\\BaseNamedObjects\\ksd-g-%s", kind[k]); made("in_global", k, at(0, name, 0)); }
    /* 目录各有一份描述符，里头的得到哪一份 */
    static const char *given[] = { "", "O:%sG:SY", "D:", "D:(A;;GA;;;WD)", "D:(A;OICI;GA;;;WD)", "D:(A;CI;GA;;;WD)(A;OI;GR;;;WD)", "D:(A;OICIIO;GA;;;WD)(A;;GA;;;WD)",
        "D:(A;OICINP;GA;;;WD)", "D:(A;OICI;GA;;;CO)(A;;GA;;;WD)", "D:(A;OICIIO;GA;;;CG)(A;;GA;;;WD)", "D:(D;OICI;0x2;;;WD)(A;OICI;GA;;;WD)", "D:(A;OICIIO;0x20001;;;WD)(A;;GA;;;WD)", "D:(A;OI;GA;;;CO)(A;;GA;;;WD)", "D:(A;OICI;0xF000F;;;WD)" };
    static const char *called[] = { "none", "no_dacl", "null", "plain", "inherit", "split", "inherit_only", "once", "creator", "creator_group", "deny", "only_specific", "objects_creator", "specific" };
    for (int i = 0; i < 14; i++) {
        char text2[300]; sprintf(text2, given[i], me_sid); void *sd = *given[i] ? sddl(text2) : 0;
        SECURITY_DESCRIPTOR null; if (!strcmp(called[i], "null")) { InitializeSecurityDescriptor(&null, 1); SetSecurityDescriptorDacl(&null, 1, 0, 0); sd = &null; }
        sprintf(name, "%s\\ksd-dir-%s", base, called[i]); sprintf(line, "dir_%s", called[i]);
        dirs[i] = made(line, 0, at(0, name, sd)); sprintf(line, "inside_%s", called[i]);
        made(line, 3, at(dirs[i], "event", 0)); HANDLE d = made(line, 0, at(dirs[i], "sub", 0)); made(line, 1, at(dirs[i], "link", 0)); made(line, 2, at(dirs[i], "port", 0));
        sprintf(line, "deeper_%s", called[i]); made(line, 3, at(d, "event", 0));
        SECURITY_DESCRIPTOR no; InitializeSecurityDescriptor(&no, 1); sprintf(line, "inside_said_no_dacl_%s", called[i]); made(line, 3, at(dirs[i], "event2", &no));
        sprintf(line, "inside_given_%s", called[i]); made(line, 3, at(dirs[i], "event3", sddl("D:(A;;GR;;;WD)")));
    }
    NtCreateDirectoryObject(&h, 0xF000F, at(0, "", 0)); made("inside_unnamed", 3, at(h, "event", 0)); made("inside_unnamed", 0, at(h, "sub", 0));
    NtCreateDirectoryObject(&h, 0xF000F, at(0, "\\BaseNamedObjects\\ksd-g-dir", 0)); made("inside_global", 3, at(h, "event", 0));
    /* 目录的 DACL 不准：只有属主的读、改描述符 */
    sprintf(name, "%s\\ksd-shut", base); HANDLE shut = made("shut", 0, at(0, name, sddl("D:")));
    opened("shut", 0, 1, at(0, name, 0)); opened("shut", 0, 0x20000, at(0, name, 0)); opened("shut", 0, 0x2000000, at(0, name, 0)); opened("shut", 0, 0x80000000, at(0, name, 0));
    HANDLE in; NTSTATUS s = NtCreateEvent(&in, 0x1F0003, at(shut, "event", 0), 0, 0); printf("shut create_through_handle=%08lX\n", s);
    sprintf(name, "%s\\ksd-shut\\event", base); opened("shut_walk", 3, 0x1F0003, at(0, name, 0)); opened("shut_root", 3, 0x1F0003, at(shut, "event", 0));
    sprintf(name, "%s\\ksd-shut\\event2", base); s = NtCreateEvent(&in, 0x1F0003, at(0, name, 0), 0, 0); printf("shut create_walk=%08lX\n", s);
    sprintf(name, "%s\\ksd-shut\\sub", base); s = NtCreateDirectoryObject(&in, 0xF000F, at(0, name, 0)); printf("shut create_walk_directory=%08lX\n", s);
    /* 里头已经有的：再建、打开；和目录同名地建一个目录 */
    sprintf(name, "%s\\ksd-later", base); HANDLE later = made("later", 0, at(0, name, sddl("D:(A;;GA;;;WD)"))); s = NtCreateEvent(&in, 0x1F0003, at(later, "event", 0), 0, 0); s = NtSetSecurityObject(later, 4, sddl("D:"));
    sprintf(name, "%s\\ksd-later\\event", base); s = NtCreateEvent(&in, 0x1F0003, at(0, name, 0), 0, 0); printf("later create_existing=%08lX\n", s);
    at(0, name, 0)->Attributes |= 0x80; s = NtCreateEvent(&in, 0x1F0003, &oa, 0, 0); printf("later create_existing_openif=%08lX access=%lX\n", s, access_of(in)); opened("later", 3, 0x1F0003, at(0, name, 0));
    s = NtCreateDirectoryObject(&in, 0xF000F, at(0, name, 0)); printf("later create_directory_like_event=%08lX\n", s);
    sprintf(name, "%s\\ksd-later", base); s = NtCreateDirectoryObject(&in, 0xF000F, at(0, name, 0)); printf("later create_again=%08lX\n", s);
    at(0, name, 0)->Attributes |= 0x80; s = NtCreateDirectoryObject(&in, 0xF000F, &oa); printf("later create_again_openif=%08lX\n", s); at(0, name, 0)->Attributes |= 0x80; s = NtCreateDirectoryObject(&in, 0x20000, &oa); printf("later create_again_openif_read=%08lX\n", s);
    /* 只准查、只准走过、只准在里头建 */
    static const char *right[] = { "D:(A;;0x1;;;WD)", "D:(A;;0x2;;;WD)", "D:(A;;0x4;;;WD)", "D:(A;;0x6;;;WD)", "D:(A;;0x8;;;WD)" };
    for (int i = 0; i < 5; i++) {
        sprintf(name, "%s\\ksd-r%d", base, i); NtCreateDirectoryObject(&h, 0xF000F, at(0, name, sddl(right[i]))); NtCreateEvent(&in, 0x1F0003, at(h, "event", 0), 0, 0);
        sprintf(line, "right_%d", i); sprintf(name, "%s\\ksd-r%d\\event", base, i); opened(line, 3, 0x1F0003, at(0, name, 0));
        sprintf(name, "%s\\ksd-r%d\\event2", base, i); s = NtCreateEvent(&in, 0x1F0003, at(0, name, 0), 0, 0); printf("%s create_event=%08lX\n", line, s);
        sprintf(name, "%s\\ksd-r%d\\sub", base, i); s = NtCreateDirectoryObject(&in, 0xF000F, at(0, name, 0)); printf("%s create_directory=%08lX\n", line, s);
    }
    /* 链接、端口自己的 */
    sprintf(name, "%s\\ksd-link-shut", base); HANDLE l = made("link_shut", 1, at(0, name, sddl("D:"))); opened("link_shut", 1, 1, at(0, name, 0)); opened("link_shut", 1, 0x2000000, at(0, name, 0));
    sprintf(name, "%s\\ksd-link-shut\\ksd-g-event", base); opened("link_shut_through", 3, 1, at(0, name, 0));
    s = NtSetSecurityObject(l, 4, sddl("D:(A;;GA;;;WD)")); printf("link_set=%08lX\n", s); show("link_after_set", l); sprintf(name, "%s\\ksd-link-shut", base); opened("link_after_set", 1, 0x2000000, at(0, name, 0));
    s = NtSetSecurityObject(shut, 4, sddl("D:(A;;GR;;;WD)")); printf("directory_set=%08lX\n", s); show("directory_after_set", shut); sprintf(name, "%s\\ksd-shut", base); opened("directory_after_set", 0, 0x2000000, at(0, name, 0)); opened("directory_after_set", 0, 4, at(0, name, 0));
    /* 系统放的 */
    static const char *kept[] = { "\\BaseNamedObjects", "\\KnownDlls", "\\Sessions", "\\GLOBAL??" };
    for (int i = 0; i < 4; i++) { s = NtOpenDirectoryObject(&h, 0x20001, at(0, kept[i], 0)); printf("%s open=%08lX\n", kept[i], s); if (!s) show(kept[i], h); }
    s = NtOpenDirectoryObject(&h, 0x20001, at(0, base, 0)); if (!s) show("session_directory", h);
    s = NtOpenDirectoryObject(&h, 0x2000000, at(0, base, 0)); printf("session_directory maximum=%08lX access=%lX\n", s, access_of(h));
    s = NtOpenDirectoryObject(&h, 0x2000000, at(0, "\\KnownDlls", 0)); printf("knowndlls maximum=%08lX access=%lX\n", s, access_of(h));
    return 0;
}
