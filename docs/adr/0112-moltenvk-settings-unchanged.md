# 0112：MoltenVK 的设置不改默认：唯一变快的「关参数缓冲」会让 D3D12 描述符上限缩到 128（B49 第一步）

- 状态：已采用（自主决定）
- 日期：2026-12-11
- 关联：B49、ADR 0111、docs/research/d3d12.md

## 背景
B49：D3D12（vkd3d → MoltenVK）的绘制吞吐只有 DXMT D3D11 的 1/4～1/5。先看 MoltenVK 自己的设置（环境变量 `MVK_CONFIG_*`）
有没有能直接用的；Keainie 现在一个也不设，只在用户自己设了时记进日志（runlog.rs）。

## 测量
bgfx-bench 64 位，D3D12，离屏 5 秒，1600 次绘制，k5 运行时，测试环境临时改 `--graphics wined3d`；机器负载约 9，
8 种设置轮流跑两轮（fps）：

| 设置 | 第一轮 | 第二轮 |
|---|---|---|
| 默认 | 392.8 | 389.9 |
| `MVK_CONFIG_SYNCHRONOUS_QUEUE_SUBMITS=0` | 380.2 | 378.5 |
| `MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS=0` | 414.4 | 415.6 |
| `MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS=1` | 390.2 | 382.1 |
| `MVK_CONFIG_PREFILL_METAL_COMMAND_BUFFERS=2` | 387.7 | 375.0 |
| `MVK_CONFIG_USE_MTLHEAP=1` | 393.5 | 393.0 |
| `MVK_CONFIG_LOG_LEVEL=1` | 380.3 | 393.3 |
| `MVK_CONFIG_USE_COMMAND_POOLING=0` | 359.3 | 361.3 |

bgfx 自己每帧提交只用 0.134 毫秒，每帧约 2.5 毫秒几乎都花在 D3D12 → Vulkan → Metal 这一路。

## 决定
1. 不改默认。唯一稳定变快的是关掉 Metal 参数缓冲（快约 6%），但 vkd3d 读到的描述符上限随之缩小：每个着色器阶段
   采样图像 1000000 → 128、采样器 1024 → 16、常量缓冲 1000000 → 31（vkd3d 的 trace 对比）。bgfx 只用几个描述符不受影响，
   真实的 D3D12 游戏用大的描述符堆，会建不出来或者画错。6% 不值得。
2. 关掉命令池（慢 8%）、同步提交改异步（慢 3%）也都不要。
3. B49 剩下的是找每次绘制的开销在哪一层（vkd3d、MoltenVK 还是 Rosetta）。这次用 `sample` 采样时找不到测试程序的进程
   （`keainie run` 报的是启动它的进程，测试程序本身在 ps 里看不到），等机器空闲时换个办法（比如 Instruments 或在程序里
   打印自己的 pid）再做。

## 后果
- 用户那边什么都不变。数字记在这里，以后 MoltenVK 升级或换 KosmicKrisp 时可以对照。
