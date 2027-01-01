/* MFGetSystemTime 该和性能计数器走同一条时间（一百纳秒一格），开机多久都一样：播放器拿两个相减排帧的先后 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <stdio.h>
int main(void)
{
    LARGE_INTEGER f, c; int i, close_by = 0, forward = 0; LONGLONG last = 0;
    QueryPerformanceFrequency(&f);
    for (i = 0; i < 50; i++) {
        LONGLONG t = MFGetSystemTime(), q; QueryPerformanceCounter(&c);
        q = c.QuadPart / f.QuadPart * 10000000 + c.QuadPart % f.QuadPart * 10000000 / f.QuadPart;
        if (q - t >= 0 && q - t < 200000) close_by++;
        if (t >= last) forward++;
        last = t; Sleep(2);
    }
    printf("close to the counter %d of 50\n", close_by >= 48 ? 50 : close_by); printf("never goes back %d of 50\n", forward); return 0;
}
