/* SPDX-License-Identifier: MIT */
/* SendMessageCallbackW：同一条线程的窗口，是当场收到，还是等取消息时才收到；回叫什么时候来。
 * 没给回叫、附带的数填 1 的是另一种。 */
#include <windows.h>
#include <stdio.h>

static int inside, depth; static const char *at = "nowhere";
static void CALLBACK answer(HWND h, UINT m, ULONG_PTR data, LRESULT r) { (void)h; if (m == WM_TIMER && r) printf("    answer %x data %lx result the time, %s, inside the call %d\n", m, (unsigned long)data, at, inside); else printf("    answer %x data %lx result %ld, %s, inside the call %d\n", m, (unsigned long)data, (long)r, at, inside); }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_USER + 9) { BOOL b; inside = 1; b = SendMessageCallbackW(h, WM_USER + 1, 7, 8, answer, 0x99); inside = 0; printf("    from the procedure: %d\n", b); return 0; }
    if (m == WM_TIMER && (DWORD)l + 1000 - GetTickCount() < 2000) { printf("    timer %lx, the time, %s, inside the call %d\n", (unsigned long)w, at, inside); return 42; }
    if (m == 0x60 || (m >= WM_USER && m < WM_USER + 9) || m == WM_NULL || m == WM_TIMER) {
        depth++; printf("    message %x %lx %lx, %s, inside the call %d, flags %lx, status %lx\n", m, (unsigned long)w, (unsigned long)l, at, inside, InSendMessageEx(NULL), GetQueueStatus(QS_ALLINPUT) >> 16); depth--; return 42;
    }
    return DefWindowProcW(h, m, w, l);
}
static HWND other; static HANDLE up, go;
static DWORD WINAPI thread(void *p)
{
    MSG m; (void)p; other = CreateWindowExW(0, L"keainie sendcb", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL); SetEvent(up); WaitForSingleObject(go, 3000);
    at = "in the other thread"; while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m); DestroyWindow(other); return 0;
}
static void pump(const char *what, UINT flags, UINT range) { MSG m; int n = 0; at = what; while (PeekMessageW(&m, NULL, range, range, PM_REMOVE | flags)) { n++; DispatchMessageW(&m); } printf("  %s: %d posted, status after %lx\n", what, n, GetQueueStatus(QS_ALLINPUT) >> 16); at = "nowhere"; }

int main(void)
{
    static const UINT msgs[] = { WM_USER, 0x60, WM_NULL, WM_TIMER }; WNDCLASSW c = { 0 }; HWND h; int i, k; BOOL b; DWORD id; HANDLE t; MSG m;
    setvbuf(stdout, NULL, _IONBF, 0); c.lpfnWndProc = proc; c.lpszClassName = L"keainie sendcb"; RegisterClassW(&c);
    for (k = 0; k < 2; k++) {
        h = CreateWindowExW(0, L"keainie sendcb", L"", k ? WS_OVERLAPPED : 0, 0, 0, 10, 10, k ? NULL : HWND_MESSAGE, NULL, NULL, NULL);
        printf("%s window\n", k ? "top" : "message only"); GetQueueStatus(QS_ALLINPUT); pump("first", 0, 0);
        for (i = 0; i < 4; i++) {
            printf(" same thread, %x\n", msgs[i]); at = "at once"; inside = 1; SetLastError(77); b = SendMessageCallbackW(h, msgs[i], 5, 5, answer, 0x1234); inside = 0; at = "nowhere"; printf("  answered %d error %lu, status %lx\n", b, GetLastError(), GetQueueStatus(QS_ALLINPUT) >> 16);
            pump("peek", 0, 0);
        }
        /* 没给回叫，附带的数从 0 到别的；给了回叫、数填 1 的 */
        for (i = 0; i < 7; i++) {
            static const ULONG_PTR data[] = { 0, 1, 2, 3, 0x10001, ~(ULONG_PTR)0, 1 };
            at = "at once"; inside = 1; SetLastError(77); b = SendMessageCallbackW(h, WM_USER, 5, 5, i < 6 ? NULL : answer, data[i]); inside = 0; at = "nowhere"; printf(" no callback, data %lx: %d error %lu, status %lx\n", (unsigned long)data[i], b, GetLastError(), GetQueueStatus(QS_ALLINPUT)); pump("peek", 0, 0);
        }
        /* 这一种和寄的、投的谁先；只取寄的取不取得到；发一条普通的会不会先送它 */
        at = "at once"; PostMessageW(h, WM_USER + 1, 1, 0); inside = 1; SendMessageCallbackW(h, WM_USER + 2, 2, 0, NULL, 1); SendMessageCallbackW(h, WM_USER + 3, 3, 0, NULL, 1); SendNotifyMessageW(h, WM_USER + 4, 4, 0); inside = 0;
        printf(" queued twice, status %lx\n", GetQueueStatus(QS_ALLINPUT)); SendMessageW(h, WM_USER + 5, 5, 0); at = "in a wait"; printf("  waited %lx\n", MsgWaitForMultipleObjects(0, NULL, FALSE, 0, QS_SENDMESSAGE)); printf("  waited %lx\n", MsgWaitForMultipleObjects(0, NULL, FALSE, 0, QS_POSTMESSAGE));
        at = "no remove"; PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE); at = "nowhere"; pump("narrow peek", 0, WM_USER + 7); pump("peek", 0, 0);
        /* 窗口没了，排着的还来不来；带指针的消息 */
        SendMessageCallbackW(h, WM_USER, 5, 5, NULL, 1); { HWND gone = CreateWindowExW(0, L"keainie sendcb", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL); at = "at once"; SendMessageCallbackW(gone, WM_USER + 6, 6, 6, NULL, 1); DestroyWindow(gone); printf(" window gone\n"); } pump("peek", 0, 0);
        SetLastError(77); b = SendMessageCallbackW(h, WM_SETTEXT, 0, (LPARAM)L"text", NULL, 1); printf(" with a pointer: %d error %lu\n", b, GetLastError()); pump("peek", 0, 0);
        /* 和寄的、投的谁先 */
        at = "at once"; PostMessageW(h, WM_USER + 1, 1, 0); inside = 1; SendMessageCallbackW(h, WM_USER + 2, 2, 0, answer, 2); SendNotifyMessageW(h, WM_USER + 3, 3, 0); inside = 0; SendMessageW(h, WM_USER + 4, 4, 0); printf(" three ways sent\n"); pump("narrow peek", 0, WM_USER + 7); pump("peek", 0, 0);
        /* 在窗口过程里叫 */
        at = "at once"; SendMessageW(h, WM_USER + 9, 0, 0); pump("peek", 0, 0);
        DestroyWindow(h);
    }
    /* WM_TIMER 的第二个参数：哪几种发法会换成时刻 */
    h = CreateWindowExW(0, L"keainie sendcb", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL); at = "sent"; SendMessageW(h, WM_TIMER, 1, 5); SendMessageW(h, WM_TIMER, 2, 0); at = "called"; CallWindowProcW(proc, h, WM_TIMER, 3, 5);
    at = "notify"; SendNotifyMessageW(h, WM_TIMER, 4, 5); at = "timeout"; SendMessageTimeoutW(h, WM_TIMER, 5, 5, SMTO_NORMAL, 100, NULL); at = "queued"; SendMessageCallbackW(h, WM_TIMER, 6, 5, NULL, 1); PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    at = "callback"; SendMessageCallbackW(h, WM_TIMER, 7, 0, answer, 0); m.hwnd = h; m.message = WM_TIMER; m.wParam = 8; m.lParam = 0; at = "dispatched"; DispatchMessageW(&m); PostMessageW(h, WM_TIMER, 9, 0); pump("timer", 0, 0); DestroyWindow(h);
    SetLastError(77); b = SendMessageCallbackW((HWND)0x7ffe, WM_USER, 0, 0, answer, 0); printf("no such window: %d %lu\n", b, GetLastError());
    SetLastError(77); b = SendMessageCallbackW((HWND)0x7ffe, WM_USER, 0, 0, NULL, 1); printf("no such window, queued: %d %lu\n", b, GetLastError());
    /* 另一条线程的窗口 */
    up = CreateEventW(NULL, 0, 0, NULL); go = CreateEventW(NULL, 0, 0, NULL); t = CreateThread(NULL, 0, thread, NULL, 0, &id); WaitForSingleObject(up, 3000);
    at = "at once"; inside = 1; b = SendMessageCallbackW(other, WM_USER, 6, 6, answer, 0x4321); SendMessageCallbackW(other, WM_USER + 1, 7, 7, NULL, 1); inside = 0; printf("other thread: %d\n", b); at = "before it runs"; PeekMessageW(&m, NULL, 0, 0, PM_REMOVE); SetEvent(go); Sleep(200);
    printf("  status %lx\n", GetQueueStatus(QS_ALLINPUT) >> 16); at = "when we look"; PeekMessageW(&m, NULL, 0, 0, PM_REMOVE); PostThreadMessageW(id, WM_QUIT, 0, 0); WaitForSingleObject(t, 3000); CloseHandle(t);
    return 0;
}
