// SPDX-License-Identifier: MIT
// [MS-ERREF] 2.1.1 和 FormatMessageW。沿用 hresult.c 的号段，以高位归成十问，
// 每段保留起号，不跨洞补位。只印有无，不收系统消息文字。
#define main all_codes
#include "../sysmessage/hresult.c"
#undef main

int main(void)
{
    const DWORD groups[] = {0x80000, 0x80010, 0x80020, 0x80030, 0x80040,
                            0x80080, 0x80090, 0x80092, 0x80096, 0x800b0, 0x800c0};
    unsigned i = 0, total = 0;
    for (unsigned g = 0; g < 10; ++g) {
        printf("Message/%lx", groups[g]);
        while (i < sizeof ranges / sizeof *ranges && (ranges[i].first >> 12) < groups[g+1]) {
            printf(" %08lx=", ranges[i].first);
            for (DWORD id = ranges[i].first; id <= ranges[i].last; ++id) {
                WCHAR *s = NULL;
                DWORD n = FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM |
                                         FORMAT_MESSAGE_IGNORE_INSERTS, NULL, id, 0, (WCHAR *)&s, 0, NULL);
                putchar(n && s && *s ? '1' : '0');
                if (s) LocalFree(s);
                total++;
            }
            i++;
        }
        puts("");
    }
    return total != 270;
}
