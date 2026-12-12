# 0111：KosmicKrisp 26.3.1 实测比 MoltenVK 慢、功能级别没提高，先不换（B92 第二步）

- 状态：已采用（自主决定）
- 日期：2026-12-11
- 关联：ADR 0100（MoltenVK 被弃用）、0110（KosmicKrisp 的构建）、docs/research/kosmickrisp.md、B48、B49

## 背景
ADR 0110 的 CI 编出了 x86_64 版 KosmicKrisp（run 48917418292：15 MB，只依赖系统库，最低 macOS 26）。B92 写的是
「快了、没少功能才考虑设为默认」。

## 实测（详见 docs/research/kosmickrisp.md）
- 能接上：CrossOver 的 Wine 只在 `CX_ACTIVE_GRAPHICS_BACKEND=wined3d` 时认 `CX_LIBVULKAN`，而且要库直接导出
  vkGetInstanceProcAddr、vkGetDeviceProcAddr、vkCreateMetalSurfaceEXT；Mesa 只导出 ICD 入口，测试时用
  `tools/kosmickrisp-shim` 补上。补上后 Vulkan、D3D12（vkd3d）都能跑，窗口模式能出图。
- 慢：bgfx 离屏，Vulkan 1600 次绘制慢 23%，D3D12 1600 次绘制慢 67%（130 对 392 fps），100 次绘制慢 31%。
- 功能：多了 depth clip、cull distance、管线统计查询池；还是没有几何着色器、流输出，功能级别还是只到 11_0。

## 决定
1. 现在不把 KosmicKrisp 做成组件，也不改默认；Vulkan 路线（B48、B49）继续按 MoltenVK 做。
2. 留着构建脚本、CI 和 `tools/kosmickrisp-shim`（只给测试，不进运行时、不发布）。Mesa 出新的大版本（27.0 起）时
   用同样的方法重测（B92b）；KosmicKrisp 有了几何着色器、流输出（功能级别能到 12_0），或者速度追上 MoltenVK，
   再做组件。到时候改 Wine（win32u 认 ICD 入口，winemac 用 vkGetInstanceProcAddr 判断 surface 扩展），不靠环境变量。

## 后果
- 不改任何用户能看到的东西。
- 记下的接法和数字以后重测直接能用；画面没截图核对，重测时补上。
