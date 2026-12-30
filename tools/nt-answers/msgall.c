// SPDX-License-Identifier: MIT
// 文档「MsgWaitForMultipleObjectsEx」：消息、两个自动重置事件，差一样时会不会先拿走另外的。
#include <windows.h>
#include <stdio.h>
int main(void) {
    MSG msg;
    PeekMessageW(&msg, NULL, 0, 0, PM_NOREMOVE);
    HANDLE h[] = {CreateEventW(NULL, FALSE, TRUE, NULL), CreateEventW(NULL, FALSE, TRUE, NULL)};
    DWORD flags = MWMO_WAITALL | MWMO_INPUTAVAILABLE;
    DWORD result = MsgWaitForMultipleObjectsEx(2, h, 0, QS_POSTMESSAGE, flags);
    printf("MsgAll/no_message\t%lu %lu\n", result, WaitForSingleObject(h[0], 0));
    PostThreadMessageW(GetCurrentThreadId(), WM_APP, 0, 0);
    result = MsgWaitForMultipleObjectsEx(2, h, 0, QS_POSTMESSAGE, flags);
    printf("MsgAll/partial\t%lu %lu\n", result, WaitForSingleObject(h[1], 0));
    SetEvent(h[0]);
    SetEvent(h[1]);
    result = MsgWaitForMultipleObjectsEx(2, h, 0, QS_POSTMESSAGE, flags);
    printf("MsgAll/ready\t%lu %lu %lu\n", result, WaitForSingleObject(h[0], 0), WaitForSingleObject(h[1], 0));
    printf("MsgAll/zero\t%lu\n", MsgWaitForMultipleObjectsEx(0, NULL, 0, QS_POSTMESSAGE, flags));
    HANDLE twice[] = {h[0], h[0]};
    SetLastError(0);
    result = MsgWaitForMultipleObjectsEx(2, twice, 0, QS_POSTMESSAGE, flags);
    printf("MsgAll/repeat\t%lu %lu\n", result, GetLastError());
    CloseHandle(h[0]);
    CloseHandle(h[1]);
    puts("END");
    return 0;
}
