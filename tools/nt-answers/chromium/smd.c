/* SPDX-License-Identifier: MIT
 * 库：-luser32
 * 系统指标按 DPI 问（文档「GetSystemMetricsForDpi」）：每个号在 96、120、144、192、240、288 下是多少，和 GetSystemMetrics 不同的标出来。 */
#include <windows.h>
#include <stdio.h>
int main(void)
{
    int (WINAPI *f)(int, UINT) = (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "GetSystemMetricsForDpi");
    static const UINT dpi[] = { 96, 120, 144, 192, 240, 288, 97, 0 };
    int i, k;
    for (i = 0; i < 100; i++) {
        printf("SMD/%d %d", i, GetSystemMetrics(i));
        for (k = 0; k < 8; k++) printf(" %u:%d", dpi[k], f(i, dpi[k]));
        printf("\n");
    }
    SetLastError(1234); printf("SMD/zero_dpi %d %lu\n", f(4, 0), GetLastError());
    SetLastError(1234); printf("SMD/bad_index %d %lu\n", f(4000, 96), GetLastError());
    return 0;
}
