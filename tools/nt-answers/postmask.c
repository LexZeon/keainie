// SPDX-License-Identifier: MIT
// 微软「GetQueueStatus」「PeekMessageW」「MsgWaitForMultipleObjectsEx」和 Window/seam_peek_*。
// 只给本线程投一条。两种投递标记各自什么时候清？查状态和每种等待分开重做，避免互相影响。
#include <windows.h>
#include <stdio.h>

enum step { FRESH, MISS, HIT, READ_POST, READ_ALL };
enum { TAG = WM_APP + 1, BOTH = QS_POSTMESSAGE | QS_ALLPOSTMESSAGE };

static int measure(enum step step, UINT mask, DWORD flags, DWORD *result)
{
    MSG m = {0};
    GetQueueStatus(BOTH);
    if (!PostThreadMessageW(GetCurrentThreadId(), TAG, 42, 0)) return 0;
    switch (step) {
    case FRESH: break;
    case MISS:
        if (PeekMessageW(&m, NULL, TAG + 1, TAG + 2, PM_NOREMOVE)) return 0;
        break;
    case HIT:
        if (!PeekMessageW(&m, NULL, TAG, TAG, PM_NOREMOVE) || m.message != TAG) return 0;
        break;
    case READ_POST: GetQueueStatus(QS_POSTMESSAGE); break;
    case READ_ALL: GetQueueStatus(QS_ALLPOSTMESSAGE); break;
    }
    *result = mask ? MsgWaitForMultipleObjectsEx(0, NULL, 0, mask, flags) : GetQueueStatus(BOTH);
    return (!mask || *result != WAIT_FAILED) && PeekMessageW(&m, NULL, TAG, TAG, PM_REMOVE)
        && !m.hwnd && m.message == TAG && m.wParam == 42;
}

int main(void)
{
    static const char *const names[] = {"fresh", "miss", "hit", "read_post", "read_all"};
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    for (int i = FRESH; i <= READ_ALL; ++i) {
        DWORD status, post, all, post_old, all_old;
        if (!measure(i, 0, 0, &status)
            || !measure(i, QS_POSTMESSAGE, 0, &post)
            || !measure(i, QS_ALLPOSTMESSAGE, 0, &all)
            || !measure(i, QS_POSTMESSAGE, MWMO_INPUTAVAILABLE, &post_old)
            || !measure(i, QS_ALLPOSTMESSAGE, MWMO_INPUTAVAILABLE, &all_old)) {
            fprintf(stderr, "PostMask/%s failed\n", names[i]);
            return 1;
        }
        printf("PostMask/%s\tstatus=%08lx wait=%lu,%lu available=%lu,%lu\n",
               names[i], status, post, all, post_old, all_old);
    }
    puts("END");
    return 0;
}
