// SPDX-License-Identifier: MIT
/* 依据微软 SetTimer、KillTimer、Window/timer_no_window。只在隔离的测试桌面跑。
 * 无窗口，取到 ADR 0273 号段以外的两个号为止。遇到失败或超过十秒提早收尾。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define LIMIT 32769
static UINT_PTR ids[LIMIT];
static int calls[2], bad;

/* 微软 TIMERPROC、DispatchMessageW 和真机 Window/timer_proc：最后两次新建
 * 分别给不同的回调，派发后核对收到的号。回调内撤销，免得同一只又到点。 */
static void record(int index, HWND hwnd, UINT msg, UINT_PTR id)
{
    if (hwnd || msg != WM_TIMER || id != ids[LIMIT - 2 + index] || !KillTimer(NULL, id))
        ++bad;
    else
        ++calls[index];
}

static void CALLBACK first(HWND hwnd, UINT msg, UINT_PTR id, DWORD time)
{
    (void)time;
    record(0, hwnd, msg, id);
}

static void CALLBACK second(HWND hwnd, UINT msg, UINT_PTR id, DWORD time)
{
    (void)time;
    record(1, hwnd, msg, id);
}

static int compare(const void *a, const void *b)
{
    UINT_PTR x = *(const UINT_PTR *)a, y = *(const UINT_PTR *)b;
    return (x > y) - (x < y);
}

int main(int argc, char **argv)
{
    int dispatch = argc == 2 && !strcmp(argv[1], "--dispatch");
    if (argc != 1 && !dispatch) return 2;
    UINT_PTR killed[2] = {0};
    DWORD start = GetTickCount(), error = 0;
    int count = 0, failed = 0, duplicates = 0, missed = 0;
    while (count < LIMIT && GetTickCount() - start < 10000) {
        TIMERPROC proc = NULL;
        if (dispatch && count >= LIMIT - 2) proc = count == LIMIT - 2 ? first : second;
        SetLastError(0xdeadbeef);
        UINT_PTR id = SetTimer(NULL, 0, proc ? 30 : 60000, proc);
        if (!id) {
            error = GetLastError();
            failed = 1;
            break;
        }
        ids[count++] = id;
    }
    if (dispatch && count == LIMIT) {
        DWORD wait = GetTickCount();
        while (!bad && calls[0] + calls[1] < 2 && GetTickCount() - wait < 500) {
            MSG m;
            if (!PeekMessageW(&m, (HWND)-1, WM_TIMER, WM_TIMER, PM_REMOVE)) Sleep(5);
            else if (m.message == WM_TIMER && (m.lParam == (LPARAM)first || m.lParam == (LPARAM)second))
                DispatchMessageW(&m);
            else ++bad;
        }
        printf("TimerIds/dispatch\tdistinct=%d calls=%d,%d bad=%d\n",
               ids[LIMIT - 2] != ids[LIMIT - 1], calls[0], calls[1], bad);
        for (int i = 0; i < 2; i++)
            if (calls[i]) killed[i] = ids[LIMIT - 2 + i];
    }
    qsort(ids, count, sizeof(ids[0]), compare);
    for (int i = 0; i < count; ++i) {
        if (i && ids[i] == ids[i - 1]) ++duplicates;
        else if (ids[i] != killed[0] && ids[i] != killed[1] && !KillTimer(NULL, ids[i])) ++missed;
    }
    printf("TimerIds/%s\tcount=%d failed=%d error=%lu duplicates=%d missed=%d\n",
           dispatch ? "checked" : "batch",
           count, failed, error, duplicates, missed);
    return 0;
}
