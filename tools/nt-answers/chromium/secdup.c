/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32
 * 对象带着安全描述符时，复制句柄多要权限要不要得到（文档「DuplicateHandle」的 dwDesiredAccess、「How AccessCheck Works」、
 * 「Null DACLs and Empty DACLs」）。Chromium 靠空的 DACL 让只读的共享内存在别的进程里变不回可写的。
 * 也问按名字打开、查和改安全描述符（文档「GetKernelObjectSecurity」「SetKernelObjectSecurity」）。 */
#include <windows.h>
#include <winternl.h>
#include <aclapi.h>
#include <sddl.h>
#include <stdio.h>
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
extern NTSTATUS NTAPI NtDuplicateObject(HANDLE, HANDLE, HANDLE, PHANDLE, ACCESS_MASK, ULONG, ULONG);
extern NTSTATUS NTAPI NtQuerySecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, ULONG, PULONG);
extern NTSTATUS NTAPI NtSetSecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static void ask(const char *name, HANDLE h, ULONG access)
{
    HANDLE t = 0; NTSTATUS s = NtDuplicateObject(GetCurrentProcess(), h, GetCurrentProcess(), &t, access, 0, 0);
    printf("SD/%s_%08lX %08lX %lX\n", name, access, s, t ? access_of(t) : 0); if (t) CloseHandle(t);
}
/* 从只有 `low` 权限的句柄多要 */
static void many(const char *name, HANDLE full, ULONG low, int event)
{
    static const ULONG for_section[] = { 1, 2, 4, 6, 7, 0xf001f, 0x20000, 0x40000, 0x80000, 0x10000, 0x60000, 0x20002, 0x80000000, 0x40000000, 0x10000000, 0x02000000, 0x100000, 0x01000000, 0 };
    static const ULONG for_event[] = { 1, 2, 3, 0x100000, 0x100002, 0x1f0003, 0x20000, 0x40000, 0x80000, 0x80000000, 0x40000000, 0x10000000, 0x02000000, 0 };
    HANDLE h = 0; int i; char label[64];
    NTSTATUS s = NtDuplicateObject(GetCurrentProcess(), full, GetCurrentProcess(), &h, low, 0, 0);
    printf("SD/%s_low %08lX %lX full=%lX\n", name, s, access_of(h), access_of(full));
    snprintf(label, sizeof label, "%s", name);
    if (event) for (i = 0; i < 14; i++) ask(label, h, for_event[i]); else for (i = 0; i < 19; i++) ask(label, h, for_section[i]);
    CloseHandle(h);
}
static SECURITY_ATTRIBUTES *from(const char *sddl)
{
    static SECURITY_ATTRIBUTES sa = { sizeof sa, 0, FALSE }; PSECURITY_DESCRIPTOR sd = 0; char text[512]; char *sid = 0; HANDLE t; BYTE user[256]; DWORD n;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t); GetTokenInformation(t, TokenUser, user, sizeof user, &n); CloseHandle(t);
    ConvertSidToStringSidA(((TOKEN_USER *)user)->User.Sid, &sid); snprintf(text, sizeof text, sddl, sid, sid);
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorA(text, 1, &sd, 0)) printf("SD/bad_sddl %s %lu\n", text, GetLastError());
    sa.lpSecurityDescriptor = sd; return &sa;
}
static HANDLE section(SECURITY_ATTRIBUTES *sa) { return CreateFileMappingA(INVALID_HANDLE_VALUE, sa, PAGE_READWRITE, 0, 4096, 0); }
static void query(const char *name, HANDLE h, SECURITY_INFORMATION what)
{
    BYTE b[1024]; ULONG need = 0x5555; SECURITY_DESCRIPTOR_RELATIVE *sd = (void *)b; NTSTATUS s = NtQuerySecurityObject(h, what, b, sizeof b, &need);
    printf("SD/query_%s_%lx %08lX", name, what, s);
    if (s) { printf(" need=%lu\n", need); return; }
    printf(" control=%04x owner=%d group=%d dacl=%d", sd->Control, sd->Owner != 0, sd->Group != 0, sd->Dacl != 0);
    if (sd->Dacl) printf(" aces=%d size_right=%d", ((ACL *)(b + sd->Dacl))->AceCount, need == sd->Dacl + ((ACL *)(b + sd->Dacl))->AclSize || need > 20);
    printf("\n");
}
int main(void)
{
    HANDLE h, r; ACL empty; SECURITY_DESCRIPTOR sd; SECURITY_ATTRIBUTES sa = { sizeof sa, &sd, FALSE }; ULONG need; NTSTATUS s; BYTE b[1024];
    h = section(0); many("section_none", h, 4, 0); query("section_none", h, 7); query("section_none", h, 4); query("section_none", h, 1); query("section_none", h, 0x10); CloseHandle(h);
    h = CreateEventA(0, 1, 0, 0); many("event_none", h, 0x100000, 1); query("event_none", h, 7); query("event_none", h, 4); CloseHandle(h);
    /* 有描述符、没有 DACL；DACL 是空指针 */
    InitializeSecurityDescriptor(&sd, 1); h = section(&sa); many("section_no_dacl", h, 4, 0); query("section_no_dacl", h, 7); CloseHandle(h);
    SetSecurityDescriptorDacl(&sd, TRUE, 0, FALSE); h = section(&sa); many("section_null_dacl", h, 4, 0); query("section_null_dacl", h, 7); CloseHandle(h);
    /* 空的 DACL：Chromium 的用法 */
    InitializeAcl(&empty, sizeof empty, ACL_REVISION); SetSecurityDescriptorDacl(&sd, TRUE, &empty, FALSE);
    h = section(&sa); many("section_empty", h, 4, 0); ask("section_empty_from_full", h, 6); ask("section_empty_from_full", h, 0xf001f); query("section_empty", h, 7); CloseHandle(h);
    h = CreateEventA(&sa, 1, 0, 0); many("event_empty", h, 0x100000, 1); query("event_empty", h, 7); CloseHandle(h);
    /* 只准读、先拒后准、给所有人、给没有的人 */
    h = section(from("D:(A;;0x4;;;%s)")); many("section_user_read", h, 1, 0); query("section_user_read", h, 7); CloseHandle(h);
    h = section(from("D:(D;;0x2;;;%s)(A;;0xf001f;;;WD)")); many("section_deny_write", h, 1, 0); CloseHandle(h);
    h = section(from("D:(A;;0xf001f;;;WD)(D;;0x2;;;%s)")); many("section_allow_first", h, 1, 0); CloseHandle(h);
    h = section(from("D:(A;;0x6;;;BG)")); many("section_guests", h, 1, 0); CloseHandle(h);
    h = section(from("D:(A;;GR;;;%s)")); many("section_generic_read", h, 2, 0); query("section_generic_read", h, 7); CloseHandle(h);
    h = CreateEventA(from("D:(A;;0x100000;;;%s)"), 1, 0, 0); many("event_user_sync", h, 0x100000, 1); CloseHandle(h);
    /* 有名字的：再打开、再建 */
    h = CreateEventA(from("D:(A;;0x100000;;;%s)"), 1, 0, "kn-secdup-ev"); printf("SD/named_created %d access=%lX\n", h != 0, access_of(h));
    SetLastError(0); r = OpenEventA(SYNCHRONIZE, 0, "kn-secdup-ev"); printf("SD/named_open_sync %d %lu\n", r != 0, GetLastError()); if (r) CloseHandle(r);
    SetLastError(0); r = OpenEventA(EVENT_MODIFY_STATE, 0, "kn-secdup-ev"); printf("SD/named_open_modify %d %lu\n", r != 0, GetLastError()); if (r) CloseHandle(r);
    SetLastError(0); r = CreateEventA(0, 1, 0, "kn-secdup-ev"); printf("SD/named_create_again %d %lu\n", r != 0, GetLastError()); if (r) CloseHandle(r);
    /* 改 DACL：以后要的照新的看，已经有的不变 */
    s = NtSetSecurityObject(h, DACL_SECURITY_INFORMATION, &sd); printf("SD/set_empty %08lX\n", s); query("after_set", h, 4); ask("after_set_full", h, 2); many("after_set", h, 0x100000, 1);
    SetSecurityDescriptorDacl(&sd, TRUE, 0, FALSE); s = NtSetSecurityObject(h, DACL_SECURITY_INFORMATION, &sd); printf("SD/set_null %08lX\n", s); many("after_null", h, 0x100000, 1);
    s = NtDuplicateObject(GetCurrentProcess(), h, GetCurrentProcess(), &r, SYNCHRONIZE, 0, 0); s = NtSetSecurityObject(r, DACL_SECURITY_INFORMATION, &sd); printf("SD/set_no_right %08lX\n", s); query("no_right", r, 4); CloseHandle(r);
    s = NtQuerySecurityObject(h, 4, 0, 0, &need); printf("SD/query_size %08lX %lu\n", s, need); s = NtQuerySecurityObject(h, 4, b, 10, &need); printf("SD/query_short %08lX %lu\n", s, need); s = NtQuerySecurityObject(h, 4, b, sizeof b, 0); printf("SD/query_null_need %08lX\n", s);
    s = NtQuerySecurityObject((HANDLE)(ULONG_PTR)0x7ff0, 4, b, sizeof b, &need); printf("SD/query_bad %08lX\n", s);
    CloseHandle(h);
    query("process", GetCurrentProcess(), 0x10); query("process", GetCurrentProcess(), 4); query("process", GetCurrentProcess(), 7);
    { HANDLE t; OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t); query("token", t, 0x10); query("token", t, 7); CloseHandle(t); }
    return 0;
}
