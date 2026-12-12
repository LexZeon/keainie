# KosmicKrisp 和 MoltenVK 比（B92，2026-12-11）

结论：Mesa 26.3.1 的 KosmicKrisp（x86_64，Rosetta 下）能接上我们的 Wine，Vulkan 和 D3D12（vkd3d）都能跑、能出图到窗口，
但比运行时自带的 MoltenVK 1.4.1 慢（D3D12 慢 31%～67%），功能级别还是只到 11_0（没有几何着色器、流输出），
对 D3D12 游戏没有实质好处。先不换（ADR 0111），Mesa 出新的大版本再用同样的方法重测。

## 条件

- M2 Max，macOS 27.2.1；机器负载 8～10（用户的 Steam 开着），两个驱动交替跑，每项各两次。
- 运行时 keainie-wine-cx26.3.0-k5，测试环境 k5probe；D3D12 那几项临时改成 `--graphics wined3d`（用 DXMT 时 D3D12
  建不出设备，见 d3d12.md、B48），测完改回 auto。
- MoltenVK：运行时自带的 1.4.1。KosmicKrisp：Mesa 26.3.1，CI run 48917418292（提交 0033d90，ADR 0110）编的 x86_64 版，
  15 MB，只依赖系统库和框架，最低 macOS 26.0。
- 测试程序：`tools/bgfx-bench`（64 位），画 40×40（或 10×10）个转动的立方体，每个一次绘制调用，离屏 5 秒。

## 怎么接上 Wine

- CrossOver 的 win32u 用 dlopen 打开 `libMoltenVK.dylib`。CW HACK 25909 允许用 `CX_LIBVULKAN` 换成别的库，但只在
  `CX_ACTIVE_GRAPHICS_BACKEND=wined3d` 时生效（`dlls/win32u/vulkan.c` 的 `vulkan_init_once`），Keainie 现在不设这个变量。
- win32u 要求库直接导出 `vkGetInstanceProcAddr`、`vkGetDeviceProcAddr`；Mesa 的驱动只导出 ICD 入口（`vk_icd*`）。
- winemac 只用 `dlsym` 看库里有没有 `vkCreateMetalSurfaceEXT`，决定把 `VK_KHR_win32_surface` 映射成 `VK_EXT_metal_surface`
  还是 MoltenVK 专有的 `VK_MVK_macos_surface`（`dlls/winemac.drv/vulkan.c`）。KosmicKrisp 只有前者，不导出这个符号时
  vkd3d 要的 `VK_KHR_win32_surface` 就没了：`D3D12CreateDevice` 失败，bgfx 退回 Vulkan。
- `tools/kosmickrisp-shim`：一层 x86_64 的小库，导出这三个函数、转给驱动，只给测试用：

  ```
  tools/kosmickrisp-shim/build.sh <CI 产物里的 x86_64 目录>
  CX_ACTIVE_GRAPHICS_BACKEND=wined3d CX_LIBVULKAN=$PWD/target/kosmickrisp-shim/libkeainie-kk.dylib keainie run <环境> <程序>
  ```

  正式用的话应该改 Wine（win32u 认 ICD 入口，winemac 用 vkGetInstanceProcAddr 判断），不靠环境变量和这一层。

## 数字（fps，越高越好）

| 测试 | MoltenVK | KosmicKrisp | KosmicKrisp 比 MoltenVK |
|---|---|---|---|
| Vulkan，离屏，1600 次绘制 | 5990.8 / 6154.3 | 4652.8 / 4636.4 | 慢 23% |
| D3D12（vkd3d），离屏，1600 次绘制 | 392.7 / 391.9 | 129.7 / 129.7 | 慢 67% |
| D3D12（vkd3d），离屏，100 次绘制 | 1212.7 | 836.3 | 慢 31% |
| D3D12，窗口 1280×720，1600 次绘制 | 120.0 | 116.4 | 都到了后台窗口的 120 上限（ADR 0118），比不出快慢 |
| Vulkan，窗口 1280×720，1600 次绘制 | 119.6 | 120.0 | 同上 |

- KosmicKrisp 的 Vulkan 离屏 100 次绘制（D3D12 建不出设备、退回 Vulkan 的那次）也是 4664.6，和 1600 次差不多：
  每帧有一块固定开销（约 0.21 毫秒），MoltenVK 约 0.16 毫秒。
- D3D12 每次绘制的开销 KosmicKrisp 大得多：1600 次绘制每秒 21 万次，MoltenVK 63 万次。

## 功能（vkd3d 自己报的，`VKD3D_DEBUG=warn`）

- KosmicKrisp 有、MoltenVK 没有：depth clip enable、`shaderCullDistance`、`viewportSubPixelBits` 达到 11_0 的要求；
  管线统计查询池建得出来（补丁 0006 的模拟用不上；功能位照样报不支持，结果对不对没查）。
- 两边都没有：`geometryShader`、流输出（stream output）；功能级别 11_1、12_0、12_1、12_2 都不支持，只到 11_0。
  要求 12_0 的游戏两边都建不出设备。

## 没做的

- 画面没截图核对：bgfx-bench 的 `RESULT ok` 只看渲染器和绘制数，不看像素。
- 运行时里没有 Windows 版 vulkaninfo；扩展列表是从 Wine 的 `+vulkan` 日志里看的。
- 离屏的 Vulkan 测试两个驱动退出时都崩在 bgfx-bench 里（`0x0def0dee…`，结果已经打印），窗口模式不崩，和驱动无关。
- 原生 arm64 的 KosmicKrisp 会快多少：我们的 Wine 是 x86_64，用不上。
