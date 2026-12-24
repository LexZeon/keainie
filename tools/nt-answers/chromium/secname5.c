/* SPDX-License-Identifier: MIT
 * 库：-lntdll -ladvapi32 -lpsapi。不是自己开的进程：孩子按进程号打开父进程、兄弟进程，它们改了类别、掩码以后，结束以后，查得到什么；
 * 已经结束的进程的句柄复制给另一个进程，那边查得到什么；
 * 从来没问过的进程自己结束、被结束以后。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
extern NTSTATUS NTAPI NtOpenSection(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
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

static void set(HANDLE p, DWORD prio, DWORD_PTR mask) { SetPriorityClass(p, prio); SetProcessAffinityMask(p, mask); }
static HANDLE event(const char *what) { char n[60]; snprintf(n, 60, "q5-%s", what); return CreateEventA(0, 0, 0, n); }
static void wait(const char *what) { if (WaitForSingleObject(event(what), 20000)) printf("timeout %s\n", what); }
int main(int argc, char **argv)
{
    PROCESS_INFORMATION one, two; DWORD_PTR all, y; HANDLE me = GetCurrentProcess();
    setvbuf(stdout, 0, _IONBF, 0); GetModuleFileNameA(0, self, 600); GetProcessAffinityMask(me, &all, &y);
    HANDLE keep[] = { event("stay"), event("go"), event("set"), event("look"), event("gone"), event("seen"), event("dup"), event("end") }; (void)keep;
    if (argc > 1 && !strcmp(argv[1], "stay")) { SetEvent(event("stay")); wait("go"); set(me, IDLE_PRIORITY_CLASS, 2); SetProcessPriorityBoost(me, TRUE); SetEvent(event("set")); wait("end"); SetPriorityClass(me, ABOVE_NORMAL_PRIORITY_CLASS); return 9; }
    if (argc > 3 && !strcmp(argv[1], "watch")) {
        DWORD up = strtoul(argv[2], 0, 10), other = strtoul(argv[3], 0, 10); HANDLE parent = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, up), sibling = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE | PROCESS_SET_INFORMATION, 0, other);
        info("parent", parent, up); info("sibling", sibling, other);
        SetEvent(event("go")); wait("set"); info("sibling_changed", sibling, other);
        SetEvent(event("look")); wait("seen"); info("parent_changed", parent, up);
        set(sibling, BELOW_NORMAL_PRIORITY_CLASS, 1); info("sibling_set", sibling, other);
        SetEvent(event("end")); WaitForSingleObject(sibling, 20000); Sleep(300); info("sibling_over", sibling, other);
        SetPriorityClass(sibling, HIGH_PRIORITY_CLASS); info("sibling_over_set", sibling, other);
        SetEvent(event("gone")); HANDLE given = 0; wait("dup"); FILE *f = fopen("q5-handle", "rb"); fread(&given, 1, 8, f); fclose(f); info("given", given, other); return 0;
    }
    set(me, BELOW_NORMAL_PRIORITY_CLASS, 1);
    if (!spawn(self, "stay", 0, &one)) return 1; wait("stay"); info("inherited", one.hProcess, one.dwProcessId);
    char a[80]; snprintf(a, 80, "watch %lu %lu", GetCurrentProcessId(), one.dwProcessId); if (!spawn(self, a, 0, &two)) return 1;
    wait("look"); SetPriorityClass(me, NORMAL_PRIORITY_CLASS); SetProcessPriorityBoost(me, TRUE); SetEvent(event("seen"));
    wait("gone"); info("mine_over", one.hProcess, one.dwProcessId); HANDLE there = 0; BOOL ok = DuplicateHandle(me, one.hProcess, two.hProcess, &there, 0, 0, DUPLICATE_SAME_ACCESS); FILE *f = fopen("q5-handle", "wb"); fwrite(&there, 1, 8, f); fclose(f); printf("dup=%d\n", ok);
    SetEvent(event("dup")); WaitForSingleObject(two.hProcess, 20000); DeleteFileA("q5-handle");
    /* 从来没问过它，直接结束：它自己最后改成的样子还查得到 */
    for (int killed = 0; killed < 2; killed++) {
        PROCESS_INFORMATION pi; if (!spawn(self, "stay", 0, &pi)) return 1; wait("stay"); SetEvent(event("go")); wait("set");
        if (killed) TerminateProcess(pi.hProcess, 77); else SetEvent(event("end"));
        WaitForSingleObject(pi.hProcess, 20000); info(killed ? "never_asked_killed" : "never_asked_over", pi.hProcess, pi.dwProcessId);
    }
    return 0;
}
