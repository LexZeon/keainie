// SPDX-License-Identifier: MIT
// NtQueryDirectoryFile。fclasses 只问 0～9 和 4096，这八类还缺分界和编号位置。
#include "edges.h"

static int cases(void)
{
    directory();
    return 0;
}

int main(void) { return isolated(cases); }
