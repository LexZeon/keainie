/* SPDX-License-Identifier: MIT
 * 库：-lntdll
 * 作业对象（文档「Job Objects」「SetInformationJobObject」「QueryInformationJobObject」「AssignProcessToJobObject」
 * 「TerminateJobObject」「IsProcessInJob」「JOBOBJECT_ASSOCIATE_COMPLETION_PORT」「Nested Jobs」）。
 * 问的机器上程序自己就在一个作业里，所以只问我们自己建的这几个。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
extern NTSTATUS NTAPI NtQueryObject(HANDLE, OBJECT_INFORMATION_CLASS, PVOID, ULONG, PULONG);
extern NTSTATUS NTAPI NtQueryInformationJobObject(HANDLE, ULONG, PVOID, ULONG, PULONG);
extern NTSTATUS NTAPI NtSetInformationJobObject(HANDLE, ULONG, PVOID, ULONG);
extern NTSTATUS NTAPI NtAssignProcessToJobObject(HANDLE, HANDLE);
extern NTSTATUS NTAPI NtIsProcessInJob(HANDLE, HANDLE);
extern NTSTATUS NTAPI NtTerminateJobObject(HANDLE, NTSTATUS);
typedef struct { ULONG attributes, access, handles, pointers, reserved[10]; } Basic;
static ULONG access_of(HANDLE h) { Basic b = { 0 }; NtQueryObject(h, 0, &b, 56, 0); return b.access; }
static char self[400];
static HANDLE start(const char *what, DWORD flags, HANDLE *thread, DWORD *pid)
{
    char line[600]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi;
    snprintf(line, sizeof line, "\"%s\" %s", self, what); fflush(stdout); SetLastError(0);
    if (!CreateProcessA(0, line, 0, 0, FALSE, flags, 0, 0, &si, &pi)) return 0;
    if (thread) *thread = pi.hThread; else CloseHandle(pi.hThread);
    if (pid) *pid = pi.dwProcessId;
    return pi.hProcess;
}
static void counts(const char *name, HANDLE job)
{
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION a; struct { DWORD all, listed; ULONG_PTR ids[16]; } l; BOOL ok, ok2;
    memset(&a, 0xcc, sizeof a); memset(&l, 0xcc, sizeof l);
    ok = QueryInformationJobObject(job, JobObjectBasicAccountingInformation, &a, sizeof a, 0); ok2 = QueryInformationJobObject(job, JobObjectBasicProcessIdList, &l, sizeof l, 0);
    printf("JB/%s %d total=%lu active=%lu terminated=%lu list %d %lu %lu\n", name, ok, a.TotalProcesses, a.ActiveProcesses, a.TotalTerminatedProcesses, ok2, l.all, l.listed);
}
static DWORD code(HANDLE p) { DWORD c = 0xdead; if (WaitForSingleObject(p, 10000)) return 0x7171; GetExitCodeProcess(p, &c); return c; }
static BOOL limit(HANDLE job, DWORD flags, DWORD active) { JOBOBJECT_EXTENDED_LIMIT_INFORMATION e = { 0 }; e.BasicLimitInformation.LimitFlags = flags; e.BasicLimitInformation.ActiveProcessLimit = active; SetLastError(0); return SetInformationJobObject(job, JobObjectExtendedLimitInformation, &e, sizeof e); }
int main(int argc, char **argv)
{
    HANDLE job, h, t, p, q, port, none; DWORD pid, e; int i; BOOL in; NTSTATUS s; ULONG need; BYTE b[512];
    GetModuleFileNameA(0, self, sizeof self);
    if (argc > 1 && !strcmp(argv[1], "sleep")) { Sleep(30000); return 5; }
    if (argc > 1 && !strcmp(argv[1], "quit")) return 7;
    if (argc > 1 && !strcmp(argv[1], "nest")) { /* 再开一个，说开得成开不成 */ h = start("sleep", 0, 0, 0); return h ? 1 : 100 + (GetLastError() & 0xffff); }
    if (argc > 1 && !strcmp(argv[1], "break")) { h = start("quit", CREATE_BREAKAWAY_FROM_JOB, 0, 0); return h ? 1 : 100 + (GetLastError() & 0xffff); }
    if (argc > 1 && !strcmp(argv[1], "owner")) { /* 建作业、放一个进去，说它的号，再等着被结束 */
        job = CreateJobObjectA(0, 0); limit(job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, 0); h = start("sleep", 0, 0, &pid); AssignProcessToJobObject(job, h);
        { HANDLE m = OpenFileMappingA(FILE_MAP_WRITE, 0, "kn-job-m"); DWORD *v = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 4); *v = pid; } h = OpenEventA(EVENT_MODIFY_STATE, 0, "kn-job-e"); SetEvent(h); Sleep(30000); return 0; }
    job = CreateJobObjectA(0, 0); printf("JB/create access=%lX\n", access_of(job));
    counts("empty", job);
    /* 各类查出来多大、什么 */
    for (i = 0; i <= 14; i++) { need = 0x5555; memset(b, 0, sizeof b); s = NtQueryInformationJobObject(job, i, b, 0, &need); printf("JB/query_%d_size %08lX need=%lX\n", i, s, need); }
    { static const ULONG n[][2] = { { 1, 48 }, { 1, 47 }, { 1, 49 }, { 2, 64 }, { 2, 63 }, { 2, 80 }, { 3, 8 }, { 3, 7 }, { 3, 16 }, { 4, 4 }, { 4, 8 }, { 5, 72 }, { 6, 4 }, { 7, 16 }, { 8, 96 }, { 9, 144 }, { 9, 143 }, { 9, 200 }, { 11, 2 }, { 12, 40 }, { 15, 8 }, { 99, 8 } };
      for (i = 0; i < (int)(sizeof n / sizeof *n); i++) { need = 0x5555; memset(b, 0, sizeof b); s = NtQueryInformationJobObject(job, n[i][0], b, n[i][1], &need); printf("JB/query_%lu_%lu %08lX need=%lX\n", n[i][0], n[i][1], s, need); } }
    { JOBOBJECT_EXTENDED_LIMIT_INFORMATION x; memset(&x, 0xcc, sizeof x); QueryInformationJobObject(job, JobObjectExtendedLimitInformation, &x, sizeof x, 0);
      printf("JB/fresh_limits flags=%lX active=%lu affinity=%llu class=%lu scheduling=%lu pm=%llu jm=%llu min=%llu max=%llu\n", x.BasicLimitInformation.LimitFlags, x.BasicLimitInformation.ActiveProcessLimit, (unsigned long long)x.BasicLimitInformation.Affinity, x.BasicLimitInformation.PriorityClass, x.BasicLimitInformation.SchedulingClass, (unsigned long long)x.ProcessMemoryLimit, (unsigned long long)x.JobMemoryLimit, (unsigned long long)x.BasicLimitInformation.MinimumWorkingSetSize, (unsigned long long)x.BasicLimitInformation.MaximumWorkingSetSize); }
    /* 设：不认的标志、长度、哪一类 */
    { static const DWORD f[] = { 0x2000, 0x3fff, 0x4000, 0x7fff, 0x8000, 0x80000000, 0x800, 0x1000, 0x400, 0x8, 0x200, 0x100, 0x10, 0x20, 0x80, 0x1, 0x2, 0x4 };
      for (i = 0; i < 18; i++) { JOBOBJECT_EXTENDED_LIMIT_INFORMATION x = { 0 }, y = { 0 }; JOBOBJECT_BASIC_LIMIT_INFORMATION z = { 0 }; NTSTATUS s2;
        x.BasicLimitInformation.LimitFlags = z.LimitFlags = f[i]; x.BasicLimitInformation.ActiveProcessLimit = z.ActiveProcessLimit = 3; x.BasicLimitInformation.PriorityClass = z.PriorityClass = 0x20; x.BasicLimitInformation.SchedulingClass = z.SchedulingClass = 5;
        x.ProcessMemoryLimit = x.JobMemoryLimit = 1 << 28; x.BasicLimitInformation.Affinity = z.Affinity = 1; x.BasicLimitInformation.MinimumWorkingSetSize = z.MinimumWorkingSetSize = 1 << 20; x.BasicLimitInformation.MaximumWorkingSetSize = z.MaximumWorkingSetSize = 1 << 24;
        x.BasicLimitInformation.PerProcessUserTimeLimit.QuadPart = z.PerProcessUserTimeLimit.QuadPart = 100000000; x.BasicLimitInformation.PerJobUserTimeLimit.QuadPart = z.PerJobUserTimeLimit.QuadPart = 100000000;
        h = CreateJobObjectA(0, 0); s = NtSetInformationJobObject(h, 9, &x, sizeof x); NtQueryInformationJobObject(h, 9, &y, sizeof y, 0); CloseHandle(h);
        h = CreateJobObjectA(0, 0); s2 = NtSetInformationJobObject(h, 2, &z, sizeof z); CloseHandle(h); printf("JB/set_%lX extended=%08lX now=%lX basic=%08lX\n", f[i], s, y.BasicLimitInformation.LimitFlags, s2); } }
    { JOBOBJECT_EXTENDED_LIMIT_INFORMATION x = { 0 }; printf("JB/set_short %08lX\n", NtSetInformationJobObject(job, 9, &x, sizeof x - 1)); printf("JB/set_long %08lX\n", NtSetInformationJobObject(job, 9, &x, sizeof x + 1)); printf("JB/set_class_1 %08lX\n", NtSetInformationJobObject(job, 1, &x, 48)); printf("JB/set_class_99 %08lX\n", NtSetInformationJobObject(job, 99, &x, 48)); printf("JB/set_bad_buffer %08lX\n", NtSetInformationJobObject(job, 9, (void *)0x10, sizeof x)); }
    { DWORD ui = 0xff; s = NtSetInformationJobObject(job, 4, &ui, 4); ui = 0; NtQueryInformationJobObject(job, 4, &ui, 4, 0); printf("JB/ui_ff %08lX %lX\n", s, ui); ui = 0x100; s = NtSetInformationJobObject(job, 4, &ui, 4); printf("JB/ui_100 %08lX\n", s); ui = 0; NtSetInformationJobObject(job, 4, &ui, 4); }
    { DWORD end = 1; s = NtSetInformationJobObject(job, 6, &end, 4); printf("JB/end_1 %08lX\n", s); end = 2; s = NtSetInformationJobObject(job, 6, &end, 4); printf("JB/end_2 %08lX\n", s); }
    /* 放进去，完成端口 */
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 1); { JOBOBJECT_ASSOCIATE_COMPLETION_PORT a = { (void *)0x77, port }; in = SetInformationJobObject(job, JobObjectAssociateCompletionPortInformation, &a, sizeof a); printf("JB/port %d\n", in); in = SetInformationJobObject(job, JobObjectAssociateCompletionPortInformation, &a, sizeof a); printf("JB/port_again %d %lu\n", in, in ? 0 : GetLastError()); }
    p = start("quit", CREATE_SUSPENDED, &t, &pid);
    in = 9; IsProcessInJob(p, job, &in); printf("JB/before_assign %d %08lX\n", in, NtIsProcessInJob(p, job));
    SetLastError(0); in = AssignProcessToJobObject(job, p); printf("JB/assign %d %lu\n", in, GetLastError()); in = 9; IsProcessInJob(p, job, &in); printf("JB/after_assign %d %08lX any=%08lX self=%08lX\n", in, NtIsProcessInJob(p, job), NtIsProcessInJob(p, 0), NtIsProcessInJob(GetCurrentProcess(), job));
    printf("JB/assign_again %08lX\n", NtAssignProcessToJobObject(job, p)); counts("one", job);
    s = NtQueryInformationJobObject(job, 3, b, 16, &need); printf("JB/list_room_1 %08lX need=%lX is_it=%d\n", s, need, *(ULONG_PTR *)(b + 8) == pid); s = NtQueryInformationJobObject(job, 3, b, 8, &need); printf("JB/list_room_0 %08lX need=%lX %lu %lu\n", s, need, ((DWORD *)b)[0], ((DWORD *)b)[1]);
    printf("JB/job_wait_running %lX\n", WaitForSingleObject(job, 0)); ResumeThread(t); printf("JB/quit_code %lu\n", code(p)); Sleep(300); counts("after_quit", job); printf("JB/job_wait_empty %lX\n", WaitForSingleObject(job, 0));
    for (i = 0; i < 6; i++) { DWORD n = 0; ULONG_PTR key = 0; OVERLAPPED *o = 0; if (!GetQueuedCompletionStatus(port, &n, &key, &o, 200)) { printf("JB/message_%d none\n", i); break; } printf("JB/message_%d %lu key=%llX pid=%d\n", i, n, (unsigned long long)key, (DWORD)(ULONG_PTR)o == pid); }
    printf("JB/assign_exited %08lX\n", NtAssignProcessToJobObject(job, p)); CloseHandle(p); counts("after_exited", job);
    /* 它的子进程也在里面；一起结束 */
    p = start("nest", CREATE_SUSPENDED, &t, 0); AssignProcessToJobObject(job, p); ResumeThread(t); printf("JB/nest_code %lu\n", code(p)); counts("nest", job); printf("JB/terminate %08lX\n", NtTerminateJobObject(job, 33)); Sleep(500); counts("terminated", job); CloseHandle(p);
    p = start("sleep", 0, 0, 0); AssignProcessToJobObject(job, p); TerminateJobObject(job, 34); printf("JB/terminate_code %lu\n", code(p)); CloseHandle(p);
    /* 个数的上限 */
    h = CreateJobObjectA(0, 0); in = limit(h, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, 1); p = start("sleep", 0, 0, 0); q = start("sleep", 0, 0, 0); printf("JB/limit_first %08lX\n", NtAssignProcessToJobObject(h, p)); printf("JB/limit_second %08lX\n", NtAssignProcessToJobObject(h, q)); printf("JB/limit_second_alive %lX\n", WaitForSingleObject(q, 300)); counts("limit", h); TerminateProcess(p, 1); TerminateProcess(q, 1); WaitForSingleObject(p, 5000); CloseHandle(p); CloseHandle(q); Sleep(200);
    p = start("nest", CREATE_SUSPENDED, &t, 0); AssignProcessToJobObject(h, p); ResumeThread(t); printf("JB/limit_nest %lu\n", code(p)); CloseHandle(p); CloseHandle(h);
    /* 出得去出不去 */
    h = CreateJobObjectA(0, 0); p = start("break", CREATE_SUSPENDED, &t, 0); AssignProcessToJobObject(h, p); ResumeThread(t); printf("JB/break_no %lu\n", code(p)); CloseHandle(p); counts("break_no", h); CloseHandle(h);
    h = CreateJobObjectA(0, 0); limit(h, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, 0); p = start("nest", CREATE_SUSPENDED, &t, 0); AssignProcessToJobObject(h, p); ResumeThread(t); printf("JB/break_silent %lu\n", code(p)); CloseHandle(p); counts("break_silent", h); CloseHandle(h);
    /* 最后一个句柄关了：不说就没事，说了就一起结束 */
    h = CreateJobObjectA(0, 0); p = start("sleep", 0, 0, 0); AssignProcessToJobObject(h, p); CloseHandle(h); printf("JB/close_plain %lX\n", WaitForSingleObject(p, 500)); TerminateProcess(p, 1); CloseHandle(p);
    h = CreateJobObjectA(0, 0); limit(h, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, 0); p = start("sleep", 0, 0, 0); AssignProcessToJobObject(h, p); DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &q, 0, 0, 2); CloseHandle(h); printf("JB/close_first %lX\n", WaitForSingleObject(p, 500)); CloseHandle(q); printf("JB/close_last %lu\n", code(p)); CloseHandle(p);
    /* 建作业的进程被强行结束 */
    { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, "kn-job-m"), ev = CreateEventA(0, 0, 0, "kn-job-e"); DWORD *v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 4); p = start("owner", 0, 0, 0); WaitForSingleObject(ev, 10000); q = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_INFORMATION, 0, *v); printf("JB/owner_child_alive %lX\n", WaitForSingleObject(q, 0)); TerminateProcess(p, 9); printf("JB/owner_killed %lu\n", code(q)); CloseHandle(p); CloseHandle(q); }
    /* 开的时候就放进去（PROC_THREAD_ATTRIBUTE_JOB_LIST） */
    { SIZE_T n = 0; STARTUPINFOEXA si = { { sizeof si } }; PROCESS_INFORMATION pi; char line[600]; InitializeProcThreadAttributeList(0, 1, 0, &n); si.lpAttributeList = malloc(n); InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &n); h = CreateJobObjectA(0, 0); SetLastError(0);
      in = UpdateProcThreadAttribute(si.lpAttributeList, 0, 0x0002000D, &h, sizeof h, 0, 0); printf("JB/list_attribute %d %lu\n", in, GetLastError()); snprintf(line, sizeof line, "\"%s\" quit", self); fflush(stdout);
      in = CreateProcessA(0, line, 0, 0, FALSE, CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT, 0, 0, &si.StartupInfo, &pi); printf("JB/list_create %d\n", in); if (in) { printf("JB/list_in %08lX\n", NtIsProcessInJob(pi.hProcess, h)); ResumeThread(pi.hThread); printf("JB/list_code %lu\n", code(pi.hProcess)); } CloseHandle(h); }
    /* 权限、种类、名字 */
    DuplicateHandle(GetCurrentProcess(), job, GetCurrentProcess(), &none, 0, 0, 0); p = start("sleep", 0, 0, 0); printf("JB/no_right_assign %08lX\n", NtAssignProcessToJobObject(none, p)); printf("JB/no_right_query %08lX\n", NtQueryInformationJobObject(none, 1, b, 48, 0)); printf("JB/no_right_set %08lX\n", NtSetInformationJobObject(none, 9, b, 144)); printf("JB/no_right_terminate %08lX\n", NtTerminateJobObject(none, 1)); printf("JB/no_right_in %08lX\n", NtIsProcessInJob(p, none)); printf("JB/wrong_type %08lX\n", NtAssignProcessToJobObject(port, p)); printf("JB/wrong_process %08lX\n", NtAssignProcessToJobObject(job, port)); printf("JB/bad_job %08lX\n", NtAssignProcessToJobObject((HANDLE)(ULONG_PTR)0x7ff0, p)); TerminateProcess(p, 1); CloseHandle(p);
    h = CreateJobObjectA(0, "kn-job"); SetLastError(0); q = CreateJobObjectA(0, "kn-job"); e = GetLastError(); printf("JB/named_again %d %lu\n", q != 0, e); SetLastError(0); q = OpenJobObjectA(JOB_OBJECT_QUERY, 0, "kn-job"); printf("JB/named_open %d %lu access=%lX\n", q != 0, GetLastError(), access_of(q)); SetLastError(0); q = OpenJobObjectA(JOB_OBJECT_QUERY, 0, "kn-job-none"); printf("JB/named_missing %d %lu\n", q != 0, GetLastError()); CloseHandle(h);
    printf("JB/self_assign %08lX\n", NtAssignProcessToJobObject(job, GetCurrentProcess())); printf("JB/self_in %08lX\n", NtIsProcessInJob(GetCurrentProcess(), job)); counts("self", job);
    return 0;
}
