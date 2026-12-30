// SPDX-License-Identifier: MIT
// 微软 GetProcessWorkingSetSizeEx 和 q_infoset.h 的 quota。只读当前进程，不设限。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

int main(void)
{
    SIZE_T low = 0, high = 0;
    DWORD flags = 0;
    QUOTA_LIMITS limits;
    HANDLE process = GetCurrentProcess();
    BOOL ok;

    if (NtQueryInformationProcess(process, (PROCESSINFOCLASS)1, &limits, sizeof(limits), NULL)) return 1;
    ok = GetProcessWorkingSetSizeEx(process, &low, &high, &flags);
    printf("quota/read %d %d %lx\n", ok && low == limits.MinimumWorkingSetSize,
           ok && high == limits.MaximumWorkingSetSize, flags);
    printf("quota/legacy %d\n", GetProcessWorkingSetSize(process, &low, &high)
           && low == limits.MinimumWorkingSetSize && high == limits.MaximumWorkingSetSize);
    printf("quota/handle %d\n", !GetProcessWorkingSetSizeEx(NULL, &low, &high, &flags));
    return 0;
}
