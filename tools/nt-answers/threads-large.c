// SPDX-License-Identifier: LGPL-2.1-or-later
// 写了 LARGE_ADDRESS_AWARE 的 32 位程序用得到的最高地址（threads.c 的 most）。
// 编：i686-w64-mingw32-gcc -O1 threads-large.c -Wl,--large-address-aware
#define BIG
#include "threads.c"
