/* SPDX-License-Identifier: MIT
 * 查、设已经结束了的进程（句柄还开着），和还活着的别的进程：每一类答什么、多长。
 * 每行一个答案：PG/<题>\t<答案>。
 * 库：-lntdll -lpsapi */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <psapi.h>
#include <stdio.h>

static void classes(const char *name, HANDLE h)
{
    /* 每类真长多少：答得出来的才写 */
    static const struct { int class, size; } all[] = {
        {0, 48}, {1, 48}, {2, 48}, {3, 88}, {4, 32}, {7, 8}, {12, 4}, {18, 2}, {20, 4}, {21, 8}, {22, 4}, {24, 4},
        {26, 8}, {28, 4}, {29, 4}, {30, 8}, {31, 4}, {33, 4}, {34, 4}, {36, 4}, {37, 64}, {38, 16}, {39, 4},
        {43, 600}, {27, 600}, {50, 24}, {52, 8}, {60, 600}, {61, 1}, {64, 40}, {75, 4}, {77, 12},
    };
    for (int i = 0; i < (int)(sizeof all / sizeof *all); i++) {
        union { BYTE b[1024]; DWORD d[8]; ULONG64 q[8]; } u;
        ULONG need = 0x5555, wrote = 0;
        NTSTATUS s;
        memset(&u, 0xCC, sizeof u);
        s = NtQueryInformationProcess(h, all[i].class, &u, all[i].size, &need);
        for (int k = 0; k < all[i].size; k++) if (u.b[k] != 0xCC) wrote = k + 1;
        printf("PG/%s_%d\t%08lx need=%lx wrote=%d", name, all[i].class, (DWORD)s, need, wrote != 0);
        switch (all[i].class) {
        case 0: printf(" exit=%lx priority=%lld peb=%d", u.d[0], (long long)u.q[3], u.q[1] != 0); break;
        case 3: printf(" now=%d peak=%d", u.q[6] != 0, u.q[5] != 0); break;
        case 4: printf(" exit=%d", u.q[1] != 0); break;
        case 18: printf(" %02x %02x", u.b[0], u.b[1]); break;
        case 20: printf(" some=%d", u.d[0] != 0); break;
        case 38: printf(" some=%d current=%d", u.q[0] != 0, u.q[1] == u.q[0]); break;
        case 12: case 22: case 24: case 29: case 31: case 33: case 39: printf(" %lx", u.d[0]); break;
        }
        printf("\n");
    }
}
static void win32(const char *name, HANDLE h)
{
    PROCESS_MEMORY_COUNTERS_EX m = {sizeof m};
    ULONG64 c = 0x55;
    DWORD n = 0x55, code = 0x55, session = 0x55;
    FILETIME a, b, k, u;
    IO_COUNTERS io;
    WCHAR path[300] = L"";
    BOOL ok, wow = 9;
    SetLastError(0); ok = QueryProcessCycleTime(h, &c); printf("PG/%s_cycles\t%d %lu some=%d\n", name, ok, GetLastError(), c != 0 && c != 0x55);
    SetLastError(0); ok = GetProcessMemoryInfo(h, (void *)&m, sizeof m); printf("PG/%s_memory\t%d %lu now=%d private=%d peak=%d faults=%d\n", name, ok, GetLastError(), m.WorkingSetSize != 0, m.PrivateUsage != 0, m.PeakWorkingSetSize != 0, m.PageFaultCount != 0);
    SetLastError(0); ok = GetProcessHandleCount(h, &n); printf("PG/%s_handles\t%d %lu some=%d\n", name, ok, GetLastError(), n != 0 && n != 0x55);
    SetLastError(0); ok = GetProcessIoCounters(h, &io); printf("PG/%s_io\t%d %lu\n", name, ok, GetLastError());
    SetLastError(0); ok = GetProcessTimes(h, &a, &b, &k, &u); printf("PG/%s_times\t%d %lu\n", name, ok, GetLastError());
    SetLastError(0); ok = GetExitCodeProcess(h, &code); printf("PG/%s_exit\t%d %lu %lx\n", name, ok, GetLastError(), code);
    SetLastError(0); ok = GetPriorityClass(h); printf("PG/%s_priority\t%x %lu\n", name, ok, GetLastError());
    SetLastError(0); ok = SetPriorityClass(h, BELOW_NORMAL_PRIORITY_CLASS); printf("PG/%s_set_priority\t%d %lu now=%lx\n", name, ok, GetLastError(), GetPriorityClass(h));
    SetLastError(0); ok = SetPriorityClass(h, IDLE_PRIORITY_CLASS); printf("PG/%s_set_idle\t%d %lu now=%lx\n", name, ok, GetLastError(), GetPriorityClass(h));
    SetLastError(0); ok = SetPriorityClass(h, NORMAL_PRIORITY_CLASS); printf("PG/%s_set_normal\t%d %lu now=%lx\n", name, ok, GetLastError(), GetPriorityClass(h));
    n = 300; SetLastError(0); ok = QueryFullProcessImageNameW(h, 0, path, &n); printf("PG/%s_path\t%d %lu some=%d\n", name, ok, GetLastError(), path[0] != 0);
    SetLastError(0); ok = IsWow64Process(h, &wow); printf("PG/%s_wow64\t%d %lu %d\n", name, ok, GetLastError(), wow);
    SetLastError(0); n = GetProcessId(h); printf("PG/%s_id\t%d %lu\n", name, n != 0, GetLastError());
    SetLastError(0); ok = ProcessIdToSessionId(GetProcessId(h), &session); printf("PG/%s_session\t%d %lu\n", name, ok, GetLastError());
    { PROCESS_POWER_THROTTLING_STATE t = {1, 1, 1};
      SetLastError(0); ok = SetProcessInformation(h, ProcessPowerThrottling, &t, sizeof t); printf("PG/%s_throttle\t%d %lu\n", name, ok, GetLastError()); }
    { MEMORY_PRIORITY_INFORMATION t = {3};
      SetLastError(0); ok = SetProcessInformation(h, ProcessMemoryPriority, &t, sizeof t); printf("PG/%s_memory_priority\t%d %lu\n", name, ok, GetLastError()); }
    { BYTE b[16]; SIZE_T got = 0x55;
      SetLastError(0); ok = ReadProcessMemory(h, GetModuleHandleW(L"ntdll"), b, 16, &got); printf("PG/%s_read\t%d %lu %d\n", name, ok, GetLastError(), (int)got); }
    { MEMORY_BASIC_INFORMATION b;
      SetLastError(0); printf("PG/%s_virtual\t%d", name, (int)VirtualQueryEx(h, GetModuleHandleW(L"ntdll"), &b, sizeof b)); printf(" %lu\n", GetLastError()); }
    { HANDLE d = 0;
      SetLastError(0); ok = DuplicateHandle(h, (HANDLE)4, GetCurrentProcess(), &d, 0, FALSE, DUPLICATE_SAME_ACCESS); printf("PG/%s_duplicate\t%d %lu\n", name, ok, GetLastError()); }
    SetLastError(0); ok = TerminateProcess(h, 5); printf("PG/%s_end\t%d %lu\n", name, ok, GetLastError());
}
int main(int argc, char **argv)
{
    WCHAR self[MAX_PATH], line[MAX_PATH + 20];
    PROCESS_INFORMATION p;
    STARTUPINFOW s = {sizeof s};
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "quit")) { volatile double x = 1; for (int i = 0; i < 20000000; i++) x += i; return 77; }
    if (argc > 1 && !strcmp(argv[1], "stay")) { volatile double x = 1; for (int i = 0; i < 20000000; i++) x += i; SetEvent(OpenEventW(EVENT_MODIFY_STATE, FALSE, L"keainie-pg")); Sleep(20000); return 78; }
    GetModuleFileNameW(NULL, self, MAX_PATH);
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, L"keainie-pg");
    swprintf(line, MAX_PATH + 20, L"\"%ls\" stay", self);
    CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &p);
    WaitForSingleObject(ready, 10000);
    classes("live", p.hProcess);
    win32("live", p.hProcess);
    WaitForSingleObject(p.hProcess, 5000);
    swprintf(line, MAX_PATH + 20, L"\"%ls\" quit", self);
    CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &p);
    WaitForSingleObject(p.hProcess, 10000);
    Sleep(200);
    classes("gone", p.hProcess);
    win32("gone", p.hProcess);
    { /* 只有一点点权限的 */
        HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
        ULONG64 c; BOOL ok;
        SetLastError(0); ok = QueryProcessCycleTime(h, &c); printf("PG/limited_cycles\t%d %lu\n", ok, GetLastError());
        h = OpenProcess(SYNCHRONIZE, FALSE, GetCurrentProcessId());
        SetLastError(0); ok = QueryProcessCycleTime(h, &c); printf("PG/none_cycles\t%d %lu\n", ok, GetLastError());
    }
    return 0;
}
