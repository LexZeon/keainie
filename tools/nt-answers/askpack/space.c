// SPDX-License-Identifier: MIT
// 据 FSCTL_SET_SPARSE、FSCTL_QUERY_ALLOCATED_RANGES、SetFileInformationByHandle
// 和 FILE_COMPRESSION_INFO。稀疏区、优先级、缩短分配和三种文件长度共七问。
#include "edges.h"
#define main compressed
#include "../compressioninfo.c"
#undef main

static int cases(void)
{
    sparse();
    settings();
    return compressed();
}

int main(void) { return isolated(cases); }
