// SPDX-License-Identifier: MIT
// 文档「JOBOBJECT_CPU_RATE_CONTROL_INFORMATION」「Nested Jobs」「JOBOBJECT_ASSOCIATE_COMPLETION_PORT」。
// 先试限速，再让自己依次进两层，最后接端口。每回都查，看看失败时旧值还在不在。
#include <windows.h>
#include <stdio.h>

static void rate(HANDLE job, DWORD flags, DWORD value) {
    DWORD pair[2] = {flags, value}, got[2] = {0};
    BOOL set = SetInformationJobObject(job, JobObjectCpuRateControlInformation, pair, sizeof pair);
    DWORD error = set ? 0 : GetLastError();
    BOOL read = QueryInformationJobObject(job, JobObjectCpuRateControlInformation, got, sizeof got, NULL);
    printf("Limits/rate_%lx_%lx\t%lu %d %lx %lu\n", flags, value, error, !!read, got[0], got[1]);
}

int main(void) {
    HANDLE outer = CreateJobObjectW(NULL, NULL), inner = CreateJobObjectW(NULL, NULL);
    HANDLE port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    // 文档「QueryInformationJobObject」和「JOBOBJECT_EXTENDED_LIMIT_INFORMATION」。
    // 没进作业时的错误码另记。内存、UI 只问空作业，不限制本题进程。
    BOOL inside = FALSE;
    IsProcessInJob(GetCurrentProcess(), NULL, &inside);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION info = {0};
    BOOL got = QueryInformationJobObject(NULL, JobObjectExtendedLimitInformation, &info, sizeof info, NULL);
    printf("Limits/before\t%d %lu\n", !!inside, got ? 0UL : GetLastError());
    HANDLE empty = CreateJobObjectW(NULL, NULL);
    ZeroMemory(&info, sizeof info);
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_JOB_MEMORY;
    info.ProcessMemoryLimit = 64 << 20;
    info.JobMemoryLimit = 128 << 20;
    BOOL set = SetInformationJobObject(empty, JobObjectExtendedLimitInformation, &info, sizeof info);
    ZeroMemory(&info, sizeof info);
    got = QueryInformationJobObject(empty, JobObjectExtendedLimitInformation, &info, sizeof info, NULL);
    printf("Limits/memory\t%d %d %lx %lu %lu\n", !!set, !!got, info.BasicLimitInformation.LimitFlags,
           (DWORD)info.ProcessMemoryLimit, (DWORD)info.JobMemoryLimit);
    DWORD ui = JOB_OBJECT_UILIMIT_HANDLES;
    set = SetInformationJobObject(empty, JobObjectBasicUIRestrictions, &ui, sizeof ui);
    ui = 0;
    got = QueryInformationJobObject(empty, JobObjectBasicUIRestrictions, &ui, sizeof ui, NULL);
    printf("Limits/ui\t%d %d %lx\n", !!set, !!got, ui);
    CloseHandle(empty);
    rate(outer, 5, 7500);
    rate(outer, 5, 0);
    rate(outer, 5, 10001);
    rate(outer, 3, 9);
    rate(outer, 3, 10);
    rate(outer, 3, 11);
    rate(outer, 7, 3);
    rate(outer, 17, MAKELONG(1000, 9000));
    rate(outer, 17, MAKELONG(9000, 1000));
    rate(outer, 0, 0);
    rate(inner, 5, 5000);
    HANDLE jobs[] = {outer, inner};
    for (int i = 0; i < 2; ++i) {
        BOOL ok = AssignProcessToJobObject(jobs[i], GetCurrentProcess());
        DWORD err = ok ? 0 : GetLastError(), got[2] = {0};
        BOOL read = QueryInformationJobObject(NULL, JobObjectCpuRateControlInformation, got, sizeof got, NULL);
        printf("Limits/level%d\t%lu %d %lx %lu\n", i, err, !!read, got[0], got[1]);
        JOBOBJECT_ASSOCIATE_COMPLETION_PORT link = {(PVOID)(ULONG_PTR)(i + 1), port};
        ok = SetInformationJobObject(jobs[i], JobObjectAssociateCompletionPortInformation, &link, sizeof link);
        printf("Limits/link%d\t%lu\n", i, ok ? 0UL : GetLastError());
    }
    // 文档「JOBOBJECT_BASIC_LIMIT_INFORMATION」：未处理异常的限制在 GetErrorMode 里看不看得到。
    DWORD before = GetErrorMode();
    ZeroMemory(&info, sizeof info);
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    set = SetInformationJobObject(inner, JobObjectExtendedLimitInformation, &info, sizeof info);
    printf("Limits/die\t%d %d %d\n", !!set, !!(before & SEM_NOGPFAULTERRORBOX), !!(GetErrorMode() & SEM_NOGPFAULTERRORBOX));
    for (int i = 0; i < 6; ++i) {
        DWORD bytes;
        ULONG_PTR key;
        LPOVERLAPPED who;
        if (!GetQueuedCompletionStatus(port, &bytes, &key, &who, 100)) break;
        printf("Limits/msg%d\t%lu %lu %d\n", i, (DWORD)key, bytes, (ULONG_PTR)who == GetCurrentProcessId());
    }
    CloseHandle(port);
    CloseHandle(inner);
    CloseHandle(outer);
    puts("END");
    return 0;
}
