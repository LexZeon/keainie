# 0023 Keainie Wine 的 32 位部分用 SSE 做浮点运算

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
Rosetta 下 x87 浮点极慢（B21）。程序自己的 x87 代码改不了，但程序调用的 Wine 32 位 DLL 是我们编译的：现在全用 x87
（mingw 的 i686 编译器默认如此，d3dx9_43 里 12224 条 x87 指令、0 条 SSE）。

## 决定
build-wine.sh 配置时加 `i386_CFLAGS="-g -O2 -msse2 -mfpmath=sse"`，只改 32 位 PE 部分，随 Keainie Wine k2 发布。

## 理由（实测，详见 docs/research/x87-rosetta.md）
- 32 位 D3DXMatrixMultiply 每秒 30 万次 → 1.14 亿次（380 倍），D3DXMatrixInverse 201 倍，msvcrt 的 sin 14 倍、pow 25 倍；
  算出的值完全一致。
- bgfx 32 位、D3D9/D3D11 探针没有变化（差别小于测量波动）；D3D9、D3D11、mshtml、.NET 探针都通过。
- Mac 上的 32 位 Windows 程序都跑在 Rosetta 下，SSE2 一定有，没有兼容性代价。CodeWeavers 在 WineConf 2022 也说过
  他们用 `-mfpmath=sse` 构建 Wine。
- DXMT 不用改：它的 meson.build 已经给 32 位加了 SSE 选项。

## 发布后复测
k2（CI 构建）从发布页装好后复测，结果和本机一致；bgfx 32 位平均低约 0.7%（40.88 → 40.59），在测量波动边缘，
记为 B25 继续查。数学密集的调用快 10～380 倍，保留这个改动。

## 后果
- 32 位调用约定要求浮点返回值放在 x87 寄存器里，所以 msvcrt 的函数仍比 64 位慢 5～7 倍。
- 程序自己的 x87 代码照样慢；Rosetta 没有官方开关，修改 Rosetta 的第三方做法违反 LEGAL.md，不用。
