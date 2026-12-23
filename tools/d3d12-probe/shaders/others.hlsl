// SPDX-License-Identifier: MIT
// 别家编译器出的 DXIL 里才有的指令（others_*.ll）的底子：读三个数、写几个数
ByteAddressBuffer given : register(t0);
RWByteAddressBuffer said : register(u0);
[numthreads(1, 1, 1)] void main(uint3 id : SV_DispatchThreadID)
{
    uint4 v = given.Load4(id.x * 16);
    said.Store4(id.x * 32, uint4(mad(v.x, v.y, v.z), (uint)mad((int)v.x, (int)v.y, (int)v.z), firstbithigh(v.x), v.w));
    said.Store4(id.x * 32 + 16, uint4(countbits(v.x), v.y, v.z, v.w));
}
