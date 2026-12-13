# 真实引擎测试：bgfx 走 D3D11（B5，2026-12-11 实测）

本机：M2 Max，macOS 27.2.1，主屏 280 Hz。运行时：Keainie Wine `keainie-wine-cx26.3.0-k1`（预编译版），DXMT v0.81，msync。

## 测试程序

- [bgfx](https://github.com/bkaradzic/bgfx) 是很多游戏和工具在用的跨平台渲染引擎（BSD-2）。它的 D3D11 后端用的是真实游戏常见的
  那一套调用：常量缓冲每次绘制都更新、状态对象缓存、输入布局、交换链等，比我们自己写的探针更接近真实游戏。
- `tools/bgfx-bench/build.sh`：按钉死的提交浅克隆 bx `8f7b191c`、bimg `8ac8ecf8`、bgfx `61b4c8ba` 到 `~/.keainie/build/bgfx`
  （不进本仓库），用 Homebrew 的 mingw-w64 交叉编译（约 35 秒）。我们自己的 `bench.cpp`（MIT）链接它们。
- `bgfx-bench.exe <d3d11|d3d12|vulkan|opengl> <window|offscreen> [秒数] [N] [宽 高] [帧延迟] [图片.bmp]`：画 N×N 个转动的立方体，每个一次绘制调用。
  离屏时测完再读回固定的一帧，打印 `image_covered`、`image_mean`、`image_grid`，换后端比这几个数看画面对不对（ADR 0170）。
  帧延迟默认 0，和 bgfx 的默认一样。
  `offscreen` 不建交换链，不受窗口出图上限影响（ADR 0010）。打印帧率和每帧在程序自己线程里提交绘制所花的时间。
  画面是否正确由 `tools/d3d11-probe` 的像素读回检查，这里核对后端类型和每帧绘制数。

## 结果

下面的数字都是最终版 `bench.cpp` 测的（立方体由代码生成，面朝外的是逆时针，bgfx 默认剔除顺时针的面）。

### DXMT 的绘制吞吐（64 位，离屏）

| 每帧绘制数 | fps | 每秒绘制数 |
|---|---|---|
| 100（N=10） | 12809 | 128 万 |
| 1600（N=40） | 1637 / 1641 / 1642（另有一次 1122，是离群值） | 约 263 万 |
| 6400（N=80） | 422.5 | 270 万 |
| 25600（N=160） | 97.2 | 249 万 |

每秒约 250～270 万次绘制，随绘制数线性。程序线程自己提交 1600 次只用 0.138 毫秒，时间主要花在 bgfx 的渲染线程调用 D3D11（DXMT）上。

### 32 位：x87 浮点在 Rosetta 下慢 8 倍

同一份源码，32 位分别用 x87 和 SSE 做浮点运算（`-mfpmath=sse`；bgfx 的 32 位库默认是 x87），离屏 N=40，交替各 3 次：

| | fps | 每帧提交（毫秒） |
|---|---|---|
| i686，x87 | 79.8 / 79.8 / 79.9 | 12.52 / 12.52 / 12.50 |
| i686，SSE | 623.4 / 624.0 / 623.2 | 0.264 / 0.264 / 0.266 |
| x86_64 | 1637.2 / 1641.1 / 1642.1 | 0.138 / 0.139 / 0.138 |

- 只换浮点指令，帧率差 7.8 倍，程序线程的 CPU 时间差 47 倍：Rosetta 2 模拟 x87 指令非常慢。用 x87 做浮点的老 32 位游戏
  （早年的 MSVC 默认就是 x87）在 Mac 上会明显受这个影响，和 Keainie、Wine、DXMT 都无关。记为已知限制，BACKLOG B21。
- 即使用 SSE，32 位也比 64 位慢约 2.5 倍（N=40：623 对 1640 fps；N=160：41.9 对 97.2 fps），来自 WoW64 的 32→64 位转换和 Rosetta 的 32 位代码。

### 后端对比（64 位，N=160，每帧 25600 次绘制）

| 路线 | 窗口 fps | 离屏 fps |
|---|---|---|
| D3D11 → DXMT → Metal | **55.4** | 97.2 |
| Vulkan → MoltenVK → Metal（bgfx 的 Vulkan 后端） | 105.2 | — |
| D3D11 → wined3d（同一个 Keainie Wine，`--graphics wined3d`） | 崩溃（wined3d 内部空指针） | 崩溃 |
| OpenGL（bgfx 的 GL 后端） | 初始化失败，bgfx 退回 D3D11 | — |

- **DXMT 在窗口里，重负载时吞吐量减半**（55.4 对离屏 97.2），而同样负载下 MoltenVK 的窗口出图有 105.2。原因已查明，
  是 DXMT 的一个 bug，见下面「窗口吞吐量减半的原因」。轻负载时窗口模式是 120 fps（出图上限，见 graphics-m2.md），那是另一回事。
- 离屏 N=40 时 bgfx 的 Vulkan 后端 5475 fps，D3D11（DXMT）约 1640 fps。两个后端在 bgfx 里实现方式不同（Vulkan 后端不需要每次
  绘制都映射常量缓冲），这个差别不全是翻译层造成的，只作参考。bgfx 的 Vulkan 无窗口模式在退出时崩在 bgfx 自己的代码里（释放后使用）。
- wined3d 跑不了 bgfx 的 D3D11，再次说明 D3D11 程序离不开 DXMT。

## 窗口吞吐量减半的原因（B16，2026-12-11 查明）

**结论**：bgfx 默认调用 `IDXGIDevice1::SetMaximumFrameLatency(0)`。按微软文档，0 表示恢复默认的 3 帧（有效范围 1～16）。
DXMT v0.81（以及目前上游最新代码）把 0 原样存成命令队列的最大帧延迟，于是 `PresentBoundary()` 在交出第 N 帧之后，等的是
第 N 帧**自己**在 GPU 上跑完。CPU 和 GPU 不再并行，吞吐量正好减半。离屏模式不调用 Present，所以不受影响。

**怎么查到的**：

1. 用 macOS 自带的 `sample` 对测试进程采样 3 秒（只采自己的进程，不需要 sudo；Rosetta 下的进程也能采）。各线程空等的比例：
   程序主线程 88%（在等 bgfx 渲染线程），bgfx 渲染线程 44%（在 `NtWaitForMultipleObjects`），DXMT 编码线程 64%（在等活干），
   DXMT 完成线程大部分时间也空闲，`waitUntilCompleted` 只占 8%。没有线程卡在 `nextDrawable`，GPU 也没被占满：
   是渲染线程在 Present 里等。
2. 读 DXMT 源码：`d3d11_device.cpp` 的 `SetMaximumFrameLatency` 直接 `cmd_queue_.SetMaxLatency(MaxLatency)`；
   `dxmt_command_queue.hpp` 的 `PresentBoundary()` 等 `frame_count - max_latency_`。交换链上的同名接口倒是把 0 当错误处理了。
3. 给 `bgfx-bench` 加了第 7 个参数 `latency`，显式传 3（bgfx 会原样传下去），交替各 3 次，N=160，窗口：

| 最大帧延迟 | fps |
|---|---|
| 0（bgfx 默认） | 55.6 / 55.8 / 56.4 |
| 3 | 97.9 / 99.0 / 99.3 |

传 3 以后窗口和离屏（97.2）一样快。

**修复**：`patches/dxmt/0001-d3d11-frame-latency-0-means-default.patch`（LGPL），0 改成 3，大于 16 返回
`DXGI_ERROR_INVALID_CALL`。构建见下面「自建 DXMT 实测」。
在那之前，自己能改代码的程序可以显式设置帧延迟（bgfx：`init.swapChain.maxFrameLatency = 3`）。

## 自建 DXMT 实测（B22，2026-12-11）

用户装好 Xcode 27.2 以后，`xcodebuild -downloadComponent MetalToolchain` 下载了 Metal 工具链（839 MB），本机就能构建 DXMT：
`scripts/build-dxmt.sh <工作目录> <Keainie Wine 构建目录>`。LLVM 15.0.7 和 DXMT v0.81 都按钉死的提交取源码并核对提交号，
打上 `patches/dxmt/`，64 位和 32 位都编。M2 Max 上从零构建 280 秒（LLVM 约 3.5 分钟，DXMT 约 1 分钟）。

- 产物和官方发布包的目录结构一样。`dxgi.dll`、32 位 `d3d11.dll` 和官方逐字节同样大小；`winemetal.so` 31.7 MB（官方 32.1 MB），
  最低系统 15.0（和官方一样），链接的是我们自己 Keainie Wine 的 `winemac.so`、`ntdll.so`。
- 没有构建 `nvapi64.dll`、`nvngx.dll`（官方包里有，默认不启用，要 `DXMT_ENABLE_NVEXT=1`）。
- 用 `KEAINIE_DXMT=<目录>` 让 `keainie run` 用自建的这份，不影响已装的官方版。

交替实测（kw 环境，Keainie Wine，bgfx-bench，1280x720）：

| 场景 | 官方 v0.81 | 自建 v0.81-k1 |
|---|---|---|
| 64 位窗口，每帧 25600 次绘制，帧延迟 0 | 49.5 / 50.1 / 50.2 | **93.6 / 93.2 / 94.7** |
| 64 位窗口，每帧 25600 次绘制，帧延迟 3 | 94.1 | 94.0 |
| 64 位离屏，每帧 1600 次绘制 | 1661 / 1688 / 1676 | 1694 / 1692 / 1687 |
| 64 位离屏，每帧 25600 次绘制 | 101.0 | 102.8 |
| 32 位窗口，每帧 25600 次绘制，帧延迟 0 | 23.5 | **39.3** |
| D3D11 探针（离屏，像素读回核对），64 / 32 位 | 11981 / 11082 | 12200 / 11151 |

受影响的程序快 67%～89%，帧延迟不为 0 的和离屏的都没有变化（差别在 1% 以内）。

### CI 构建的发布包（dxmt-v0.81-k1）

`.github/workflows/dxmt.yml` 在 GitHub 的 macos-15 机器上构建（ADR 0020），用的工具链版本和本机不同，64 位 `d3d11.dll`、`winemetal.so`
的大小略有差别。交替实测（同一天，同样的设置）：

| 场景 | 官方 v0.81 | 本机构建 | CI 构建 |
|---|---|---|---|
| 64 位窗口，每帧 25600 次绘制，帧延迟 0 | 55.9 / 55.9 / 56.1 | 98.2 / 98.2 / 98.4 | 98.3 / 98.5 / 98.6 / 98.2 / 97.8 / 98.4 |
| 32 位窗口，同上 | 24.7 | 40.5 | 41.0 |
| 64 位窗口，帧延迟 3 | 98.6 | — | 98.6 |
| 64 位离屏，每帧 1600 次绘制 | 1698 | — | 1690 |
| D3D11 探针，64 / 32 位 | — | — | 12066 / 11571，都通过 |

CI 的包和本机构建一样快，已设为默认组件（ADR 0021）。
