/* SPDX-License-Identifier: MIT
 * 据 Window/timer_other_thread、timer_kill_pending 和微软 MsgWaitForMultipleObjectsEx。
 * 第一只到期后只问状态，另一线程撤掉它。等第二只时能否按时醒来？
 * 只用自己的隐藏窗。链接 -luser32。 */
#include <windows.h>
#include <stdio.h>

static HANDLE done_waiting;

static DWORD WINAPI cancel(void *window)
{
    Sleep(60);
    DWORD killed = !!KillTimer((HWND)window, 1);
    /* 线程退出也可能唤醒等待者。让它留到窗口线程等完。 */
    WaitForSingleObject(done_waiting, 3000);
    return killed;
}

int main(void)
{
    HWND window = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    HANDLE worker = NULL;
    DWORD killed = 0;
    int result = 1;
    MSG msg;
    if (!window || !SetTimer(window, 1, 10, NULL)) goto done;
    Sleep(60);
    if (!(HIWORD(GetQueueStatus(QS_TIMER)) & QS_TIMER)) goto done;
    if (!SetTimer(window, 2, 300, NULL)) goto done;
    done_waiting = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!done_waiting) goto done;
    worker = CreateThread(NULL, 0, cancel, window, 0, NULL);
    if (!worker) goto done;
    DWORD start = GetTickCount();
    DWORD wait = MsgWaitForMultipleObjectsEx(0, NULL, 1500, QS_TIMER, 0);
    DWORD ms = GetTickCount() - start;
    SetEvent(done_waiting);
    if (WaitForSingleObject(worker, 2000) != WAIT_OBJECT_0 || !GetExitCodeThread(worker, &killed)) goto done;
    BOOL got = PeekMessageW(&msg, window, WM_TIMER, WM_TIMER, PM_REMOVE);
    printf("TimerWake/cancel\tkill=%lu wait=%lu ms=%lu id=%u\n", killed, wait, ms, got ? (UINT)msg.wParam : 0);
    result = 0;
done:
    if (worker) CloseHandle(worker);
    if (done_waiting) CloseHandle(done_waiting);
    if (window) DestroyWindow(window);
    return result;
}
