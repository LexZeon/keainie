/* SPDX-License-Identifier: MIT
 * 库：-lntdll
 * 查别的进程（文档「GetProcessTimes」「IsWow64Process」「GetExitCodeProcess」「GetPriorityClass」「GetProcessId」「GetProcessHandleCount」）。
 * 自己开一个子进程（参数 child）睡一会儿、烧一点 CPU。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
static ULONG64 v(FILETIME f) { return (ULONG64)f.dwHighDateTime << 32 | f.dwLowDateTime; }
int main(int argc, char **argv)
{
    char self[MAX_PATH], line[MAX_PATH + 16]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; FILETIME before, after, c, e, k, u; BOOL ok, wow = 7; HANDLE q; DWORD n = 0; ULONG got = 0; NTSTATUS s; ULONG64 raw[8];
    if (argc > 1 && !strcmp(argv[1], "child")) { ULONG64 t = GetTickCount64(); volatile ULONG64 x = 0; while (GetTickCount64() - t < 300) x++; Sleep(400); return 9; }
    GetModuleFileNameA(0, self, sizeof self); snprintf(line, sizeof line, "\"%s\" child", self);
    GetSystemTimeAsFileTime(&before); CreateProcessA(0, line, 0, 0, FALSE, 0, 0, 0, &si, &pi); GetSystemTimeAsFileTime(&after);
    ok = GetProcessTimes(pi.hProcess, &c, &e, &k, &u);
    printf("PT/running %d created_between=%d exit=%llu\n", ok, v(c) + 200000 >= v(before) && v(c) <= v(after) + 200000, v(e));
    Sleep(500); ok = GetProcessTimes(pi.hProcess, &c, &e, &k, &u); printf("PT/cpu %d used=%d not_too_much=%d\n", ok, v(k) + v(u) > 1000000, v(k) + v(u) < 10000000);
    ok = IsWow64Process(pi.hProcess, &wow); printf("PT/wow64 %d %d\n", ok, wow);
    printf("PT/priority %lx\n", GetPriorityClass(pi.hProcess));
    { DWORD_PTR a = 0, b = 0, a2 = 0, b2 = 0; ok = GetProcessAffinityMask(pi.hProcess, &a, &b); GetProcessAffinityMask(GetCurrentProcess(), &a2, &b2); printf("PT/affinity %d same=%d\n", ok, a == a2 && b == b2); }
    ok = GetProcessHandleCount(pi.hProcess, &n); printf("PT/handles %d some=%d\n", ok, n > 0);
    q = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pi.dwProcessId); ok = GetProcessTimes(q, &c, &e, &k, &u); printf("PT/limited %d\n", ok); CloseHandle(q);
    q = OpenProcess(SYNCHRONIZE, 0, pi.dwProcessId); SetLastError(0); ok = GetProcessTimes(q, &c, &e, &k, &u); printf("PT/no_right %d %lu\n", ok, GetLastError()); CloseHandle(q);
    s = NtQueryInformationProcess(pi.hProcess, 4, raw, 24, &got); printf("PT/times_short %08lX %lu\n", s, got);
    WaitForSingleObject(pi.hProcess, 5000); GetSystemTimeAsFileTime(&after); ok = GetProcessTimes(pi.hProcess, &c, &e, &k, &u);
    printf("PT/after %d created_kept=%d exit_near=%d used=%d\n", ok, v(c) + 200000 >= v(before) && v(c) < v(e), v(e) <= v(after) + 200000 && v(e) + 5000000 > v(after), v(k) + v(u) > 1000000);
    ok = IsWow64Process(pi.hProcess, &wow); printf("PT/after_wow64 %d %d\n", ok, wow);
    printf("PT/after_priority %lx\n", GetPriorityClass(pi.hProcess));
    ok = GetProcessHandleCount(pi.hProcess, &n); printf("PT/after_handles %d %lu\n", ok, n);
    return 0;
}
