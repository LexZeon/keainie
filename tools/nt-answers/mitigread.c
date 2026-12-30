// SPDX-License-Identifier: MIT
// 文档「SetProcessMitigationPolicy」「GetProcessMitigationPolicy」：设、重设、减弱，再读。只改本进程。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static void ask(PROCESS_MITIGATION_POLICY policy, int step, DWORD flags) {
    BOOL ok = SetProcessMitigationPolicy(policy, &flags, sizeof flags);
    DWORD err = ok ? 0 : GetLastError(), got = 0;
    BOOL read = GetProcessMitigationPolicy(GetCurrentProcess(), policy, &got, sizeof got);
    printf("MitigRead/%u_%d\t%lu %d %lx\n", (unsigned)policy, step, err, !!read, got);
}
int main(void) {
    PROCESS_MITIGATION_POLICY policies[] = {ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy};
    for (int i = 0; i < 2; ++i) {
        ask(policies[i], 1, 1);
        ask(policies[i], 2, 1);
        ask(policies[i], 3, 0);
    }
    puts("END");
    return 0;
}
