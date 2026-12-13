/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* 测 API 集合表用的 dll（ADR 0165）：只有一个 .apiset 节，开头照 Wine 的 API_SET_NAMESPACE（include/apiset.h）摆
 * Version、Size、Flags、Count，后面再留一些地方，Size 比整个节小。 */
struct head {
    unsigned int version, size, flags, count;
    unsigned char rest[48];
};

__attribute__((section(".apiset"), used)) const struct head api_sets = {6, 16, 0, 0, {0}};

int entry(void) { return 1; }
