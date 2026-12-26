/* SPDX-License-Identifier: MIT */
/* 主人在第二条线程上、弹窗在第三条线程上，主线程摆主人，弹窗跟着动：弹窗那条线程正醒着等消息，它收到的是不是回回都先有人叫它画边框、擦背景
 * （WM_SYNCPAINT），不是自己先取到 WM_PAINT（抢先了的，次序是 85 88 这样）。window.c 的 `seam_popup_frame` 只问一回，抢没抢先要多做几回才看得出来。
 * 每样做 300 回，一行一种次序：THIRD/<哪样> <几回> <弹窗收到的消息>。
 *   gcc -O1 -static -o third.exe third.c -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define ROUNDS 300
static HWND owner, popup;
static HANDLE ready;
static CRITICAL_SECTION lock;
static volatile LONG watch, add, turn;
static char got[256];

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (watch && h == popup && (m == WM_SYNCPAINT || m == WM_NCPAINT || m == WM_ERASEBKGND)) {
        char one[8];
        EnterCriticalSection(&lock);
        sprintf(one, " %x", m);
        if (strlen(got) < 200) strcat(got, one);
        LeaveCriticalSection(&lock);
    }
    if (watch && h == popup && m == WM_WINDOWPOSCHANGING) {
        WINDOWPOS *p = (WINDOWPOS *)l;
        if (add == 1) p->flags |= SWP_FRAMECHANGED;
        if (add == 2) p->flags &= ~SWP_NOSIZE, p->cx = 200 + turn % 2 * 60, p->cy = 190;
        return 0;
    }
    return DefWindowProcA(h, m, w, l);
}

static DWORD WINAPI run(void *which)
{
    MSG m;
    if (which == &popup)
        popup = CreateWindowA("third", "3", WS_POPUP | WS_CAPTION | WS_VISIBLE, 320, 80, 200, 150, owner, NULL, NULL, NULL);
    else
        owner = CreateWindowA("third", "2", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 300, 60, 200, 150, NULL, NULL, NULL, NULL);
    SetEvent(ready);
    while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
    return 0;
}

/* 等两条线程都画完、闲下来 */
static void settle(void)
{
    int i;
    for (i = 0; i < 3; i++) {
        SendMessageA(owner, WM_NULL, 0, 0);
        SendMessageA(popup, WM_NULL, 0, 0);
        if (i == 1) Sleep(1);
    }
}

static void rounds(const char *name, int what)
{
    char seen[16][256];
    int count[16] = {0}, kinds = 0, i, j;
    add = what;
    for (i = 0; i < ROUNDS; i++) {
        settle();
        got[0] = 0;
        turn = i;
        watch = 1;
        SetWindowPos(owner, HWND_TOP, 330 + (i & 1) * 10, 70, 240, 170, SWP_NOACTIVATE);
        settle();
        watch = 0;
        for (j = 0; j < kinds && strcmp(seen[j], got); j++) {}
        if (j == kinds && kinds < 16) strcpy(seen[kinds++], got);
        if (j < 16) count[j]++;
    }
    for (j = 0; j < kinds; j++) printf("THIRD/%s %d%s\n", name, count[j], seen[j]);
}

int main(void)
{
    WNDCLASSA c = {0};
    setvbuf(stdout, NULL, _IONBF, 0);
    InitializeCriticalSection(&lock);
    ready = CreateEventA(NULL, FALSE, FALSE, NULL);
    c.lpfnWndProc = proc;
    c.lpszClassName = "third";
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassA(&c);
    CloseHandle(CreateThread(NULL, 0, run, &owner, 0, NULL));
    WaitForSingleObject(ready, 5000);
    CloseHandle(CreateThread(NULL, 0, run, &popup, 0, NULL));
    WaitForSingleObject(ready, 5000);
    rounds("plain", 0);
    rounds("frame", 1);
    rounds("size", 2);
    return 0;
}
