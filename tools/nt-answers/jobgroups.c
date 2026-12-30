// SPDX-License-Identifier: MIT
// 在作业里的进程照 JDK 21 起的样子问处理器组：先给零长度问要多长，再问。底座答「没有这个功能」，JVM 每数一次处理器打一行警告。
// 依据：微软「QueryInformationJobObject」JobObjectGroupInformationEx（14）答一串 GROUP_AFFINITY；次序照 OpenJDK（GPL）os_windows.cpp
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
int main(void) {
    HANDLE job = CreateJobObjectW(0, 0);
    for (int k = 0; k < 3; k++) { // 0 自己建的空作业；1 进了作业以后拿空句柄；2 拿自己的句柄
        if (k == 1) printf("进作业\t%d\n", AssignProcessToJobObject(job, GetCurrentProcess()));
        HANDLE h = k == 1 ? 0 : job;
        DWORD got = 0; SetLastError(0);
        BOOL ok = QueryInformationJobObject(h, 14, 0, 0, &got);
        printf("%d/零长度\t%d %lu %lu\n", k, ok, ok ? 0 : GetLastError(), got);
        GROUP_AFFINITY g[8] = {0}; got = 0; SetLastError(0);
        ok = QueryInformationJobObject(h, 14, g, sizeof g, &got);
        printf("%d/问\t%d %lu 几组 %lu 有没有核 %d\n", k, ok, ok ? 0 : GetLastError(), got / (DWORD)sizeof *g, g[0].Mask != 0);
    }
}
