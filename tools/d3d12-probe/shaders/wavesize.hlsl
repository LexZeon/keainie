// SPDX-License-Identifier: MIT
// 着色器自己要几条道一个波（[WaveSize]，着色器模型 6.6，v5-75）。W 是要几条
// dxc -T cs_6_6 -E cs_main -D W=<几条>
RWStructuredBuffer<uint> o : register(u0);
[RootSignature("UAV(u0)")]
[WaveSize(W)]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    if (id.x == 0) o[0] = WaveGetLaneCount();
}
