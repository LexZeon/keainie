// SPDX-License-Identifier: MIT
// 据 window.c 的 hook_getmessage_change、stock 和微软 PostThreadMessageW、wglGetProcAddress。
// 只投给自己，只观察本线程的队列，不开窗口，不创建图形上下文。
#include <windows.h>
#include <stdio.h>

static int seen, removed;
static LRESULT CALLBACK observe(int code, WPARAM take, LPARAM value)
{
    if (code == HC_ACTION) {
        MSG *m = (MSG *)value;
        if (!m->hwnd && m->message == WM_APP + 7) {
            ++seen;
            if (take == PM_REMOVE) ++removed;
            m->message++;
            m->lParam = 63;
        }
    }
    return CallNextHookEx(NULL, code, take, value);
}

int main(void)
{
    MSG m = {0};
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    DWORD me = GetCurrentThreadId();
    HHOOK h = SetWindowsHookExW(WH_GETMESSAGE, observe, NULL, me);
    if (!h || !PostThreadMessageW(me, WM_APP + 7, 2, 3)) return 2;
    for (int i = 0; i < 3; ++i) {
        BOOL ok = PeekMessageW(&m, (HWND)(LONG_PTR)-1, WM_APP + 7, WM_APP + 7, i ? PM_REMOVE : PM_NOREMOVE);
        printf("peek %d %d %u %d %d %d\n", i, !!ok, ok ? m.message : 0,
               ok && m.wParam == 2 && m.lParam == 63, seen, removed);
    }
    if (!UnhookWindowsHookEx(h)) return 2;
    HGDIOBJ brush = GetStockObject(WHITE_BRUSH);
    DWORD type = GetObjectType(brush);
    BOOL deleted = DeleteObject(brush);
    int kept = brush == GetStockObject(WHITE_BRUSH) && GetObjectType(brush) == OBJ_BRUSH;
    printf("stock %lu %d %d %d\n", type, !!deleted, kept, !GetStockObject(9));
    if (wglGetCurrentContext()) return 2;
    SetLastError(777);
    PROC proc = wglGetProcAddress("glGetString");
    DWORD e = GetLastError();
    printf("no-context %d %lu\n", !!proc, e);
    return proc || type != OBJ_BRUSH || !deleted || !kept || GetStockObject(9) != NULL;
}
