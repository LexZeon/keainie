# 0008 D3D9 暂时留在 wined3d

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
DXMT 只翻译 D3D10/11。D3D9 的候选：Wine 自带的 wined3d（OpenGL 4.1）；DXVK-macOS 的 d3d9 + MoltenVK（停在 2023 年的 v1.10.3）。
本机实测（`tools/d3d9-probe`）：两种 Wine 上 wined3d 都给到 VS/PS 3.0，64 位约 3000～3200 fps，读回正确；
Keainie Wine 的 32 位 4 次全部正常，官方 Wine 的 32 位 4 次里 2 次在启动时崩溃。

## 决定
D3D9 继续走 wined3d，图形后端 `auto` 和 `dxmt` 都不改动 D3D9（DXMT 本来也不替换 d3d9.dll）。

## 后果
- 简单场景没问题；重的 D3D9 游戏可能受 OpenGL 4.1 和 wined3d 的开销限制，要用真实游戏测（BACKLOG B5）。
- 如果实测不够用，再评估 DXVK-macOS 的 d3d9 或其他方案。
