/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32。没名字的对象查出来有没有描述符；给了描述符没给 DACL 的有名字、没名字各得到什么；令牌默认的 DACL；
 * 没描述符的对象复制时要这类对象没有的位；进程改了自己 PEB 里的映像路径以后第 27、43、60 类答什么；子进程改 PEB 后父进程看到什么。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
extern NTSTATUS NTAPI NtQuerySecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, ULONG, PULONG);
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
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
static HANDLE make(int k, SECURITY_ATTRIBUTES *sa, const char *name)
{
    switch (k) {
    case 0: return CreateEventA(sa, 1, 0, name);
    case 1: return CreateMutexA(sa, 0, name);
    case 2: return CreateSemaphoreA(sa, 0, 9, name);
    case 3: return CreateFileMappingA(INVALID_HANDLE_VALUE, sa, PAGE_READWRITE, 0, 4096, name);
    case 4: return CreateJobObjectA(sa, name);
    default: return CreateWaitableTimerA(sa, 1, name);
    }
}
static const char *kind[] = { "event", "mutex", "semaphore", "section", "job", "timer" };
static void names(const char *who, HANDLE p)
{
    static const int which[] = { 27, 43, 60 }; BYTE b[4096]; UNICODE_STRING *u = (void *)b; ULONG need;
    for (int i = 0; i < 3; i++) { NTSTATUS s = NtQueryInformationProcess(p, which[i], b, sizeof b, &need); WCHAR *t = 0; if (!s) { t = wcsrchr(u->Buffer, '\\'); t = t ? t + 1 : u->Buffer; } printf("%s class%d %08lX %ls\n", who, which[i], s, t ? t : L""); }
}
int main(int argc, char **argv)
{
    char name[60]; setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "kid")) { UNICODE_STRING *u = &NtCurrentTeb()->ProcessEnvironmentBlock->ProcessParameters->ImagePathName; WCHAR *t = u->Buffer + u->Length / 2 - 4; t[1] = 'Q'; names("kid own", GetCurrentProcess()); Sleep(2500); return 0; }
    sids();
    for (int k = 0; k < 6; k++) { sprintf(name, "unnamed_none %s", kind[k]); show(name, make(k, 0, 0)); }
    SECURITY_DESCRIPTOR sd; InitializeSecurityDescriptor(&sd, 1); SECURITY_ATTRIBUTES sa = { sizeof sa, &sd, 0 };
    show("no_dacl unnamed event", make(0, &sa, 0)); show("no_dacl named event", make(0, &sa, "kc2-nd")); show("no_dacl named section", make(3, &sa, "kc2-ns"));
    { HANDLE d = CreateEventA(0, 1, 0, "Global\\kc2-g"); show("global event", d); }
    static const ULONG want[] = { 0xFFFF, 0x1FFFFF, 0x200000, 0x400000, 0x800000, 0xFFFFFF, 0x01000002, 0x02000000, 0x0C000000 };
    for (int k = 0; k < 6; k++) { HANDLE h = make(k, 0, 0); printf("dup_strange %s", kind[k]); for (int i = 0; i < 9; i++) { HANDLE t = 0; BOOL ok = DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &t, want[i], 0, 0); DWORD e = GetLastError(); if (ok) printf(" %lX:%lX", want[i], access_of(t)); else printf(" %lX:err%lu", want[i], e); if (ok) CloseHandle(t); } printf("\n"); }
    char self[600], line[700]; GetModuleFileNameA(0, self, 600); STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; sprintf(line, "\"%s\" kid", self);
    if (CreateProcessA(self, line, 0, 0, 0, 0, 0, 0, &si, &pi)) { Sleep(1200); names("kid seen", pi.hProcess); WaitForSingleObject(pi.hProcess, 10000); }
    return 0;
}
