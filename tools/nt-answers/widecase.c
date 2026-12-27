// SPDX-License-Identifier: LGPL-2.1-or-later
/* 不分大小写比宽字符：_wcsicmp、_wcsnicmp、towlower、towupper 在 C 语言环境和几种语言环境里怎么答（真 Windows 的答案在
 * widecase/）。每个字都比一遍，答案收成几个数：变了的字有几个、摘要是多少。 */
#include <locale.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

static unsigned mix(unsigned sum, unsigned value) { return (sum ^ value) * 16777619u; }

static void all(const char *where)
{
    unsigned lower = 2166136261u, upper = 2166136261u, same = 2166136261u, lowered = 0, uppered = 0, twins = 0, c;
    printf("%s\t英文字母", where);
    for (c = 'A'; c <= 'Z'; c++)
        if (towlower((wint_t)c) != c + 32 || towupper((wint_t)(c + 32)) != c) printf(" %c", c);
    printf("\n");
    for (c = 1; c < 0x10000; c++) {
        WCHAR one[2] = { (WCHAR)c, 0 }, other[2] = { (WCHAR)towupper((wint_t)c), 0 };
        unsigned l = towlower((wint_t)c), u = towupper((wint_t)c);
        lowered += l != c, uppered += u != c, lower = mix(lower, l), upper = mix(upper, u);
        twins += c != other[0] && !_wcsicmp(one, other);
        same = mix(same, (unsigned)_wcsicmp(one, other));
        if (c < 0x100) { WCHAR k[2] = { 'k', 0 }; same = mix(same, (unsigned)_wcsicmp(one, k)); }
    }
    printf("%s\t变小写 %u %08x\n%s\t变大写 %u %08x\n%s\t和自己的大写一样 %u %08x\n", where, lowered, lower, where, uppered, upper,
           where, twins, same);
}
static void pair(const char *where, const char *what, const WCHAR *a, const WCHAR *b)
{
    printf("%s\t%s\t%d %d", where, what, _wcsicmp(a, b), _wcsicmp(b, a));
    for (size_t n = 0; n < 5; n++) printf(" %d", _wcsnicmp(a, b, n));
    printf("\n");
}
static void pairs(const char *where)
{
    pair(where, "一样", L"Abc", L"Abc");
    pair(where, "只差大小写", L"ABCd", L"abcD");
    pair(where, "短的", L"ab", L"abc");
    pair(where, "空的", L"", L"");
    pair(where, "空的和 a", L"", L"a");
    pair(where, "下划线在大小写中间", L"_", L"A");
    pair(where, "方括号和大写", L"[", L"Z");
    pair(where, "I 和 i", L"I", L"i");
    pair(where, "I 和没点的 i", L"I", L"\u0131");
    pair(where, "带点的 I 和 i", L"\u0130", L"i");
    pair(where, "开尔文和 k", L"\u212a", L"k");
    pair(where, "埃和 å", L"\u212b", L"\u00e5");
    pair(where, "É 和 é", L"\u00c9", L"\u00e9");
    pair(where, "Я 和 я", L"a\u042f", L"A\u044f");
    pair(where, "汉字", L"\u5b57\u4f53", L"\u5b57\u4f54");
    pair(where, "全角 A 和 a", L"\uff21", L"\uff41");
    pair(where, "代理对", L"\xd801\xdc00", L"\xd801\xdc28");
    pair(where, "ß 和 ss", L"\u00df", L"ss");
    pair(where, "é 和 z", L"\u00e9", L"z");
}
int main(void)
{
    static const char *const names[] = { "C", "", "en-US", "tr-TR", "zh-CN", ".UTF8", "de-DE" };
    static const char *const labels[] = { "C", "系统的", "en-US", "tr-TR", "zh-CN", ".UTF8", "de-DE" };
    SetConsoleOutputCP(65001);
    all("一开始");
    for (int i = 0; i < 7; i++) {
        printf("%s\t设得上\t%d\n", labels[i], setlocale(LC_ALL, names[i]) != NULL);
        all(labels[i]);
        pairs(labels[i]);
    }
    return 0;
}
