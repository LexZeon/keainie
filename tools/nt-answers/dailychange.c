// SPDX-License-Identifier: MIT
// 微软 WM_TIMECHANGE、WM_SETTINGCHANGE、WM_POWERBROADCAST、GetSystemPowerStatus。
// 只听二十五秒，等答案：单换时区有哪些消息，插拔电源时收到几回、当时读到什么。
// 不改钟、不改设置、不申请权限。只建隐藏顶层窗口。链接 user32。
#include <windows.h>
#include <stdio.h>

static DWORD start;

static void report(UINT msg, UINT code)
{
    SYSTEM_POWER_STATUS power = {0};
    TIME_ZONE_INFORMATION zone = {0};
    DWORD id = GetTimeZoneInformation(&zone);
    BOOL ok = GetSystemPowerStatus(&power);
    printf("DailyChange/%04x\tms=%lu code=%u zone=%lu bias=%ld power=%d ac=%u pct=%u flags=%u\n",
           msg, GetTickCount() - start, code, id, zone.Bias, !!ok,
           (UINT)power.ACLineStatus, (UINT)power.BatteryLifePercent, (UINT)power.BatteryFlag);
    fflush(stdout);
}

static LRESULT CALLBACK window(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_TIMECHANGE || msg == WM_SETTINGCHANGE || msg == WM_POWERBROADCAST)
        report(msg, (UINT)wp);
    if (msg == WM_POWERBROADCAST) return TRUE;
    return DefWindowProcW(w, msg, wp, lp);
}

int main(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = window;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieDailyChange";
    if (!RegisterClassW(&c)) return 1;
    start = GetTickCount();
    HWND w = CreateWindowW(c.lpszClassName, L"", WS_OVERLAPPED, 0, 0, 100, 100, NULL, NULL, c.hInstance, NULL);
    if (!w) return 1;
    report(0, 0);
    while (GetTickCount() - start < 25000) {
        MSG m;
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        else Sleep(10);
    }
    report(0, 1);
    DestroyWindow(w);
    return 0;
}
