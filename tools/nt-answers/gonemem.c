// SPDX-License-Identifier: MIT
// 库：-lpsapi。程序结束以后，开它的那个（编译工具、测速、任务管理器一类）拿着句柄查它用过多少：内存、读写、时间、句柄数。
// 依据（文档名）：「GetProcessMemoryInfo」「PROCESS_MEMORY_COUNTERS_EX」「GetProcessIoCounters」「GetProcessTimes」「GetProcessHandleCount」。
// 每台机器不一样的数只印在哪个档里：0、一兆以下、六十四兆以下、六十四兆以上；读写数的是子进程自己做的那几次，减掉开头结尾系统做的，只印够不够。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <psapi.h>
#include <stdio.h>
#include <string.h>

static const char *big(SIZE_T n)
{
    return n == 0 ? "0" : n < 1 << 20 ? "K" : n < 64 << 20 ? "M" : "64M";
}

static void show(const char *when, HANDLE h)
{
    PROCESS_MEMORY_COUNTERS_EX m;
    IO_COUNTERS io = {0};
    FILETIME made, ended, kernel, user;
    DWORD handles = 0x55;
    memset(&m, 0xcc, sizeof m);
    SetLastError(0);
    BOOL ok = GetProcessMemoryInfo(h, (void *)&m, sizeof m);
    printf("Gone/%s_memory %d %lu", when, ok, GetLastError());
    if (ok)
        printf(" cb=%d peak=%s now=%s page=%s peakpage=%s private=%s same=%d faults=%d", m.cb == sizeof m ? 2 : m.cb == sizeof(PROCESS_MEMORY_COUNTERS) ? 1 : 0, big(m.PeakWorkingSetSize), big(m.WorkingSetSize),
               big(m.PagefileUsage), big(m.PeakPagefileUsage), big(m.PrivateUsage), m.PrivateUsage == m.PagefileUsage, m.PageFaultCount > 1000);
    puts("");
    SetLastError(0);
    ok = GetProcessIoCounters(h, &io);
    printf("Gone/%s_io %d %lu wrote=%d,%d read=%d,%d\n", when, ok, GetLastError(), io.WriteOperationCount >= 10, io.WriteTransferCount >= 10000 && io.WriteTransferCount < 20000,
           io.ReadOperationCount >= 5, io.ReadTransferCount >= 5000);
    SetLastError(0);
    ok = GetProcessTimes(h, &made, &ended, &kernel, &user);
    printf("Gone/%s_times %d %lu ended=%d used=%d\n", when, ok, GetLastError(), ended.dwHighDateTime != 0, (user.dwLowDateTime | kernel.dwLowDateTime) != 0);
    SetLastError(0);
    ok = GetProcessHandleCount(h, &handles);
    printf("Gone/%s_handles %d %lu %s\n", when, ok, GetLastError(), handles == 0 ? "0" : handles == 0x55 ? "kept" : "some");
}

int main(int argc, char **argv)
{
    if (argc > 1)
    {
        // 碰过八十兆，写十次、读五次，每次一千字节
        static char bytes[1000];
        DWORD n;
        char *p = VirtualAlloc(NULL, 80 << 20, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        for (int i = 0; i < 80 << 20; i += 4096) p[i] = 1;
        HANDLE f = CreateFileA("gonemem.tmp", GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
        for (int i = 0; i < 10; ++i) WriteFile(f, bytes, sizeof bytes, &n, NULL);
        SetFilePointer(f, 0, NULL, FILE_BEGIN);
        for (int i = 0; i < 5; ++i) ReadFile(f, bytes, sizeof bytes, &n, NULL);
        CloseHandle(f);
        if (argv[1][0] == 'f') VirtualFree(p, 0, MEM_RELEASE);
        SetEvent(OpenEventA(EVENT_MODIFY_STATE, FALSE, "keainie-gonemem"));
        if (argv[1][0] == 'k') Sleep(30000);
        else WaitForSingleObject(OpenEventA(SYNCHRONIZE, FALSE, "keainie-gonemem-go"), 10000);
        return 3;
    }
    // 只问短的，和没给够大的
    PROCESS_MEMORY_COUNTERS_EX m;
    static const DWORD sizes[] = {0, sizeof(PROCESS_MEMORY_COUNTERS) - 1, sizeof(PROCESS_MEMORY_COUNTERS), sizeof(PROCESS_MEMORY_COUNTERS) + 4, sizeof m - 1, sizeof m, sizeof m + 16};
    for (int i = 0; i < 7; ++i)
    {
        union { PROCESS_MEMORY_COUNTERS_EX m; BYTE b[256]; } u;
        int wrote = 0;
        memset(&u, 0xcc, sizeof u);
        SetLastError(0);
        BOOL ok = GetProcessMemoryInfo(GetCurrentProcess(), (void *)&u, sizes[i]);
        DWORD e = GetLastError();
        for (int k = 0; k < 256; ++k) if (u.b[k] != 0xcc) wrote = k + 1;
        int which = wrote == 0 ? 0 : wrote <= sizeof(PROCESS_MEMORY_COUNTERS) ? 1 : wrote <= sizeof(PROCESS_MEMORY_COUNTERS_EX) ? 2 : 3;
        printf("Gone/size_%d %d %lu wrote=%d cb=%d\n", i, ok, e, which, u.m.cb == sizeof u.m ? 2 : u.m.cb == sizeof(PROCESS_MEMORY_COUNTERS) ? 1 : 0);
    }
    HANDLE ready = CreateEventA(NULL, FALSE, FALSE, "keainie-gonemem"), go = CreateEventA(NULL, FALSE, FALSE, "keainie-gonemem-go");
    static const char *const ways[] = {"held", "freed", "killed"};
    for (int i = 0; i < 3; ++i)
    {
        char self[MAX_PATH], line[MAX_PATH + 20], when[40];
        STARTUPINFOA s = {sizeof s};
        PROCESS_INFORMATION p;
        GetModuleFileNameA(NULL, self, MAX_PATH);
        snprintf(line, sizeof line, "\"%s\" %s", self, ways[i]);
        if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &p)) return 1;
        WaitForSingleObject(ready, 20000);
        snprintf(when, sizeof when, "%s_live", ways[i]);
        show(when, p.hProcess);
        if (i == 2) TerminateProcess(p.hProcess, 9);
        else SetEvent(go);
        WaitForSingleObject(p.hProcess, 20000);
        Sleep(200);
        snprintf(when, sizeof when, "%s_gone", ways[i]);
        show(when, p.hProcess);
        CloseHandle(p.hThread);
        CloseHandle(p.hProcess);
    }
    return 0;
}
