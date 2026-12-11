# 0050 Keainie Wine k5 设为默认运行时

- 日期：2026-12-11
- 状态：已采纳（自主决定，B44、B43）

## 背景
k5 在 k4 上加了三个补丁：0004（Windows 任务栏，ADR 0037）、0005（按环境设 Windows 用户名，ADR 0039）、
0006（D3D12 的管线统计查询，ADR 0042）。CI 从干净的 CrossOver 26.3.0 源码构建并发布（标签 wine-cx26.3.0-k5）。

## 决定
- 钉进 pins.rs：sha256 `c9a31fbe8c33ec7a3177a765cc268d3d6fe4650f6dc1215dae202480e11e1c02`，78 953 060 字节
  （本机下载核对过，和发布页记录的一致），设为默认。已有的环境不自动换（`doctor` 的 runtime-current 会列出来，换不换由用户决定）。

## 实测（M2 Max，macOS 27.2.1）
- 全新的根目录从零跑冒烟测试：装 k5 和 DXMT 24 秒，新建环境 15 秒；inspect 1415 个文件全对，必过探针、图形探针全部通过。
- 能力：crossover_user、dllpath_prepend、dxmt_hooks、gecko、gstreamer、in_process_gpu、mono、msync、shell_taskbar、user_name 都是 true。
- D3D11（d3d11-probe，DXMT，离屏），k4 和 k5 交替各 3 次：64 位平均 11578 对 11537 fps（-0.4%），32 位 11037 对 11026（-0.1%），
  都在每次之间约 1% 的波动里，没有变慢。
- `--username pat` 的环境用户目录是 `C:\users\pat`，`%USERNAME%` 是 pat；不给时是 user。这样的环境换到 k4 被拒绝（会找不到存档）。
- `--shell on`：屏幕底部出现任务栏，有开始按钮和正在运行的记事本的按钮。
- D3D12（bgfx，`--graphics wined3d`，离屏）：每帧 100 次绘制 1129 fps，1600 次 366 fps（上次在本地补丁版上是 928、315）。
  窗口模式这次 120.0 fps，正好是屏幕刷新率；上次本地测是 254，原因没查，记进 B49。

## 后果
- README、AGENTS.md、路线图里「要 k5 起（还没发布）」改成现在的默认。
- 用 k4 及以前的环境要用任务栏、改用户名、跑 D3D12，要先 `env set --runtime keainie-wine-cx26.3.0-k5`（用户决定）。
