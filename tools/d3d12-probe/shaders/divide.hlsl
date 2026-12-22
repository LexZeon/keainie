// SPDX-License-Identifier: MIT
// 标了 precise 的除法在边角上答什么（v5-70）：除数极大、极小、是 0、是无穷，和随手一千多对平常的数。数从缓冲里读，编译的时候不知道。
// 用 dxc 编：-T cs_6_0 -E cs_main
#define RS "UAV(u0)"
RWByteAddressBuffer data : register(u0);

[RootSignature(RS)]
[numthreads(64, 1, 1)]
void cs_main(uint t : SV_DispatchThreadID)
{
    float a = asfloat(data.Load(t * 12)), b = asfloat(data.Load(t * 12 + 4));
    precise float q = a / b;
    data.Store(t * 12 + 8, isnan(q) ? 0x7fc00000 : asuint(q)); // NaN 是哪一种不比
}
