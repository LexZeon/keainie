# 待办

每轮取「收益÷工作量」最高、而且没被别的项卡住的一项。收益和工作量都按 1～5 估。
做完的移到最下面「已完成」，附提交号。同一项失败 3 次，写进 `docs/stuck/` 再换下一项。

| 编号 | 项 | 收益 | 工作量 | 比值 | 状态 |
|---|---|---|---|---|---|
| B2 | 发布预编译 Keainie Wine（`wine-cx*` 标签），钉进 pins，`runtime install` 能直接装 | 5 | 2 | 2.5 | 进行中：CI 已发布 wine-cx26.3.0-k1（78,252,952 字节），下一步钉进 pins、本机安装实测、设为默认 |
| B5 | 真实 D3D 程序测试：从源码构建 bgfx 示例（BSD-2）的 D3D11 版本，测帧率 | 4 | 3 | 1.3 | 待做 |
| B19 | macOS 28 测试版（预计 2027 年 6 月）出来后，实测 x86_64 Keainie Wine 还能不能跑，弄清「老游戏」例外怎么界定 | 5 | 1 | — | 等 2027 年 6 月 |
| B18 | 为原生 ARM64 做准备：运行时记录架构，DXMT 按架构选 `aarch64-*` 目录；跟踪上游 Wine ARM64 macOS 和 FEX，CrossOver 27 源码一发布就评估 | 4 | 3 | 1.3 | 待做（真机运行要等 entitlement，见 NEEDS_YOU） |
| B9 | GStreamer 音视频组件 | 3 | 3 | 1.0 | 待做 |
| B20 | 查清 Keainie Wine 在会话收尾时 RpcSs 起不来的根本原因（初始化后马上运行要多等 40 秒；现在靠 env create 等 wineserver 退出绕开）。游戏启动器连着启动游戏时可能也会撞上 | 2 | 2 | 1.0 | 待做 |
| B16 | 窗口模式出图被限在约 120 fps（DXMT、MoltenVK 都是，主屏 280 Hz）：查原因（全屏、游戏模式、CAMetalLayer 设置、窗口是否被遮挡），能解除就解除 | 3 | 3 | 1.0 | 待做 |
| B10 | `keainie env delete`，清理测试环境（现有测试环境：smoke、smoke2、dx、dxw、b13new） | 1 | 1 | 1.0 | 待做 |
| B11 | CI 冒烟：在 CI 上用 Keainie Wine 跑 `cmd` 和探针 | 2 | 2 | 1.0 | 待做 |
| B6 | 依赖库从源码构建，不再借用官方构建的 dylib | 3 | 4 | 0.8 | 待做 |
| B12 | M3 启动器 / Steam | — | — | — | 等顾问对 M3/M4/M5 推迟的意见 |

## 已完成

- 自建 Wine + DXMT，D3D11 本机跑通：3921e7a
- B3 D3D9 路线：探针实测，暂时留在 wined3d（ADR 0008）：51a16c4
- B1 CI 上复现 Keainie Wine 构建：wine.yml 运行 48713084411 通过（3921e7a）
- B13 程序崩溃时 `run` 不再卡住（ADR 0009）：ade771c
- B15 帧率稳定在约 120 的原因：macOS 出图上限，不是 DXMT；改用离屏吞吐量做性能对比（ADR 0010）：cd3b2ba
- B14 msync 和正在运行的 wineserver 不一致时不再直接失败（Wine 补丁 0002，ADR 0011）：851eba7
- B8 msync 收益实测：事件来回 4.5 倍、互斥体 19.5 倍、等待 105 倍（ADR 0013）：7001b6e
- B7 Rosetta 之后的路线调研（收益从 3 上调到 5：本机已是 macOS 27，苹果说这是最后一个支持 Rosetta 的版本）（ADR 0014）：8c2db7a
- B4 启用 Mono 和 Gecko：官方构建已带要求的版本，不用另外下载；.NET 和网页控件 64/32 位实测通过（ADR 0015）：本轮提交
