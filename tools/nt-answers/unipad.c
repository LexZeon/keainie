// SPDX-License-Identifier: MIT
// 据微软 ToUnicodeEx、ToUnicode、ToAsciiEx。放字的那块先被清掉多少：写不出字的键、写得出的、放不下的、
// 各种大小的地方，大小不对时。只在本地数组里给键态。库：-luser32
#include <windows.h>
#include <stdio.h>
#include <string.h>

static BYTE state[256];

static void show(const WCHAR *text, int most)
{
    int zeros = 0, kept = 0, first = -1;
    for (int i = 0; i < most; i++) {
        if (!text[i]) zeros++;
        else if (text[i] == 0xbbbb) { kept++; if (first < 0) first = i; }
        else printf(" [%d]=%04x", i, text[i]);
    }
    printf(" zero=%d kept=%d from=%d\n", zeros, kept, first);
}

int main(void)
{
    HKL layout = GetKeyboardLayout(0);
    static const int sizes[] = {1, 2, 3, 4, 5, 16, 17, 64, 200, 255, 256, 257, 300, 0, -1, -300};
    static const UINT keys[] = {'A', VK_SHIFT, VK_F5, VK_RETURN, 0xE8, 0x1FF};
    static WCHAR text[400];
    for (int k = 0; k < 6; k++)
        for (int i = 0; i < 16; i++) {
            for (int j = 0; j < 400; j++) text[j] = 0xbbbb;
            SetLastError(777);
            int n = ToUnicodeEx(keys[k], MapVirtualKeyExW(keys[k], MAPVK_VK_TO_VSC, layout), state, text, sizes[i], 4, layout);
            printf("UP/%x_%d n=%d e=%lu", keys[k], sizes[i], n, GetLastError());
            show(text, 400);
        }
    // 松开的键（扫描码最高位）
    for (int j = 0; j < 400; j++) text[j] = 0xbbbb;
    int n = ToUnicodeEx('A', 0x801E, state, text, 8, 4, layout);
    printf("UP/up n=%d", n); show(text, 400);
    // ToAsciiEx 自己备地方，写回一个字
    static WORD ascii[8];
    for (int k = 0; k < 6; k++) {
        memset(ascii, 0xbb, sizeof ascii);
        n = ToAsciiEx(keys[k], MapVirtualKeyExW(keys[k], MAPVK_VK_TO_VSC, layout), state, ascii, 4, layout);
        printf("UP/ascii_%x n=%d %04x %04x %04x\n", keys[k], n, ascii[0], ascii[1], ascii[2]);
    }
    return 0;
}
