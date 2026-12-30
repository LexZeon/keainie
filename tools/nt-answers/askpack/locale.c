// SPDX-License-Identifier: MIT
// 据 GetNumberFormatEx、GetCurrencyFormatEx。分别问三地分组与金额，逐个印 UTF-16
// 码元，保留空格、方向符和顺序。不取当前账号的默认格式，不输出日期或原文。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

int main(void)
{
    const WCHAR *regions[] = {L"ar-EG", L"he-IL", L"fr-FR"};
    int failed = 0;
    for (int i = 0; i < 3; ++i) {
        for (int money = 0; money <= 1; ++money) {
            WCHAR out[96];
            int n = money ? GetCurrencyFormatEx(regions[i], 0, L"1234567.89", NULL, out, 96)
                          : GetNumberFormatEx(regions[i], 0, L"1234567.89", NULL, out, 96);
            DWORD err = n ? 0 : GetLastError();
            printf("Locale/%ls_%s e=%lu", regions[i], money ? "money" : "number", err);
            for (int j = 0; j + 1 < n; ++j) printf(" %04x", (unsigned)out[j]);
            puts("");
            if (!n) failed = 1;
        }
    }
    return failed;
}
