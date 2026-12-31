// 着色器拼接器（公开接口 ID3D11Linker、ID3D11FunctionLinkingGraph）：几段事先编好的函数在运行时连成一个着色器。
// 库是拿下面那几段自己写的 HLSL 在真 Windows 上用 D3DCompile 编的，原样嵌在这里，两边用同一份；拼好以后真的画一遍，读像素。
// SPDX-License-Identifier: MIT
#include <windows.h>
#include <d3d11.h>
#include <d3d11shader.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#ifndef D3D_RETURN_PARAMETER_INDEX
#define D3D_RETURN_PARAMETER_INDEX (-1)
#endif
/* pixel_lib：
cbuffer C : register(b0) { float4 k; float2 off; float4 many[4]; };
Texture2D t : register(t0); Texture2D t2 : register(t1); SamplerState s : register(s0);
export float4 Pick(float2 uv) { return t.Sample(s, uv); }
export float4 Pick2(float2 uv) { return t2.SampleLevel(s, uv, 0); }
export float4 Tint(float4 c, float a) { return c * k * a; }
export float2 Move(float2 uv) { return uv + off; }
export void Two(in float2 a, out float3 b, inout float c) { b = a.xyx * c; c = a.x; }
export float4 Same(float4 c) { return c; }
export float One(float a) { return a * 0.5; }
export float4 Early(float4 c, float a) { [branch] if (a > 0.5) { c.x = a; return c; } c = c * c + many[0]; [branch] if (c.y > 0.25) return c.yxzw; return c + 0.125; }
export float4 Seek(float2 uv, int n) { [loop] for (int i = 0; i < 8; i++) { [loop] for (int j = 0; j < 4; j++) { [branch] if (i * j + uv.x > n) return float4(i / 8.0, j / 4.0, uv); } } return float4(uv, 1, 1); }
export float4 Many(int i) { return many[i]; }
static const float4 table[4] = { {0.1, 0.2, 0.3, 0.4}, {0.5, 0.6, 0.7, 0.8}, {0.9, 0.25, 0.35, 0.45}, {0.55, 0.65, 0.75, 0.85} };
export float4 Table(int i) { return table[i]; }
static const float4 other[3] = { {1, 0, 0, 1}, {0, 1, 0, 0.5}, {0, 0, 1, 0.25} };
export float4 Table2(int i) { return other[i]; }
export float4 Heap(float2 uv, int i) { float4 x[3]; x[0] = uv.xyxy; x[1] = uv.yxyx * 0.5; x[2] = uv.xxyy * 0.25; x[i] = x[i] + 0.125; return x[2 - i] + x[i]; }
export int Whole(float2 uv) { return (int)(uv.x * 3); }
export float4 Lines(float2x4 m, float2 a) { return m[0] * a.x + m[1] * a.y; }
export float2x4 Rows(float4 c) { return float2x4(c, c.wzyx); }
export float4 Pair(float4 a, float4 b) { return a * 0.5 + b * 0.25; }
   corner_lib：
cbuffer V : register(b0) { float4 scale; float4 shift; };
export float4 Place(float2 p) { return float4(p * scale.xy + shift.xy, 0, 1); }
export float2 Turn(float2 uv) { return uv.yx; }
export float4 Corner(uint id) { return float4(id & 1, id >> 1, 0.5, 1); }
   five_lib：
struct Item { float4 c; uint n; }; StructuredBuffer<Item> items : register(t0); RWStructuredBuffer<uint> tally : register(u1); Texture2D<float> g : register(t1); SamplerState s : register(s0);
export float4 Item5(uint i) { return items[i].c * (items[i].n + 1); }
export float4 Gather5(float2 uv) { return g.GatherRed(s, uv); }
export float Tally(float a) { uint was; InterlockedAdd(tally[1], 1, was); return a; }
   nine_lib：
cbuffer N : register(b0) { float4 k; }; Texture2D t : register(t0); SamplerState s : register(s0);
export float4 Pick9(float2 uv) { return t.Sample(s, uv); }
export float4 Tint9(float4 c, float a) { return c * k * a; }
*/
static const DWORD pixel_lib[3092] = { /* lib_4_0 */
0x43425844,0x88a9a671,0xf7091c0c,0x604be232,0x620ca61c,1,0x304e,0x12,0x68,0x2b0,0x508,0x8a0,0xbd4,0xe44,0x101c,0x11fc,0x1644,0x1a60,0x1db0,0x1ff0,0x2224,0x257c,0x277c,0x2a8c,
0x2cc4,0x2f28,0x4642494c,0x240,0x43425844,0xe37b8789,0x6f69952d,0x175150f1,0xc19fa965,1,0x240,4,0x30,0xe0,0x158,0x1c4,0x46454452,0xa8,0,0,2,0x3c,0x4c460400,0x8100,
0x80,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7c,3,0,0,0,0,1,1,0x7e,2,5,4,0xffffffff,0,1,
0xd,0x740073,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,8,0x68,0,3,1,1,4,0,2,
0xffffffff,0xffffffff,0,0,0x6d,0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0x6b636950,0x767500,0x52444853,0x64,0xfff00040,0x19,0x300005a,0x106000,
0,0x4001858,0x107000,0,0x5555,0x300005f,0x101032,0,0x3000065,0x1020f2,0,0x9000045,0x1020f2,0,0x101046,0,0x107e46,0,0x106000,0,0x100003e,0x54415453,0x74,2,
0,0,2,0,0,0,1,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,
0,0,0,0,0x4642494c,0x250,0x43425844,0x87531e29,0x12113016,0x11b48a9,0x455304a3,1,0x250,4,0x30,0xe4,0x160,0x1d4,0x46454452,0xac,0,0,2,0x3c,
0x4c460400,0x8100,0x81,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7c,3,0,0,0,0,1,1,0x7e,2,5,4,0xffffffff,
1,1,0xd,0x32740073,0x63694d00,0x6f736f72,0x28207466,0x48202952,0x204c534c,0x64616853,0x43207265,0x69706d6f,0x2072656c,0x312e3031,0xababab00,0x3053464c,0x74,2,8,0x68,0,3,1,1,
4,0,2,0xffffffff,0xffffffff,0,0,0x6e,0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0x6b636950,0x76750032,0xababab00,0x52444853,0x6c,
0xfff00040,0x1b,0x300005a,0x106000,0,0x4001858,0x107000,1,0x5555,0x300005f,0x101032,0,0x3000065,0x1020f2,0,0xb000048,0x1020f2,0,0x101046,0,0x107e46,1,0x106000,0,
0x4001,0,0x100003e,0x54415453,0x74,2,0,0,2,0,0,0,1,0,0,0,0,0,0,0,1,0,0,0,
0,0,0,0,0,0,0,0,0,0,0x4642494c,0x390,0x43425844,0x2beb35f3,0xffd33a26,0xb04cba62,0x220c6ea1,1,0x390,4,0x30,0x1dc,0x288,0x314,
0x46454452,0x1a4,1,0x60,1,0x3c,0x4c460400,0x8100,0x17c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x5c,0,0,0,0,0,1,
1,0xabab0043,0x5c,3,0x78,0x60,0,0,0xf0,0,0x10,2,0xfc,0,0xffffffff,0,0xffffffff,0,0x120,0x10,8,0,0x12c,0,
0xffffffff,0,0xffffffff,0,0x150,0x20,0x40,0,0x158,0,0xffffffff,0,0xffffffff,0,0x6c66006b,0x3474616f,0xababab00,0x30001,0x40001,0,0,0,0,0,
0,0xf2,0x66666f,0x616f6c66,0xab003274,0x30001,0x20001,0,0,0,0,0,0,0x124,0x796e616d,0xababab00,0x30001,0x40001,4,0,0,0,0,0,
0xf2,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0xa4,3,8,0x98,0,3,1,1,4,0,2,0xffffffff,
0xffffffff,0,0,0x9d,0,3,1,1,4,0,1,0,0,0xffffffff,0xffffffff,0x9f,0,3,0,1,1,0,1,1,
0,0xffffffff,0xffffffff,0x746e6954,0x61006300,0xababab00,0x52444853,0x84,0xfff00040,0x21,0x4000059,0x208e46,0,1,0x300005f,0x1010f2,0,0x300005f,0x101012,1,0x3000065,0x1020f2,0,0x2000068,
1,0x8000038,0x1000f2,0,0x101e46,0,0x208e46,0,0,0x7000038,0x1020f2,0,0x100e46,0,0x101006,1,0x100003e,0x54415453,0x74,3,1,0,3,2,
0,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,
0x4642494c,0x32c,0x43425844,0x96b39d88,0x2f27a467,0x12d411b9,0xac993118,1,0x32c,4,0x30,0x1dc,0x254,0x2b0,0x46454452,0x1a4,1,0x60,1,0x3c,0x4c460400,0x8100,0x17c,0x31314452,
0x3c,0x18,0x20,0x28,0x24,0xc,0,0x5c,0,0,0,0,0,1,1,0xabab0043,0x5c,3,0x78,0x60,0,0,0xf0,0,
0x10,0,0xfc,0,0xffffffff,0,0xffffffff,0,0x120,0x10,8,2,0x12c,0,0xffffffff,0,0xffffffff,0,0x150,0x20,0x40,0,0x158,0,
0xffffffff,0,0xffffffff,0,0x6c66006b,0x3474616f,0xababab00,0x30001,0x40001,0,0,0,0,0,0,0xf2,0x66666f,0x616f6c66,0xab003274,0x30001,0x20001,0,0,0,
0,0,0,0x124,0x796e616d,0xababab00,0x30001,0x40001,4,0,0,0,0,0,0xf2,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,
0x312e30,0x3053464c,0x70,2,8,0x68,0,3,1,1,2,0,2,0xffffffff,0xffffffff,0,0,0x6d,0,3,1,1,2,0,
1,0,0,0xffffffff,0xffffffff,0x65766f4d,0x767500,0x52444853,0x54,0xfff00040,0x15,0x4000059,0x208e46,0,2,0x300005f,0x101032,0,0x3000065,0x102032,0,0x8000000,0x102032,0,
0x101046,0,0x208046,0,1,0x100003e,0x54415453,0x74,2,0,0,2,1,0,0,1,0,0,0,0,0,0,0,0,
0,0,0,0,0,0,0,0,0,0,0,0,0,0x4642494c,0x268,0x43425844,0xd6f315f7,0x6ce1ecd,0x8a7d30fd,0xfe0bdf25,1,0x268,4,0x30,
0x9c,0x178,0x1ec,0x46454452,0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,
0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0xd4,4,8,0xc8,0,0,0,0,0,0,0,0xffffffff,0xffffffff,0xffffffff,0xffffffff,0xcc,0,
3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0xce,0,3,1,1,3,0,2,0xffffffff,0xffffffff,0,0,0xd0,0,
3,0,1,1,0,3,1,0,1,0,0x6f7754,0x620061,0xabab0063,0x52444853,0x6c,0xfff00040,0x1b,0x300005f,0x101032,0,0x300005f,0x101012,1,0x3000065,
0x102072,0,0x3000065,0x102012,1,0x7000038,0x102072,0,0x101046,0,0x101006,1,0x5000036,0x102012,1,0x10100a,0,0x100003e,0x54415453,0x74,3,0,0,4,
1,0,0,1,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,
0,0x4642494c,0x1d0,0x43425844,0x101d60c0,0x90ff1c3e,0xba7ba89d,0x9f581c98,1,0x1d0,4,0x30,0x9c,0x114,0x154,0x46454452,0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,
0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,8,0x68,0,
3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x6d,0,3,1,1,4,0,1,0,0,0xffffffff,0xffffffff,0x656d6153,0xab006300,
0x52444853,0x38,0xfff00040,0xe,0x300005f,0x1010f2,0,0x3000065,0x1020f2,0,0x5000036,0x1020f2,0,0x101e46,0,0x100003e,0x54415453,0x74,2,0,0,2,0,0,
0,1,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,0,0x4642494c,
0x1d8,0x43425844,0xf79f16e9,0xde661a8a,0x9348e5d4,0xb1041b53,1,0x1d8,4,0x30,0x9c,0x114,0x15c,0x46454452,0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,
0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,8,0x68,0,3,0,
1,1,0,2,0xffffffff,0xffffffff,0,0,0x6c,0,3,0,1,1,0,1,0,0,0xffffffff,0xffffffff,0x656e4f,0xabab0061,0x52444853,0x40,
0xfff00040,0x10,0x300005f,0x101012,0,0x3000065,0x102012,0,0x7000038,0x102012,0,0x10100a,0,0x4001,0x3f000000,0x100003e,0x54415453,0x74,2,0,0,2,1,0,
0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0x4642494c,
0x440,0x43425844,0xdeebdfbb,0xc2743cd1,0xc1bddca,0xeb31af4b,1,0x440,4,0x30,0x1dc,0x288,0x3c4,0x46454452,0x1a4,1,0x60,1,0x3c,0x4c460400,0x8100,0x17c,0x31314452,0x3c,
0x18,0x20,0x28,0x24,0xc,0,0x5c,0,0,0,0,0,1,1,0xabab0043,0x5c,3,0x78,0x60,0,0,0xf0,0,0x10,
0,0xfc,0,0xffffffff,0,0xffffffff,0,0x120,0x10,8,0,0x12c,0,0xffffffff,0,0xffffffff,0,0x150,0x20,0x40,2,0x158,0,0xffffffff,
0,0xffffffff,0,0x6c66006b,0x3474616f,0xababab00,0x30001,0x40001,0,0,0,0,0,0,0xf2,0x66666f,0x616f6c66,0xab003274,0x30001,0x20001,0,0,0,0,
0,0,0x124,0x796e616d,0xababab00,0x30001,0x40001,4,0,0,0,0,0,0xf2,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,
0x3053464c,0xa4,3,8,0x98,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x9e,0,3,1,1,4,0,1,
0,0,0xffffffff,0xffffffff,0xa0,0,3,0,1,1,0,1,1,0,0xffffffff,0xffffffff,0x6c726145,0x630079,0xabab0061,0x52444853,0x134,0xfff00040,0x4d,0x4000059,
0x208e46,0,3,0x300005f,0x1010f2,0,0x300005f,0x101012,1,0x3000065,0x1020f2,0,0x2000068,2,0x7000031,0x100012,0,0x4001,0x3f000000,0x10100a,1,0x304001f,0x10000a,0,
0x5000036,0x102012,0,0x10100a,1,0x5000036,0x1020e2,0,0x101e56,0,0x100003e,0x1000015,0xa000032,0x1000f2,0,0x101e46,0,0x101e46,0,0x208e46,0,2,0x7000031,0x100012,
1,0x4001,0x3e800000,0x10001a,0,0x304001f,0x10000a,1,0x5000036,0x1020f2,0,0x100e16,0,0x100003e,0x1000015,0xa000000,0x1020f2,0,0x100e46,0,0x4002,0x3e000000,0x3e000000,0x3e000000,
0x3e000000,0x100003e,0x54415453,0x74,0xe,2,0,3,4,0,0,3,2,0,0,0,0,0,0,0,0,0,0,3,
0,0,0,0,0,0,0,0,0,0x4642494c,0x414,0x43425844,0x813abbcb,0x32f92b28,0xbf3168ca,0x5b53d30b,1,0x414,4,0x30,0x9c,0x148,0x398,0x46454452,
0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,
0x31207265,0x312e30,0x3053464c,0xa4,3,8,0x98,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x9d,0,3,1,1,2,
0,1,0,0,0xffffffff,0xffffffff,0xa0,0,2,0,1,1,0,1,1,0,0xffffffff,0xffffffff,0x6b656553,0x767500,0xabab006e,0x52444853,0x248,0xfff00040,
0x92,0x300005f,0x101032,0,0x300005f,0x101012,1,0x3000065,0x1020f2,0,0x2000068,2,0x500002b,0x100012,0,0x10100a,1,0x5000036,0x100022,0,0x4001,0,0x1000030,0x7000021,
0x100042,0,0x10001a,0,0x4001,8,0x3040003,0x10002a,0,0x500002b,0x100042,0,0x10001a,0,0x7000038,0x100042,0,0x10002a,0,0x4001,0x3e000000,0x5000036,0x100082,0,
0x4001,0,0x1000030,0x7000021,0x100012,1,0x10003a,0,0x4001,4,0x3040003,0x10000a,1,0x8000026,0xd000,0x100012,1,0x10003a,0,0x10001a,0,0x500002b,0x100012,1,
0x10000a,1,0x7000000,0x100012,1,0x10000a,1,0x10100a,0,0x7000031,0x100012,1,0x10000a,0,0x10000a,1,0x304001f,0x10000a,1,0x500002b,0x100012,1,0x10003a,0,
0x7000038,0x102022,0,0x10000a,1,0x4001,0x3e800000,0x5000036,0x1020c2,0,0x101406,0,0x5000036,0x102012,0,0x10002a,0,0x100003e,0x1000015,0x700001e,0x100082,0,0x10003a,0,
0x4001,1,0x1000016,0x700001e,0x100022,0,0x10001a,0,0x4001,1,0x1000016,0x5000036,0x102032,0,0x101046,0,0x8000036,0x1020c2,0,0x4002,0,0,0x3f800000,0x3f800000,
0x100003e,0x54415453,0x74,0x1d,2,0,3,4,5,0,2,3,0,0,0,0,0,0,0,0,0,0,6,0,
4,0,0,0,0,0,0,0,0x4642494c,0x348,0x43425844,0xdd8c46dc,0xaba49bb3,0x82162a58,0x37fc4451,1,0x348,4,0x30,0x1dc,0x254,0x2cc,0x46454452,0x1a4,
1,0x60,1,0x3c,0x4c460400,0x8100,0x17c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x5c,0,0,0,0,0,1,1,0xabab0043,
0x5c,3,0x78,0x60,0,0,0xf0,0,0x10,0,0xfc,0,0xffffffff,0,0xffffffff,0,0x120,0x10,8,0,0x12c,0,0xffffffff,0,
0xffffffff,0,0x150,0x20,0x40,2,0x158,0,0xffffffff,0,0xffffffff,0,0x6c66006b,0x3474616f,0xababab00,0x30001,0x40001,0,0,0,0,0,0,0xf2,
0x66666f,0x616f6c66,0xab003274,0x30001,0x20001,0,0,0,0,0,0,0x124,0x796e616d,0xababab00,0x30001,0x40001,4,0,0,0,0,0,0xf2,0x7263694d,
0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,8,0x68,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,
0,0x6d,0,2,0,1,1,0,1,0,0,0xffffffff,0xffffffff,0x796e614d,0xab006900,0x52444853,0x70,0xfff00040,0x1c,0x4000859,0x208e46,0,6,0x300005f,
0x101012,0,0x3000065,0x1020f2,0,0x2000068,1,0x5000036,0x100012,0,0x10100a,0,0x8000036,0x1020f2,0,0x6208e46,0,2,0x10000a,0,0x100003e,0x54415453,0x74,3,
1,0,2,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,2,0,0,0,0,0,
0,0,0,0,0x4642494c,0x238,0x43425844,0x2e811872,0xc43c5cab,0x290fb5c2,0xce49ebe3,1,0x238,4,0x30,0x9c,0x114,0x1bc,0x46454452,0x64,0,0,0,0x3c,
0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,
8,0x68,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x6e,0,2,0,1,1,0,1,0,0,0xffffffff,
0xffffffff,0x6c626154,0x690065,0x52444853,0xa0,0xfff00040,0x28,0x1835,0x12,0x3dcccccd,0x3e4ccccd,0x3e99999a,0x3ecccccd,0x3f000000,0x3f19999a,0x3f333333,0x3f4ccccd,0x3f666666,0x3e800000,0x3eb33333,0x3ee66666,0x3f0ccccd,0x3f266666,0x3f400000,
0x3f59999a,0x300005f,0x101012,0,0x3000065,0x1020f2,0,0x2000068,1,0x5000036,0x100012,0,0x10100a,0,0x6000036,0x1020f2,0,0x909e46,0x10000a,0,0x100003e,0x54415453,0x74,3,
1,4,2,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,2,0,0,0,0,0,
0,0,0,0,0x4642494c,0x22c,0x43425844,0xe4f23484,0x3761b8c0,0xa0a5e9d6,0xe1f3ec7b,1,0x22c,4,0x30,0x9c,0x118,0x1b0,0x46454452,0x64,0,0,0,0x3c,
0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x74,2,
8,0x68,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x6f,0,2,0,1,1,0,1,0,0,0xffffffff,
0xffffffff,0x6c626154,0x69003265,0xababab00,0x52444853,0x90,0xfff00040,0x24,0x1835,0xe,0x3f800000,0,0,0x3f800000,0,0x3f800000,0,0x3f000000,0,0,0x3f800000,0x3e800000,0x300005f,0x101012,
0,0x3000065,0x1020f2,0,0x2000068,1,0x5000036,0x100012,0,0x10100a,0,0x6000036,0x1020f2,0,0x909e46,0x10000a,0,0x100003e,0x54415453,0x74,3,1,3,2,
0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,2,0,0,0,0,0,0,0,0,
0,0x4642494c,0x350,0x43425844,0x18697986,0x8c4a3f9d,0xf2b118e6,0x678f80e,1,0x350,4,0x30,0x9c,0x148,0x2d4,0x46454452,0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,
0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0xa4,3,8,0x98,0,
3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x9d,0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0xa0,0,
2,0,1,1,0,1,1,0,0xffffffff,0xffffffff,0x70616548,0x767500,0xabab0069,0x52444853,0x184,0xfff00040,0x61,0x300005f,0x101032,0,0x300005f,0x101012,1,0x3000065,
0x1020f2,0,0x2000068,2,0x4000069,0,3,4,0x6000036,0x2030f2,0,0,0x101446,0,0xa000038,0x1000f2,0,0x101416,0,0x4002,0x3f000000,0x3f000000,0x3e800000,0x3e800000,
0x6000036,0x2030f2,0,1,0x100446,0,0x6000036,0x2030f2,0,2,0x100fa6,0,0x5000036,0x100012,0,0x10100a,1,0x7000036,0x1000f2,1,0x4203e46,0,0x10000a,0,
0xa000000,0x1000f2,1,0x100e46,1,0x4002,0x3e000000,0x3e000000,0x3e000000,0x3e000000,0x7000036,0x42030f2,0,0x10000a,0,0x100e46,1,0x800001e,0x100012,0,0x8010100a,0x41,1,0x4001,
2,0x7000036,0x1000f2,0,0x4203e46,0,0x10000a,0,0x7000000,0x1020f2,0,0x100e46,1,0x100e46,0,0x100003e,0x54415453,0x74,0xc,2,0,3,3,1,
0,1,0,0,3,6,0,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,0,0x4642494c,
0x1f8,0x43425844,0xe1a300e,0x5f7c69a7,0x5576865,0xebc5b7dc,1,0x1f8,4,0x30,0x9c,0x118,0x17c,0x46454452,0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,
0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x74,2,8,0x68,0,2,0,
1,1,0,2,0xffffffff,0xffffffff,0,0,0x6e,0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0x6c6f6857,0x76750065,0xababab00,0x52444853,
0x5c,0xfff00040,0x17,0x300005f,0x101012,0,0x3000065,0x102012,0,0x2000068,1,0x7000038,0x100012,0,0x10100a,0,0x4001,0x40400000,0x500001b,0x102012,0,0x10000a,0,0x100003e,
0x54415453,0x74,3,1,0,2,1,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,1,
0,0,0,0,0,0,0,0x4642494c,0x308,0x43425844,0xe5c3a01d,0x4b053395,0x3bec7f41,0x986d7aac,1,0x308,4,0x30,0x9c,0x148,0x28c,0x46454452,0x64,0,
0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,
0x3053464c,0xa4,3,8,0x98,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x9e,0,3,3,4,2,0,1,
0,0,0xffffffff,0xffffffff,0xa0,0,3,1,1,2,0,1,4,0,0xffffffff,0xffffffff,0x656e694c,0x6d0073,0xabab0061,0x52444853,0x13c,0xfff00040,0x4f,0x300005f,
0x101032,0,0x300005f,0x101032,1,0x300005f,0x101032,2,0x300005f,0x101032,3,0x300005f,0x101032,4,0x3000065,0x1020f2,0,0x2000068,2,0x5000036,0x100012,0,0x10101a,0,
0x5000036,0x100022,0,0x10101a,1,0x5000036,0x100042,0,0x10101a,2,0x5000036,0x100082,0,0x10101a,3,0x7000038,0x1000f2,0,0x100e46,0,0x101556,4,0x5000036,0x100012,
1,0x10100a,0,0x5000036,0x100022,1,0x10100a,1,0x5000036,0x100042,1,0x10100a,2,0x5000036,0x100082,1,0x10100a,3,0x9000032,0x1020f2,0,0x100e46,1,0x101006,
4,0x100e46,0,0x100003e,0x54415453,0x74,0xb,2,0,6,2,0,0,1,0,0,0,0,0,0,0,0,0,0,
0,8,0,0,0,0,0,0,0,0,0,0x4642494c,0x230,0x43425844,0x60b2b1c6,0xa0306e21,0x891dbb4a,0x9ed18271,1,0x230,4,0x30,0x9c,0x114,
0x1b4,0x46454452,0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,
0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,8,0x68,0,3,3,4,2,0,2,0xffffffff,0xffffffff,0,0,0x6d,0,3,1,
1,4,0,1,0,0,0xffffffff,0xffffffff,0x73776f52,0xab006300,0x52444853,0x98,0xfff00040,0x26,0x300005f,0x1010f2,0,0x3000065,0x102032,0,0x3000065,0x102032,1,0x3000065,
0x102032,2,0x3000065,0x102032,3,0x5000036,0x102032,0,0x1010c6,0,0x5000036,0x102032,1,0x101596,0,0x5000036,0x102032,2,0x101a66,0,0x5000036,0x102032,3,0x101f36,
0,0x100003e,0x54415453,0x74,5,0,0,5,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,4,
0,0,0,0,0,0,0,0,0,0x4642494c,0x25c,0x43425844,0x279473f2,0x530cc3d7,0x5a05024,0xc1fa0398,1,0x25c,4,0x30,0x9c,0x148,0x1e0,0x46454452,
0x64,0,0,0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,
0x31207265,0x312e30,0x3053464c,0xa4,3,8,0x98,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x9d,0,3,1,1,4,
0,1,0,0,0xffffffff,0xffffffff,0x9f,0,3,1,1,4,0,1,1,0,0xffffffff,0xffffffff,0x72696150,0x62006100,0xababab00,0x52444853,0x90,0xfff00040,
0x24,0x300005f,0x1010f2,0,0x300005f,0x1010f2,1,0x3000065,0x1020f2,0,0x2000068,1,0xa000038,0x1000f2,0,0x101e46,1,0x4002,0x3e800000,0x3e800000,0x3e800000,0x3e800000,0xc000032,0x1020f2,
0,0x101e46,0,0x4002,0x3f000000,0x3f000000,0x3f000000,0x3f000000,0x100e46,0,0x100003e,0x54415453,0x74,3,1,0,3,2,0,0,1,0,0,0,
0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0x4842494c,0x11e,1,0x9c,0,0x11,
0x14,0,0xc4,0,0xc9,0,0xcf,0,0xd4,0,0xd9,0,0xdd,0,0xe2,0,0xe6,0,0xec,0,0xf1,0,0xf6,0,
0xfc,0,0x103,0,0x108,0,0x10e,0,0x114,0,0x119,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x6b636950,0x63695000,0x5400326b,
0x746e69,0x65766f4d,0x6f775400,0x6d615300,0x6e4f0065,0x61450065,0x796c72,0x6b656553,0x6e614d00,0x61540079,0x656c62,0x6c626154,0x48003265,0x706165,0x6c6f6857,0x694c0065,0x73656e,0x73776f52,0x69615000,0x72,};
static const DWORD corner_lib[492] = { /* lib_4_0 */
0x43425844,0xf5951be5,0xe16d5b3b,0x9c33d92a,0xb5b01eb5,1,0x7ae,4,0x30,0x318,0x4f0,0x740,0x4642494c,0x2e0,0x43425844,0xc24ea7eb,0x73041bb9,0xbd8b34f,0xbe7950d0,1,0x2e0,4,0x30,0x164,
0x1dc,0x264,0x46454452,0x12c,1,0x60,1,0x3c,0x4c460400,0x8100,0x102,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x5c,0,0,0,0,
0,1,1,0xabab0056,0x5c,2,0x78,0x20,0,0,0xc8,0,0x10,2,0xd8,0,0xffffffff,0,0xffffffff,0,0xfc,0x10,0x10,2,
0xd8,0,0xffffffff,0,0xffffffff,0,0x6c616373,0x6c660065,0x3474616f,0xababab00,0x30001,0x40001,0,0,0,0,0,0,0xce,0x66696873,0x694d0074,0x736f7263,0x2074666f,0x20295228,
0x4c534c48,0x61685320,0x20726564,0x706d6f43,0x72656c69,0x2e303120,0xabab0031,0x3053464c,0x70,2,8,0x68,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x6e,
0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0x63616c50,0x700065,0x52444853,0x80,0xfff00040,0x20,0x4000059,0x208e46,0,2,0x300005f,0x101032,0,
0x3000065,0x1020f2,0,0xb000032,0x102032,0,0x101046,0,0x208046,0,0,0x208046,0,1,0x8000036,0x1020c2,0,0x4002,0,0,0,0x3f800000,0x100003e,0x54415453,
0x74,3,0,0,2,1,0,0,1,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,
0,0,0,0,0,0,0x4642494c,0x1d0,0x43425844,0x8cb84259,0xa50e00da,0x2e0aee7d,0xc7434d8,1,0x1d0,4,0x30,0x9c,0x114,0x154,0x46454452,0x64,0,0,
0,0x3c,0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,
0x70,2,8,0x68,0,3,1,1,2,0,2,0xffffffff,0xffffffff,0,0,0x6d,0,3,1,1,2,0,1,0,
0,0xffffffff,0xffffffff,0x6e727554,0x767500,0x52444853,0x38,0xfff00040,0xe,0x300005f,0x101032,0,0x3000065,0x102032,0,0x5000036,0x102032,0,0x101516,0,0x100003e,0x54415453,0x74,2,
0,0,2,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,0,0,
0,0,0,0,0x4642494c,0x248,0x43425844,0x19300ae,0xbf5a660b,0xf5d650fa,0xd842a0dc,1,0x248,4,0x30,0x9c,0x118,0x1cc,0x46454452,0x64,0,0,0,0x3c,
0x4c460400,0x8100,0x3c,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x74,2,
8,0x68,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x6f,0,0x13,0,1,1,0,1,0,0,0xffffffff,
0xffffffff,0x6e726f43,0x69007265,0xabab0064,0x52444853,0xac,0xfff00040,0x2b,0x300005f,0x101012,0,0x3000065,0x1020f2,0,0x2000068,1,0x7000001,0x100012,0,0x10100a,0,0x4001,1,0x5000056,
0x102012,0,0x10000a,0,0x7000055,0x100012,0,0x10100a,0,0x4001,1,0x5000056,0x102022,0,0x10000a,0,0x8000036,0x1020c2,0,0x4002,0,0,0x3f000000,0x3f800000,
0x100003e,0x54415453,0x74,6,1,0,2,0,0,2,1,0,0,0,0,0,0,0,0,0,0,0,1,0,
2,0,0,0,0,0,0,0,0x4842494c,0x66,1,0x2c,0,3,0x14,0,0x54,0,0x5a,0,0x5f,0x7263694d,0x666f736f,0x52282074,
0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x63616c50,0x75540065,0x43006e72,0x656e726f,0x72,};
static const DWORD five_lib[619] = { /* lib_5_0 */
0x43425844,0xbca982df,0xc98dca5a,0xb8c9f41,0x80f812da,1,0x9ac,4,0x30,0x3e0,0x658,0x93c,0x4642494c,0x3a8,0x43425844,0xddd7ce9b,0x2b308241,0x142deb9a,0xcc55fd81,1,0x3a8,4,0x30,0x1a8,
0x220,0x30c,0x46454452,0x170,1,0x64,1,0x3c,0x4c460500,0x8100,0x148,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x5c,5,6,1,0x14,
0,1,1,0x6d657469,0xabab0073,0x5c,1,0x7c,0x14,0,3,0xa4,0,0x14,2,0x124,0,0xffffffff,0,0xffffffff,0,0x656c4524,0x746e656d,0x65744900,
0x63006d,0x616f6c66,0xab003474,0x30001,0x40001,0,0,0,0,0,0,0xb4,0x7764006e,0x64726f,0x130000,0x10001,0,0,0,0,0,0,0xe2,0xb2,
0xbc,0,0xe0,0xe8,0x10,5,0x50001,0x20000,0x10c,0,0,0,0,0xad,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,
0x3053464c,0x70,2,8,0x68,0,3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x6e,0,0x13,0,1,1,0,1,
0,0,0xffffffff,0xffffffff,0x6d657449,0x690035,0x58454853,0xe4,0xfff00050,0x39,0x100086a,0x40000a2,0x107000,0,0x14,0x300005f,0x101012,0,0x3000065,0x1020f2,0,0x2000068,2,0x8b0000a7,
0x8000a302,0x199983,0x100012,0,0x10100a,0,0x4001,0x10,0x107006,0,0x700001e,0x100012,0,0x10000a,0,0x4001,1,0x5000056,0x100012,0,0x10000a,0,0x8b0000a7,0x8000a302,
0x199983,0x1000f2,1,0x10100a,0,0x4001,0,0x107e46,0,0x7000038,0x1020f2,0,0x100006,0,0x100e46,1,0x100003e,0x54415453,0x94,6,2,0,2,1,
1,0,1,0,0,0,0,0,0,0,2,0,0,0,0,0,1,0,0,0,0,0,0,0,
0,0,0,0,0,0,0,0,0x4642494c,0x270,0x43425844,0x499b042e,0xb5d55c69,0x99eda9f0,0x7414caed,1,0x270,4,0x30,0xe0,0x15c,0x1d4,0x46454452,0xa8,
0,0,2,0x3c,0x4c460500,0x8100,0x80,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7c,3,0,0,0,0,1,1,0x7e,
2,5,4,0xffffffff,1,1,1,0x670073,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x74,2,8,0x68,0,
3,1,1,4,0,2,0xffffffff,0xffffffff,0,0,0x70,0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0x68746147,0x357265,
0xab007675,0x58454853,0x70,0xfff00050,0x1c,0x100086a,0x300005a,0x106000,0,0x4001858,0x107000,1,0x5555,0x300005f,0x101032,0,0x3000065,0x1020f2,0,0x8b00006d,0x800000c2,0x155543,0x1020f2,0,
0x101046,0,0x107e46,1,0x10600a,0,0x100003e,0x54415453,0x94,2,0,0,2,0,0,0,1,0,0,0,0,0,0,0,
0,0,0,0,0,0,0,0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0x4642494c,0x2dc,
0x43425844,0xaed7d4f1,0xf7d451c4,0xa6e91018,0x54236c26,1,0x2dc,5,0x34,0x13c,0x1b4,0x230,0x240,0x46454452,0x100,1,0x64,1,0x3c,0x4c460500,0x8100,0xd8,0x31314452,0x3c,
0x18,0x20,0x28,0x24,0xc,0,0x5c,6,6,1,4,1,1,1,0x6c6c6174,0xabab0079,0x5c,1,0x7c,4,0,3,0xa4,0,
4,2,0xb4,0,0xffffffff,0,0xffffffff,0,0x656c4524,0x746e656d,0x6f776400,0xab006472,0x130000,0x10001,0,0,0,0,0,0,0xad,0x7263694d,0x666f736f,0x52282074,
0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x70,2,8,0x68,0,3,0,1,1,0,2,0xffffffff,0xffffffff,0,0,0x6e,
0,3,0,1,1,0,1,0,0,0xffffffff,0xffffffff,0x6c6c6154,0x610079,0x58454853,0x74,0xfff00050,0x1d,0x100086a,0x400009e,0x11e000,1,4,0x300005f,0x101012,
0,0x3000065,0x102012,0,0xa0000ad,0x11e000,1,0x4002,1,0,0,0,0x4001,1,0x5000036,0x102012,0,0x10100a,0,0x100003e,0x30494653,8,0xc,0,
0x54415453,0x94,3,0,0,2,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,1,0,0,
0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,0x4842494c,0x68,1,0x2c,0,3,0x14,0,0x54,
0,0x5a,0,0x62,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x6d657449,0x61470035,0x72656874,0x61540035,0x796c6c,};
static const DWORD nine_lib[462] = { /* lib_4_0_level_9_3 */
0x43425844,0xc282b9ce,0xb63234f6,0x144143d5,0xcf71a74,1,0x738,3,0x2c,0x2e8,0x6d8,0x4642494c,0x2b4,0x43425844,0x5d7c51ff,0x3e19718a,0x741a7f2d,0x65103ca7,1,0x2b4,5,0x34,0xa0,0x10c,
0x188,0x238,0x396e6f41,0x64,0x64,0x4c500200,0x3c,0x28,0x280000,0x280000,0x280000,0x240001,0x280000,0,0x4c500201,0x200001f,0x80000000,0xb0030000,0x200001f,0x90000000,0xa00f0800,0x3000042,0x800f0000,0xb0e40000,
0xa0e40800,0x2000001,0xe00f0000,0x80e40000,0xffff,0x52444853,0x64,0xfff00040,0x19,0x300005a,0x106000,0,0x4001858,0x107000,0,0x5555,0x300005f,0x101032,0,0x3000065,0x1020f2,0,0x9000045,0x1020f2,
0,0x101046,0,0x107e46,0,0x106000,0,0x100003e,0x54415453,0x74,2,0,0,2,0,0,0,1,0,0,0,0,0,0,
1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0x46454452,0xa8,0,0,2,0x3c,0x4c460400,0x8100,0x80,
0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x7c,3,0,0,0,0,1,1,0x7e,2,5,4,0xffffffff,0,1,0xd,
0x740073,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0x74,2,8,0x68,0,3,1,1,4,0,2,0xffffffff,
0xffffffff,0,0,0x6e,0,3,1,1,2,0,1,0,0,0xffffffff,0xffffffff,0x6b636950,0x76750039,0xababab00,0x4642494c,0x3e8,0x43425844,0x6a54b4fa,0x16c51b37,0x68a36892,
0xa1537898,1,0x3e8,6,0x38,0xb0,0x134,0x1c0,0x23c,0x33c,0x396e6f41,0x70,0x70,0x4c560200,0x40,0x30,0x240001,0x300000,0x300000,0x240000,0x300000,0,1,0,
0x4c560201,0x200001f,0x80000005,0x900f0000,0x200001f,0x80010005,0x900f0001,0x3000005,0x800f0000,0x90e40000,0xa0e40000,0x3000005,0xe00f0000,0x80e40000,0x90000001,0xffff,0x396e6f41,0x7c,0x7c,0x4c500200,0x4c,0x30,0x240001,0x300000,
0x300000,0x240000,0x300000,0,1,0,0x4c500201,0x200001f,0x80000000,0xb00f0000,0x200001f,0x80000000,0xb0010001,0x3000005,0x800f0000,0xb0e40000,0xa0e40000,0x3000005,0x800f0000,0x80e40000,0xb0000001,0x2000001,0xe00f0000,0x80e40000,
0xffff,0x52444853,0x84,0xfff00040,0x21,0x4000059,0x208e46,0,1,0x300005f,0x1010f2,0,0x300005f,0x101012,1,0x3000065,0x1020f2,0,0x2000068,1,0x8000038,0x1000f2,0,0x101e46,
0,0x208e46,0,0,0x7000038,0x1020f2,0,0x100e46,0,0x101006,1,0x100003e,0x54415453,0x74,3,1,0,3,2,0,0,1,0,0,
0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0x46454452,0xf8,1,0x60,1,
0x3c,0x4c460400,0x8100,0xd0,0x31314452,0x3c,0x18,0x20,0x28,0x24,0xc,0,0x5c,0,0,0,0,0,1,1,0xabab004e,0x5c,1,0x78,
0x10,0,0,0xa0,0,0x10,2,0xac,0,0xffffffff,0,0xffffffff,0,0x6c66006b,0x3474616f,0xababab00,0x30001,0x40001,0,0,0,0,0,0,
0xa2,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,0x6c69706d,0x31207265,0x312e30,0x3053464c,0xa4,3,8,0x98,0,3,1,1,4,0,2,0xffffffff,
0xffffffff,0,0,0x9e,0,3,1,1,4,0,1,0,0,0xffffffff,0xffffffff,0xa0,0,3,0,1,1,0,1,1,
0,0xffffffff,0xffffffff,0x746e6954,0x630039,0xabab0061,0x4842494c,0x58,1,0x24,0,2,0x14,2,0x4c,3,0x52,0x7263694d,0x666f736f,0x52282074,0x4c482029,0x53204c53,0x65646168,0x6f432072,
0x6c69706d,0x31207265,0x312e30,0x6b636950,0x69540039,0x39746e,};
static HRESULT (WINAPI *load)(const void *, SIZE_T, ID3D11Module **); static HRESULT (WINAPI *mklink)(ID3D11Linker **); static HRESULT (WINAPI *mkgraph)(UINT, ID3D11FunctionLinkingGraph **); static HRESULT (WINAPI *reflect)(const void *, SIZE_T, REFIID, void **);
static ID3D11Device *dev; static ID3D11DeviceContext *dc; static ID3D11VertexShader *quad; static ID3D11Buffer *cb[2]; static ID3D11ShaderResourceView *tex[2], *items; static ID3D11UnorderedAccessView *tally; static ID3D11SamplerState *near1;
static ID3D11Module *px, *corner, *five, *nine;
#define STDU "i SV_POSITION f4 n;i TEXCOORD0 f2 l;i TEXCOORD1 f1 l;i TEXCOORD2 u1 c;"
#define STD "i SV_POSITION f4 n;i TEXCOORD0 f2 l;i TEXCOORD1 f1 l;i TEXCOORD2 i1 c;"
#define TO "o SV_TARGET f4;"
static ID3D11Buffer *buffer(const void *p, UINT n, UINT bind, UINT misc = 0, UINT stride = 0) { D3D11_BUFFER_DESC d = { n, D3D11_USAGE_DEFAULT, bind, 0, misc, stride }; D3D11_SUBRESOURCE_DATA s = { p, 0, 0 }; ID3D11Buffer *b = 0; dev->CreateBuffer(&d, &s, &b); return b; }
static void start()
{
    static const char vs[] = "struct O { float4 p : SV_POSITION; float2 uv : TEXCOORD0; float a : TEXCOORD1; nointerpolation int n : TEXCOORD2; }; O main(uint i : SV_VERTEXID) { O o; float2 q = float2(i & 1, i >> 1); o.p = float4(q.x * 2 - 1, 1 - q.y * 2, 0, 1); o.uv = q; o.a = q.x * 0.75 + 0.125; o.n = 1; return o; }";
    ID3DBlob *b = 0; float c[2][32]; float px4[2][16][4]; struct { float c[4]; UINT n; } it[3]; UINT zero[4] = {0, 0, 0, 0}; D3D_FEATURE_LEVEL l; int i, k;
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &dev, &l, &dc))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, 0, 0, 0, D3D11_SDK_VERSION, &dev, &l, &dc);
    D3DCompile(vs, sizeof vs - 1, 0, 0, 0, "main", "vs_4_0", 0, 0, &b, 0); dev->CreateVertexShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &quad);
    for (k = 0; k < 2; k++) { for (i = 0; i < 32; i++) c[k][i] = (float)((i * (k ? 5 : 3) % 16) / 16.0); c[1][24] = c[1][25] = 2; c[1][28] = c[1][29] = -1; cb[k] = buffer(c[k], sizeof c[k], D3D11_BIND_CONSTANT_BUFFER); }
    for (k = 0; k < 2; k++) { D3D11_TEXTURE2D_DESC d = { 4, 4, 1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, 0, 0 }; D3D11_SUBRESOURCE_DATA s = { px4[k], 64, 0 }; ID3D11Texture2D *t = 0; for (i = 0; i < 64; i++) px4[k][i / 4][i % 4] = (float)((i * (k ? 7 : 11) % 64) / 64.0); dev->CreateTexture2D(&d, &s, &t); dev->CreateShaderResourceView(t, 0, &tex[k]); }
    for (k = 0; k < 3; k++) { for (i = 0; i < 4; i++) it[k].c[i] = (float)(k * 4 + i) / 16; it[k].n = k; }
    { D3D11_SHADER_RESOURCE_VIEW_DESC v; memset(&v, 0, sizeof v); v.ViewDimension = D3D11_SRV_DIMENSION_BUFFER; v.Buffer.NumElements = 3; dev->CreateShaderResourceView(buffer(it, sizeof it, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, 20), &v, &items); }
    { D3D11_UNORDERED_ACCESS_VIEW_DESC v; memset(&v, 0, sizeof v); v.ViewDimension = D3D11_UAV_DIMENSION_BUFFER; v.Buffer.NumElements = 4; dev->CreateUnorderedAccessView(buffer(zero, 16, D3D11_BIND_UNORDERED_ACCESS, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, 4), &v, &tally); }
    { D3D11_SAMPLER_DESC s; memset(&s, 0, sizeof s); s.Filter = D3D11_FILTER_MIN_MAG_MIP_POINT; s.AddressU = s.AddressV = s.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP; s.MaxLOD = 9; dev->CreateSamplerState(&s, &near1); }
}
static void draw(ID3DBlob *vs, ID3DBlob *ps)
{
    ID3D11VertexShader *v = quad; ID3D11PixelShader *p = 0; ID3D11Texture2D *t = 0, *r = 0; ID3D11RenderTargetView *rt = 0; HRESULT hr = 0; int k;
    if (vs) hr = dev->CreateVertexShader(vs->GetBufferPointer(), vs->GetBufferSize(), 0, &v); if (FAILED(hr)) { printf("  no vertex shader %08lx\n", hr); return; }
    hr = dev->CreatePixelShader(ps->GetBufferPointer(), ps->GetBufferSize(), 0, &p); if (FAILED(hr)) { printf("  no pixel shader %08lx\n", hr); return; }
    D3D11_TEXTURE2D_DESC d = { 4, 4, 1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0 }; dev->CreateTexture2D(&d, 0, &t); dev->CreateRenderTargetView(t, 0, &rt); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D(&d, 0, &r);
    float back[4] = { -1, -1, -1, -1 }; D3D11_VIEWPORT w = { 0, 0, 4, 4, 0, 1 }; ID3D11Buffer *cbs[4] = { cb[0], cb[1], cb[0], cb[1] }; ID3D11ShaderResourceView *srv[6] = { tex[0], tex[1], tex[1], tex[0], items, items }; ID3D11SamplerState *ss[3] = { near1, near1, near1 }; UINT none = 0;
    dc->OMSetRenderTargetsAndUnorderedAccessViews(1, &rt, 0, 1, 1, &tally, &none); dc->ClearRenderTargetView(rt, back); dc->RSSetViewports(1, &w); dc->VSSetShader(v, 0, 0); dc->PSSetShader(p, 0, 0); dc->VSSetConstantBuffers(0, 4, cbs); dc->PSSetConstantBuffers(0, 4, cbs); dc->PSSetShaderResources(0, 6, srv); dc->PSSetSamplers(0, 3, ss); dc->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    dc->Draw(4, 0); dc->CopyResource(r, t); D3D11_MAPPED_SUBRESOURCE m; if (FAILED(dc->Map(r, 0, D3D11_MAP_READ, 0, &m))) { printf("  nothing to read\n"); return; }
    for (k = 0; k < 3; k++) { float *f = (float *)((char *)m.pData + m.RowPitch * (k == 1 ? 1 : k ? 3 : 0)) + 4 * (k == 1 ? 2 : k ? 3 : 0); printf("%s%.3f %.3f %.3f %.3f", k ? " | " : "  drawn ", f[0] + 0.0f, f[1] + 0.0f, f[2] + 0.0f, f[3] + 0.0f); } printf("\n"); dc->Unmap(r, 0); dc->ClearState(); t->Release(); r->Release(); rt->Release(); p->Release(); if (vs) v->Release();
}
static void sides(ID3DBlob *b)
{
    const DWORD *d = (const DWORD *)b->GetBufferPointer(); UINT i, k; printf("  version %x;", (UINT)0); for (i = 0; i < d[7]; i++) { const DWORD *c = (const DWORD *)((const char *)d + d[8 + i]); if (c[0] == 0x58454853 || c[0] == 0x52444853) printf(" code %x", c[2]); }
    for (i = 0; i < d[7]; i++) { const DWORD *c = (const DWORD *)((const char *)d + d[8 + i]); const char *base = (const char *)(c + 2); if (c[0] != 0x4e475349 && c[0] != 0x4e47534f) continue; printf(c[0] == 0x4e475349 ? "; in" : "; out"); for (k = 0; k < c[2]; k++) { const DWORD *e = c + 4 + k * 6; printf(" %s%u@%u.%x:%u:%u", base + e[0], e[1], e[4], e[5] & 15, e[2], e[3]); } } printf("\n");
}
static char *strsep_(char **s) { char *a = *s, *b; if (!a || !*a) return 0; b = strchr(a, ';'); if (b) { *b = 0; *s = b + 1; } else *s = 0; return a; }
static int kind(const char *t, D3D11_PARAMETER_DESC *p) { p->Type = *t == 'f' ? D3D_SVT_FLOAT : *t == 'i' ? D3D_SVT_INT : *t == 'u' ? D3D_SVT_UINT : D3D_SVT_BOOL; p->Rows = 1; p->Columns = t[1] - '0'; p->Class = t[1] == '1' ? D3D_SVC_SCALAR : D3D_SVC_VECTOR; return 0; }
/* 一句一步：i 语义 类型 插值；o 语义 类型；c 名字空间:函数；p 哪个.第几格[:分量] 哪个.第几格[:分量]（0 是输入，O 是输出，r 是返回值） */
static ID3D11FunctionLinkingGraph *graph(const char *text, ID3D11ModuleInstance **made)
{
    static char keep[4096]; char *s = keep, *step; ID3D11FunctionLinkingGraph *g = 0; ID3D11LinkingNode *n[24], *out = 0; D3D11_PARAMETER_DESC pin[12], pout[8]; int ins = 0, outs = 0, calls = 1, nth = 0; ID3DBlob *e = 0; HRESULT hr; memset(n, 0, sizeof n); mkgraph(0, &g); strcpy(keep, text);
    while ((step = strsep_(&s))) {
        char a[64] = "", b[64] = "", c[64] = ""; nth++; int got = sscanf(step + 1, "%63s %63s %63s", a, b, c); (void)got;
        if (*step == 'i') { D3D11_PARAMETER_DESC *p = &pin[ins]; memset(p, 0, sizeof *p); static char names[12][32]; strcpy(names[ins], a); p->Name = "x"; p->SemanticName = names[ins]; kind(b, p); p->Flags = D3D_PF_IN; p->InterpolationMode = *c == 'n' ? D3D_INTERPOLATION_LINEAR_NOPERSPECTIVE : *c == 'l' ? D3D_INTERPOLATION_LINEAR : *c == 'c' ? D3D_INTERPOLATION_CONSTANT : D3D_INTERPOLATION_UNDEFINED; { static char pn[12][8]; sprintf(pn[ins], "in%d", ins); p->Name = pn[ins]; } ins++; if (s && *s == 'i') continue; hr = g->SetInputSignature(pin, ins, &n[0]); }
        else if (*step == 'o') { D3D11_PARAMETER_DESC *p = &pout[outs]; memset(p, 0, sizeof *p); static char names[8][32], pn[8][8]; strcpy(names[outs], a); sprintf(pn[outs], "out%d", outs); p->Name = pn[outs]; p->SemanticName = names[outs]; kind(b, p); p->Flags = D3D_PF_OUT; outs++; if (s && *s == 'o') continue; hr = g->SetOutputSignature(pout, outs, &out); }
        else if (*step == 'c') { char *x = strchr(a, ':'); if (x) *x++ = 0; const char *fn = x ? x : a, *ns = x ? a : ""; char in[72]; sprintf(in, " %s ", fn); ID3D11Module *m = strstr(" Place Turn Corner ", in) ? corner : strstr(" Item5 Gather5 Tally ", in) ? five : strstr(" Pick9 Tint9 ", in) ? nine : px; hr = g->CallFunction(ns, m, fn, &n[calls++]); }
        else { ID3D11LinkingNode *f = *a == 'O' ? out : n[atoi(a)], *t = *b == 'O' ? out : n[atoi(b)]; char *fp = strchr(a, '.') + 1, *tp = strchr(b, '.') + 1, *fs = strchr(a, ':'), *ts = strchr(b, ':'); int fi = *fp == 'r' ? D3D_RETURN_PARAMETER_INDEX : atoi(fp), ti = *tp == 'r' ? D3D_RETURN_PARAMETER_INDEX : atoi(tp); if (fs || ts) hr = g->PassValueWithSwizzle(f, fi, fs ? fs + 1 : NULL, t, ti, ts ? ts + 1 : NULL); else hr = g->PassValue(f, fi, t, ti); }
        if (hr) { ID3DBlob *w = 0; HRESULT h2 = g->GetLastError(&w); printf("  step %d %08lx, last error %08lx %s\n", nth, hr, h2, w ? "said" : "nothing"); }
    }
    if (made) { *made = 0; hr = g->CreateModuleInstance(made, &e); if (hr || e) printf("  instance %08lx %s %s\n", hr, *made ? "made" : "null", e ? "said" : "nothing"); }
    return g;
}

static int said;
struct lib { const char *ns; int what; UINT c0, off, t0, t1, s0, u1; };
static ID3DBlob *join(const char *text, const char *target = "ps_4_0", const struct lib *l = 0, int nl = 0, const char *entry = "main", int show = 1)
{
    static const struct lib plain = { "", 0, 0, 0, 0, 1, 0 }; ID3D11Linker *k = 0; ID3D11ModuleInstance *g = 0; ID3DBlob *b = 0, *e = 0; HRESULT hr; int i; mklink(&k); if (!l) { l = &plain; nl = 1; }
    for (i = 0; i < nl; i++) { ID3D11ModuleInstance *m = 0; ID3D11Module *o = l[i].what == 1 ? corner : l[i].what == 2 ? five : l[i].what == 3 ? nine : px; o->CreateInstance(l[i].ns, &m); if (l[i].c0 < 99) m->BindConstantBuffer(0, l[i].c0, l[i].off); if (l[i].t0 < 99) m->BindResource(0, l[i].t0, 1); if (l[i].t1 < 99) m->BindResource(1, l[i].t1, 1); if (l[i].s0 < 99) m->BindSampler(0, l[i].s0, 1); if (l[i].u1) m->BindUnorderedAccessView(1, l[i].u1, 1); hr = k->UseLibrary(m); if (hr) printf("  library %d %08lx\n", i, hr); }
    graph(text, &g); if (!g) return 0; hr = k->Link(g, entry, target, 0, &b, &e); if (hr || e || !b) printf("  link %08lx %s %s\n", hr, b ? "made" : "null", e ? "said" : "nothing"); if (said && e) printf("%s\n", (char *)e->GetBufferPointer()); if (b && show) sides(b); return b;
}
static void shown(const char *what, const char *text, const char *target = "ps_4_0", const struct lib *l = 0, int nl = 0) { printf("%s\n", what); ID3DBlob *b = join(text, target, l, nl); if (b) draw(0, b); }
static void bind()
{
    ID3D11ModuleInstance *m = 0, *f = 0; ID3D11Module *x = 0; px->CreateInstance("", &m); five->CreateInstance("z", &f); printf("bindings\n");
    HRESULT hr; struct { const char *what; int kind; UINT a, b, c; const char *name; } q[] = { { "odd offset", 0, 0, 1, 4 }, { "far", 0, 0, 14, 0 }, { "missing", 0, 3, 1, 0 }, { "there", 0, 0, 1, 16 }, { "the same again", 0, 0, 1, 16 }, { "elsewhere", 0, 0, 2, 0 }, { "by name after", 1, 0, 1, 0, "C" }, { "no such name", 1, 0, 1, 0, "Z" }, { "no name", 1, 0, 1, 0, 0 },
        { "resource, none of it", 2, 0, 1, 0 }, { "far", 2, 0, 128, 1 }, { "missing", 2, 7, 1, 1 }, { "nine", 2, 0, 1, 9 }, { "there", 2, 0, 5, 1 }, { "both, one is bound", 2, 0, 1, 2 }, { "the other", 2, 1, 5, 1 }, { "by name after", 3, 0, 1, 1, "t" }, { "no such name", 3, 0, 1, 1, "u" }, { "far sampler", 4, 0, 16, 1 }, { "missing", 4, 4, 1, 1 }, { "wrong name", 5, 0, 2, 1, "t" }, { "by name", 5, 0, 2, 1, "s" }, { "after that", 4, 0, 1, 1 },
        { "unordered, missing", 6, 0, 1, 1 }, { "far", 7, 1, 8, 1 }, { "there", 7, 1, 2, 1 }, { "by name after", 8, 0, 2, 1, "tally" }, { "a resource as one", 9, 0, 3, 1 }, { "by name after", 10, 0, 3, 1, "items" }, { "one that cannot", 9, 1, 4, 1 } };
    for (const auto &x : q) { switch (x.kind) { case 0: hr = m->BindConstantBuffer(x.a, x.b, x.c); break; case 1: hr = m->BindConstantBufferByName(x.name, x.b, x.c); break; case 2: hr = m->BindResource(x.a, x.b, x.c); break; case 3: hr = m->BindResourceByName(x.name, x.b, x.c); break; case 4: hr = m->BindSampler(x.a, x.b, x.c); break; case 5: hr = m->BindSamplerByName(x.name, x.b, x.c); break; case 6: hr = m->BindUnorderedAccessView(x.a, x.b, x.c); break; case 7: hr = f->BindUnorderedAccessView(x.a, x.b, x.c); break; case 8: hr = f->BindUnorderedAccessViewByName(x.name, x.b, x.c); break; case 9: hr = f->BindResourceAsUnorderedAccessView(x.a, x.b, x.c); break; default: hr = f->BindResourceAsUnorderedAccessViewByName(x.name, x.b, x.c); } printf("  %s %08lx\n", x.what, hr); }
    m = 0; hr = px->CreateInstance(0, &m); printf("  no namespace %08lx %s\n", hr, m ? "made" : "null"); hr = px->CreateInstance("a b", &m); printf("  odd namespace %08lx\n", hr);
    hr = load(pixel_lib, pixel_lib[6], 0); printf("load: nowhere %08lx", hr); hr = load(0, 0, &x); printf(", nothing %08lx", hr); hr = load("hello, this is no library at all", 32, &x); printf(", junk %08lx", hr); hr = load(pixel_lib, 64, &x); printf(", cut short %08lx", hr);
    { ID3DBlob *b = 0; static const char ps[] = "float4 main(float4 p : SV_POSITION) : SV_TARGET { return p; }"; D3DCompile(ps, sizeof ps - 1, 0, 0, 0, "main", "ps_4_0", 0, 0, &b, 0); x = 0; hr = load(b->GetBufferPointer(), b->GetBufferSize(), &x); printf(", a whole shader %08lx %s\n", hr, x ? "made" : "null"); }
    { ID3D11FunctionLinkingGraph *g = 0; hr = mkgraph(1, &g); printf("graph: flags %08lx", hr); hr = mkgraph(0, 0); printf(", nowhere %08lx", hr); hr = mklink(0); printf(", linker nowhere %08lx\n", hr); }
}
int main(int argc, char **argv)
{
    HMODULE m = LoadLibraryA("d3dcompiler_47.dll"); int w = argc > 1 ? atoi(argv[1]) : 0; said = argc > 2; ID3DBlob *b, *v; setvbuf(stdout, NULL, _IONBF, 0);
    load = (decltype(load))GetProcAddress(m, "D3DLoadModule"); mklink = (decltype(mklink))GetProcAddress(m, "D3DCreateLinker"); mkgraph = (decltype(mkgraph))GetProcAddress(m, "D3DCreateFunctionLinkingGraph"); (void)reflect; start();
    HRESULT a = load(pixel_lib, pixel_lib[6], &px), c = load(corner_lib, corner_lib[6], &corner), f = load(five_lib, five_lib[6], &five), g9 = load(nine_lib, nine_lib[6], &nine); printf("load %08lx %08lx %08lx %08lx\n", a, c, f, g9); if (!px || !corner || !five || !nine) return 0;
    if (w == 0 || w == 1) {
        shown("pick and tint", STD "c Pick;c Tint;p 0.1 1.0;p 1.r 2.0;p 0.2 2.1;" TO "p 2.r O.0");
        shown("straight through", STD "c Same;p 0.0 1.0;" TO "p 1.r O.0"); shown("no function at all", STD TO "p 0.0 O.0");
        shown("put together from halves", STD "c Same;p 0.1:xy 1.0:xy;p 0.1:yx 1.0:zw;" TO "p 1.r O.0"); shown("one part to all", STD "c Same;p 0.2:xxxx 1.0:xyzw;" TO "p 1.r:wzyx O.0:xyzw");
        shown("out and inout", STD "c Two;c Same;p 0.1 1.0;p 0.2 1.2;p 1.1:xyz 2.0:xyz;p 1.2:x 2.0:w;" TO "p 2.r O.0");
        shown("early return", STD "c Early;p 0.0:xyxy 1.0:xyzw;p 0.2 1.1;c Early;p 1.r:zwxy 2.0:xyzw;p 0.1:y 2.1:x;" TO "p 2.r O.0"); shown("return out of two loops", STD "c Seek;p 0.1 1.0;p 0.3 1.1;" TO "p 1.r O.0");
        shown("array in constants", STD "c Many;p 0.3 1.0;" TO "p 1.r O.0"); shown("two tables", STD "c Table;c Table2;c Pair;p 0.3 1.0;p 0.3 2.0;p 1.r 3.0;p 2.r 3.1;" TO "p 3.r O.0"); shown("two heaps", STD "c Heap;c Heap;c Pair;p 0.1 1.0;p 0.3 1.1;p 0.1:yx 2.0:xy;p 0.3 2.1;p 1.r 3.0;p 2.r 3.1;" TO "p 3.r O.0");
        shown("whole numbers", STD "c Whole;c Table;p 0.1 1.0;p 1.r 2.0;" TO "p 2.r O.0"); shown("matrices", STD "c Rows;c Lines;p 0.0:xyxy 1.0:xyzw;p 1.r 2.0;p 0.1 2.1;" TO "p 2.r O.0");
        shown("two targets", STD "c Pick;c Tint;p 0.1 1.0;p 1.r 2.0;p 0.2 2.1;o SV_TARGET1 f4;o SV_TARGET0 f4;p 2.r O.0;p 1.r O.1");
        shown("written twice", STD "c Same;p 0.0 1.0;p 0.2:xxxx 1.0:xyzw;" TO "p 1.r O.0");
    }
    if (w == 0 || w == 2) {
        static const struct lib two[] = { { "a", 0, 2, 16, 1, 0, 1 }, { "b", 0, 1, 0, 3, 2, 0 } }, moved[] = { { "", 0, 1, 32, 1, 0, 2 } }, five5[] = { { "", 0, 1, 0, 1, 0, 0 }, { "", 2, 99, 0, 4, 0, 0, 1 } }, fiveonly[] = { { "", 2, 99, 0, 4, 0, 0 } }, corners[] = { { "", 1, 1, 96, 99, 99, 99 } };
        shown("moved bindings", STD "c Pick;c Tint;p 0.1 1.0;p 1.r 2.0;p 0.2 2.1;" TO "p 2.r O.0", "ps_4_0", moved, 1); shown("moved array", STD "c Many;p 0.3 1.0;" TO "p 1.r O.0", "ps_4_0", moved, 1);
        shown("one library, two instances", STD "c a:Pick;c b:Pick;c a:Tint;c b:Tint;c Pair;p 0.1 1.0;p 0.1 2.0;p 1.r 3.0;p 0.2 3.1;p 2.r 4.0;p 0.2 4.1;p 3.r 5.0;p 4.r 5.1;" TO "p 5.r O.0", "ps_4_0", two, 2); shown("the same, named", STD "c a:Pick;c b:Pick;c a:Tint;c b:Tint;c a:Pair;p 0.1 1.0;p 0.1 2.0;p 1.r 3.0;p 0.2 3.1;p 2.r 4.0;p 0.2 4.1;p 3.r 5.0;p 4.r 5.1;" TO "p 5.r O.0", "ps_4_0", two, 2);
        shown("old code, new target", STD "c Pick;p 0.1 1.0;" TO "p 1.r O.0", "ps_5_0"); shown("4_1", STD "c Pick;p 0.1 1.0;" TO "p 1.r O.0", "ps_4_1"); shown("9_3", STD "c Pick;p 0.1 1.0;" TO "p 1.r O.0", "ps_4_0_level_9_3");
        shown("new code, signs differ", STD "c Item5;p 0.3 1.0;" TO "p 1.r O.0", "ps_5_0", fiveonly, 1); shown("new code", STDU "c Item5;p 0.3 1.0;" TO "p 1.r O.0", "ps_5_0", fiveonly, 1); shown("new code, old target", STDU "c Item5;p 0.3 1.0;" TO "p 1.r O.0", "ps_4_0", fiveonly, 1);        shown("gather", STD "c Gather5;p 0.1 1.0;" TO "p 1.r O.0", "ps_5_0", five5, 2);
        { static const struct lib n9[] = { { "", 3, 1, 0, 1, 99, 0 } }, mixed[] = { { "", 3, 1, 0, 1, 99, 0 }, { "", 0, 0, 0, 0, 1, 0 } }; static const char g9[] = STD "c Pick9;c Tint9;p 0.1 1.0;p 1.r 2.0;p 0.2 2.1;" TO "p 2.r O.0"; shown("old hardware", g9, "ps_4_0_level_9_3", n9, 1); shown("its code on new", g9, "ps_4_0", n9, 1); shown("on older", g9, "ps_4_0_level_9_1", n9, 1); shown("both", STD "c Pick9;c Pick;c Pair;p 0.1 1.0;p 0.1 2.0;p 1.r 3.0;p 2.r 3.1;" TO "p 3.r O.0", "ps_4_0", mixed, 2); }
        printf("corners\n"); b = join("i SV_VERTEXID u1 u;c Corner;c Turn;c Place;c One;p 0.0 1.0;p 1.r:xy 2.0:xy;p 2.r 3.0;p 1.r:z 4.0;o SV_POSITION f4;o TEXCOORD0 f2;o TEXCOORD1 f1;p 3.r O.0;p 2.r O.1;p 4.r O.2", "vs_4_0", corners, 1); v = join("i SV_POSITION f4 n;i TEXCOORD0 f2 l;i TEXCOORD1 f1 l;c Same;p 0.1:xy 1.0:xz;p 0.2:xx 1.0:yw;" TO "p 1.r O.0"); if (b && v) draw(b, v);
        printf("many sides\n"); b = join("i POSITION f3 u;i TEXCOORD0 f1 u;i TEXCOORD5 f2 u;i SV_INSTANCEID u1 u;c Place;p 0.2 1.0;o TEXCOORD0 f2;o SV_POSITION f4;o TEXCOORD1 f1;o TEXCOORD2 f3;o COLOR f1;o TEXCOORD7 f2;p 0.2 O.0;p 1.r O.1;p 0.1 O.2;p 0.0 O.3;p 0.1 O.4;p 0.2 O.5", "vs_4_0", corners, 1);
        join("i POSITION f3 l;i SV_POSITION f4 u;c Same;p 0.1 1.0;o SV_POSITION f4;o SV_CLIPDISTANCE0 f1;o TEXCOORD0 f1 c;o TEXCOORD1 i1;p 1.r O.0", "vs_4_0"); join("c Corner;o SV_POSITION f4;o SV_RENDERTARGETARRAYINDEX u1;p 1.r O.0", "vs_4_0", corners, 1); join("i SV_POSITION f4 u;i SV_CLIPDISTANCE f1 l;i TEXCOORD0 f1 l;i SV_CULLDISTANCE f1 l;c Same;p 0.0 1.0;" TO "p 1.r O.0"); join("i SV_POSITION f4 u;i SV_PRIMITIVEID u1 c;i TEXCOORD3 u1 c;c Same;p 0.0 1.0;" TO "p 1.r O.0"); join("i SV_POSITION f4 u;i SV_SAMPLEINDEX u1 c;c Same;p 0.0 1.0;" TO "p 1.r O.0", "ps_4_1");
        join("i TEXCOORD0 f2 l;i COLOR0 f1 n;i TEXCOORD1 f1 l;i SV_POSITION f4 n;i TEXCOORD2 f3 l;i TEXCOORD3 f1 c;i TEXCOORD4 i1 c;i TEXCOORD9 f1 l;i SV_ISFRONTFACE u1 c;c Same;p 0.3 1.0;" TO "p 1.r O.0"); join("i SV_POSITION f4 n;i TEXCOORD0 f2 u;c Same;p 0.0 1.0;o SV_DEPTH f1;o SV_TARGET2 f4;p 0.1:x O.0:x;p 1.r O.1");
    }
    if (w == 0 || w == 3) {
        bind(); printf("wrong ways\n");
        static const struct { const char *what, *text; } bad[] = {
            { "wider into narrower", STD "c Pick;p 0.0 1.0;" TO "p 1.r O.0" }, { "narrower into wider", STD "c Same;p 0.1 1.0;" TO "p 1.r O.0" }, { "one into many", STD "c Same;p 0.2 1.0;" TO "p 1.r O.0" }, { "whole into real", STD "c One;p 0.3 1.0;o SV_TARGET f1;p 1.r O.0" }, { "real into whole", STD "c Many;p 0.2 1.0;" TO "p 1.r O.0" }, { "never given", STD "c Pair;p 0.0 1.0;" TO "p 1.r O.0" }, { "half given", STD "c Same;p 0.1:xy 1.0:xy;" TO "p 1.r O.0" },
            { "output never given", STD "c Same;p 0.0 1.0;" TO }, { "no output", STD "c Same;p 0.0 1.0;" }, { "no input", "c Same;" TO "p 1.r O.0" }, { "no such function", STD "c Nosuch;" TO }, { "no such parameter", STD "c Same;p 0.0 1.1;" TO "p 1.r O.0" }, { "from an input that is not there", STD "c Same;p 0.7 1.0;" TO "p 1.r O.0" }, { "into the return", STD "c Same;p 0.0 1.r;" TO "p 1.r O.0" }, { "out of an in", STD "c Same;p 0.0 1.0;" TO "p 1.0 O.0" }, { "back in time", STD "c Same;c Same;p 0.0 2.0;p 2.r 1.0;" TO "p 1.r O.0" }, { "into itself", STD "c Same;p 1.r 1.0;" TO "p 1.r O.0" },
            { "return of nothing", STD "c Two;p 0.1 1.0;p 0.2 1.2;" TO "p 1.r O.0" }, { "swizzles that do not match", STD "c Same;p 0.0:xy 1.0:xyz;" TO "p 1.r O.0" }, { "letters that are none", STD "c Same;p 0.0:xq 1.0:xy;" TO "p 1.r O.0" }, { "beyond the width", STD "c Same;p 0.1:xyzw 1.0:xyzw;" TO "p 1.r O.0" }, { "colours", STD "c Same;p 0.0:rgba 1.0:rgba;" TO "p 1.r O.0" }, { "three into two", "i SV_POSITION f4 n;c Same;p 0.0:xyz 1.0:xy;" TO "p 1.r O.0" }, { "one into two", STD "c Same;p 0.2 1.0:xy;" TO "p 1.r O.0" }, { "half an output", "i SV_POSITION f4 n;c Same;p 0.0 1.0;o SV_TARGET f4;p 1.r:xy O.0:xy" }, { "whole, unsaid", "i TEXCOORD0 i1 u;c Many;p 0.0 1.0;" TO "p 1.r O.0" }, { "a vertex number here", "i SV_VERTEXID u1 c;" TO }, { "outputs first", STD TO "c Same;p 0.0 1.0;p 1.r O.0" }, { "inputs last", "c Same;" STD TO "p 0.0 1.0;p 1.r O.0" }, { "a matrix from a vector", STD "c Lines;p 0.0 1.0;" TO "p 1.r O.0" }, { "a part of a matrix", STD "c Rows;c Same;p 0.0 1.0;p 1.r:xy 2.0:xy;" TO "p 2.r O.0" }, { "the same place twice", STD "c Same;p 0.0:xyzw 1.0:xxyy;" TO "p 1.r O.0" }, { "one swizzle", STD "c Same;p 0.0:wzyx 1.0;" TO "p 1.r O.0" }, { "from the output", STD "c Same;" TO "p O.0 1.0;p 1.r O.0" }, { "into the input", STD "c Same;p 1.r 0.0;" TO "p 1.r O.0" },
            { "inputs twice", STD "c Same;" STD "p 0.0 1.0;" TO "p 1.r O.0" }, { "no meaning", "i SV_POSITION f4 n;i NOSUCH f2 l;c Same;p 0.0 1.0;" TO "p 1.r O.0" }, { "meaning twice", "i TEXCOORD0 f4 l;i TEXCOORD0 f2 l;c Same;p 0.0 1.0;" TO "p 1.r O.0" }, { "position undefined", "i SV_POSITION f4 u;c Same;p 0.0 1.0;" TO "p 1.r O.0" }, { "position linear", "i SV_POSITION f4 l;c Same;p 0.0 1.0;" TO "p 1.r O.0" }, { "position as output", "i TEXCOORD0 f4 l;c Same;p 0.0 1.0;o SV_POSITION f4;p 1.r O.0" }, { "whole, blended", "i TEXCOORD0 i1 l;c Many;p 0.0 1.0;" TO "p 1.r O.0" },
        }; for (const auto &x : bad) { printf("%s\n", x.what); ID3DBlob *z = join(x.text); if (z && strstr(x.text, STD) == x.text && strstr(x.text, TO "p")) draw(0, z); }
        static const char ok[] = STD "c Same;p 0.0 1.0;" TO "p 1.r O.0"; static const char *const to[] = { "ps_4_0", "ps_3_0", "vs_4_0", "lib_4_0", "gs_4_0", "PS_4_0", "ps_6_0", "", 0 }; static const char *const as[] = { "main", "other", "", 0 };
        for (const char *t : to) { printf("target %s\n", t ? t : "none"); join(ok, t); } for (const char *e : as) { printf("called %s\n", e ? e : "nothing"); join(ok, "ps_4_0", 0, 0, e); }
        static const struct lib wrong[] = { { "q", 0, 99, 0, 99, 99, 99 } }, same[] = { { "", 0, 1, 0, 1, 0, 0 }, { "", 0, 2, 0, 3, 2, 0 } }, clash[] = { { "a", 0, 1, 0, 1, 0, 0 }, { "b", 0, 1, 0, 1, 0, 0 } }; static const struct lib loose[] = { { "", 0, 99, 0, 99, 99, 99 } }; printf("nothing bound\n"); join(STD "c Pick;p 0.1 1.0;" TO "p 1.r O.0", "ps_4_0", loose, 1); printf("nothing bound, nothing needed\n"); join(ok, "ps_4_0", loose, 1); printf("no such library\n"); join(ok, "ps_4_0", wrong, 1); printf("the same namespace twice\n"); draw(0, join(STD "c Tint;p 0.0 1.0;p 0.2 1.1;" TO "p 1.r O.0", "ps_4_0", same, 2)); printf("the same place twice\n"); join(STD "c a:Tint;c b:Tint;p 0.0 1.0;p 0.2 1.1;p 1.r 2.0;p 0.2 2.1;" TO "p 2.r O.0", "ps_4_0", clash, 2);
        { ID3D11FunctionLinkingGraph *g = graph(ok, 0); ID3DBlob *h = 0; HRESULT hr = g->GenerateHlsl(0, &h); printf("hlsl before %08lx %s", hr, h ? "made" : "null"); ID3D11ModuleInstance *i = 0; g->CreateModuleInstance(&i, 0); hr = g->GenerateHlsl(0, &h); printf(", after %08lx %s", hr, h ? "made" : "null"); hr = g->GenerateHlsl(1, &h); printf(", flags %08lx", hr); hr = i->BindResource(0, 1, 1); printf(", binding a graph %08lx\n", hr); ID3D11ModuleInstance *j = 0; hr = g->CreateModuleInstance(&j, 0); printf("a second instance %08lx %s", hr, j == i ? "the same" : j ? "another" : "null"); ID3D11LinkingNode *n = 0; hr = g->CallFunction("", px, "Same", &n); printf(", a call after that %08lx\n", hr); }
        { ID3D11FunctionLinkingGraph *g = 0; ID3D11LinkingNode *n = 0; ID3DBlob *e = (ID3DBlob *)1; mkgraph(0, &g); HRESULT hr = g->GetLastError(&e); printf("no error yet %08lx %s", hr, e == (ID3DBlob *)1 ? "untouched" : e ? "said" : "null"); g = 0; mkgraph(0, &g); hr = g->CallFunction(0, px, "Same", &n); printf(", no namespace %08lx %s", hr, n ? "made" : "null"); g = 0; mkgraph(0, &g); hr = g->SetInputSignature(0, 0, &n); printf(", no inputs %08lx", hr); hr = g->CallFunction("", px, "Same", &n); printf(", then %08lx\n", hr); }
        { ID3D11FunctionLinkingGraph *g = graph(STD "c a:Two;c Pair;c Rows;c Lines;p 0.1 1.0;p 0.2 1.2;p 1.1 2.0:xyz;p 1.2 2.0:w;p 0.0:wz 2.1:yx;p 2.r 3.0;p 3.r 4.0;p 0.0:zzzz 2.1:zw;" "o SV_TARGET f4;o SV_TARGET1 f2;p 4.r O.0;p 1.2 O.1", 0); ID3DBlob *h = 0; if (SUCCEEDED(g->GenerateHlsl(0, &h)) && h) printf("%s\n", (char *)h->GetBufferPointer()); }
        { ID3D11Linker *k = 0; ID3D11ModuleInstance *i = 0, *j = 0; ID3DBlob *o = 0; mklink(&k); px->CreateInstance("", &i); printf("slots"); for (UINT s = 13; s < 18; s++) { ID3D11ModuleInstance *m = 0; px->CreateInstance("", &m); printf(" %u %08lx", s, m->BindConstantBuffer(0, s, 0)); } printf("\n"); k->UseLibrary(i); graph(ok, &j); HRESULT hr = k->Link(j, "main", "ps_4_0", 0, &o, 0); printf("link %08lx", hr); hr = k->UseLibrary(j); printf(", a graph as a library %08lx", hr); printf("\n"); }
        { ID3D11Linker *k = 0; ID3D11ModuleInstance *i = 0; ID3DBlob *o = 0; mklink(&k); px->CreateInstance("", &i); HRESULT hr = k->UseLibrary(0); printf("no library %08lx", hr); k->UseLibrary(i); hr = k->Link(i, "Same", "ps_4_0", 0, &o, 0); printf(", link a library %08lx", hr); hr = k->Link(0, "main", "ps_4_0", 0, &o, 0); printf(", link nothing %08lx", hr); hr = k->AddClipPlaneFromCBuffer(0, 0); printf(", clip plane %08lx\n", hr); }
    }
    return 0;
}
