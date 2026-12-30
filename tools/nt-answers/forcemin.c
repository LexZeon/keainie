/* SPDX-License-Identifier: MIT
 * 据微软 ShowWindow、WINDOWPLACEMENT 和 Window/state_normal_11、zm_forcemin。
 * 同线程强制最小化，返回时和取消息后各看一次。只用自己建的窗口。链接 -luser32。 */
#include <windows.h>
#include <stdio.h>
#include <stdarg.h>
#include "w_state.h"

static int ask(int beside, int from, int repeat)
{
    int answer;
    if (beside) {
        state_other = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
        if (!state_other) return 1;
    }
    state_main = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
    if (!state_main) return 1;
    if (from == 1) ShowWindow(state_main, SW_MAXIMIZE);
    if (from == 2) ShowWindow(state_main, SW_SHOWMINIMIZED);
    if (from == 3) ShowWindow(state_main, SW_HIDE);
    if (from == 4) {
        ShowWindow(state_main, SW_MINIMIZE);
        ShowWindow(state_main, SW_HIDE);
        ShowWindow(state_main, SW_RESTORE);
    }
    state_start();
    answer = ShowWindow(state_main, SW_FORCEMINIMIZE);
    printf("Force/%d_%d_%d\tret=%d now=%s", beside, from, repeat, answer, state_log);
    state_after(state_main);
    state_log[0] = 0;
    if (repeat) printf(" again=%d", ShowWindow(state_main, SW_FORCEMINIMIZE));
    state_pump();
    state_on = 0;
    printf(" then=%s", state_log);
    state_after(state_main);
    putchar('\n');
    state_drop();
    if (state_other) DestroyWindow(state_other);
    state_other = NULL;
    return 0;
}

int main(void)
{
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    /* 只登记原题的窗口类并记下工作区。 */
    probe_state(99);
    for (int beside = 0; beside < 2; ++beside) {
        for (int from = 0; from < 5; ++from)
            if (ask(beside, from, 0)) return 1;
        if (ask(beside, 0, 1)) return 1;
    }
    return 0;
}
