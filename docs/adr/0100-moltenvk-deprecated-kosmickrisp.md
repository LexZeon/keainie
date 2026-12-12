# 0100：MoltenVK 已被 Khronos 弃用，接班的是 KosmicKrisp；现在不换，Vulkan 路线排进 B92 评估

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：BACKLOG B66（顾问调研 5）、B48、B49、B6；ADR 0008（D3D9 留在 wined3d）

## 核实（官方页面）
- Khronos 博客《From Portability to Conformance》（2026-11-25）：Khronos 已弃用 MoltenVK，GitHub 仓库不再由 Khronos 维护，
  社区尽力维护；已经发出去的 MoltenVK 照常能用。苹果芯片上 macOS 26 起推荐 LunarG 的 KosmicKrisp
  （基于 Metal 4，Vulkan 1.4 一致性测试已通过）；Intel Mac、macOS 26 以前的苹果芯片、iOS 仍推荐 MoltenVK。
  KosmicKrisp 不支持 Intel 平台。https://www.khronos.org/blog/from-portability-to-conformance-a-new-chapter-for-layered-vulkan-on-apple
- Mesa 文档：KosmicKrisp 是 Mesa 里的驱动，要 macOS 26 起，只写了从源码用 meson 构建（Xcode、LLVM 20.1.8 起、libclc 等），
  没提 x86_64。https://docs.mesa3d.org/drivers/kosmickrisp.html
- 顾问说的日期（11-25）对；维基百科写的 10-13 对不上，以 Khronos 博客为准。

## 和我们的关系
- 我们的 Wine 在 Rosetta 下以 x86_64 运行，Vulkan 驱动也得是 x86_64：现在运行时里的 libMoltenVK.dylib 是 x86_64，
  和其他依赖库一起从 Gcenx 的 Wine 构建复制来（pins.rs 的 deps_from，本机 `lipo -archs` 核对过）。
- KosmicKrisp 官方只面向苹果芯片原生；有第三方项目自己编了 x86_64 版给 Rosetta 下的 Wine 用（windoof-wine、MetalSharp 的
  发布说明里这样写），没核实、没下载，也不能直接用（外部组件只用官方来源、钉 sha256，LEGAL.md）。
- 受影响的是 Vulkan 这条路：D3D12（vkd3d → MoltenVK，B48、B49，绘制吞吐只有 DXMT D3D11 的 1/4～1/5）、Vulkan 游戏、
  以后 D3D9 走 DXVK 的可能。D3D10/11 走 DXMT 直接到 Metal，不受影响。用户这台是 M2 Max、macOS 27，满足 KosmicKrisp 的条件。

## 决定
1. 现在不换：MoltenVK 照常能用，Gcenx 构建里也还是它；没有 x86_64 的官方 KosmicKrisp 可以钉。
2. 新增 B92：在 CI 上从 Mesa 官方源码（钉版本和 sha256）编 x86_64 的 KosmicKrisp，作为可选组件（不打进运行时，和 DXMT 组件一样单独装），
   只在苹果芯片、macOS 26 起提供；用 bgfx 的 D3D12 测试和 vkd3d 探针跟 MoltenVK 比，快了、没少功能才考虑设为默认，MoltenVK 留作退路。
3. 顾问提到的 DXVK 候选（Sikarugir-App/dxvk v3.2.1，Zlib）这次没查，留在 B66 的说明里，等 B92 有结果再一起看。

## 后果
- B66 改成「已核实」；B49 的分析加上「可能换 KosmicKrisp」这条路。
