// SPDX-License-Identifier: MIT
// 多重采样（v5-75）：计算着色器一个采样点一个采样点地读多重采样纹理；像素着色器按采样点跑（SV_SampleIndex），每个点出不同的颜色。
// dxc -T cs_6_0 -E cs_count / -T ps_6_0 -E ps_each
#define RootSig "DescriptorTable(SRV(t0)), UAV(u0)"
Texture2DMS<float4> t : register(t0);
RWStructuredBuffer<uint> o : register(u0);
[RootSignature(RootSig)]
[numthreads(8, 8, 1)]
void cs_count(uint3 id : SV_DispatchThreadID)
{
    uint w, h, n;
    t.GetDimensions(w, h, n);
    for (uint s = 0; s < n && s < 4; s++) {
        if (t.Load(int2(id.xy), s).x > 0.5) {
            InterlockedAdd(o[s], 1);
            InterlockedAdd(o[4 + s], id.x + id.y * 64);
        }
    }
    if (id.x == 0 && id.y == 0) {
        o[8] = w;
        o[9] = h;
        o[10] = n;
    }
}
struct Varying {
    float4 position : SV_Position;
    float4 color : COLOR;
};
float4 ps_each(Varying v, uint s : SV_SampleIndex) : SV_Target
{
    return float4(v.color.x * (s + 1) * 0.25, s == 1, frac(v.position.x), 1);
}
