// SPDX-License-Identifier: MIT
// 微软 Get/SetDisplayAutoRotationPreferences。只验底座进程内偏好，不调用系统显示配置。
#define _WIN32_WINNT 0x0602
#include <windows.h>
#include <stdio.h>

int main(void)
{
    ORIENTATION_PREFERENCE original, read, want;
    if (!GetDisplayAutoRotationPreferences(&original)) return 1;
    want = ORIENTATION_PREFERENCE_LANDSCAPE | ORIENTATION_PREFERENCE_PORTRAIT;
    printf("orientation/set %d\n", SetDisplayAutoRotationPreferences(want)
           && GetDisplayAutoRotationPreferences(&read) && read == want);
    printf("orientation/reset %d\n", SetDisplayAutoRotationPreferences(original)
           && GetDisplayAutoRotationPreferences(&read) && read == original);
    return 0;
}
