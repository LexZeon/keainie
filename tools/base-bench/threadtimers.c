// SPDX-License-Identifier: MIT
/* 依据微软 SetTimer、KillTimer 和真 Windows Window/timer_no_window。
 * 按 ADR 0273 核对底座的取号顺序。计时只含新建或补齐，不含核对、重设和撤销。
 * 每行是个数、新建整批的纳秒、撤掉偶数下标后补齐的纳秒。 */
#include <windows.h>
#include <stdio.h>

static int batch(int count, LONGLONG frequency)
{
    UINT_PTR ids[1024];
    LARGE_INTEGER start, full, holes, end;
    if (count < 1 || count > 1024) return 6;

    QueryPerformanceCounter(&start);
    for (int i = 0; i < count; ++i) ids[i] = SetTimer(NULL, 0, 60000, NULL);
    QueryPerformanceCounter(&full);
    for (int i = 0; i < count; ++i)
        if (ids[i] != (UINT_PTR)(0x7fff - i)) return 1;
    /* 重设一个已有号，倒着撤，补齐时仍从最大的空号开始。 */
    if (SetTimer(NULL, ids[count - 1], 30000, NULL) != ids[count - 1]) return 2;
    for (int i = (count - 1) & ~1; i >= 0; i -= 2)
        if (!KillTimer(NULL, ids[i])) return 3;
    QueryPerformanceCounter(&holes);
    for (int i = 0; i < count; i += 2) ids[i] = SetTimer(NULL, 0, 60000, NULL);
    QueryPerformanceCounter(&end);
    for (int i = 0; i < count; ++i)
        if (ids[i] != (UINT_PTR)(0x7fff - i) || !KillTimer(NULL, ids[i])) return 4;
    printf("%d %.0f %.0f\n", count, (full.QuadPart - start.QuadPart) * 1e9 / frequency,
           (end.QuadPart - holes.QuadPart) * 1e9 / frequency);
    return 0;
}

int main(void)
{
    LARGE_INTEGER frequency;
    const int sizes[] = {1, 16, 64, 256, 512, 1024};
    if (!QueryPerformanceFrequency(&frequency)) return 5;
    for (int round = 0; round < 4; ++round)
        for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; ++i) {
            int result = batch(sizes[i], frequency.QuadPart);
            if (result) return result;
        }
    return 0;
}
