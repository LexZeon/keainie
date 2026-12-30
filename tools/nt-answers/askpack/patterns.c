// SPDX-License-Identifier: MIT
// FindFirstFileExW。九种掩码分别查 Standard 和 Basic，另比扩展前缀。
#include "edges.h"

static int cases(void)
{
    masks();
    long_path();
    return 0;
}

int main(void) { return isolated(cases); }
