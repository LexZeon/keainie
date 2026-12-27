// SPDX-License-Identifier: MIT
// 文档「QueryInformationJobObject」「JOBOBJECT_CPU_RATE_CONTROL_INFORMATION」：空句柄问自己，和新建的作业比较。
// x86_64-w64-mingw32-gcc -O1 -static jobcpu.c -o jobcpu.exe
#include <windows.h>
#include <stdio.h>

static void ask(const char *name, HANDLE job, DWORD size) {
    DWORD info[3] = {0xaaaa, 0xbbbb, 0xcccc}, used = 0xdddd;
    BOOL ok = QueryInformationJobObject(job, JobObjectCpuRateControlInformation, info, size, &used);
    DWORD err = ok ? 0 : GetLastError();
    printf("答 JobCPU/%s\t%d %lu %lx %lx %lx\n", name, !!ok, err, used, info[0], info[1]);
}
int main(void) {
    BOOL in = FALSE;
    IsProcessInJob(GetCurrentProcess(), NULL, &in);
    printf("答 JobCPU/原来就在\t%d\n", !!in);
    ask("自己", NULL, 8);
    HANDLE job = CreateJobObjectW(NULL, NULL);
    if (job) {
        ask("短", job, 7);
        ask("刚好", job, 8);
        ask("长", job, 9);
        if (AssignProcessToJobObject(job, GetCurrentProcess())) ask("加入后", NULL, 8);
        CloseHandle(job);
    }
    puts("END");
}
