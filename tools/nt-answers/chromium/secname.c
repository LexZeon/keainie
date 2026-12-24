/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32 -lpsapi。安全描述符、调节类、进程信息：默认描述符长什么样、通用权限和 MAXIMUM_ALLOWED 按名字打开、
 * 别的进程按名字打开和改描述符、复制失败时关不关源句柄、查和设子进程的类别掩码名字命令行、别的处理器的程序开不开得了。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <aclapi.h>
#include <sddl.h>
#include <psapi.h>
#include <stdio.h>
#include <string.h>
extern NTSTATUS NTAPI NtQuerySecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, ULONG, PULONG);
extern NTSTATUS NTAPI NtSetSecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR);
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static SECURITY_ATTRIBUTES *from(const char *sddl)
{
    static SECURITY_ATTRIBUTES sa = { sizeof sa, 0, FALSE }; PSECURITY_DESCRIPTOR sd = 0;
    if (!sddl) return 0;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl, 1, &sd, 0)) printf("bad_sddl %lu\n", GetLastError());
    sa.lpSecurityDescriptor = sd; return &sa;
}
enum { EV, MU, SE, SC, JO, TI, KINDS };
static const char *kind[] = { "event", "mutex", "semaphore", "section", "job", "timer" };
static HANDLE make(int k, const char *sddl, const char *name)
{
    SECURITY_ATTRIBUTES *sa = from(sddl);
    switch (k) {
    case EV: return CreateEventA(sa, 1, 0, name);
    case MU: return CreateMutexA(sa, 0, name);
    case SE: return CreateSemaphoreA(sa, 0, 9, name);
    case SC: return CreateFileMappingA(INVALID_HANDLE_VALUE, sa, PAGE_READWRITE, 0, 4096, name);
    case JO: return CreateJobObjectA(sa, name);
    default: return CreateWaitableTimerA(sa, 1, name);
    }
}
static HANDLE opened(int k, ULONG want, const char *name)
{
    switch (k) {
    case EV: return OpenEventA(want, 0, name);
    case MU: return OpenMutexA(want, 0, name);
    case SE: return OpenSemaphoreA(want, 0, name);
    case SC: return OpenFileMappingA(want, 0, name);
    case JO: return OpenJobObjectA(want, 0, name);
    default: return OpenWaitableTimerA(want, 0, name);
    }
}
/* 用户、这次登录的 SID 每台不一样，换成记号 */
static char me_sid[200], logon_sid[200];
static void sids(void)
{
    HANDLE t; BYTE b[2000]; DWORD n; char *s; OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    if (GetTokenInformation(t, TokenUser, b, sizeof b, &n)) { ConvertSidToStringSidA(((TOKEN_USER *)b)->User.Sid, &s); strcpy(me_sid, s); }
    if (GetTokenInformation(t, TokenGroups, b, sizeof b, &n)) { TOKEN_GROUPS *g = (void *)b; for (DWORD i = 0; i < g->GroupCount; i++) if ((g->Groups[i].Attributes & SE_GROUP_LOGON_ID) == SE_GROUP_LOGON_ID) { ConvertSidToStringSidA(g->Groups[i].Sid, &s); strcpy(logon_sid, s); } }
    if (GetTokenInformation(t, TokenOwner, b, sizeof b, &n)) { ConvertSidToStringSidA(((TOKEN_OWNER *)b)->Owner, &s); printf("token_owner %s\n", !strcmp(s, me_sid) ? "ME" : s); }
    if (GetTokenInformation(t, TokenDefaultDacl, b, sizeof b, &n)) printf("token_default_dacl aces=%d\n", ((TOKEN_DEFAULT_DACL *)b)->DefaultDacl->AceCount);
}
static void show(const char *name, HANDLE h)
{
    BYTE b[1024] = { 0 }; ULONG need = 0; NTSTATUS s = NtQuerySecurityObject(h, 7, b, sizeof b, &need); SECURITY_DESCRIPTOR_RELATIVE *r = (void *)b;
    printf("%s query=%08lX control=%04x", name, s, r->Control);
    if (!s && r->Dacl) { ACL *a = (void *)(b + r->Dacl); BYTE *p = (BYTE *)(a + 1); for (int i = 0; i < a->AceCount; i++) { ACCESS_ALLOWED_ACE *e = (void *)p; char *t; ConvertSidToStringSidA(&e->SidStart, &t); printf(" [%d %x %lX %s]", e->Header.AceType, e->Header.AceFlags, e->Mask, !strcmp(t, me_sid) ? "ME" : !strcmp(t, logon_sid) ? "LOGON" : t); p += e->Header.AceSize; } }
    if (!s && r->Owner) { char *t; ConvertSidToStringSidA(b + r->Owner, &t); printf(" owner=%s", !strcmp(t, me_sid) ? "ME" : t); }
    printf("\n");
}
static void tell(const char *what, HANDLE h, DWORD e) { if (h) printf("%s access=%lX\n", what, access_of(h)); else printf("%s err=%lu\n", what, e); if (h) CloseHandle(h); }
static void dup(const char *name, HANDLE sp, HANDLE h, HANDLE tp, ULONG want, ULONG opt)
{
    HANDLE t = 0; SetLastError(0); BOOL ok = DuplicateHandle(sp, h, tp, &t, want, 0, opt); DWORD e = GetLastError(), f = 0;
    if (sp == GetCurrentProcess()) printf("dup %s ok=%d err=%lu source_alive=%d\n", name, ok, ok ? 0 : e, GetHandleInformation(h, &f));
    else { HANDLE u = 0; BOOL alive = DuplicateHandle(sp, h, GetCurrentProcess(), &u, 0, 0, DUPLICATE_SAME_ACCESS); printf("dup %s ok=%d err=%lu source_alive=%d\n", name, ok, ok ? 0 : e, alive); }
}
static void info(const char *name, HANDLE p)
{
    BYTE b[4096]; ULONG need; NTSTATUS s; UNICODE_STRING *u = (void *)b; static const int which[] = { 27, 43, 60 }; DWORD_PTR m = 0, y = 0;
    for (int i = 0; i < 3; i++) {
        s = NtQueryInformationProcess(p, which[i], b, sizeof b, &need); WCHAR *t = 0;
        if (!s && u->Length) { u->Buffer[u->Length / 2] = 0; t = wcsrchr(u->Buffer, '\\'); }
        printf("%s class%d %08lX %ls\n", name, which[i], s, t ? t + 1 : s ? L"" : u->Length ? u->Buffer : L"(empty)");
    }
    BOOL ok = GetProcessAffinityMask(p, &m, &y); DWORD c = GetPriorityClass(p); printf("%s prio=%lx affinity=%d %s\n", name, c, ok, !ok ? "-" : m == y ? "all" : m == 1 ? "1" : m == 2 ? "2" : "other");
    ULONG v = 0; s = NtQueryInformationProcess(p, 22, &v, 4, 0); printf("%s class22 %08lX %lu\n", name, s, v);
}
static char self[600];
static HANDLE spawn(const char *exe, const char *args, DWORD flags, PROCESS_INFORMATION *pi)
{
    STARTUPINFOA si = { sizeof si }; char line[1300]; snprintf(line, sizeof line, "\"%s\" %s", exe, args);
    if (!CreateProcessA(exe, line, 0, 0, FALSE, flags, 0, 0, &si, pi)) { printf("spawn err=%lu\n", GetLastError()); return 0; }
    return pi->hProcess;
}
int main(int argc, char **argv)
{
    HANDLE h, r, w; char name[80], what[200]; PROCESS_INFORMATION pi;
    setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, self, 600); sids();
    if (argc > 1 && !strcmp(argv[1], "kid")) {
        for (int k = 0; k < KINDS; k++) {
            sprintf(name, "kc-x-ro-%d", k); static const ULONG modify[] = { 2, 1, 2, 2, 2, 2 };
            r = opened(k, modify[k], name); sprintf(what, "kid open_modify %s", kind[k]); tell(what, r, GetLastError());
            r = opened(k, MAXIMUM_ALLOWED, name); sprintf(what, "kid open_maximum %s", kind[k]); tell(what, r, GetLastError());
            r = make(k, 0, name); DWORD e = GetLastError(); sprintf(what, "kid create_again %s last=%lu", kind[k], e); tell(what, r, e);
        }
        r = OpenEventA(SYNCHRONIZE, 0, "kc-x-later"); tell("kid open_later_before", r, GetLastError());
        r = OpenEventA(READ_CONTROL | WRITE_DAC, 0, "kc-x-mine"); show("kid sees_default", r); 
        { SECURITY_ATTRIBUTES *sa = from("D:P"); printf("kid set %08lX\n", NtSetSecurityObject(r, DACL_SECURITY_INFORMATION, sa->lpSecurityDescriptor)); }
        SetEvent(OpenEventA(EVENT_MODIFY_STATE, 0, "kc-ready")); WaitForSingleObject(OpenEventA(SYNCHRONIZE, 0, "kc-go"), 20000);
        r = OpenEventA(SYNCHRONIZE, 0, "kc-x-later"); tell("kid open_later_after", r, GetLastError());
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
        { PEB *peb = NtCurrentTeb()->ProcessEnvironmentBlock; WCHAR *t = peb->ProcessParameters->CommandLine.Buffer; WCHAR *z = wcsstr(t, L"kid"); if (z) memcpy(z, L"KID", 6); }
        SetEvent(OpenEventA(EVENT_MODIFY_STATE, 0, "kc-ready2")); WaitForSingleObject(OpenEventA(SYNCHRONIZE, 0, "kc-go2"), 20000);
        return 7;
    }
    if (argc > 1 && !strcmp(argv[1], "idle")) { DWORD_PTR m = 0, y = 0; GetProcessAffinityMask(GetCurrentProcess(), &m, &y); printf("inherit prio=%lx affinity=%s\n", GetPriorityClass(GetCurrentProcess()), m == y ? "all" : m == 1 ? "1" : "other"); return 0; }
    /* 默认的描述符 */
    for (int k = 0; k < KINDS; k++) {
        sprintf(name, "kc-d-%d", k); h = make(k, 0, name); sprintf(what, "default named %s", kind[k]); show(what, h);
        SECURITY_DESCRIPTOR sd; InitializeSecurityDescriptor(&sd, 1); SetSecurityDescriptorDacl(&sd, TRUE, 0, FALSE);
        NTSTATUS s = NtSetSecurityObject(h, DACL_SECURITY_INFORMATION, &sd); sprintf(what, "after_null_dacl %08lX named %s", s, kind[k]); show(what, h); CloseHandle(h);
        h = make(k, 0, 0); s = NtSetSecurityObject(h, DACL_SECURITY_INFORMATION, &sd); sprintf(what, "unnamed set=%08lX %s", s, kind[k]); show(what, h); CloseHandle(h);
    }
    /* 按名字打开 */
    static const char *dacl[] = { 0, "D:(A;;GA;;;WD)", "D:(A;;GR;;;WD)", "D:(A;;0x100000;;;WD)", "D:P", "D:(D;;0x2;;;WD)(A;;GA;;;WD)" };
    static const char *dname[] = { "none", "GA", "GR", "sync", "empty", "deny2" };
    static const ULONG ask[] = { GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, GENERIC_ALL, MAXIMUM_ALLOWED, MAXIMUM_ALLOWED | 2, MAXIMUM_ALLOWED | GENERIC_READ, 0x1FFFFF };
    for (int k = 0; k < KINDS; k++) for (int d = 0; d < 6; d++) {
        sprintf(name, "kc-o-%d-%d", k, d); h = make(k, dacl[d], name); printf("open %s %s", kind[k], dname[d]);
        for (int i = 0; i < 8; i++) { SetLastError(0); r = opened(k, ask[i], name); DWORD e = GetLastError(); if (r) printf(" %lX:%lX", ask[i], access_of(r)); else printf(" %lX:err%lu", ask[i], e); if (r) CloseHandle(r); }
        printf("\n"); CloseHandle(h);
    }
    h = CreateEventA(from("D:(A;;0x100002;;;WD)"), 1, 0, "kc-again"); r = CreateEventA(0, 1, 0, "kc-again"); tell("again_all", r, GetLastError());
    r = CreateEventExA(0, "kc-again", 0, MAXIMUM_ALLOWED); tell("again_maximum", r, GetLastError()); r = CreateEventExA(0, "kc-again", 0, GENERIC_EXECUTE); tell("again_execute", r, GetLastError());
    h = CreateEventExA(0, "kc-new", 0, MAXIMUM_ALLOWED); tell("new_maximum", h, GetLastError()); h = CreateEventExA(0, "kc-new2", 0, GENERIC_READ); tell("new_generic_read", h, GetLastError()); h = CreateEventExA(from("D:P"), "kc-new3", 0, MAXIMUM_ALLOWED); tell("new_maximum_empty_dacl", h, GetLastError()); h = CreateEventExA(from("D:P"), "kc-new4", 0, EVENT_MODIFY_STATE); tell("new_modify_empty_dacl", h, GetLastError());
    h = CreateEventA(0, 1, 0, "kc-use"); r = OpenEventA(MAXIMUM_ALLOWED, 0, "kc-use"); printf("maximum_then_set %d\n", SetEvent(r)); r = OpenEventA(GENERIC_WRITE, 0, "kc-use"); printf("generic_write_then_set %d\n", SetEvent(r)); r = OpenEventA(GENERIC_EXECUTE, 0, "kc-use"); printf("generic_execute_then_wait %lx\n", WaitForSingleObject(r, 0));
    /* 别的进程 */
    HANDLE keep[KINDS]; for (int k = 0; k < KINDS; k++) { static const char *ro[] = { "D:(A;;0x100001;;;WD)", "D:(A;;0x100000;;;WD)", "D:(A;;0x100001;;;WD)", "D:(A;;0x5;;;WD)", "D:(A;;0x4;;;WD)", "D:(A;;0x100001;;;WD)" }; sprintf(name, "kc-x-ro-%d", k); keep[k] = make(k, ro[k], name); } (void)keep;
    HANDLE later = CreateEventA(0, 1, 0, "kc-x-later"), mine = CreateEventA(0, 1, 0, "kc-x-mine"), ready = CreateEventA(0, 1, 0, "kc-ready"), go = CreateEventA(0, 1, 0, "kc-go"), ready2 = CreateEventA(0, 1, 0, "kc-ready2"), go2 = CreateEventA(0, 1, 0, "kc-go2");
    char other[600]; strcpy(other, self); strcpy(strrchr(other, '\\') + 1, "other.exe"); CopyFileA(self, other, FALSE);
    SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
    HANDLE kid = spawn(other, "kid", CREATE_SUSPENDED, &pi); if (!kid) return 1;
    info("suspended", kid); ResumeThread(pi.hThread); WaitForSingleObject(ready, 20000);
    SetProcessAffinityMask(GetCurrentProcess(), 1);
    show("parent sees_kids_dacl", mine); r = OpenEventA(SYNCHRONIZE, 0, "kc-x-mine"); tell("parent open_after_kid_set", r, GetLastError());
    printf("parent set_later %08lX\n", NtSetSecurityObject(later, DACL_SECURITY_INFORMATION, from("D:P")->lpSecurityDescriptor)); SetEvent(go); WaitForSingleObject(ready2, 20000);
    info("kid_changed_itself", kid); printf("set_kid prio=%d affinity=%d boost=%d\n", SetPriorityClass(kid, IDLE_PRIORITY_CLASS), SetProcessAffinityMask(kid, 2), SetProcessPriorityBoost(kid, TRUE)); info("after_set_kid", kid);
    printf("own_after prio=%lx\n", GetPriorityClass(GetCurrentProcess()));
    { HANDLE p = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, pi.dwProcessId); info("no_right", p); }
    /* 复制失败关不关源句柄 */
    HANDLE me = GetCurrentProcess(), nodup = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pi.dwProcessId);
#define LOW() (CreatePipe(&r, &w, 0, 0), r)
    dup("access", me, LOW(), me, GENERIC_WRITE, 1); dup("access_not_close", me, LOW(), me, GENERIC_WRITE, 0); dup("strange_bits", me, CreateEventA(0, 1, 0, 0), me, 0x1FFFFF, 1);
    h = LOW(); SetHandleInformation(h, HANDLE_FLAG_PROTECT_FROM_CLOSE, HANDLE_FLAG_PROTECT_FROM_CLOSE); dup("access_protected", me, h, me, GENERIC_WRITE, 1);
    dup("bad_target", me, LOW(), (HANDLE)0x7ffc, 0, 3); dup("target_not_a_process", me, LOW(), go, 0, 3); dup("target_no_right", me, LOW(), nodup, 0, 3);
    dup("to_kid_access", me, LOW(), kid, GENERIC_WRITE, 1); dup("to_kid_fine", me, LOW(), kid, 0, 3);
    { HANDLE t = 0; h = LOW(); DuplicateHandle(me, h, kid, &t, 0, 0, 2); dup("from_kid_access", kid, t, me, GENERIC_WRITE, 1); t = 0; DuplicateHandle(me, h, kid, &t, 0, 0, 2); dup("within_kid_access", kid, t, kid, GENERIC_WRITE, 1); t = 0; DuplicateHandle(me, h, kid, &t, 0, 0, 2); dup("from_kid_bad_target", kid, t, (HANDLE)0x7ffc, 0, 3); }
    SetEvent(go2); WaitForSingleObject(kid, 20000); info("gone", kid); dup("to_gone", me, LOW(), kid, 0, 3);
    SetPriorityClass(me, IDLE_PRIORITY_CLASS); if (spawn(self, "idle", 0, &pi)) WaitForSingleObject(pi.hProcess, 20000); SetPriorityClass(me, NORMAL_PRIORITY_CLASS);
    /* 别的处理器的程序：拿自己改了处理器号的 */
    static const USHORT machine[] = { 0x14c, 0xAA64, 0x1c4, 0x8664 };
    for (int i = 0; i < 4; i++) {
        typedef NTSTATUS(NTAPI *R)(USHORT, BOOLEAN *); BOOLEAN yes = 9; R f = (R)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "RtlWow64IsWowGuestMachineSupported"); NTSTATUS s = f ? f(machine[i], &yes) : -1;
        FILE *in = fopen(self, "rb"), *out = fopen("mach.exe", "wb"); static BYTE all[1 << 20]; size_t n = fread(all, 1, sizeof all, in); IMAGE_NT_HEADERS64 *nt = (void *)(all + ((IMAGE_DOS_HEADER *)all)->e_lfanew); nt->FileHeader.Machine = machine[i]; fwrite(all, 1, n, out); fclose(in); fclose(out);
        STARTUPINFOA si = { sizeof si }; char line[] = "mach.exe idle"; BOOL ok = CreateProcessA("mach.exe", line, 0, 0, 0, 0, 0, 0, &si, &pi); DWORD e = GetLastError(); if (ok) { WaitForSingleObject(pi.hProcess, 10000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
        printf("machine %x supported=%08lX %d start=%d err=%lu\n", machine[i], s, yes, ok, ok ? 0 : e); Sleep(200);
    }
    DeleteFileA("mach.exe"); DeleteFileA(other);
    return 0;
}
