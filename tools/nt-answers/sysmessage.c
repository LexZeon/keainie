/* SPDX-License-Identifier: MIT
 * 文档「FormatMessageW」：系统表，忽略插入项，不带末尾的零，按 UTF-16 单元计。
 * 每行从左边的号起，0 是没有，正数是长度，长度*次数是连续相同。绝不印正文。
 * 每行至多 64 段，共至多 313 行加 END。 */
#include <windows.h>
#include <stdio.h>

static DWORD length(DWORD id)
{
    WCHAR *s=NULL;
    DWORD n=FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM |
                           FORMAT_MESSAGE_IGNORE_INSERTS,NULL,id,0,(WCHAR *)&s,0,NULL);
    if (s) LocalFree(s);
    return n;
}
int main(void)
{
    DWORD start=0, last=length(0), segments=0;
    for (DWORD id=1; id<=20001; id++) {
        DWORD n=id<=20000 ? length(id) : 0;
        if (id<=20000 && n==last) continue;
        if (!(segments%64)) printf("系统字数/%lu\t",start);
        else putchar(' ');
        printf("%lu",last);
        if (id-start>1) printf("*%lu",id-start);
        if (!(++segments%64) || id==20001) putchar('\n');
        last=n;
        start=id;
    }
    puts("END");
    return 0;
}
