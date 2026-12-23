// SPDX-License-Identifier: MIT
// flow.py 把翻出来的 Metal 着色语言当 C++ 编时用的：补上流程那几样用得到的名字，不多补
#pragma once
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <unistd.h>

typedef unsigned uint;
template <class T, int n> using vec = T __attribute__((ext_vector_type(n)));
typedef vec<uint, 2> uint2;
typedef vec<uint, 3> uint3;
typedef vec<uint, 4> uint4;
typedef vec<int, 4> int4;
typedef vec<float, 4> float4;
template <class T, class F> T as_type(F from)
{
    static_assert(sizeof(T) == sizeof(F));
    T to;
    memcpy(&to, &from, sizeof to);
    return to;
}
inline uint min(uint a, uint b) { return a < b ? a : b; }
#define device
#define thread
#define constant const
#define kernel static

// 几号线程各跑一遍，写下的每一格打出来；转不完的 5 秒就停
inline void each(int which, void (*go)(uint *, uint))
{
    static uint buffer[20000];
    for (uint t : { 0u, 1u, 2u, 3u, 5u }) {
        memset(buffer, 0xee, sizeof buffer);
        alarm(5);
        go(buffer, t);
        int count = 20000;
        while (count && buffer[count - 1] == 0xeeeeeeee) count--;
        printf("%d %u", which, t);
        for (int i = 0; i < count; i++) printf(" %x", buffer[i]);
        printf("\n");
    }
}
