// SPDX-License-Identifier: MIT
// 据 [MS-FSCC]、[MS-FSA] FileNormalizedNameInformation。第 48 类先改第一个名字，
// 再反过来改第二个、删除，与第 9 类比。第一组即使内容与预期不同也要收第二组。
#define main first_name
#include "../normalized.c"
#undef main
#define main second_name
#include "../normname.c"
#undef main

int main(void)
{
    int first = first_name();
    int second = second_name();
    return first | (second << 2);
}
