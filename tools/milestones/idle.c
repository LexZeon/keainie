// SPDX-License-Identifier: MIT
// 键盘、鼠标多少秒没动过，打一个整数。只看按键、点、动、滚：「随便哪种」里混着蓝牙之类的空信号，会一直是 0。
//
//   clang -O2 -o idle idle.c -framework ApplicationServices
#include <ApplicationServices/ApplicationServices.h>
#include <stdio.h>

int main(void)
{
    const CGEventType kinds[] = { kCGEventKeyDown, kCGEventFlagsChanged, kCGEventMouseMoved, kCGEventLeftMouseDown,
        kCGEventRightMouseDown, kCGEventOtherMouseDown, kCGEventScrollWheel, kCGEventLeftMouseDragged,
        kCGEventRightMouseDragged, kCGEventOtherMouseDragged };
    double least = 1e9;
    for (size_t i = 0; i < sizeof kinds / sizeof *kinds; i++) {
        double one = CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState, kinds[i]);
        if (one < least)
            least = one;
    }
    printf("%d\n", (int)least);
    return 0;
}
