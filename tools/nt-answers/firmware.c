/* SPDX-License-Identifier: MIT
 * 固件表（NtQuerySystemInformation 第 76 类，文档「GetSystemFirmwareTable」走它）：总长度、程序在「表多长」那一格里填的数，哪个算数。
 * 头 16 个字节是谁家的表、列还是取、第几张、表多长。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define RSMB 0x52534D42 /* 四个字高位在前 */
#define ACPI 0x41435049
typedef LONG (WINAPI *Q)(ULONG, void *, ULONG, ULONG *);
static BYTE b[200000];
int main(void)
{
    Q q = (Q)GetProcAddress(GetModuleHandleA("ntdll"), "NtQuerySystemInformation");
    ULONG *h = (ULONG *)b, need, ret; int i, action;
    static const char *const how[] = {"length_exact_room_0", "length_exact_room_1", "length_exact_room_exact", "length_exact_room_huge",
        "length_big_room_0", "length_minus1_room_exact", "length_minus1_room_minus1", "length_exact_room_minus1", "length_16_room_0", "length_16_room_huge", "length_15"};
    for (action = 1; action >= 0; action--) {
        h[0] = RSMB; h[1] = action; h[2] = 0; h[3] = 0; need = 0;
        q(76, b, 16, &need);
        printf("Firmware/need_%d\t%d\n", action, need > 16);
        for (i = 0; i < 11; i++) {
            ULONG t = need - 16, len, room, k, filled = 0; LONG s;
            switch (i) {
            case 0: len = need; room = 0; break;
            case 1: len = need; room = 1; break;
            case 2: len = need; room = t; break;
            case 3: len = need; room = 0xffffffff; break;
            case 4: len = need + 100; room = 0; break;
            case 5: len = need - 1; room = t; break;
            case 6: len = need - 1; room = t - 1; break;
            case 7: len = need; room = t - 1; break;
            case 8: len = 16; room = 0; break;
            case 9: len = 16; room = 0xffffffff; break;
            default: len = 15; room = 0; break;
            }
            memset(b, 0xcc, sizeof(b));
            h[0] = RSMB; h[1] = action; h[2] = 0; h[3] = room; ret = 0xabcd;
            s = q(76, b, len, &ret);
            for (k = 16; k < need; k++) if (b[k] != 0xcc) filled = 1;
            printf("Firmware/%d_%s\t%lx ret=%s room=%s %s\n", action, how[i], s, ret == need ? "要的" : ret == 0xabcd ? "没动" : ret == 0x10 ? "10" : "别的",
                   h[3] == t ? "要的" : h[3] == room ? "没动" : "别的", filled ? "写了" : "没写");
        }
    }
    h[0] = RSMB; h[1] = 1; h[2] = 7; h[3] = 0; ret = 0xabcd;
    { LONG s = q(76, b, sizeof(b), &ret); printf("Firmware/table_7\t%lx %d %d\n", s, ret > 16, ret > 24 && *(ULONG *)(b + 20) == ret - 24); }
    h[0] = RSMB; h[1] = 2; h[2] = 0; h[3] = 0; ret = 0xabcd;
    { LONG s = q(76, b, sizeof(b), &ret); printf("Firmware/action_2\t%lx %lx\n", s, ret); }
    ret = 0xabcd;
    { LONG s = q(76, b, 100, &ret); printf("Firmware/action_2_100\t%lx %lx\n", s, ret); }
    h[0] = ACPI; h[1] = 0; h[2] = 0; h[3] = 0; ret = 0xabcd;
    { LONG s = q(76, b, 16, &ret); printf("Firmware/acpi_list\t%lx %d\n", s, ret > 16); }
    return 0;
}
