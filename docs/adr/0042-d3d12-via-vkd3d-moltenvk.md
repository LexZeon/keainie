# 0042 D3D12 先走 Wine 自带的 vkd3d → MoltenVK；补上 MoltenVK 缺的管线统计查询

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
D3D12 是近几年大作的主流。可选的路：
- Apple 的 D3DMetal：LEGAL.md 规定不打包、不自动下载、不改动，不能用。
- DXMT：只做 D3D10/11，D3D12 还在开发、没发布。
  （更新，2026-12-12：主分支已有 `src/d3d12`；v0.81 的发布说明说「大致能用，但很早期」，近期不发布，想试要自己编。我们编一个测试版来量，见 ADR 0116、B97。）
- vkd3d-proton：要求的 Vulkan 特性比 Wine 自带的 vkd3d 多得多，MoltenVK 缺的更多。
- Wine 自带的 vkd3d：k3 本来就带（编进了 wined3d.dll），配上 k3 带的 MoltenVK 就是一条现成的路。

实测（docs/research/d3d12.md）：k3 上 D3D12 程序跑不起来。一是 DXMT 的 dxgi 和 Wine 的 d3d12 配不上；二是 MoltenVK
不支持管线统计查询，D3D12 又规定必须有，程序不检查就崩。

## 决定
- 先用 Wine 自带的 vkd3d → MoltenVK 这条路，不另引入 vkd3d-proton。
- 补丁 0006：Vulkan 不支持管线统计查询时，查询堆照样建出来，结果全是 0（LGPL，只改 vkd3d 的两个文件）。随 k5 发布。
- 暂时要 `--graphics wined3d` 才能用 D3D12（文档写明）；让 DXMT 的环境里 D3D12 也能用记为 B48。
- 如实写明限制：功能级别只到 11_0，要求 12_0 以上的游戏建不出设备；吞吐约是 DXMT D3D11 的 1/4～1/5。

## 后果
- 补丁后 bgfx 的 D3D12 后端在 Mac 上能跑，画面正确；离屏 1600 次绘制 315 fps（补丁前崩溃）。
- 不影响 D3D11（DXMT）和别的东西：只改管线统计查询堆、只在 Vulkan 报「功能不存在」时生效。
