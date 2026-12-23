// SPDX-License-Identifier: MIT
// 像素着色器出的类型和画布的格式对不上：小数画到整数的画布、整数画到小数的画布、有符号画到无符号的
[RootSignature("")]
float4 vs_cross(uint i : SV_VertexID) : SV_Position { return float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0, 1); }
float4 ps_cross_float() : SV_Target { return float4(1, 2.5, -3, 0.25); }
uint4 ps_cross_uint() : SV_Target { return uint4(1, 0x3f000000, 300, 7); }
int4 ps_cross_int() : SV_Target { return int4(-1, 2, 300, -7); }
