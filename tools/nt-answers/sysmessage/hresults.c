// SPDX-License-Identifier: MIT
// 库：无。FormatMessageW(FROM_SYSTEM)：每个设施号里哪些 HRESULT 查得到字。号据 [MS-ERREF] 2.1 和公开的 winerror.h。
// 只印有无（连着有的写成 起-止），不印文字。
#include <windows.h>
#include <stdio.h>

static int has(DWORD id)
{
    static WCHAR s[4096];
    return FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, id, 0, s, 4096, NULL) != 0;
}

static void scan(DWORD top, DWORD last)
{
    DWORD from = 0;
    int run = 0, any = 0;
    for (DWORD code = 0; code <= last + 1; ++code)
    {
        int now = code <= last && has(top + code);
        if (now && !run) from = code;
        if (!now && run)
        {
            if (!any++) printf("Hresult/%08lx", top);
            if (from == code - 1) printf(" %lx", from);
            else printf(" %lx-%lx", from, code - 1);
        }
        run = now;
    }
    if (any) puts("");
}

int main(void)
{
    for (DWORD facility = 0; facility < 0x100; ++facility) if (facility != 7) scan(0x80000000 | facility << 16, 0x7fff);
    static const DWORD more[] = {0x876, 0x87a, 0x87b, 0x87c, 0x87d, 0x87e, 0x87f, 0x880, 0x881, 0x882, 0x883, 0x884, 0x885, 0x886, 0x887,
                                 0x888, 0x889, 0x890, 0x891, 0x898, 0x899, 0x89a, 0x8a0, 0x8af, 0x100, 0x101, 0x102, 0x200, 0x201, 0x300, 0x400, 0x401, 0x500, 0x501};
    for (unsigned i = 0; i < sizeof more / sizeof *more; ++i) scan(0x80000000 | more[i] << 16, 0x7fff);
    // 成功的一边和 NTSTATUS 的一边
    static const DWORD good[] = {0, 3, 4, 8, 9, 0xb, 0x87a};
    for (unsigned i = 0; i < sizeof good / sizeof *good; ++i) if (good[i]) scan(good[i] << 16, 0x7fff);
    scan(0xc0000000, 0x7fff);
    scan(0x40000000, 0x7fff);
    scan(0xc00d0000, 0x7fff);
    scan(0xc0000000 | 0x22 << 16, 0x7fff);
    // 设施号下的后一半：类型库、事务
    scan(0x80028000, 0x7fff); scan(0x80038000, 0x7fff); scan(0x80048000, 0x7fff); scan(0x80098000, 0x7fff); scan(0x80418000, 0x7fff); scan(0x88908000, 0x7fff);
    return 0;
}
