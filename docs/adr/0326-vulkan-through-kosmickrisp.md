# 0326 底座的 Vulkan 走 KosmicKrisp，新 OpenGL 叠在它上面

- 日期：2026-12-27
- 状态：已采纳
- 相关：[0110](0110-build-kosmickrisp.md)、[0111](0111-kosmickrisp-not-yet.md)、[实测](../research/vulkan.md)

## 决定

1. 借来的 winevulkan 留着，它要的那张驱动表由底座自己给（`host/src/vulkan.rs`），下面直接接 Mesa 的 KosmicKrisp，不经装载器。
2. 驱动从运行时的 `lib/keainie/libvulkan_kosmickrisp.dylib` 找。没有这个文件、或者系统太旧它起不来，和以前一样答没有 Vulkan。
3. 苹果的 OpenGL 照旧是默认。Zink 那条先放在开关后面，等它自己会挑、快慢也量过再说。

## 为什么

- 以前底座完全没有 Vulkan，OpenGL 只有苹果的 2.1 和 4.1 核心版。一批新一点的软件两样都要不到，不是哪一款的毛病。
- 默认运行时用的 MoltenVK 没有几何着色器，也叠不起 Zink。KosmicKrisp 是照 Vulkan 1.4 一致的，2026-12-11 比 D3D12 时它慢，
  那是拿来翻译 D3D12；这回补的是本来一样都没有的地方，D3D12 我们已经自己写。
- 32 位程序拿不到 4 GB 以上的地址，KosmicKrisp 有 `VK_EXT_map_memory_placed`，能指定映到哪。

## 代价

- 驱动 15 MB，要 macOS 26 起。项目最低是 macOS 15，那两版上照旧没有 Vulkan。
- 句柄换来换去的那一层要跟着借来的 winevulkan 的版本走（第 47 版），换 Wine 时要重新核对，测试里钉着表的大小。
