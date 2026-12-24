/* SPDX-License-Identifier: MIT
 * 透明窗口的题（w_layered.h）单独跑：要等屏幕，一遍一分多钟，不放进 window.c。真 Windows 2025 的答案在 layered/windows-2025.tsv
 * （分两趟问的，一趟在 CI 上跑不完）。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdarg.h>
#include <string.h>
#include "w_layered.h"

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    probe_layered();
    printf("END\n");
    return 0;
}
