/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32 -lpsapi。补问：系统放的 section 按名字打开给多少、空指针的表多要没有的位、属主被点名不准；
 * 子进程继承类别和掩码、各种权限的句柄查得到哪几类、被强行结束以后还查得到什么；开别的处理器的程序时的状态码。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
extern NTSTATUS NTAPI NtOpenSection(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static SECURITY_ATTRIBUTES *from(const char *sddl)
{
    static SECURITY_ATTRIBUTES sa = { sizeof sa, 0, FALSE }; PSECURITY_DESCRIPTOR sd = 0;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl, 1, &sd, 0)) printf("bad_sddl %lu\n", GetLastError());
    sa.lpSecurityDescriptor = sd; return &sa;
}
static void tries(const char *what, const char *name)
{
    static const ULONG ask[] = { MAXIMUM_ALLOWED, GENERIC_READ, 0x1FFFFF, 0x400000, 0x1000000, 0x3000000, 0x60000, 0xE0000 };
    printf("open %s", what);
    for (int i = 0; i < 8; i++) { HANDLE r = OpenEventA(ask[i], 0, name); DWORD e = GetLastError(); if (r) printf(" %lX:%lX", ask[i], access_of(r)); else printf(" %lX:err%lu", ask[i], e); if (r) CloseHandle(r); }
    printf("\n");
}
static void info(const char *name, HANDLE p, DWORD pid)
{
    BYTE b[4096]; ULONG need; NTSTATUS s; UNICODE_STRING *u = (void *)b; static const int which[] = { 27, 43, 60 };
    printf("%s access=%lX", name, access_of(p));
    for (int i = 0; i < 3; i++) { s = NtQueryInformationProcess(p, which[i], b, sizeof b, &need); WCHAR *t = 0; if (!s && u->Length) { u->Buffer[u->Length / 2] = 0; t = wcsrchr(u->Buffer, '\\'); } printf(" c%d=%08lX:%ls", which[i], s, t ? t + 1 : L""); }
    BYTE k[2] = { 9, 9 }; s = NtQueryInformationProcess(p, 18, k, 2, 0); printf(" c18=%08lX:%d,%d", s, k[0], k[1]);
    ULONG v = 9; s = NtQueryInformationProcess(p, 22, &v, 4, 0); printf(" c22=%08lX:%lu", s, v);
    ULONG_PTR a[3] = { 9, 9, 9 }; s = NtQueryInformationProcess(p, 21, a, 16, 0); DWORD_PTR m, y; GetProcessAffinityMask(GetCurrentProcess(), &m, &y); printf(" c21=%08lX:%s,%llx", s, a[0] == y ? "all" : a[0] == 1 ? "1" : a[0] == 2 ? "2" : "other", (unsigned long long)a[1]);
    ULONG_PTR z[6] = { 0 }; s = NtQueryInformationProcess(p, 0, z, 48, 0); printf(" c0=%08lX:exit=%lx,mask=%s,base=%lx", s, (ULONG)z[0], z[2] == y ? "all" : z[2] == 1 ? "1" : z[2] == 2 ? "2" : "other", (ULONG)z[3]);
    struct { HANDLE pid; UNICODE_STRING n; WCHAR t[600]; } q = { (HANDLE)(ULONG_PTR)pid }; q.n.MaximumLength = 1200; q.n.Buffer = q.t; s = NtQuerySystemInformation(88, &q, 24, &need); if (!s) q.t[q.n.Length / 2] = 0; printf(" s88=%08lX:%ls\n", s, s ? L"" : wcsrchr(q.t, '\\') ? wcsrchr(q.t, '\\') + 1 : q.t);
}
static char self[600];
static HANDLE spawn(const char *exe, const char *args, DWORD flags, PROCESS_INFORMATION *pi)
{
    STARTUPINFOA si = { sizeof si }; char line[1300]; snprintf(line, sizeof line, "\"%s\" %s", exe, args);
    if (!CreateProcessA(exe, line, 0, 0, FALSE, flags, 0, 0, &si, pi)) { printf("spawn err=%lu status=%08lX\n", GetLastError(), *(ULONG *)((BYTE *)NtCurrentTeb() + 0x1250)); return 0; }
    return pi->hProcess;
}
int main(int argc, char **argv)
{
    PROCESS_INFORMATION pi; HANDLE h, r, kid;
    setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, self, 600);
    if (argc > 1 && !strcmp(argv[1], "say")) { DWORD_PTR m = 0, y = 0; BOOL b = 9; GetProcessAffinityMask(GetCurrentProcess(), &m, &y); GetProcessPriorityBoost(GetCurrentProcess(), &b); printf("%s prio=%lx affinity=%s boost_off=%d\n", argv[2], GetPriorityClass(GetCurrentProcess()), m == y ? "all" : m == 1 ? "1" : "other", b); return 0; }
    if (argc > 1 && !strcmp(argv[1], "stay")) { SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS); SetProcessAffinityMask(GetCurrentProcess(), 2); SetProcessPriorityBoost(GetCurrentProcess(), TRUE); SetEvent(OpenEventA(EVENT_MODIFY_STATE, 0, "q3-ready")); WaitForSingleObject(OpenEventA(SYNCHRONIZE, 0, "q3-go"), 30000); return 5; }
    /* 系统放的 section */
    static const ULONG ask[] = { MAXIMUM_ALLOWED, GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, GENERIC_ALL, 0xF, 0x2000F, 0x20000, 0x1F, MAXIMUM_ALLOWED | 1 };
    UNICODE_STRING n; RtlInitUnicodeString(&n, L"\\KnownDlls\\ntdll.dll"); OBJECT_ATTRIBUTES o; InitializeObjectAttributes(&o, &n, 0x40, 0, 0);
    printf("known_dll"); for (int i = 0; i < 10; i++) { NTSTATUS s = NtOpenSection(&r, ask[i], &o); if (s) printf(" %lX:%08lX", ask[i], s); else { printf(" %lX:%lX", ask[i], access_of(r)); NtClose(r); } } printf("\n");
    /* 空指针的表、属主被点名不准、只有别人的 */
    h = CreateEventA(from("D:NO_ACCESS_CONTROL"), 1, 0, "q3-null"); tries("null_dacl", "q3-null"); CloseHandle(h);
    h = CreateEventA(from("D:(D;;0x60000;;;WD)(A;;GA;;;WD)"), 1, 0, "q3-owner"); tries("deny_owner_rights", "q3-owner"); CloseHandle(h);
    h = CreateEventA(from("O:BAD:P"), 1, 0, "q3-admins"); printf("owner_admins made=%d\n", h != 0); tries("owner_admins", "q3-admins"); CloseHandle(h);
    h = CreateEventA(from("O:SYD:P"), 1, 0, "q3-system"); printf("owner_system made=%d err=%lu\n", h != 0, h ? 0 : GetLastError()); if (h) CloseHandle(h);
    h = CreateEventA(0, 1, 0, "q3-default"); tries("default", "q3-default"); CloseHandle(h);
    static const ULONG fresh[] = { 0x1FFFFF, 0x400000, 0x1000000, 0x3000000 }; printf("new"); for (int i = 0; i < 4; i++) { h = CreateEventExA(0, "q3-new", 0, fresh[i]); if (h) printf(" %lX:%lX", fresh[i], access_of(h)); else printf(" %lX:err%lu", fresh[i], GetLastError()); if (h) CloseHandle(h); } printf("\n");
    /* 继承 */
    HANDLE me = GetCurrentProcess(); static const struct { DWORD mine, flags; const char *name; } way[] = { { IDLE_PRIORITY_CLASS, 0, "from_idle" }, { BELOW_NORMAL_PRIORITY_CLASS, 0, "from_below" }, { ABOVE_NORMAL_PRIORITY_CLASS, 0, "from_above" }, { HIGH_PRIORITY_CLASS, 0, "from_high" }, { IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, "from_idle_asks_normal" }, { NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, "from_normal_asks_high" }, { NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, "from_normal_asks_idle" } };
    SetProcessPriorityBoost(me, TRUE);
    for (int i = 0; i < 7; i++) { char a[80]; SetPriorityClass(me, way[i].mine); snprintf(a, 80, "say %s", way[i].name); if (spawn(self, a, way[i].flags, &pi)) WaitForSingleObject(pi.hProcess, 20000); }
    SetPriorityClass(me, NORMAL_PRIORITY_CLASS); SetProcessPriorityBoost(me, FALSE);
    /* 查：各种权限、结束以后 */
    HANDLE ready = CreateEventA(0, 1, 0, "q3-ready"), go = CreateEventA(0, 1, 0, "q3-go");
    for (int killed = 0; killed < 2; killed++) {
        ResetEvent(ready); ResetEvent(go); kid = spawn(self, "stay", CREATE_SUSPENDED, &pi); if (!kid) break;
        HANDLE few = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pi.dwProcessId), most = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pi.dwProcessId), sync = OpenProcess(SYNCHRONIZE, 0, pi.dwProcessId);
        info("fresh", kid, pi.dwProcessId); ResumeThread(pi.hThread); WaitForSingleObject(ready, 20000); info("runs_all", kid, pi.dwProcessId); info("runs_few", few, pi.dwProcessId); info("runs_most", most, pi.dwProcessId); info("runs_sync", sync, pi.dwProcessId);
        if (killed) TerminateProcess(kid, 77); else SetEvent(go);
        WaitForSingleObject(kid, 20000); Sleep(300); info(killed ? "killed_all" : "ended_all", kid, pi.dwProcessId); info("over_few", few, pi.dwProcessId); info("over_most", most, pi.dwProcessId);
        ULONG v = 0; printf("over_set c22=%08lX prio=%d,%lu affinity=%d,%lu\n", NtSetInformationProcess(kid, 22, &v, 4), SetPriorityClass(kid, HIGH_PRIORITY_CLASS), GetLastError(), SetProcessAffinityMask(kid, 1), GetLastError());
        info("over_after_set", kid, pi.dwProcessId);
    }
    /* 别的处理器的程序 */
    static const USHORT machine[] = { 0x14c, 0xAA64, 0x1c4 };
    for (int i = 0; i < 3; i++) {
        FILE *in = fopen(self, "rb"), *out = fopen("mach.exe", "wb"); static BYTE all[1 << 20]; size_t k = fread(all, 1, sizeof all, in); IMAGE_NT_HEADERS64 *nt = (void *)(all + ((IMAGE_DOS_HEADER *)all)->e_lfanew); nt->FileHeader.Machine = machine[i]; fwrite(all, 1, k, out); fclose(in); fclose(out);
        printf("machine %x: ", machine[i]); if (spawn("mach.exe", "say x", 0, &pi)) WaitForSingleObject(pi.hProcess, 10000);
    }
    DeleteFileA("mach.exe");
    return 0;
}
