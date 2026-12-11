# M3 及以后的芯片：开发手册

- 状态（2026-12-11 用户决定）：
  - **兼容 M3 以后的芯片，尽可能用满它们的性能**：用户原话「也兼容 M3，尽可能发挥性能」。
  - **只有在真机上才能验证的专门优化推迟**：用户原话「我们暂时做不了 M3+」。
- 原因：开发机是 M2 Max，手上没有 M3 以后的 Mac，测不了。GitHub 的 macOS 运行器也没有能用的 GPU（ADR 0031），
  图形和虚拟化相关的东西只能在真机上测。
- 所以现在的做法是：所有代码按「运行时检测能力」写，新芯片有的能力自动用上，没有的退回原来的做法；
  再让有新芯片的人能方便地跑测试、交回结果（B67、B68）。
- 这份手册写给以后接手的人（人或 agent）：现在的代码在 M3 以后的芯片上处于什么状态，那些芯片多了什么能用，
  拿到真机后先测什么，平时写代码要注意什么。

## 什么时候开始做专门的优化

满足任意一条，就在 STATUS.md 的「等用户」里提醒用户，由用户决定要不要开始：

1. M2 上能稳定跑 D3D11 游戏（主线 M2 图形做完）。
2. Asahi Linux 宣布 M3 及以后的显卡有了加速（2026 年 11 月时 M3 能装、能用，但还没有显卡加速）。
3. 有人能提供 M3 及以后的 Mac 来测（贡献者的机器，或者带 GPU 的 CI 运行器）。

## 现在的代码在 M3 以后的芯片上：应该能用，但没测过

Keainie 没有任何按芯片型号分支的代码。用到的东西对芯片的要求：

| 部分 | 要求 | M3 以后 |
|---|---|---|
| Keainie Wine（x86_64，跑在 Rosetta 2 上） | Apple 芯片 + Rosetta 2 | 理论上一样；Rosetta 的期限（macOS 28 起只给部分老游戏留精简版）对所有芯片都一样，见 research/post-rosetta.md |
| DXMT（D3D10/11 → Metal） | Metal 3，M1 起 | 理论上能用；只在 M2（Apple8 GPU 家族）上测过 |
| MoltenVK（运行时自带） | M1 起 | 一样 |
| KosmicKrisp（Mesa 的 Vulkan on Metal，B66） | Metal 4，macOS 26 起，M1 起 | 一样；Mesa 的文档说测试优先 M1、M2 |
| Wine 自带的 vkd3d（D3D12，补丁 0006） | 经 Vulkan | 一样；功能级别受 Vulkan 层限制，和芯片关系不大 |
| QEMU + HVF（可选虚拟机，M7） | Hypervisor.framework | 能用；M3 起多了嵌套虚拟化，见下一节 |

**没测过的风险**（拿到真机时重点看）：
- 图形：M3 起 GPU 换了架构（Dynamic Caching 等），DXMT 的着色器和内存用法只在 M2 上验证过。
- 性能数字：docs/research/ 里的所有数字都是 M2 Max 测的，不能直接拿来说 M3 以后的芯片。
- 显示：新机型的屏幕刷新率、缩放系数不一样，`display-dpi` 检查和 Retina 默认值要再看一遍。

## M3 以后多出来、以后可能用上的东西

| 能力 | 从哪代起 | 对 Keainie 的用处 | 前提 |
|---|---|---|---|
| GPU 硬件光线追踪、网格着色（mesh shading） | M3 | D3D12 的 DXR、网格着色器可以映射到 Metal 的硬件实现 | D3D12 先要做到功能级别 12_0 以上（B48、B49），现在只到 11_0 |
| 嵌套虚拟化 | M3，macOS 15 起 | 可选虚拟机里的 Windows 能用 WSL2、Hyper-V 这类功能 | 苹果的 Virtualization.framework 目前只对 Linux 客户机公开（`VZGenericPlatformConfiguration.isNestedVirtualizationSupported`）；QEMU 走 Hypervisor.framework 要另外查。本机 M2 实测没有 EL2（`el2_supported=0`） |
| SME（可伸缩矩阵扩展） | M4（待核实） | 将来原生 ARM64 的路线（不靠 Rosetta）里，数学库可以用 | ARM64 路线本身还在等（B18） |

**原则**：都按运行时检测能力来用，不按芯片型号判断。比如 Metal 用 `MTLDevice supportsFamily:`，嵌套虚拟化读
`isNestedVirtualizationSupported`。这样新芯片出来不用改代码。

## 拿到 M3 以后的 Mac 时，先做这些

都在一台干净的环境里做，结果写进 `docs/research/<芯片型号>.md`，和 M2 Max 的数字并排列出：

1. `keainie doctor --json`：记下 `host.chip`、`host.gpu`（显卡型号、核数、Metal 版本、驱动代号）、macOS 版本、Rosetta 状态，确认所有检查项都过。
2. `scripts/smoke.sh target/release/keainie m3test all`：冒烟测试，必过项、图形探针都要过。
3. 图形数字，每项跑 3 次：
   - `tools/d3d11-probe`、`tools/d3d9-probe`（64 位、32 位，窗口和离屏）；
   - `tools/bgfx-bench`：d3d11、d3d12、vulkan 三个后端，离屏，N=10、40、80（research/bgfx-d3d11.md、research/d3d12.md 有 M2 的数字）。
4. 程序：Steam 登录窗口（research/steam.md）、`--shell` 的任务栏（research/shell.md）、视频（research/gstreamer-media.md）。
5. 有差别的地方，先查是芯片的原因、macOS 版本的原因，还是那台机器的设置；不要因为一台机器的结果改默认值。

## 现在就能为新芯片做的（不用真机）

- B67（已做，ADR 0065）：`doctor --json` 的 `host.gpu` 报显卡型号、核数、支持的 Metal 版本和驱动代号，不同芯片上的测试结果才能放在一起比。
- B68（已做，ADR 0073）：`scripts/bench.sh <keainie>` 跑冒烟测试、图形探针和 bgfx-bench，写一份带芯片信息的 Markdown 报告
  （用户名、电脑名、家目录路径换掉，换完再检查一遍，有残留就不写报告）；GitHub 的「硬件测试报告」issue 模板
  （`.github/ISSUE_TEMPLATE/hardware-report.yml`，中英文）让有 M3 以后 Mac 的人把结果贡献回来。上面「先做这些」的 1～3 步就是它。
- 2026-12-11 查过一遍：Keainie 的代码和脚本里没有写死的硬件假设（核数、并行数、屏幕缩放都是运行时读的）。

## 平时写代码要守的约定

- 不写死芯片型号、GPU 家族、核数；要用就在运行时查（`doctor` 的 `host` 已经报芯片型号、性能核和效率核数）。
- 线程数、并行数、缓存大小这类跟着硬件走的值，按运行时读到的核数、内存算，不写成 M2 Max 的数字。
- 性能数字一律写明芯片型号和 macOS 版本。
- 用到只有新芯片才有的功能时，没有就退回原来的做法，不能让 M1、M2 跑不起来。
- 显卡逆向（给 Asahi、KosmicKrisp 贡献）这条线用户已同意（ADR 0048），排在主线之后，只做合法的：净室、只为互操作，
  不碰安全和 DRM，按 [reverse-engineering-policy.md](reverse-engineering-policy.md) 做。

## 参考

- Asahi Linux 支持 M3（2026 年 9 月起，还没有显卡加速）：https://asahilinux.org/2026/09/m2-episode-1/ ；
  https://phoronix.com/news/apple-m3-asahi-linux-2026
- KosmicKrisp（Metal 4，macOS 26 起，Vulkan 1.4 一致性）：https://docs.mesa3d.org/drivers/kosmickrisp.html ；
  Khronos 推荐它代替 MoltenVK（MoltenVK 继续能用）：https://khronos.org/blog/from-portability-to-conformance-a-new-chapter-for-layered-vulkan-on-apple
- 嵌套虚拟化要 M3 起、macOS 15 起：苹果文档 `VZGenericPlatformConfiguration.isNestedVirtualizationSupported`；
  UTM 的说明：https://github.com/utmapp/UTM/issues/6700
