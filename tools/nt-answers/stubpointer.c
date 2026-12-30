// SPDX-License-Identifier: MIT
// tools/nt-answers/pointers/windows-2025.txt 第 1～5、12～22、40～59 行及历史查询。
// 无笔、无触摸屏、没有正在处理的指针消息。-luser32
#define _WIN32_WINNT 0x0602
#include <windows.h>
#include <stdio.h>

int main(void)
{
    POINTER_DEVICE_INFO devices[4];
    POINTER_DEVICE_PROPERTY props[4] = {0};
    POINTER_TOUCH_INFO touch[4];
    POINTER_PEN_INFO pen;
    POINTER_INPUT_TYPE type;
    POINTER_INFO info;
    UINT32 count = 4;
    LONG data = 0;
    SetLastError(0xdead);
    printf("pointer/count %d\n", GetPointerDevices(&count, NULL) && !count && GetLastError() == 0xdead);
    count = 4;
    printf("pointer/list %d\n", !GetPointerDevices(&count, devices) && count == 4 && GetLastError() == 0x3bc3);
    printf("pointer/prop %d\n", !GetPointerDeviceProperties((HANDLE)-1, &count, props) &&
           count == 4 && GetLastError() == ERROR_INVALID_HANDLE);
    printf("pointer/null %d\n", !GetPointerDeviceProperties(NULL, &count, props) &&
           count == 4 && GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0xdead);
    printf("pointer/type %d\n", GetPointerType(1, &type) && GetLastError() == 0xdead &&
           !GetPointerType(2, &type) && GetLastError() == ERROR_INVALID_PARAMETER);
    printf("pointer/info %d\n", !GetPointerInfo(1, &info) && GetLastError() == ERROR_INVALID_PARAMETER);
    printf("pointer/pen %d\n", !GetPointerPenInfo(1, &pen) && GetLastError() == ERROR_INVALID_PARAMETER);
    printf("pointer/touch %d\n", !GetPointerTouchInfo(1, touch) && GetLastError() == ERROR_INVALID_PARAMETER);
    printf("pointer/history %d\n", !GetPointerTouchInfoHistory(1, &count, touch) && count == 4 &&
           GetLastError() == ERROR_INVALID_PARAMETER);
    printf("pointer/raw %d\n", !GetRawPointerDeviceData(1, 1, 1, props, &data) &&
           GetLastError() == ERROR_INVALID_PARAMETER);
    return 0;
}
