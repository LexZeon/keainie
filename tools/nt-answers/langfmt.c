/* SPDX-License-Identifier: MIT
 * 微软 GetDateFormatEx、GetNumberFormatEx、GetCurrencyFormatEx、GetUserDefaultLocaleName。
 * 同一日期和十进制串，先问用户默认值，再指定各地区。输出 UTF-8，保留空格和方向符。
 * 格式依据和许可见 docs/research/lang.md。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

static int row(const WCHAR *name)
{
    SYSTEMTIME day = {2026, 3, 0, 7, 0, 0, 0, 0};
    WCHAR date[96], number[96], money[96], user[LOCALE_NAME_MAX_LENGTH];
    char out[4][384];
    if (!GetUserDefaultLocaleName(user, LOCALE_NAME_MAX_LENGTH) ||
        !GetDateFormatEx(name, DATE_SHORTDATE, &day, NULL, date, 96, NULL) ||
        !GetNumberFormatEx(name, 0, L"1234567.89", NULL, number, 96) ||
        !GetCurrencyFormatEx(name, 0, L"1234567.89", NULL, money, 96)) return 1;
    const WCHAR *fields[] = {name ? name : user, date, number, money};
    for (int i = 0; i < 4; i++)
        if (!WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, fields[i], -1, out[i], sizeof(out[i]), NULL, NULL))
            return 1;
    printf("%s%s\t%s\t%s\t%s\n", name ? "" : "*", out[0], out[1], out[2], out[3]);
    return 0;
}

int main(void)
{
    const WCHAR *regions[] = {
        L"zh-CN", L"en-US", L"zh-TW", L"ja-JP", L"ko-KR", L"fr-FR", L"de-DE", L"es-ES", L"pt-BR", L"it-IT",
        L"nl-NL", L"sv-SE", L"da-DK", L"nb-NO", L"fi-FI", L"pl-PL", L"cs-CZ", L"hu-HU", L"ro-RO", L"el-GR",
        L"ru-RU", L"uk-UA", L"tr-TR", L"ar-EG", L"he-IL", L"hi-IN", L"th-TH", L"vi-VN", L"id-ID", L"ms-MY"
    };
    if (row(LOCALE_NAME_USER_DEFAULT)) return 1;
    for (unsigned i = 0; i < sizeof(regions)/sizeof(*regions); i++)
        if (row(regions[i])) return 1;
    return 0;
}
