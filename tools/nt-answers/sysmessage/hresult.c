/* SPDX-License-Identifier: MIT
 * 号据 [MS-ERREF] 2.1.1 HRESULT Values。照 FormatMessageW 文档查系统表，
 * 每行从左边的十六进制号起，每个号一位。只问有没有字，不印消息原文。 */
#include <windows.h>
#include <stdio.h>

static const struct { DWORD first, last; } ranges[] = {
    {0x8000000a, 0x8000000a},
    {0x80004002, 0x80004004},
    {0x80004006, 0x8000400a},
    {0x80004012, 0x8000402a},
    {0x8000ffff, 0x8000ffff},
    {0x80010001, 0x80010010},
    {0x80010012, 0x80010012},
    {0x80010100, 0x80010101},
    {0x80010103, 0x80010114},
    {0x80010117, 0x8001011f},
    {0x80020001, 0x80020001},
    {0x80020003, 0x80020013},
    {0x80030001, 0x80030006},
    {0x80030008, 0x80030009},
    {0x80030012, 0x80030013},
    {0x80030019, 0x80030019},
    {0x8003001d, 0x8003001e},
    {0x80030020, 0x80030021},
    {0x80030050, 0x80030050},
    {0x80030057, 0x80030057},
    {0x80030070, 0x80030070},
    {0x800300fb, 0x80030105},
    {0x80030109, 0x80030109},
    {0x80030111, 0x80030111},
    {0x80040110, 0x80040112},
    {0x80040150, 0x80040156},
    {0x800401f0, 0x800401ff},
    {0x80080001, 0x80080006},
    {0x80080008, 0x80080008},
    {0x80090300, 0x80090311},
    {0x80090316, 0x80090318},
    {0x80090320, 0x80090322},
    {0x80090324, 0x80090329},
    {0x80090330, 0x80090343},
    {0x80090345, 0x80090349},
    {0x80090350, 0x8009035b},
    {0x8009035d, 0x8009035f},
    {0x80092004, 0x80092005},
    {0x80092010, 0x80092014},
    {0x80096001, 0x80096005},
    {0x80096010, 0x80096010},
    {0x800b0001, 0x800b0004},
    {0x800b0101, 0x800b0114},
};

int main(void)
{
    for (unsigned i = 0; i < sizeof(ranges) / sizeof(ranges[0]); ++i) {
        printf("%08lX\t", ranges[i].first);
        for (DWORD id = ranges[i].first; id <= ranges[i].last; ++id) {
            WCHAR *s = NULL;
            DWORD n = FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM |
                                     FORMAT_MESSAGE_IGNORE_INSERTS, NULL, id, 0, (WCHAR *)&s, 0, NULL);
            putchar(n && s && *s ? '1' : '0');
            if (s) LocalFree(s);
        }
        putchar('\n');
    }
    puts("END");
    return 0;
}
