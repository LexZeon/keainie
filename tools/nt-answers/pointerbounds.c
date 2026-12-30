// SPDX-License-Identifier: MIT
/* 接 pointers.c。文档 GetPointerDeviceRects、EvaluateProximityToPolygon。
 * 无触屏的桌面，问鼠标的两个范围、多边形边界命中分数。只查询，不发送输入。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

static void bounds(HANDLE h, const char *name)
{
    RECT device = {-9, -9, -9, -9}, display = {-9, -9, -9, -9};
    SetLastError(0xdead);
    BOOL ok = GetPointerDeviceRects(h, &device, &display);
    DWORD error = GetLastError();
    printf("Bounds/%s ok %d err %lx device %ld,%ld,%ld,%ld display %ld,%ld,%ld,%ld\n",
           name, ok, error, device.left, device.top, device.right, device.bottom,
           display.left, display.top, display.right, display.bottom);
}

int main(void)
{
    RAWINPUTDEVICELIST list[64];
    UINT count = 64;
    UINT n = GetRawInputDeviceList(list, &count, sizeof(list[0]));
    if (n == (UINT)-1) return 1;
    bounds(INVALID_HANDLE_VALUE, "invalid");
    for (UINT i = 0; i < n; ++i) {
        if (list[i].dwType == RIM_TYPEMOUSE) {
            bounds(list[i].hDevice, "mouse");
            break;
        }
    }
    POINT square[] = {{30, 30}, {70, 30}, {70, 70}, {30, 70}};
    POINT concave[] = {{30, 30}, {70, 30}, {70, 70}, {50, 42}, {30, 70}};
    for (int kind = 0; kind < 2; ++kind)
    for (int x = 18; x <= 82; x += 2) {
        TOUCH_HIT_TESTING_INPUT hit = {1, {x, 50}, {x-10, 40, x+10, 60}, {x-10, 40, x+10, 60}, 0};
        TOUCH_HIT_TESTING_PROXIMITY_EVALUATION out = {0};
        out.adjustedPoint.x = out.adjustedPoint.y = -9;
        SetLastError(0xdead);
        BOOL ok = EvaluateProximityToPolygon(kind ? 5 : 4, kind ? concave : square, &hit, &out);
        DWORD error = GetLastError();
        printf("Polygon/%d_%d ok %d err %lx score %x point %ld,%ld\n", kind, x, ok, error,
               (unsigned)out.score, out.adjustedPoint.x, out.adjustedPoint.y);
    }
    return 0;
}
