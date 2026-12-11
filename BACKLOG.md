# 待办

每轮取「收益÷工作量」最高、而且没被别的项卡住的一项。收益和工作量都按 1～5 估。
做完的移到最下面「已完成」，附提交号。同一项失败 3 次，写进 `docs/stuck/` 再换下一项。

| 编号 | 项 | 收益 | 工作量 | 比值 | 状态 |
|---|---|---|---|---|---|
| B14 | 环境里已有没开 msync 的 wineserver（比如手动跑的 `wine` 命令留下的）时，用 msync 启动会立刻以退出码 1 结束、日志只有一行 `msync_init Failed bootstrap_look_up`：要识别出来，说清原因，或者退回不用 msync | 3 | 1 | 3.0 | 待做 |
| B2 | 发布预编译 Keainie Wine（`wine-cx*` 标签），钉进 pins，`runtime install` 能直接装 | 5 | 2 | 2.5 | 待做（B1 已通过） |
| B4 | Mono/Gecko 组件：从 WineHQ 官方下载 MSI，钉死 sha256，按环境安装 | 3 | 2 | 1.5 | 待做 |
| B7 | Rosetta 之后的长期路线调研：ARM64 Wine + ARM64EC 的 DXMT + FEX 等转译器 | 3 | 2 | 1.5 | 待做 |
| B8 | msync 收益实测：多线程同步基准，msync 对比 wineserver | 3 | 2 | 1.5 | 待做 |
| B5 | 真实 D3D 程序测试：从源码构建 bgfx 示例（BSD-2）的 D3D11 版本，测帧率 | 4 | 3 | 1.3 | 待做 |
| B9 | GStreamer 音视频组件 | 3 | 3 | 1.0 | 待做 |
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
- B15 帧率稳定在约 120 的原因：macOS 出图上限，不是 DXMT；改用离屏吞吐量做性能对比（ADR 0010）：本轮提交
