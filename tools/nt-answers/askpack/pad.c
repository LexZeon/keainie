// SPDX-License-Identifier: MIT
// 据 ToUnicodeEx 的第 2 位、MapVirtualKeyExW 和 keyedges.c。只在本地数组里给出键态，
// 不切换布局，不改键盘状态。每组按虚拟键码 60～6F 各比 NumLock 关和开。
#include <windows.h>
#include <stdio.h>

int main(void)
{
    HKL layout = GetKeyboardLayout(0);
    if (!layout) return 1;
    for (unsigned mask = 0; mask < 8; ++mask) {
        printf("Pad/%u", mask);
        for (unsigned vk = VK_NUMPAD0; vk <= VK_DIVIDE; ++vk) {
            printf(" %02x=", vk);
            for (int on = 0; on < 2; ++on) {
                BYTE state[256] = {0};
                state[VK_SHIFT] = mask & 1 ? 128 : 0;
                state[VK_CONTROL] = mask & 2 ? 128 : 0;
                state[VK_MENU] = mask & 4 ? 128 : 0;
                state[VK_NUMLOCK] = (BYTE)on;
                WCHAR text[4] = {0xaaaa,0xbbbb,0xcccc,0xdddd};
                UINT scan = MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, layout);
                int n = ToUnicodeEx(vk, scan, state, text, 4, 4, layout);
                printf("%s%d:%04x%04x%04x%04x", on ? "/" : "", n, text[0], text[1], text[2], text[3]);
            }
        }
        puts("");
    }
    return 0;
}
